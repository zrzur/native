//! Zrzur's own links, in one place (owner, 2026-12-19: every link Zrzur
//! hands out is on our short domain `https://zrzur.cc/…`, and the app knows
//! every one of our links when it sees it).
//!
//! **Building.** Every Copy link and Share action asks here: [`invite`],
//! [`bot`], [`event`], [`event_share`], [`event_invitation`], [`server`],
//! [`channel`], [`message`], [`discover_server`]; [`web_page`] for a page of
//! the web app opened in the browser (sign-in, captcha, OAuth).
//!
//! | kind                | link                                         |
//! |---------------------|----------------------------------------------|
//! | invite              | `zrzur.cc/<code>`                            |
//! | bot                 | `zrzur.cc/b/<bot id>[?permissions=<n>]`      |
//! | event               | `<place>/server/<server>/events/<event>`     |
//! | event share link    | `<place>/e/<name>-<code>`                    |
//! | event invitation    | `<place>/e/join/<code>`                      |
//! | server              | `<place>/server/<server>`                    |
//! | channel             | `<place>/server/<server>/channel/<channel>` (DMs: `/channel/<id>`) |
//! | message             | `<place>/server/<s>/channel/<c>/<message>`   |
//!
//! `<place>` is `https://zrzur.cc` once zrzur.cc forwards these paths to the
//! web app ([`SHORT_SERVES_APP_PATHS`]); until then `https://app.zrzur.com`,
//! the only address where they open today (zrzur.cc answered 404 on
//! 2026-12-19; the Caddy change is written up in
//! the maintainers' notes).
//!
//! **Reading.** [`parse`] knows every form we ever handed out: zrzur.cc (and
//! `www.`), app.zrzur.com and beta.zrzur.com (old links, `/i/<host>/…`),
//! zrzur.com for the place links older desktop builds made, and `zrzur://`.
//! Clicks (`app_links::open_in_app`), message cards (chat.rs) and the
//! website-preview rule (embeds.rs) all use it.

use url::Url;

use crate::ui::activity::Came;
use crate::ui::pages::event_links::EventLink;

/// zrzur.cc forwards the app's paths (`/server/…`, `/channel/…`, `/e/…`) to
/// the web app. The Caddy rule went live on 2026-12-19, so every place link
/// goes out on zrzur.cc (the parser still reads both hosts).
pub const SHORT_SERVES_APP_PATHS: bool = true;

/// Our short domain
pub const SHORT_ORIGIN: &str = "https://zrzur.cc";
/// The web app
pub const WEB_APP_ORIGIN: &str = "https://app.zrzur.com";

/// The short domain (a development build may set `ZRZUR_INVITE_ORIGIN`).
pub fn short_origin() -> String {
    crate::ui::modals::invite_origin()
        .trim()
        .trim_end_matches('/')
        .to_owned()
}

/// The web app's address (a development build may set `ZRZUR_APP_ORIGIN`
/// for a local stack). Never the website (zrzur.com has no app pages).
pub fn web_app_origin() -> String {
    std::env::var("ZRZUR_APP_ORIGIN")
        .ok()
        .filter(|s| cfg!(debug_assertions) && !s.trim().is_empty())
        .map(|s| s.trim().trim_end_matches('/').to_owned())
        .unwrap_or_else(|| WEB_APP_ORIGIN.to_owned())
}

/// Where links to places in the app start (see the table above).
pub fn place_origin() -> String {
    if SHORT_SERVES_APP_PATHS {
        short_origin()
    } else {
        web_app_origin()
    }
}

/// A place in the app: `place_origin()` and `path` (starting with `/`).
pub fn place(path: &str) -> String {
    format!("{}{path}", place_origin())
}

/// A page of the web app opened in the browser (sign-in, captcha, OAuth):
/// always the web app itself, never the short domain (no sign-in there).
pub fn web_page(path: &str) -> String {
    format!("{}{path}", web_app_origin())
}

/// [`web_page`] of the server at `api`: of its own web app, from its own
/// answer (`config`). `None` when it names none.
pub fn server_page(
    api: &str,
    config: Option<&zrzur_core::InstanceConfig>,
    path: &str,
) -> Option<String> {
    if zrzur_core::accounts::is_default_server(api) {
        return Some(web_page(path));
    }
    config?.app_page(path)
}

