//! Network rules shared by the clients: which redirects are followed and
//! which server addresses are accepted.
//!
//! - Redirects stay on the origin the request started on, so a header we
//!   add ourselves (the session or bot token) never reaches another site
//!   (reqwest only drops `Authorization`/`Cookie` on a host change).
//! - A server address is `https`/`wss`, or plain `http`/`ws` on this
//!   machine (local development) and on a private network address whose
//!   server the person agreed to use without encryption ([`accept_plain`]).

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

/// A redirect that never leaves TLS: to `https` (any host), or plain
/// `http` between addresses on this machine only. For fetches that carry
/// no token (pictures from other sites, which may sit behind a CDN).
pub fn redirect_keeps_tls(first: &Url, next: &Url) -> bool {
    match next.scheme() {
        "https" => next.host().is_some(),
        "http" => is_loopback(first) && is_loopback(next),
        _ => false,
    }
}

/// reqwest's redirect policy for [`redirect_keeps_tls`], at most
/// [`MAX_REDIRECTS`] hops.
pub fn tls_redirects() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        let allowed = attempt
            .previous()
            .first()
            .is_some_and(|first| redirect_keeps_tls(first, attempt.url()));
        if attempt.previous().len() > MAX_REDIRECTS {
            attempt.error("too many redirects")
        } else if allowed {
            attempt.follow()
        } else {
            attempt.error("redirect to an address without TLS refused")
        }
    })
}

/// (secfix) One client for small files the app fetches by address
/// (notification pictures, sounds, a file copied to the clipboard): same
/// origin redirects, timeouts. Use [`get_capped`].
pub fn small_client() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(crate::api::USER_AGENT.as_str())
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(60))
            .redirect(same_origin_redirects())
            .build()
            .expect("http client")
    })
}

