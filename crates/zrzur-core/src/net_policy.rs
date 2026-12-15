//! Network rules shared by the clients: which redirects are followed and
//! which server addresses are accepted.
//!
//! - Redirects stay on the origin the request started on, so a header we
//!   add ourselves (the session or bot token) never reaches another site
//!   (reqwest only drops `Authorization`/`Cookie` on a host change).
//! - A server address is `https`/`wss`, or plain `http`/`ws` on this
//!   machine only (local development).

use reqwest::Url;

/// Most hops a request may take
pub const MAX_REDIRECTS: usize = 10;

/// A redirect from a request that started at `first` to `next` is followed
/// only when it keeps the same origin (scheme, host and port).
pub fn redirect_allowed(first: &Url, next: &Url) -> bool {
    first.origin() == next.origin()
}

/// reqwest's redirect policy for [`redirect_allowed`]: another origin stops
/// the request with an error.
pub fn same_origin_redirects() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        let allowed = attempt
            .previous()
            .first()
            .is_some_and(|first| redirect_allowed(first, attempt.url()));
        if attempt.previous().len() > MAX_REDIRECTS {
            attempt.error("too many redirects")
        } else if allowed {
            attempt.follow()
        } else {
            attempt.error("redirect to another site refused")
        }
    })
}

/// The host is this machine (`localhost`, `127.0.0.0/8`, `::1`)
pub fn is_loopback(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase();
    host == "localhost" || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// An API (or file server) address the app may talk to: `https`, or
/// `http` on this machine only
pub fn api_url_allowed(text: &str) -> bool {
    match Url::parse(text) {
        Ok(u) => match u.scheme() {
            "https" => u.host().is_some(),
            "http" => is_loopback(&u),
            _ => false,
        },
        Err(_) => false,
    }
}

/// An events socket address: `wss`, or `ws` on this machine only
pub fn ws_url_allowed(text: &str) -> bool {
    match Url::parse(text) {
        Ok(u) => match u.scheme() {
            "wss" => u.host().is_some(),
            "ws" => is_loopback(&u),
            _ => false,
        },
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn redirects_keep_origin() {
        let first = u("https://api.zrzur.com/users/@me");
        assert!(redirect_allowed(&first, &u("https://api.zrzur.com/other")));
        assert!(!redirect_allowed(&first, &u("https://evil.example/")));
        assert!(!redirect_allowed(&first, &u("http://api.zrzur.com/x")), "downgrade");
        assert!(!redirect_allowed(&first, &u("https://api.zrzur.com:8443/x")), "port");
        assert!(!redirect_allowed(&first, &u("https://cdn.zrzur.com/x")), "other host");
    }

    #[tokio::test]
    async fn redirect_policy_refuses_other_site() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        // a tiny server: /same redirects to itself, /away to another origin
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = std::sync::Arc::new(parking_lot::Mutex::new(Vec::<String>::new()));
        let seen2 = seen.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut s, _)) = listener.accept().await else { return };
                let mut buf = vec![0u8; 4096];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("").to_string();
                seen2.lock().push(req.clone());
                let reply = match path.as_str() {
                    "/same" => "HTTP/1.1 302 Found\r\nLocation: /done\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string(),
                    // another origin: same host, another port
                    "/away" => "HTTP/1.1 302 Found\r\nLocation: http://localhost:9/x\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string(),
                    _ => "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_string(),
                };
                let _ = s.write_all(reply.as_bytes()).await;
            }
        });
        let client = reqwest::Client::builder().redirect(same_origin_redirects()).build().unwrap();
        let ok = client
            .get(format!("http://127.0.0.1:{port}/same"))
            .header("X-Session-Token", "t")
            .send()
            .await
            .unwrap();
        assert_eq!(ok.text().await.unwrap(), "ok");
        let away = client.get(format!("http://127.0.0.1:{port}/away")).send().await;
        assert!(away.is_err(), "a redirect to another origin is refused");
        assert_eq!(seen.lock().len(), 3);
    }

    #[test]
    fn server_addresses() {
        assert!(api_url_allowed("https://api.zrzur.com"));
        assert!(api_url_allowed("http://127.0.0.1:54702"));
        assert!(api_url_allowed("http://localhost:14702/"));
        assert!(api_url_allowed("http://[::1]:8000"));
        assert!(!api_url_allowed("http://api.zrzur.com"));
        assert!(!api_url_allowed("http://192.168.1.5:8000"));
        assert!(!api_url_allowed("http://localhost.evil.example"));
        assert!(!api_url_allowed("ftp://api.zrzur.com"));
        assert!(!api_url_allowed("file:///C:/x"));
        assert!(!api_url_allowed("not a url"));
        assert!(ws_url_allowed("wss://events.zrzur.com"));
        assert!(ws_url_allowed("ws://127.0.0.1:54703"));
        assert!(!ws_url_allowed("ws://events.zrzur.com"));
        assert!(!ws_url_allowed("https://events.zrzur.com"));
    }
}