/// `zrzur.cc/<code>`
pub fn invite(code: &str) -> String {
    format!("{}/{}", short_origin(), code.trim())
}

/// `zrzur.cc/b/<id>` with the permissions it asks for
pub fn bot(id: &str, permissions: Option<i64>) -> String {
    match permissions.filter(|p| *p > 0) {
        Some(p) => format!("{}/b/{id}?permissions={p}", short_origin()),
        None => format!("{}/b/{id}", short_origin()),
    }
}

/// An event by its place in the app
pub fn event(server: &str, id: &str) -> String {
    place(&format!("/server/{server}/events/{id}"))
}

/// An event's share link (`sharePath`: `name-code`, or the code alone)
pub fn event_share(name: Option<&str>, code: &str) -> String {
    match name.map(str::trim).filter(|n| !n.is_empty()) {
        Some(name) => place(&format!("/e/{name}-{code}")),
        None => place(&format!("/e/{code}")),
    }
}

/// An event invitation
pub fn event_invitation(code: &str) -> String {
    place(&format!("/e/join/{code}"))
}

/// A server
pub fn server(id: &str) -> String {
    place(&format!("/server/{id}"))
}

/// A channel: in a server, or a conversation (`/channel/<id>`)
pub fn channel(server: Option<&str>, channel: &str) -> String {
    match server {
        Some(s) => place(&format!("/server/{s}/channel/{channel}")),
        None => place(&format!("/channel/{channel}")),
    }
}

/// A message in a channel
pub fn message(server: Option<&str>, channel_id: &str, message: &str) -> String {
    format!("{}/{message}", channel(server, channel_id))
}

/// A server's page on Discover
pub fn discover_server(id: &str) -> String {
    place(&format!("/discover/servers/{id}"))
}

// ------------------------------------------------------------- reading

/// What one of our links points at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OwnLink {
    Invite(String),
    Bot {
        id: String,
        permissions: Option<i64>,
    },
    /// by its place, or by its share link
    Event(EventLink),
    EventInvitation(String),
    Server(String),
    /// a server channel, or a conversation when `server` is None
    Channel {
        server: Option<String>,
        channel: String,
    },
    Message {
        channel: String,
        message: String,
    },
    Tournament(String),
    ServerTournaments {
        server: String,
        path: Vec<String>,
    },
    DiscoverBot(String),
    /// `/activities/:id`: the card of a bot's activity
    Activity(ActivityLink),
    VoiceSignIn(Option<String>),
    Friends,
    Home,
}

/// A link to an activity, wherever it is opened
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActivityLink {
    pub app: String,
    /// words and a picture of its own, kept by the server
    pub link: Option<String>,
    /// for the page
    pub came: Came,
}

impl ActivityLink {
    /// Anybody can write one: what is not as we write it is left out
    fn read(app: &str, url: &Url) -> Self {
        let word = |name: &str| {
            url.query_pairs()
                .find(|(n, _)| n == name)
                .map(|(_, v)| v.into_owned())
        };
        ActivityLink {
            app: app.to_owned(),
            link: word("link").filter(|l| is_id(l)),
            came: Came {
                custom: word("custom").filter(|c| Came::is_custom(c)),
                referrer: word("referrer").filter(|r| Came::is_sealed(r)),
            },
        }
    }

    pub fn path(&self) -> String {
        let link = self
            .link
            .as_ref()
            .map(|l| format!("&link={l}"))
            .unwrap_or_default();
        let more = link + &self.came.write();
        format!("/activities/{}{}", self.app, more.replacen('&', "?", 1))
    }
}

/// `RE_BOT_ID`: a ULID (every id)
pub fn is_id(s: &str) -> bool {
    s.len() == 26
        && s.chars().all(|c| {
            c.is_ascii_digit() || (c.is_ascii_uppercase() && !matches!(c, 'I' | 'L' | 'O' | 'U'))
        })
}

fn plain_host(host: &str) -> String {
    let h = host.to_ascii_lowercase();
    let h = h.trim_end_matches('.');
    h.strip_prefix("www.").unwrap_or(h).to_owned()
}

/// `host[:port]` of an origin or a link, plain
fn host_of(url: &Url) -> Option<String> {
    let h = url.host_str()?;
    Some(plain_host(&match url.port() {
        Some(p) => format!("{h}:{p}"),
        None => h.to_owned(),
    }))
}

