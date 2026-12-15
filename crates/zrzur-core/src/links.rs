//! `zrzur://` links (the Tauri app's `deep_link.rs`), shared by every app:
//! `zrzur://invite/<code>`, `zrzur://server/<id>`,
//! `zrzur://channel/<server>/<channel>`, `zrzur://t/<id>` and a service's
//! sign-in return. Anything else is ignored; every part must be a short
//! plain id (letters, digits, `-`, `_`). Moved from the desktop app's
//! `platform/links.rs` (lane core); opening a link stays in each app.

pub const SCHEME: &str = "zrzur";

#[derive(Debug, Clone, PartialEq)]
pub enum Link {
    Invite(String),
    Server(String),
    Channel { server: String, channel: String },
    /// (lane pagesx) `zrzur://connections/<service>/return?…`: a service's
    /// sign-in page sends the person back (`/connections/:service/return`,
    /// `/connections/steam/return` on the web): the query, decoded
    ConnectionReturn { service: String, query: Vec<(String, String)> },
    /// (lane pagesx) `zrzur://t/<id>`: a public tournament (`/t/:id`)
    Tournament(String),
}

fn safe(s: &str) -> bool {
    (1..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub fn parse(link: &str) -> Option<Link> {
    let rest = link.trim().strip_prefix("zrzur://")?;
    let path = rest.split(['?', '#']).next().unwrap_or_default();
    // the path only: a sign-in return carries encoded fields in its query
    if path.contains("..") || path.contains('%') || path.contains('@') {
        return None;
    }
    let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if !parts.iter().all(|p| safe(p)) {
        return None;
    }
    match parts.as_slice() {
        ["invite", code] => Some(Link::Invite((*code).to_owned())),
        ["server", id] => Some(Link::Server((*id).to_owned())),
        ["t", id] => Some(Link::Tournament((*id).to_owned())),
        ["channel", server, channel] => Some(Link::Channel { server: (*server).to_owned(), channel: (*channel).to_owned() }),
        // (lane setx) `zrzur://app/connections/…`: the return address the
        // server builds from the origin "zrzur://app" (it appends
        // "/connections/<service>/return" to an origin)
        ["connections", service, "return"] | ["app", "connections", service, "return"] => {
            let query = rest.split_once('?').map(|(_, q)| q.split('#').next().unwrap_or_default()).unwrap_or_default();
            let query = serde_urlencoded::from_str::<Vec<(String, String)>>(query).unwrap_or_default();
            Some(Link::ConnectionReturn { service: (*service).to_owned(), query })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links() {
        assert_eq!(parse("zrzur://invite/Ab3-x"), Some(Link::Invite("Ab3-x".into())));
        assert_eq!(parse("zrzur://server/01ABC/"), Some(Link::Server("01ABC".into())));
        assert_eq!(
            parse("zrzur://channel/S1/C2?x=1"),
            Some(Link::Channel { server: "S1".into(), channel: "C2".into() })
        );
        assert_eq!(parse("zrzur://invite/../x"), None);
        assert_eq!(parse("zrzur://invite/a%2Fb"), None);
        assert_eq!(parse("zrzur://evil/x"), None);
        assert_eq!(
            parse("zrzur://app/connections/twitch/return?state=s&code=c"),
            Some(Link::ConnectionReturn { service: "twitch".into(), query: vec![("state".into(), "s".into()), ("code".into(), "c".into())] })
        );
        assert_eq!(parse("https://invite/x"), None);
        assert_eq!(parse("zrzur://user@invite/x"), None);
        assert_eq!(
            parse("zrzur://connections/github/return?state=s1&code=a%2Fb"),
            Some(Link::ConnectionReturn {
                service: "github".into(),
                query: vec![("state".into(), "s1".into()), ("code".into(), "a/b".into())]
            })
        );
    }
}