/// (secfix) GET `url` (https, or http on this machine only) with
/// [`small_client`], the body read up to `max` bytes (refused past it,
/// with or without a `Content-Length`).
pub async fn get_capped(url: &str, max: u64) -> Result<Vec<u8>, String> {
    if !api_url_allowed(url) {
        return Err("address without TLS refused".into());
    }
    let mut res = small_client()
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?;
    if res.content_length().is_some_and(|n| n > max) {
        return Err("too large".into());
    }
    let mut body = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|e| e.to_string())? {
        if (body.len() + chunk.len()) as u64 > max {
            return Err("too large".into());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// The host is this machine (`localhost`, `127.0.0.0/8`, `::1`)
pub fn is_loopback(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();
    host == "localhost"
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// This machine, or an address of a private network: `10/8`, `172.16/12`,
/// `192.168/16`, `169.254/16`, `fc00::/7`, `fe80::/10`. Written as numbers
/// only: a name could lead anywhere.
pub fn is_private_host(url: &Url) -> bool {
    if is_loopback(url) {
        return true;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    match host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<std::net::IpAddr>()
    {
        Ok(std::net::IpAddr::V4(ip)) => is_private_v4(ip),
        Ok(std::net::IpAddr::V6(ip)) => match ip.to_ipv4_mapped() {
            Some(v4) => is_private_v4(v4),
            None => (ip.segments()[0] & 0xfe00) == 0xfc00 || (ip.segments()[0] & 0xffc0) == 0xfe80,
        },
        Err(_) => false,
    }
}

fn is_private_v4(ip: std::net::Ipv4Addr) -> bool {
    ip.is_private() || ip.is_link_local() || ip.is_loopback()
}

/// Hosts of private networks the person signs in to without encryption.
static PLAIN: parking_lot::RwLock<Vec<String>> = parking_lot::RwLock::new(Vec::new());

/// The person agreed to use the server at `api` over plain `http`: its host
/// (its files, events and calls have ports of their own) may then be talked
/// to without TLS. Only for private network addresses; anything else stays
/// refused, so no other server can send the app to an open address.
pub fn accept_plain(api: &str) {
    let Ok(url) = Url::parse(api) else { return };
    if url.scheme() != "http" || !is_private_host(&url) {
        return;
    }
    let Some(host) = url.host_str() else { return };
    let mut plain = PLAIN.write();
    if !plain.iter().any(|h| h == host) {
        plain.push(host.to_owned());
    }
}

/// Plain `http`/`ws` may go there
fn plain_allowed(url: &Url) -> bool {
    is_loopback(url)
        || url
            .host_str()
            .is_some_and(|h| PLAIN.read().iter().any(|p| p == h))
}

/// An API (or file server) address the app may talk to: `https`, or `http`
/// on this machine and where [`accept_plain`] allowed it
pub fn api_url_allowed(text: &str) -> bool {
    match Url::parse(text) {
        Ok(u) => match u.scheme() {
            "https" => u.host().is_some(),
            "http" => plain_allowed(&u),
            _ => false,
        },
        Err(_) => false,
    }
}

/// An events socket address: `wss`, or `ws` as [`api_url_allowed`]
pub fn ws_url_allowed(text: &str) -> bool {
    match Url::parse(text) {
        Ok(u) => match u.scheme() {
            "wss" => u.host().is_some(),
            "ws" => plain_allowed(&u),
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
        assert!(
            !redirect_allowed(&first, &u("http://api.zrzur.com/x")),
            "downgrade"
        );
        assert!(
            !redirect_allowed(&first, &u("https://api.zrzur.com:8443/x")),
            "port"
        );
        assert!(
            !redirect_allowed(&first, &u("https://cdn.zrzur.com/x")),
            "other host"
        );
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
                let Ok((mut s, _)) = listener.accept().await else {
                    return;
                };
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
        let client = reqwest::Client::builder()
            .redirect(same_origin_redirects())
            .build()
            .unwrap();
        let ok = client
            .get(format!("http://127.0.0.1:{port}/same"))
            .header("X-Session-Token", "t")
            .send()
            .await
            .unwrap();
        assert_eq!(ok.text().await.unwrap(), "ok");
        let away = client
            .get(format!("http://127.0.0.1:{port}/away"))
            .send()
            .await;
        assert!(away.is_err(), "a redirect to another origin is refused");
        assert_eq!(seen.lock().len(), 3);
    }

    #[test]
    fn redirects_keep_tls() {
        let first = u("https://cdn.example/a.png");
        assert!(redirect_keeps_tls(
            &first,
            &u("https://other.example/b.png")
        ));
        assert!(!redirect_keeps_tls(
            &first,
            &u("http://other.example/b.png")
        ));
        assert!(!redirect_keeps_tls(&first, &u("http://127.0.0.1/b.png")));
        assert!(!redirect_keeps_tls(&first, &u("file:///C:/x")));
        assert!(redirect_keeps_tls(
            &u("http://127.0.0.1:1/a"),
            &u("http://localhost:2/b")
        ));
    }

    #[tokio::test]
    async fn capped_bodies() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        // /small: 5 bytes; /chunked: an endless chunked body; /long: a big Content-Length
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let Ok((mut s, _)) = listener.accept().await else {
                    return;
                };
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let path = req.split_whitespace().nth(1).unwrap_or("").to_string();
                    match path.as_str() {
                        "/small" => {
                            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello").await;
                        }
                        "/long" => {
                            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 99999999\r\nConnection: close\r\n\r\n").await;
                        }
                        _ => {
                            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n").await;
                            let chunk = format!("{:x}\r\n{}\r\n", 1024, "x".repeat(1024));
                            for _ in 0..200 {
                                if s.write_all(chunk.as_bytes()).await.is_err() {
                                    return;
                                }
                            }
                        }
                    }
                });
            }
        });
        let base = format!("http://127.0.0.1:{port}");
        assert_eq!(
            get_capped(&format!("{base}/small"), 100).await.unwrap(),
            b"hello"
        );
        assert!(get_capped(&format!("{base}/long"), 1000).await.is_err());
        assert!(
            get_capped(&format!("{base}/chunked"), 10_000)
                .await
                .is_err()
        );
        assert!(
            get_capped("http://example.com/x", 10).await.is_err(),
            "no TLS, not this machine"
        );
    }

    #[test]
    fn private_hosts() {
        for yes in [
            "http://10.1.2.3",
            "http://172.16.0.1",
            "http://172.31.255.254",
            "http://192.168.1.5:8080",
            "http://169.254.3.4",
            "http://127.0.0.1",
            "http://localhost",
            "http://[::1]",
            "http://[fd12::5]",
            "http://[fe80::1]",
            "http://[::ffff:192.168.1.5]",
        ] {
            assert!(is_private_host(&u(yes)), "{yes}");
        }
        for no in [
            "http://8.8.8.8",
            "http://172.15.0.1",
            "http://172.32.0.1",
            "http://192.169.0.1",
            "http://100.64.0.1",
            "http://0.0.0.0",
            "http://[2001:db8::1]",
            "http://[::ffff:8.8.8.8]",
            "http://home.example",
            "http://10.0.0.1.evil.example",
            "http://nas",
        ] {
            assert!(!is_private_host(&u(no)), "{no}");
        }
    }

    #[test]
    fn plain_http_only_where_the_person_agreed() {
        assert!(!api_url_allowed("http://10.77.0.1:8080"));
        assert!(!ws_url_allowed("ws://10.77.0.1/ws"));
        accept_plain("http://10.77.0.1:8080/api");
        // the host's files, events and calls too, on ports of their own
        assert!(api_url_allowed("http://10.77.0.1:8080/api"));
        assert!(api_url_allowed("http://10.77.0.1/autumn"));
        assert!(ws_url_allowed("ws://10.77.0.1:14703"));
        // no other address, and never one on the internet
        assert!(!api_url_allowed("http://10.77.0.2"));
        accept_plain("http://chat.example.org");
        assert!(!api_url_allowed("http://chat.example.org"));
        accept_plain("https://10.77.0.3");
        assert!(!api_url_allowed("http://10.77.0.3"));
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