fn origin_host(origin: &str) -> Option<String> {
    Url::parse(origin.trim()).ok().as_ref().and_then(host_of)
}

/// Hosts where every page of the app lives (Home, Friends, Discover …).
fn app_hosts() -> Vec<String> {
    let mut hosts: Vec<String> = [WEB_APP_ORIGIN, "https://beta.zrzur.com"]
        .iter()
        .filter_map(|o| origin_host(o))
        .collect();
    hosts.extend(origin_host(&web_app_origin()));
    // the desktop's own origin when a local stack sets one (by default it
    // is the website, which has no app pages)
    hosts.extend(origin_host(&crate::ui::modals::app_origin()).filter(|h| h != "zrzur.com"));
    hosts
}

/// Hosts whose links name only places (servers, channels, messages,
/// events): the short domain, and the website for links older desktop
/// builds made. Their bare address is a website, never Home.
fn place_hosts() -> Vec<String> {
    let mut hosts: Vec<String> = ["https://zrzur.cc", "https://zrzur.com"]
        .iter()
        .filter_map(|o| origin_host(o))
        .collect();
    hosts.extend(origin_host(&short_origin()));
    hosts
}

/// Whether `origin` is one of Zrzur's own app addresses (not a self-hosted
/// instance's), so its links go out on ours.
pub fn is_zrzur_app(origin: &str) -> bool {
    origin_host(origin).is_some_and(|h| {
        matches!(
            h.as_str(),
            "app.zrzur.com" | "beta.zrzur.com" | "zrzur.com" | "zrzur.cc"
        )
    })
}

/// Which of our links `href` is, in any form we hand out or handed out;
/// None for anything else (other sites, lookalike hosts, the website's own
/// pages, malformed ids).
pub fn parse(href: &str) -> Option<OwnLink> {
    let href = href.trim();
    let url = Url::parse(href).ok()?;
    if url.scheme() == "zrzur" {
        // a place only: sign-in returns come from the system, never a message
        return match zrzur_core::links::parse(href)? {
            zrzur_core::links::Link::Invite(code) => Some(OwnLink::Invite(code)),
            zrzur_core::links::Link::Server(id) if is_id(&id) => Some(OwnLink::Server(id)),
            zrzur_core::links::Link::Channel { server, channel }
                if is_id(&server) && is_id(&channel) =>
            {
                Some(OwnLink::Channel {
                    server: Some(server),
                    channel,
                })
            }
            zrzur_core::links::Link::Tournament(id) if is_id(&id) => Some(OwnLink::Tournament(id)),
            _ => None,
        };
    }
    if !matches!(url.scheme(), "https" | "http")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    // the parseOwnLink kinds first: invite, event, bot
    if let Some(code) = crate::ui::modals::misc::own_invite_code(&url) {
        return Some(OwnLink::Invite(code));
    }
    if let Some(link) = crate::ui::pages::event_links::own_event_link(&url) {
        return Some(OwnLink::Event(link));
    }
    let all: Vec<&str> = url.path().split('/').filter(|s| !s.is_empty()).collect();
    if let Some((id, permissions)) = crate::ui::app_links::bot_link(&url, &all) {
        return Some(OwnLink::Bot { id, permissions });
    }
    let host = host_of(&url)?;
    let full = app_hosts().contains(&host);
    if !full && !place_hosts().contains(&host) {
        return None;
    }
    // `/i/<host>/…`: this instance only (no multi-instance in the app)
    let mut rest = &all[..];
    if rest.first() == Some(&"i") {
        let prefixed = plain_host(rest.get(1)?);
        if prefixed != host && !app_hosts().contains(&prefixed) {
            return None;
        }
        rest = &rest[2..];
    }
    let own = |s: &&str| (*s).to_owned();
    let found = match rest {
        // `paramsFromPathname` `exactMessage`
        ["server", s, "channel", c, m] if is_id(s) && is_id(c) && is_id(m) => {
            Some(OwnLink::Message {
                channel: own(c),
                message: own(m),
            })
        }
        ["channel", c, m] if is_id(c) && is_id(m) => Some(OwnLink::Message {
            channel: own(c),
            message: own(m),
        }),
        ["server", s, "channel", c, ..] if is_id(s) && is_id(c) => Some(OwnLink::Channel {
            server: Some(own(s)),
            channel: own(c),
        }),
        ["channel", c, ..] if is_id(c) => Some(OwnLink::Channel {
            server: None,
            channel: own(c),
        }),
        ["e", "join", code] if crate::ui::pages::event_links::is_invitation_code(code) => {
            Some(OwnLink::EventInvitation(own(code)))
        }
        // (lane pagesx) `/server/:s/tournaments/...`
        ["server", s, "tournaments", path @ ..] if is_id(s) => Some(OwnLink::ServerTournaments {
            server: own(s),
            path: path.iter().take(3).map(own).collect(),
        }),
        ["server", s, ..] if is_id(s) => Some(OwnLink::Server(own(s))),
        _ => None,
    };
    if found.is_some() || !full {
        return found;
    }
    match rest {
        // (lane pagesx) `/t/:id`: a public tournament
        ["t", id] if is_id(id) => Some(OwnLink::Tournament(own(id))),
        // (lane gaps) `/discover/bots/:id`: that bot's listing page
        ["discover", "bots", id] if is_id(id) => Some(OwnLink::DiscoverBot(own(id))),
        ["activities", id] if is_id(id) => Some(OwnLink::Activity(ActivityLink::read(id, &url))),
        // (lane gaps) `/voice-sign-in?code=…`
        ["voice-sign-in"] => Some(OwnLink::VoiceSignIn(
            crate::ui::modals::voice_sign_in::code_of(url.query().unwrap_or_default()),
        )),
        ["friends"] => Some(OwnLink::Friends),
        [] | ["app"] | ["home"] => Some(OwnLink::Home),
        _ => None,
    }
}

