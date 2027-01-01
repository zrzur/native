//! The address of a Zrzur server a person types on the sign-in screen
//! (proposal 0087, point 1): read, looked up and checked here, before
//! anything of an account is sent there.
//!
//! - [`parse`] takes `chat.example.org`, with or without `https://`, a port
//!   or a path, and names the host exactly as it will be connected to:
//!   letters of other alphabets come out as `xn--…`, so a look-alike shows.
//! - [`check`] finds the API behind it. A self-hosted server answers under
//!   `/api` (its Caddyfile); an API with a host of its own at `/`.
//! - TLS everywhere; plain `http` only on this computer and on private
//!   network addresses, and the caller says so ([`Found::encrypted`]).
//! - A redirect to another address is never followed, only named.

use std::time::Duration;

use reqwest::Url;
use serde_json::Value;

use crate::accounts::{DEFAULT_API, is_default_server};
use crate::net_policy::is_private_host;

/// The oldest server this app signs in to: `(year, release)`. The desktop
/// app was built against the web app of 26.5 and its API.
pub const OLDEST: (u32, u32) = (26, 5);

/// The name people know Zrzur's own server by (its API is `api.zrzur.com`).
pub const DEFAULT_NAME: &str = "zrzur.com";

/// Addresses people may type for Zrzur's own server.
const OWN_NAMES: [&str; 5] = [
    "zrzur.com",
    "www.zrzur.com",
    "app.zrzur.com",
    "api.zrzur.com",
    "zrzur.cc",
];

/// Why a typed address cannot be used at all (nothing was asked yet).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddressError {
    Empty,
    /// not an address
    Invalid,
    /// a name or password before an `@`
    Credentials,
    /// `http://` to an address on the internet
    NotEncrypted,
}

/// A typed address, read: where to look for the API, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerAddress {
    /// `host` or `host:port`, as it will be connected to (ASCII)
    pub host: String,
    /// possible API addresses, without a slash at the end
    candidates: Vec<String>,
}

impl ServerAddress {
    /// Zrzur's own server: nothing to look up
    pub fn is_default(&self) -> bool {
        self.candidates
            .first()
            .is_some_and(|c| is_default_server(c))
    }

    pub fn candidates(&self) -> &[String] {
        &self.candidates
    }
}

/// `host` or `host:port` of an address (no port when it is the usual one).
fn host_and_port(url: &Url) -> Option<String> {
    let host = url.host_str()?;
    Some(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    })
}

/// The name an API address is shown by: `zrzur.com` for Zrzur's own server,
/// else its host, and its port when it has one.
pub fn shown_host(api: &str) -> String {
    if is_default_server(api) {
        return DEFAULT_NAME.to_owned();
    }
    Url::parse(api)
        .ok()
        .and_then(|u| host_and_port(&u))
        .unwrap_or_else(|| api.to_owned())
}

/// True when a shown host has letters of another alphabet in it (`xn--…`).
pub fn has_foreign_letters(host: &str) -> bool {
    host.split('.').any(|label| label.starts_with("xn--"))
}

