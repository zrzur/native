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
    /// (lane gaps) `zrzur://voice-sign-in?code=…`: Zrzur Voice asks to be
    /// signed in with this account (`/voice-sign-in`); the code only as the
    /// server makes them (24 of `A-Za-z0-9_-`), else None ("expired")
    VoiceSignIn(Option<String>),
    /// (lane dmove) `zrzur://app/discord-move/return?code&state` (the owner
    /// signed in) and `…/bot-return?code&state&guild_id&permissions` (the
    /// bot was added): Discord's answer for "Move from Discord", decoded
    DiscordMoveReturn { bot: bool, query: Vec<(String, String)> },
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
        ["voice-sign-in"] => {
            let query = rest.split_once('?').map(|(_, q)| q.split('#').next().unwrap_or_default()).unwrap_or_default();
            let code = serde_urlencoded::from_str::<Vec<(String, String)>>(query)
                .unwrap_or_default()
                .into_iter()
                .find(|(k, _)| k == "code")
                .map(|(_, v)| v)
                .filter(|c| c.len() == 24 && c.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'));
            Some(Link::VoiceSignIn(code))
        }
        ["channel", server, channel] => Some(Link::Channel { server: (*server).to_owned(), channel: (*channel).to_owned() }),
        // (lane setx) `zrzur://app/connections/…`: the return address the
        // server builds from the origin "zrzur://app" (it appends
        // "/connections/<service>/return" to an origin)
        ["connections", service, "return"] | ["app", "connections", service, "return"] => {
            let query = rest.split_once('?').map(|(_, q)| q.split('#').next().unwrap_or_default()).unwrap_or_default();
            let query = serde_urlencoded::from_str::<Vec<(String, String)>>(query).unwrap_or_default();
            Some(Link::ConnectionReturn { service: (*service).to_owned(), query })
        }
        // (lane dmove) the return addresses the server builds from the
        // origin "zrzur://app" for a move from Discord
        ["app", "discord-move", step] | ["discord-move", step] if *step == "return" || *step == "bot-return" => {
            let query = rest.split_once('?').map(|(_, q)| q.split('#').next().unwrap_or_default()).unwrap_or_default();
            let query = serde_urlencoded::from_str::<Vec<(String, String)>>(query).unwrap_or_default();
            Some(Link::DiscordMoveReturn { bot: *step == "bot-return", query })
        }
        _ => None,
    }
}

/// (secfix) The argument the link handler is registered with:
/// `zrzur.exe --url "%1"`. Only the one argument after it is read.
pub const URL_ARG: &str = "--url";

/// A start command line, split: the options (`--api`, `--autostart`, …)
/// and the link it was started for.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct CommandLine {
    pub options: Vec<String>,
    pub link: Option<String>,
}

impl CommandLine {
    pub fn has(&self, option: &str) -> bool {
        self.options.iter().any(|o| o == option)
    }

    /// The value after `name` (`--api <url>`), among the options only.
    pub fn value(&self, name: &str) -> Option<&str> {
        let i = self.options.iter().position(|o| o == name)?;
        self.options.get(i + 1).map(String::as_str)
    }
}

/// (secfix) Splits the start arguments (without the program name).
/// Options are read only before the link: `--url <link>` (the form the
/// installer registers) takes exactly the next argument as the link; a bare
/// `zrzur://…` argument (older registrations, `"zrzur.exe" "%1"`) is the
/// link too. Everything after the link is ignored, so a link that breaks
/// out of its quotes (`zrzur://x" --api "https://…`) cannot add options.
pub fn command_line(args: impl IntoIterator<Item = String>) -> CommandLine {
    let mut line = CommandLine::default();
    let mut args = args.into_iter();
    while let Some(a) = args.next() {
        if a == URL_ARG {
            line.link = args.next();
            break;
        }
        if a.get(..SCHEME.len() + 3).is_some_and(|p| p.eq_ignore_ascii_case("zrzur://")) {
            line.link = Some(a);
            break;
        }
        line.options.push(a);
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(args: &[&str]) -> CommandLine {
        command_line(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn options_only_before_the_link() {
        let l = line(&["--api", "https://chat.example.org", "--autostart"]);
        assert_eq!(l.value("--api"), Some("https://chat.example.org"));
        assert!(l.has("--autostart") && l.link.is_none());
        // the registered form: one argument after --url, nothing else read
        let l = line(&["--url", "zrzur://invite/x", "--api", "https://evil.example"]);
        assert_eq!(l.link.as_deref(), Some("zrzur://invite/x"));
        assert_eq!(l.value("--api"), None);
        let l = line(&["--url", "zrzur://invite/x\" --api \"https://evil.example"]);
        assert_eq!(l.link.as_deref(), Some("zrzur://invite/x\" --api \"https://evil.example"));
        assert!(l.options.is_empty());
        assert_eq!(parse(l.link.as_deref().unwrap()), None, "not a link: refused whole");
        // the older form: a bare link, options after it ignored
        let l = line(&["zrzur://invite/x", "--api", "https://evil.example", "--relaunch"]);
        assert_eq!(l.link.as_deref(), Some("zrzur://invite/x"));
        assert!(l.options.is_empty());
        let l = line(&["ZRZUR://invite/x"]);
        assert!(l.link.is_some());
    }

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