/// The link of a chat message that is nothing but one of our links (the
/// web's `plain` rule: a card only for a message that is the link alone; a
/// link in a sentence stays a link).
pub fn message_link(content: &str) -> Option<OwnLink> {
    let href = content.trim();
    if href.is_empty() || href.contains(char::is_whitespace) {
        return None;
    }
    parse(href)
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: &str = "01J0000000000000000000000A";
    const C: &str = "01J0000000000000000000000B";
    const M: &str = "01J0000000000000000000000C";
    const E: &str = "01J0000000000000000000000D";

    fn ev(server: &str, id: &str) -> OwnLink {
        OwnLink::Event(EventLink {
            server: Some(server.into()),
            id: Some(id.into()),
            share: None,
        })
    }

    #[test]
    fn links_go_out_on_our_domains() {
        assert_eq!(invite("KFMgzH2C"), "https://zrzur.cc/KFMgzH2C");
        assert_eq!(bot(S, None), format!("https://zrzur.cc/b/{S}"));
        assert_eq!(
            bot(S, Some(8)),
            format!("https://zrzur.cc/b/{S}?permissions=8")
        );
        assert_eq!(bot(S, Some(0)), format!("https://zrzur.cc/b/{S}"));
        let base = if SHORT_SERVES_APP_PATHS {
            "https://zrzur.cc"
        } else {
            "https://app.zrzur.com"
        };
        assert_eq!(event(S, E), format!("{base}/server/{S}/events/{E}"));
        assert_eq!(
            event_share(Some("night"), "bcdfghjk"),
            format!("{base}/e/night-bcdfghjk")
        );
        assert_eq!(
            event_share(Some(" "), "bcdfghjk"),
            format!("{base}/e/bcdfghjk")
        );
        assert_eq!(
            event_invitation("bcdfghjkbcdfghjk"),
            format!("{base}/e/join/bcdfghjkbcdfghjk")
        );
        assert_eq!(server(S), format!("{base}/server/{S}"));
        assert_eq!(
            channel(Some(S), C),
            format!("{base}/server/{S}/channel/{C}")
        );
        assert_eq!(channel(None, C), format!("{base}/channel/{C}"));
        assert_eq!(
            message(Some(S), C, M),
            format!("{base}/server/{S}/channel/{C}/{M}")
        );
        assert_eq!(discover_server(S), format!("{base}/discover/servers/{S}"));
        assert_eq!(web_page("/login"), "https://app.zrzur.com/login");
        // never the website, which has no app pages
        for l in [
            event(S, E),
            server(S),
            channel(Some(S), C),
            message(None, C, M),
            web_page("/login"),
        ] {
            assert!(!l.starts_with("https://zrzur.com/"), "{l}");
        }
    }

    #[test]
    fn what_we_build_we_read_back() {
        assert_eq!(
            parse(&invite("KFMgzH2C")),
            Some(OwnLink::Invite("KFMgzH2C".into()))
        );
        assert_eq!(
            parse(&bot(S, Some(8))),
            Some(OwnLink::Bot {
                id: S.into(),
                permissions: Some(8)
            })
        );
        assert_eq!(parse(&event(S, E)), Some(ev(S, E)));
        assert_eq!(
            parse(&event_share(Some("night"), "bcdfghjk")),
            Some(OwnLink::Event(EventLink {
                server: None,
                id: None,
                share: Some("night-bcdfghjk".into())
            }))
        );
        assert_eq!(
            parse(&event_invitation("bcdfghjkbcdfghjk")),
            Some(OwnLink::EventInvitation("bcdfghjkbcdfghjk".into()))
        );
        assert_eq!(parse(&server(S)), Some(OwnLink::Server(S.into())));
        assert_eq!(
            parse(&channel(Some(S), C)),
            Some(OwnLink::Channel {
                server: Some(S.into()),
                channel: C.into()
            })
        );
        assert_eq!(
            parse(&channel(None, C)),
            Some(OwnLink::Channel {
                server: None,
                channel: C.into()
            })
        );
        assert_eq!(
            parse(&message(Some(S), C, M)),
            Some(OwnLink::Message {
                channel: C.into(),
                message: M.into()
            })
        );
        assert_eq!(
            parse(&message(None, C, M)),
            Some(OwnLink::Message {
                channel: C.into(),
                message: M.into()
            })
        );
    }

    #[test]
    fn every_host_we_used() {
        for host in [
            "https://zrzur.cc",
            "https://www.zrzur.cc",
            "https://app.zrzur.com",
            "https://beta.zrzur.com",
            "https://zrzur.com",
            "http://app.zrzur.com",
        ] {
            assert_eq!(
                parse(&format!("{host}/server/{S}/events/{E}")),
                Some(ev(S, E)),
                "{host}"
            );
            assert_eq!(
                parse(&format!("{host}/server/{S}/channel/{C}/{M}")),
                Some(OwnLink::Message {
                    channel: C.into(),
                    message: M.into()
                }),
                "{host}"
            );
            assert_eq!(
                parse(&format!("{host}/server/{S}")),
                Some(OwnLink::Server(S.into())),
                "{host}"
            );
        }
        // the owner's event link (2026-12-19), old host
        assert_eq!(
            parse(&format!("https://app.zrzur.com/server/{S}/events/{E}")),
            Some(ev(S, E))
        );
        // invites: short `/code`, app `/invite/code`
        assert_eq!(
            parse("https://zrzur.cc/arab-gamers"),
            Some(OwnLink::Invite("arab-gamers".into()))
        );
        assert_eq!(
            parse("https://app.zrzur.com/invite/KFMgzH2C"),
            Some(OwnLink::Invite("KFMgzH2C".into()))
        );
        assert_eq!(
            parse(&format!("https://app.zrzur.com/bot/{S}")),
            Some(OwnLink::Bot {
                id: S.into(),
                permissions: None
            })
        );
        // `/i/<host>/…`
        assert_eq!(
            parse(&format!("https://app.zrzur.com/i/app.zrzur.com/server/{S}")),
            Some(OwnLink::Server(S.into()))
        );
        assert_eq!(
            parse(&format!("https://app.zrzur.com/i/evil.com/server/{S}")),
            None
        );
        // zrzur:// (the registered scheme)
        assert_eq!(
            parse("zrzur://invite/abc123"),
            Some(OwnLink::Invite("abc123".into()))
        );
        assert_eq!(
            parse(&format!("zrzur://server/{S}")),
            Some(OwnLink::Server(S.into()))
        );
        assert_eq!(
            parse(&format!("zrzur://channel/{S}/{C}")),
            Some(OwnLink::Channel {
                server: Some(S.into()),
                channel: C.into()
            })
        );
        assert_eq!(parse("zrzur://voice-sign-in?code=x"), None);
    }

    #[test]
    fn slashes_queries_and_fragments() {
        assert_eq!(
            parse(&format!("https://zrzur.cc/server/{S}/events/{E}?x=1#top")),
            Some(ev(S, E))
        );
        assert_eq!(
            parse(&format!("https://app.zrzur.com/server/{S}/channel/{C}/")),
            Some(OwnLink::Channel {
                server: Some(S.into()),
                channel: C.into()
            })
        );
        assert_eq!(
            parse(&format!(
                "  https://app.zrzur.com/server/{S}/channel/{C}/{M}?utm=x  "
            )),
            Some(OwnLink::Message {
                channel: C.into(),
                message: M.into()
            })
        );
        assert_eq!(
            parse(&format!("https://app.zrzur.com/server/{S}/")),
            Some(OwnLink::Server(S.into()))
        );
        assert_eq!(
            parse("https://zrzur.cc/KFMgzH2C?ref=x"),
            Some(OwnLink::Invite("KFMgzH2C".into()))
        );
        // a message id that is not one: the channel
        assert_eq!(
            parse(&format!("https://app.zrzur.com/channel/{C}/nope")),
            Some(OwnLink::Channel {
                server: None,
                channel: C.into()
            })
        );
    }

    #[test]
    fn not_ours() {
        for href in [
            "https://zrzur.com".to_owned(),
            "https://zrzur.com/download".to_owned(),
            "https://zrzur.cc/".to_owned(),
            "https://zrzur.com/friends".to_owned(),
            format!("https://zrzur.cc.evil.com/server/{S}"),
            format!("https://evil.com/server/{S}/events/{E}"),
            format!("https://user:pw@app.zrzur.com/server/{S}"),
            format!("ftp://app.zrzur.com/server/{S}"),
            "https://app.zrzur.com/server/notanid".to_owned(),
            "https://app.zrzur.com/settings".to_owned(),
            "javascript:alert(1)".to_owned(),
            "".to_owned(),
        ] {
            assert_eq!(parse(&href), None, "{href}");
        }
        // pages of the app only on the app's hosts
        assert_eq!(
            parse("https://app.zrzur.com/friends"),
            Some(OwnLink::Friends)
        );
        assert_eq!(parse("https://app.zrzur.com/"), Some(OwnLink::Home));
    }

    #[test]
    fn a_link_to_an_activity_keeps_what_its_page_hears() {
        let read = |more: &str| match parse(&format!("https://app.zrzur.com/activities/{S}{more}"))
        {
            Some(OwnLink::Activity(a)) => a,
            other => panic!("{other:?}"),
        };
        let plain = ActivityLink {
            app: S.into(),
            ..Default::default()
        };
        assert_eq!(
            (read(""), plain.path()),
            (plain.clone(), format!("/activities/{S}"))
        );
        let whole = ActivityLink {
            app: S.into(),
            link: Some(C.into()),
            came: Came {
                custom: Some("game-7.12".into()),
                referrer: Some("a.b_c-d".into()),
            },
        };
        assert_eq!(
            whole.path(),
            format!("/activities/{S}?link={C}&custom=game-7.12&referrer=a.b_c-d")
        );
        let only = ActivityLink {
            app: S.into(),
            came: Came {
                custom: Some("x".into()),
                referrer: None,
            },
            link: None,
        };
        for one in [&whole, &only] {
            assert_eq!(
                &read(
                    one.path()
                        .strip_prefix(&format!("/activities/{S}"))
                        .unwrap()
                ),
                one
            );
        }
        // what we never write is as if it were not there
        for bad in [
            "?link=nope",
            "?custom=a%20b",
            "?custom=",
            "?referrer=a%26b",
            "?utm=1",
        ] {
            assert_eq!(read(bad), plain, "{bad}");
        }
    }

    #[test]
    fn a_card_only_for_the_link_alone() {
        let l = format!("https://app.zrzur.com/server/{S}/events/{E}");
        assert_eq!(message_link(&format!(" {l}\n")), Some(ev(S, E)));
        assert_eq!(message_link(&format!("come {l}")), None);
        assert!(is_zrzur_app("https://app.zrzur.com/"));
        assert!(!is_zrzur_app("http://localhost:5173"));
    }
}