/// Reads what a person typed.
pub fn parse(typed: &str) -> Result<ServerAddress, AddressError> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Err(AddressError::Empty);
    }
    // the parser would drop tabs and line breaks silently
    if typed.len() > 2048 || typed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(AddressError::Invalid);
    }
    let (scheme, rest) = match typed.split_once("://") {
        Some((s, rest)) => (Some(s.to_ascii_lowercase()), rest),
        None => (None, typed),
    };
    if !matches!(scheme.as_deref(), None | Some("https" | "http")) {
        return Err(AddressError::Invalid);
    }
    let authority = rest.split(['/', '\\', '?', '#']).next().unwrap_or_default();
    if authority.contains('@') {
        return Err(AddressError::Credentials);
    }
    // an IPv6 address without its brackets
    let bare_v6 = authority.parse::<std::net::Ipv6Addr>().is_ok();
    let rest = if bare_v6 {
        format!("[{authority}]{}", &rest[authority.len()..])
    } else {
        rest.to_owned()
    };

    let mut url = Url::parse(&format!(
        "{}://{rest}",
        scheme.as_deref().unwrap_or("https")
    ))
    .map_err(|_| AddressError::Invalid)?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(AddressError::Credentials);
    }
    // `example.org.` is the same host
    if let Some(host) = url
        .host_str()
        .and_then(|h| h.strip_suffix('.'))
        .map(str::to_owned)
    {
        url.set_host(Some(&host))
            .map_err(|_| AddressError::Invalid)?;
    }
    let plain_ok = is_private_host(&url);
    if scheme.as_deref() == Some("http") && !plain_ok {
        return Err(AddressError::NotEncrypted);
    }
    let host = url
        .host_str()
        .filter(|h| !h.is_empty())
        .ok_or(AddressError::Invalid)?;
    if url.port().is_none() && OWN_NAMES.contains(&host) {
        return Ok(ServerAddress {
            host: DEFAULT_NAME.to_owned(),
            candidates: vec![DEFAULT_API.to_owned()],
        });
    }

    // where the API may be: under `/api` of what was typed, there itself,
    // then the same at the root (a pasted page of the web app)
    let path = url.path().trim_end_matches('/').to_owned();
    let mut paths = Vec::new();
    if path.ends_with("/api") {
        paths.push(path);
    } else {
        for p in [
            format!("{path}/api"),
            path,
            "/api".to_owned(),
            String::new(),
        ] {
            if !paths.contains(&p) {
                paths.push(p);
            }
        }
    }
    let schemes: &[&str] = match scheme.as_deref() {
        Some("https") => &["https"],
        Some(_) => &["http"],
        // no scheme typed: TLS first, plain only where it may be
        None if plain_ok => &["https", "http"],
        None => &["https"],
    };
    // the port as typed: `:80` and `:443` mean something else per scheme
    let typed_port = url.port().or_else(|| {
        authority
            .rsplit_once(':')
            .filter(|_| !bare_v6)
            .and_then(|(_, p)| p.parse().ok())
    });
    let mut candidates = Vec::new();
    for scheme in schemes {
        let port = typed_port.map(|p| format!(":{p}")).unwrap_or_default();
        let origin =
            Url::parse(&format!("{scheme}://{host}{port}")).map_err(|_| AddressError::Invalid)?;
        let origin = origin.origin().ascii_serialization();
        candidates.extend(paths.iter().map(|p| format!("{origin}{p}")));
    }
    Ok(ServerAddress {
        host: host_and_port(&url).ok_or(AddressError::Invalid)?,
        candidates,
    })
}

/// A Zrzur server, found and new enough.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// its API address
    pub api: String,
    /// its host, for the person to confirm
    pub host: String,
    /// `26.5.0`
    pub version: String,
    /// false: plain `http` (this computer or a private network)
    pub encrypted: bool,
}

/// Why no sign-in is possible at an address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckError {
    /// no answer
    Unreachable,
    /// it answers, but not as a Zrzur server
    NotZrzur,
    /// its certificate is not valid for it
    Certificate,
    /// a Zrzur server older than [`OLDEST`]
    TooOld { version: String },
    /// it sends on to another address: named, never followed
    Moved { to: String },
}

impl CheckError {
    /// Of several places looked at, the reason that helps most.
    fn weight(&self) -> u8 {
        match self {
            CheckError::Unreachable => 0,
            CheckError::NotZrzur => 1,
            CheckError::Moved { .. } => 2,
            CheckError::Certificate => 3,
            CheckError::TooOld { .. } => 4,
        }
    }
}

/// `26.5.0`, `27.1.0-beta.2` → its numbers.
fn version_numbers(version: &str) -> Option<(u32, u32, u32)> {
    let core = version.trim().split(['-', '+']).next()?;
    let mut parts = core.split('.').map(|p| p.parse::<u32>().ok());
    let numbers = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(numbers)
}

/// What the answer of an API's root says: its version, or why not.
/// Zrzur servers name themselves in `zrzur` and list their `features`.
pub fn read_root(body: &[u8]) -> Result<String, CheckError> {
    let root: Value = serde_json::from_slice(body).map_err(|_| CheckError::NotZrzur)?;
    if !root.get("features").is_some_and(Value::is_object) {
        return Err(CheckError::NotZrzur);
    }
    let (year, release, patch) = root
        .get("zrzur")
        .and_then(Value::as_str)
        .and_then(version_numbers)
        .ok_or(CheckError::NotZrzur)?;
    let version = format!("{year}.{release}.{patch}");
    if (year, release) < OLDEST {
        return Err(CheckError::TooOld { version });
    }
    Ok(version)
}

/// The largest root answer read (it is a few kilobytes)
const MAX_ROOT: usize = 1024 * 1024;
const MAX_HOPS: usize = 5;

/// The error, or one under it, is about the server's certificate.
fn is_certificate(error: &(dyn std::error::Error + 'static)) -> bool {
    let mut next = Some(error);
    while let Some(e) = next {
        if let Some(tls) = e.downcast_ref::<rustls::Error>() {
            return matches!(
                tls,
                rustls::Error::InvalidCertificate(_) | rustls::Error::NoCertificatesPresented
            );
        }
        // an io::Error hands out the source of what it holds, not itself
        if let Some(inner) = e
            .downcast_ref::<std::io::Error>()
            .and_then(|io| io.get_ref())
            && is_certificate(inner)
        {
            return true;
        }
        next = e.source();
    }
    false
}

/// Asks one possible API address (`GET <api>/`, no account data).
async fn ask(client: &reqwest::Client, api: &str) -> Result<(String, String), CheckError> {
    let start = Url::parse(&format!("{api}/")).map_err(|_| CheckError::NotZrzur)?;
    let mut url = start.clone();
    for _ in 0..=MAX_HOPS {
        let mut res = client.get(url.clone()).send().await.map_err(|e| {
            if is_certificate(&e) {
                CheckError::Certificate
            } else {
                CheckError::Unreachable
            }
        })?;
        if res.status().is_redirection() {
            let to = res
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|l| l.to_str().ok())
                .and_then(|l| url.join(l).ok());
            let Some(to) = to else {
                return Err(CheckError::NotZrzur);
            };
            if !crate::net_policy::redirect_allowed(&start, &to) {
                let same_host = to.host_str() == start.host_str();
                let to = if same_host {
                    Some(to.origin().ascii_serialization())
                } else {
                    host_and_port(&to)
                };
                return Err(to.map_or(CheckError::NotZrzur, |to| CheckError::Moved { to }));
            }
            url = to;
            continue;
        }
        if !res.status().is_success() {
            return Err(CheckError::NotZrzur);
        }
        let mut body = Vec::new();
        while let Some(chunk) = res.chunk().await.map_err(|_| CheckError::Unreachable)? {
            if body.len() + chunk.len() > MAX_ROOT {
                return Err(CheckError::NotZrzur);
            }
            body.extend_from_slice(&chunk);
        }
        let version = read_root(&body)?;
        url.set_query(None);
        url.set_fragment(None);
        return Ok((url.as_str().trim_end_matches('/').to_owned(), version));
    }
    Err(CheckError::NotZrzur)
}

/// Looks for a Zrzur server at `address`. Sends nothing but the question.
pub async fn check(address: &ServerAddress) -> Result<Found, CheckError> {
    let client = reqwest::Client::builder()
        .user_agent(crate::api::USER_AGENT.as_str())
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| CheckError::Unreachable)?;
    let mut worst = CheckError::Unreachable;
    let mut closed: Option<String> = None;
    for api in &address.candidates {
        let origin = crate::accounts::origin_of(api);
        // no connection there: its other paths have none either
        if closed.as_ref() == Some(&origin) {
            continue;
        }
        match ask(&client, api).await {
            Ok((api, version)) => {
                let encrypted = api.starts_with("https://");
                return Ok(Found {
                    host: shown_host(&api),
                    api,
                    version,
                    encrypted,
                });
            }
            Err(e) => {
                if matches!(e, CheckError::Unreachable | CheckError::Certificate) {
                    closed = Some(origin);
                }
                let last = matches!(e, CheckError::TooOld { .. });
                if e.weight() >= worst.weight() {
                    worst = e;
                }
                if last {
                    break;
                }
            }
        }
    }
    Err(worst)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(typed: &str) -> (String, Vec<String>) {
        let a = parse(typed).unwrap_or_else(|e| panic!("{typed}: {e:?}"));
        (a.host, a.candidates)
    }

    #[test]
    fn hosts_with_and_without_a_scheme() {
        let both = [
            "https://chat.example.org/api".to_owned(),
            "https://chat.example.org".to_owned(),
        ];
        for typed in [
            "chat.example.org",
            " chat.example.org ",
            "https://chat.example.org",
            "HTTPS://Chat.Example.ORG/",
            "chat.example.org.",
        ] {
            let (host, at) = found(typed);
            assert_eq!(host, "chat.example.org", "{typed}");
            assert_eq!(at, both, "{typed}");
        }
        assert_eq!(parse(""), Err(AddressError::Empty));
        assert_eq!(parse("   "), Err(AddressError::Empty));
        for bad in [
            "https://",
            "chat example.org",
            "chat.exa\nmple.org",
            "ftp://chat.example.org",
            "zrzur://chat.example.org",
            "javascript://x",
            "a..b:x",
        ] {
            assert_eq!(parse(bad), Err(AddressError::Invalid), "{bad}");
        }
    }

    #[test]
    fn ports_and_paths() {
        let (host, at) = found("chat.example.org:8443");
        assert_eq!(host, "chat.example.org:8443");
        assert_eq!(
            at,
            [
                "https://chat.example.org:8443/api",
                "https://chat.example.org:8443"
            ]
        );
        assert_eq!(found("https://chat.example.org:443").0, "chat.example.org");
        assert_eq!(parse("chat.example.org:99999"), Err(AddressError::Invalid));
        // the API's own address, and a pasted page
        assert_eq!(
            found("https://chat.example.org/api/").1,
            ["https://chat.example.org/api"]
        );
        assert_eq!(
            found("https://chat.example.org/login/create?x=1#y").1,
            [
                "https://chat.example.org/login/create/api",
                "https://chat.example.org/login/create",
                "https://chat.example.org/api",
                "https://chat.example.org"
            ]
        );
    }

    #[test]
    fn a_name_or_password_is_refused() {
        for typed in [
            "user:pass@chat.example.org",
            "https://user@chat.example.org",
            "https://zrzur.com@evil.example",
            "https://zrzur.com:443@evil.example/api",
            "https://@chat.example.org",
        ] {
            assert_eq!(parse(typed), Err(AddressError::Credentials), "{typed}");
        }
        // an @ after the host is only a path
        assert_eq!(found("chat.example.org/@x").0, "chat.example.org");
        assert_eq!(
            found("https://chat.example.org\\@evil.example").0,
            "chat.example.org"
        );
    }

    #[test]
    fn look_alikes_show_as_punycode() {
        // a Cyrillic "а" in place of the Latin one
        let (host, at) = found("ch\u{0430}t.example.org");
        assert!(host.starts_with("xn--") && host.is_ascii(), "{host}");
        assert!(has_foreign_letters(&host));
        assert!(at.iter().all(|a| a.contains(&host)));
        assert!(!has_foreign_letters("chat.example.org"));
        // Zrzur's own name with a Cyrillic "с" is not Zrzur's server
        let fake = parse("zrzur.\u{0441}om").unwrap();
        assert!(!fake.is_default());
        assert!(has_foreign_letters(&fake.host));
        // full-width letters are the plain ones
        assert_eq!(found("\u{ff43}hat.example.org").0, "chat.example.org");
    }

    #[test]
    fn plain_http_only_on_private_networks() {
        assert_eq!(
            parse("http://chat.example.org"),
            Err(AddressError::NotEncrypted)
        );
        assert_eq!(parse("http://8.8.8.8"), Err(AddressError::NotEncrypted));
        assert_eq!(parse("http://172.32.0.1"), Err(AddressError::NotEncrypted));
        assert_eq!(
            parse("http://localhost.evil.example"),
            Err(AddressError::NotEncrypted)
        );
        assert_eq!(
            parse("http://192.168.1.5.evil.example"),
            Err(AddressError::NotEncrypted)
        );
        assert_eq!(
            found("http://192.168.1.5").1,
            ["http://192.168.1.5/api", "http://192.168.1.5"]
        );
        // no scheme: TLS is tried first
        assert_eq!(
            found("192.168.1.5:8080").1,
            [
                "https://192.168.1.5:8080/api",
                "https://192.168.1.5:8080",
                "http://192.168.1.5:8080/api",
                "http://192.168.1.5:8080"
            ]
        );
        assert_eq!(found("localhost:80").1[2], "http://localhost/api");
        assert_eq!(
            found("https://10.0.0.2").1,
            ["https://10.0.0.2/api", "https://10.0.0.2"]
        );
        assert!(
            found("chat.example.org")
                .1
                .iter()
                .all(|a| a.starts_with("https://"))
        );
    }

    #[test]
    fn ipv6() {
        assert_eq!(found("[2001:db8::1]").1[0], "https://[2001:db8::1]/api");
        assert_eq!(found("2001:db8::1").0, "[2001:db8::1]");
        assert_eq!(found("[2001:db8::1]:8443").0, "[2001:db8::1]:8443");
        assert_eq!(
            parse("http://[2001:db8::1]"),
            Err(AddressError::NotEncrypted)
        );
        assert_eq!(found("http://[::1]:54702").1[1], "http://[::1]:54702");
        assert_eq!(found("http://[fd12::5]").0, "[fd12::5]");
        assert_eq!(found("::1").1.len(), 4);
    }

    #[test]
    fn zrzur_itself() {
        for typed in [
            "zrzur.com",
            "https://app.zrzur.com/login",
            "www.zrzur.com",
            "https://api.zrzur.com/",
            "ZRZUR.com",
        ] {
            let a = parse(typed).unwrap();
            assert!(a.is_default(), "{typed}");
            assert_eq!(a.host, DEFAULT_NAME);
        }
        for typed in ["zrzur.com.evil.example", "zrzur.com:8443", "notzrzur.com"] {
            assert!(!parse(typed).unwrap().is_default(), "{typed}");
        }
        assert_eq!(shown_host(DEFAULT_API), "zrzur.com");
        assert_eq!(
            shown_host("https://chat.example.org/api"),
            "chat.example.org"
        );
        assert_eq!(shown_host("http://127.0.0.1:54702"), "127.0.0.1:54702");
    }

    #[test]
    fn roots() {
        let root = |v: &str| {
            read_root(format!(r#"{{"zrzur":"{v}","features":{{}},"ws":"wss://x"}}"#).as_bytes())
        };
        assert_eq!(root("26.5.0"), Ok("26.5.0".into()));
        assert_eq!(root("27.1.0-beta.2"), Ok("27.1.0".into()));
        assert_eq!(
            root("26.4.1"),
            Err(CheckError::TooOld {
                version: "26.4.1".into()
            })
        );
        assert_eq!(
            root("0.15.5"),
            Err(CheckError::TooOld {
                version: "0.15.5".into()
            })
        );
        assert_eq!(root("new"), Err(CheckError::NotZrzur));
        assert_eq!(root("99.9.9.9"), Err(CheckError::NotZrzur));
        // another project of the same family, a page, another service
        assert_eq!(
            read_root(br#"{"revolt":"0.15.5","features":{}}"#),
            Err(CheckError::NotZrzur)
        );
        assert_eq!(read_root(b"<!doctype html>"), Err(CheckError::NotZrzur));
        assert_eq!(
            read_root(br#"{"zrzur":"27.0.0"}"#),
            Err(CheckError::NotZrzur)
        );
    }

    #[test]
    fn certificate_errors_are_told_apart() {
        let bad = rustls::Error::InvalidCertificate(rustls::CertificateError::Expired);
        assert!(is_certificate(&std::io::Error::other(bad.clone())));
        assert!(is_certificate(&std::io::Error::other(
            std::io::Error::other(bad)
        )));
        assert!(!is_certificate(&std::io::Error::other(
            rustls::Error::HandshakeNotComplete
        )));
        assert!(!is_certificate(&std::io::Error::from(
            std::io::ErrorKind::ConnectionRefused
        )));
    }

    /// A small server: `answer(path)` gives the whole response. Returns its
    /// port and the requests it saw.
    async fn serve(
        answer: impl Fn(&str) -> String + Send + Sync + 'static,
    ) -> (u16, std::sync::Arc<parking_lot::Mutex<Vec<String>>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = std::sync::Arc::new(parking_lot::Mutex::new(Vec::new()));
        let log = seen.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut s, _)) = listener.accept().await else {
                    return;
                };
                let mut buf = vec![0u8; 4096];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = request.split_whitespace().nth(1).unwrap_or("").to_owned();
                log.lock().push(path.clone());
                let _ = s.write_all(answer(&path).as_bytes()).await;
            }
        });
        (port, seen)
    }

    fn ok(body: &str) -> String {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn to(location: &str) -> String {
        format!(
            "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
    }

    const ROOT: &str = r#"{"zrzur":"27.0.0","features":{},"ws":"ws://x"}"#;

    async fn look(port: u16) -> Result<Found, CheckError> {
        check(&parse(&format!("http://127.0.0.1:{port}")).unwrap()).await
    }

    #[tokio::test]
    async fn finds_the_api_under_api_or_at_the_root() {
        let (port, seen) = serve(|p| {
            ok(if p == "/api/" {
                ROOT
            } else {
                "<!doctype html>"
            })
        })
        .await;
        let f = look(port).await.unwrap();
        assert_eq!(f.api, format!("http://127.0.0.1:{port}/api"));
        assert_eq!(
            (f.host, f.version.as_str(), f.encrypted),
            (format!("127.0.0.1:{port}"), "27.0.0", false)
        );
        assert_eq!(*seen.lock(), ["/api/"]);

        let (port, seen) = serve(|p| {
            if p == "/" {
                ok(ROOT)
            } else {
                "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
            }
        })
        .await;
        assert_eq!(
            look(port).await.unwrap().api,
            format!("http://127.0.0.1:{port}")
        );
        assert_eq!(*seen.lock(), ["/api/", "/"]);
    }

    #[tokio::test]
    async fn another_address_is_named_and_not_followed() {
        let (other, seen) = serve(|_| ok(ROOT)).await;
        let (port, _) = serve(move |_| to(&format!("http://localhost:{other}/api/"))).await;
        assert_eq!(
            look(port).await,
            Err(CheckError::Moved {
                to: format!("localhost:{other}")
            })
        );
        assert!(seen.lock().is_empty(), "the other address was never asked");
        // the same address: followed, and that is where the API is
        let (port, _) = serve(|p| if p == "/v1/" { ok(ROOT) } else { to("/v1/") }).await;
        assert_eq!(
            look(port).await.unwrap().api,
            format!("http://127.0.0.1:{port}/v1")
        );
        // round in circles
        let (port, _) = serve(|_| to("/again")).await;
        assert_eq!(look(port).await, Err(CheckError::NotZrzur));
    }

    #[tokio::test]
    async fn why_not() {
        let (port, _) = serve(|_| ok("<!doctype html>")).await;
        assert_eq!(look(port).await, Err(CheckError::NotZrzur));
        let (port, _) = serve(|p| {
            ok(if p == "/api/" {
                r#"{"zrzur":"26.3.6","features":{}}"#
            } else {
                "x"
            })
        })
        .await;
        assert_eq!(
            look(port).await,
            Err(CheckError::TooOld {
                version: "26.3.6".into()
            })
        );
        // nobody listens there
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        assert_eq!(look(port).await, Err(CheckError::Unreachable));
    }
}
