//! When the app opens a link straight away and when it shows the external
//! link warning first, as the web decides it. Ports, pure:
//! - `components/markdown/plugins/anchors.tsx`: allowed schemes,
//!   `namesOtherSite`, the trust check of `RenderAnchor` (web links only;
//!   our own invite/bot/channel links are routed in the app before this)
//! - `components/modal/modals/LinkWarning.tsx`: the dialog's rules
//! - `components/modal/modals/openableUrl.ts`: `isOpenableUrl`
//! - `components/modal/modals/ownLink.ts`: `isOwnDomain`
//! - `components/state/stores/browsePlace.ts`: `WATCH_HOSTS`, `isWatchHost`,
//!   `webPage`, `watchPage`
//! - `components/state/stores/LinkSafety.ts`: `isTrusted`, `trust` (over the
//!   store's `savedOrigins` list, which the state store keeps)

use url::Url;

/// `RenderAnchor`: the only schemes a link in text may have; any other link
/// shows as its text only
pub fn is_allowed_link(href: &str) -> bool {
    !href.is_empty()
        && Url::parse(href).is_ok_and(|u| matches!(u.scheme(), "http" | "https" | "mailto" | "tel"))
}

/// `isOpenableUrl`: the last check before the browser opens anything, so
/// `javascript:`, `data:`, `file:` and the like never run
pub fn is_openable_url(url: &str) -> bool {
    Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "https" | "http"))
}

/// `namesOtherSite`: the text of a link names a site other than the one it
/// goes to
pub fn names_other_site(text: &str, url: &Url) -> bool {
    let shown = super::js::js_trim(text);
    if shown.is_empty() || shown.chars().any(super::js::is_js_space) || !shown.contains('.') {
        return false;
    }
    let with_scheme = if has_scheme(shown) {
        shown.to_string()
    } else {
        format!("https://{shown}")
    };
    let Ok(named) = Url::parse(&with_scheme) else {
        return false;
    };
    bare_host(named.host_str().unwrap_or("")) != bare_host(url.host_str().unwrap_or(""))
}

/// `^[a-z][a-z0-9+.-]*:\/\/` (case-insensitive)
fn has_scheme(text: &str) -> bool {
    let Some((scheme, _)) = text.split_once("://") else {
        return false;
    };
    let mut chars = scheme.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
}

/// The text reads as a web address: a host whose last label is letters
/// (`paypal.com`, `www.bank.co.uk/login`), not `v1.2` or `3.14`.
fn shows_a_domain(text: &str) -> bool {
    let shown = super::js::js_trim(text);
    let with_scheme = if has_scheme(shown) {
        shown.to_string()
    } else {
        format!("https://{shown}")
    };
    let Ok(named) = Url::parse(&with_scheme) else {
        return false;
    };
    let host = named.host_str().unwrap_or("").trim_end_matches('.');
    let tld = host.rsplit('.').next().unwrap_or("");
    host.contains('.')
        && tld.len() >= 2
        && (tld.chars().all(|c| c.is_ascii_alphabetic()) || tld.starts_with("xn--"))
}

fn bare_host(host: &str) -> String {
    let host = host.to_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    host.strip_suffix('.').unwrap_or(host).to_string()
}

/// `OWN_HOSTS`: the sites whose pages we vouch for. Not `zrzur.cc` (invite
/// links there open in the app; anything else keeps the warning), not
/// `cdn.`/`proxy.` (uploads and proxied media).
pub const OWN_HOSTS: [&str; 8] = [
    "zrzur.com",
    "www.zrzur.com",
    "app.zrzur.com",
    "beta.zrzur.com",
    "developers.zrzur.com",
    "discover.zrzur.com",
    "docs.zrzur.com",
    "status.zrzur.com",
];

/// `SENSITIVE_PATHS`: app pages that hand out access always warn first
fn is_sensitive_path(path: &str) -> bool {
    let path = path
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    ["/voice-sign-in", "/oauth", "/oauth2"].iter().any(|p| {
        path.strip_prefix(p)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    })
}

/// `isOwnDomain`: one of our own sites, over https, without user info, not
/// a page that grants access
pub fn is_own_domain(url: &Url) -> bool {
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    if is_sensitive_path(url.path()) {
        return false;
    }
    let host = url.host_str().unwrap_or("").to_lowercase();
    OWN_HOSTS.contains(&host.as_str())
}

/// `WATCH_HOSTS`: video, live and music sites; a link of one skips the
/// warning in the in-app browser
pub const WATCH_HOSTS: [&str; 30] = [
    "youtube.com",
    "youtu.be",
    "youtube-nocookie.com",
    "kick.com",
    "twitch.tv",
    "tiktok.com",
    "instagram.com",
    "facebook.com",
    "fb.watch",
    "x.com",
    "twitter.com",
    "snapchat.com",
    "douyin.com",
    "vimeo.com",
    "dailymotion.com",
    "dai.ly",
    "streamable.com",
    "bilibili.com",
    "b23.tv",
    "youku.com",
    "v.qq.com",
    "nicovideo.jp",
    "tv.naver.com",
    "chzzk.naver.com",
    "sooplive.co.kr",
    "ted.com",
    "loom.com",
    "spotify.com",
    "soundcloud.com",
    "deezer.com",
];

/// `isWatchHost`: a watch site, or a subdomain of one
pub fn is_watch_host(host: &str) -> bool {
    let name = host.to_lowercase();
    let name = name.strip_suffix('.').unwrap_or(&name);
    WATCH_HOSTS
        .iter()
        .any(|site| name == *site || name.ends_with(&format!(".{site}")))
}

/// `webPage`: a web page as a clean address, or `None` (not http(s), user
/// info, no host, the app's own origin, longer than 4000)
pub fn web_page(text: &str, app_origin: Option<&str>) -> Option<String> {
    let url = Url::parse(super::js::js_trim(text)).ok()?;
    if !matches!(url.scheme(), "https" | "http") {
        return None;
    }
    if !url.username().is_empty()
        || url.password().is_some()
        || url.host_str().unwrap_or("").is_empty()
    {
        return None;
    }
    if app_origin.is_some_and(|o| !o.is_empty() && url.origin().ascii_serialization() == o) {
        return None;
    }
    if super::js::utf16_len(url.as_str()) > 4000 {
        return None;
    }
    Some(url.as_str().to_string())
}

/// `watchPage`: a web page of a watch site, or `None`
pub fn watch_page(text: &str, app_origin: Option<&str>) -> Option<String> {
    let page = web_page(text, app_origin)?;
    let host = Url::parse(&page).ok()?.host_str()?.to_string();
    is_watch_host(&host).then_some(page)
}

/// `LinkSafety.isTrusted`: the origin was saved by "Don't ask me again"
pub fn is_trusted(url: &Url, saved_origins: &[String]) -> bool {
    let origin = url.origin().ascii_serialization();
    origin != "null" && saved_origins.iter().any(|o| *o == origin)
}

/// `LinkSafety.trust`: the origin to append to `savedOrigins` (the web
/// appends it as is), or `None` for an opaque origin
pub fn origin_to_trust(url: &Url) -> Option<String> {
    let origin = url.origin().ascii_serialization();
    (origin != "null").then_some(origin)
}

/// What a link from a bot's button (or a directory card) does
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BotLink {
    /// One of our own sites (`isOwnDomain`): open at once
    Open(Url),
    /// Any other site: the link warning first; `host` is shown in it
    Warn { url: Url, host: String },
}

/// A link from a bot: parsed by the URL rules (as the browser would), only
/// `http(s)` with a host, never with user info (`user@host` can hide the
/// real site); our own sites open at once, any other site warns first.
/// `None`: do nothing. Open the returned `Url` (its serialisation), not the
/// raw text, so what opens is what was checked.
pub fn bot_link(raw: &str) -> Option<BotLink> {
    let url = Url::parse(super::js::js_trim(raw)).ok()?;
    if !matches!(url.scheme(), "https" | "http") {
        return None;
    }
    if !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let host = url.host_str().unwrap_or("").to_string();
    if host.is_empty() {
        return None;
    }
    if is_own_domain(&url) {
        Some(BotLink::Open(url))
    } else {
        Some(BotLink::Warn { url, host })
    }
}

/// What a click on a web link does
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkClick {
    /// Open it in the system browser (`target=_blank`, `noreferrer`)
    Open,
    /// Open it beside the chat in the in-app browser (this page address)
    OpenBeside(String),
    /// Show the link warning; `beside` is the page to open beside on Continue
    Warn { beside: Option<String> },
}

/// `RenderAnchor` for a web link (after our own links were routed in the
/// app): what a plain left click does.
/// - `display`: the link's text as shown (`textContent`/`innerText`)
/// - `in_app_browser`: the person turned the in-app browser on
/// - `app_origin`: the app's own origin (`location.origin`)
pub fn link_click(
    url: &Url,
    display: &str,
    saved_origins: &[String],
    in_app_browser: bool,
    app_origin: Option<&str>,
) -> LinkClick {
    let trusted_site = is_own_domain(url) || is_trusted(url, saved_origins);
    if in_app_browser {
        if let Some(page) = web_page(url.as_str(), app_origin) {
            // no warning first: a video or live site, our own domain, or a
            // site the person said to trust; text naming another site warns
            let trusted = watch_page(url.as_str(), None).is_some() || trusted_site;
            return if names_other_site(display, url) || !trusted {
                LinkClick::Warn { beside: Some(page) }
            } else {
                LinkClick::OpenBeside(page)
            };
        }
    }
    if trusted_site {
        LinkClick::Open
    } else {
        LinkClick::Warn { beside: None }
    }
}

/// How far the shown text and the real address differ (`scrutiny`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scrutiny {
    /// The text is the address
    Same = 0,
    /// Plain words, or the same address written differently
    Words = 1,
    /// The text is another address: "Be careful!"
    OtherAddress = 2,
}

/// The rules of the link warning dialog (`LinkWarningModal`)
#[derive(Clone, Debug)]
pub struct LinkWarning {
    pub url: Url,
    pub display: String,
}

impl LinkWarning {
    pub fn new(url: Url, display: impl Into<String>) -> Self {
        Self {
            url,
            display: display.into(),
        }
    }

    pub fn scrutiny(&self) -> Scrutiny {
        let dest = self.url.as_str();
        if dest == self.display {
            return Scrutiny::Same;
        }
        match Url::parse(&self.display) {
            Ok(shown) if shown.as_str() != dest => Scrutiny::OtherAddress,
            // (secfix) text written as a bare domain (`paypal.com`) that is
            // not where the link goes gets the strong warning too
            _ if names_other_site(&self.display, &self.url) && shows_a_domain(&self.display) => {
                Scrutiny::OtherAddress
            }
            _ => Scrutiny::Words,
        }
    }

    /// No encryption (`http:`)
    pub fn insecure(&self) -> bool {
        self.url.scheme() == "http"
    }

    /// A look-alike (punycode) domain
    pub fn lookalike(&self) -> bool {
        self.url
            .host_str()
            .unwrap_or("")
            .split('.')
            .any(|part| part.starts_with("xn--"))
    }

    pub fn risky(&self) -> bool {
        self.insecure() || self.lookalike()
    }

    /// The title, bold host line under it: `url.hostname`
    pub fn hostname(&self) -> &str {
        self.url.host_str().unwrap_or("")
    }

    /// "I understand the consequences" under the risk notes
    pub fn shows_understand_box(&self) -> bool {
        self.risky() && self.scrutiny() != Scrutiny::OtherAddress
    }

    /// "Don't ask me again for <origin>" (the Switch fallback)
    pub fn shows_dont_ask_box(&self) -> bool {
        self.scrutiny() == Scrutiny::Same && !self.risky()
    }

    /// Continue is enabled (`checked`: the dialog's one checkbox)
    pub fn can_continue(&self, checked: bool) -> bool {
        is_openable_url(self.url.as_str())
            && !((self.scrutiny() == Scrutiny::OtherAddress || self.risky()) && !checked)
    }

    /// On Continue: the origin to remember, never for a risky site
    pub fn remember_on_continue(&self, checked: bool) -> Option<String> {
        (checked && self.scrutiny() == Scrutiny::Same && !self.risky())
            .then(|| origin_to_trust(&self.url))
            .flatten()
    }
}

/// The dialog's msgids (exact web text, `messages.po`)
pub mod msg {
    pub const TITLE: &str = "External links can be dangerous!";
    pub const CLOSE: &str = "Close";
    pub const CONTINUE: &str = "Continue";
    pub const INSECURE: &str = "This site doesn't use a secure connection (no HTTPS). Others on your network could see or change what you send.";
    pub const LOOKALIKE: &str = "This address uses special characters that can imitate another site's name. Check it carefully before you continue.";
    pub const UNDERSTAND: &str = "I understand the consequences";
    /// followed by the origin
    pub const DONT_ASK: &str = "Don't ask me again for ";
    /// `{0}`: the shown text
    pub const CLICKED_ON: &str = "You clicked on \"{0}\"";
    /// rich text: `<0>` bold, `<1/>` a line break
    pub const BE_CAREFUL: &str =
        "<0>Be careful!</0><1/>This is not the same as the link that was displayed:";
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn openable() {
        assert!(is_openable_url("https://example.com/"));
        assert!(is_openable_url("http://example.com/"));
        for no in [
            "javascript:alert(1)",
            "JaVaScRiPt:alert(1)",
            " javascript:alert(1)",
            "java\tscript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "file:///etc/passwd",
            "vbscript:msgbox(1)",
            "blob:https://example.com/id",
            "not a url",
            "",
        ] {
            assert!(!is_openable_url(no), "{no}");
        }
        assert!(is_allowed_link("mailto:a@b.c"));
        assert!(!is_allowed_link("javascript:alert(1)"));
        assert!(!is_allowed_link("/relative"));
    }

    #[test]
    fn own_domains() {
        for ok in [
            "https://zrzur.com",
            "https://app.zrzur.com/x",
            "https://developers.zrzur.com/docs",
        ] {
            assert!(is_own_domain(&u(ok)), "{ok}");
        }
        for no in [
            "http://app.zrzur.com/x",
            "https://zrzur.com.evil.io",
            "https://evilzrzur.com",
            "https://user:pass@app.zrzur.com",
            "https://zrzur.cc.example.com",
            "javascript:alert(1)",
            "https://zrzur.cc/melzo",
            "https://zrzur.cc/Dm8w7T5p/extra",
            "https://cdn.zrzur.com/a",
            "https://proxy.zrzur.com/?url=x",
            "https://anything.zrzur.com/",
            "https://app.zrzur.com/voice-sign-in?code=ABCD",
            "https://app.zrzur.com/oauth2/authorize?client_id=x",
        ] {
            assert!(!is_own_domain(&u(no)), "{no}");
        }
    }

    #[test]
    fn bot_links() {
        let open = |s: &str| matches!(bot_link(s), Some(BotLink::Open(_)));
        let warn_host = |s: &str| match bot_link(s) {
            Some(BotLink::Warn { host, .. }) => Some(host),
            _ => None,
        };
        // a backslash ends the host under the URL rules: the site is evil.example
        assert_eq!(
            warn_host(r"https://evil.example\@zrzur.com/").as_deref(),
            Some("evil.example")
        );
        // user info is refused outright
        assert_eq!(bot_link("https://zrzur.com@evil.example/"), None);
        assert_eq!(bot_link("https://user:pw@app.zrzur.com/"), None);
        assert_eq!(bot_link("https://app.zrzur.com:x@evil.example/"), None);
        // own sites: OWN_HOSTS only, not any *.zrzur.com nor zrzur.cc
        assert!(open("https://zrzur.com/"));
        assert!(open("https://APP.zrzur.com/x"));
        assert_eq!(
            warn_host("https://anything.zrzur.com/").as_deref(),
            Some("anything.zrzur.com")
        );
        assert!(warn_host("https://cdn.zrzur.com/a").is_some());
        assert!(warn_host("https://zrzur.cc/x").is_some());
        assert!(warn_host("http://app.zrzur.com/").is_some());
        assert!(warn_host("https://zrzur.com.evil.io/").is_some());
        assert!(warn_host("https://app.zrzur.com/oauth2/authorize").is_some());
        // other schemes, no host
        for no in [
            "javascript:alert(1)",
            "file:///C:/x",
            "data:text/html,x",
            "zrzur.com",
            "",
        ] {
            assert_eq!(bot_link(no), None, "{no}");
        }
        // what opens is the parsed form
        assert_eq!(
            bot_link("https://zrzur.com").map(|l| match l {
                BotLink::Open(u) | BotLink::Warn { url: u, .. } => u.to_string(),
            }),
            Some("https://zrzur.com/".into())
        );
    }

    #[test]
    fn other_site_text() {
        let url = u("https://evil.io/login");
        assert!(names_other_site("paypal.com", &url));
        assert!(names_other_site("https://www.paypal.com/x", &url));
        assert!(!names_other_site("www.evil.io", &url));
        assert!(!names_other_site("click here", &url));
        assert!(!names_other_site("hello", &url));
    }

    #[test]
    fn clicks() {
        let saved = vec!["https://example.com".to_string()];
        assert_eq!(
            link_click(&u("https://example.com/a"), "x", &saved, false, None),
            LinkClick::Open
        );
        assert_eq!(
            link_click(&u("https://zrzur.com/blog"), "x", &[], false, None),
            LinkClick::Open
        );
        assert_eq!(
            link_click(&u("https://other.io/"), "x", &saved, false, None),
            LinkClick::Warn { beside: None }
        );
        // the in-app browser: watch sites go beside without a warning
        assert_eq!(
            link_click(
                &u("https://www.youtube.com/watch?v=1"),
                "video",
                &[],
                true,
                None
            ),
            LinkClick::OpenBeside("https://www.youtube.com/watch?v=1".into())
        );
        // ... unless the text names another site
        assert_eq!(
            link_click(
                &u("https://www.youtube.com/watch?v=1"),
                "paypal.com",
                &[],
                true,
                None
            ),
            LinkClick::Warn {
                beside: Some("https://www.youtube.com/watch?v=1".into())
            }
        );
        assert_eq!(
            link_click(&u("https://other.io/"), "x", &[], true, None),
            LinkClick::Warn {
                beside: Some("https://other.io/".into())
            }
        );
    }

    #[test]
    fn warning_dialog() {
        let same = LinkWarning::new(u("https://example.com/"), "https://example.com/");
        assert_eq!(same.scrutiny(), Scrutiny::Same);
        assert!(same.shows_dont_ask_box());
        assert!(same.can_continue(false));
        assert_eq!(
            same.remember_on_continue(true).as_deref(),
            Some("https://example.com")
        );
        assert_eq!(same.remember_on_continue(false), None);

        let words = LinkWarning::new(u("https://example.com/"), "our site");
        assert_eq!(words.scrutiny(), Scrutiny::Words);
        assert!(words.can_continue(false));
        assert_eq!(words.remember_on_continue(true), None);

        let other = LinkWarning::new(u("https://evil.io/"), "https://paypal.com/");
        assert_eq!(other.scrutiny(), Scrutiny::OtherAddress);
        assert!(!other.can_continue(false));
        assert!(other.can_continue(true));
        assert!(!other.shows_understand_box());

        // schemeless text naming another site: the strong warning too
        let bare = LinkWarning::new(u("https://evil.example/"), "paypal.com");
        assert_eq!(bare.scrutiny(), Scrutiny::OtherAddress);
        assert!(!bare.can_continue(false));
        let bare_path = LinkWarning::new(u("https://evil.example/"), "www.paypal.com/login");
        assert_eq!(bare_path.scrutiny(), Scrutiny::OtherAddress);
        // the same site written without a scheme, or not a domain at all
        let same_site = LinkWarning::new(u("https://www.example.com/a"), "example.com");
        assert_eq!(same_site.scrutiny(), Scrutiny::Words);
        let version = LinkWarning::new(u("https://example.com/"), "v1.2");
        assert_eq!(version.scrutiny(), Scrutiny::Words);
        let number = LinkWarning::new(u("https://example.com/"), "3.14");
        assert_eq!(number.scrutiny(), Scrutiny::Words);

        let http = LinkWarning::new(u("http://example.com/"), "http://example.com/");
        assert!(http.insecure() && http.risky());
        assert!(http.shows_understand_box() && !http.shows_dont_ask_box());
        assert!(!http.can_continue(false));
        assert_eq!(http.remember_on_continue(true), None);

        let puny = LinkWarning::new(
            u("https://xn--pypal-4ve.com/"),
            "https://xn--pypal-4ve.com/",
        );
        assert!(puny.lookalike());
        let idn = LinkWarning::new(u("https://pаypal.com/"), "x");
        assert!(idn.lookalike(), "Cyrillic a becomes punycode");
    }

    #[test]
    fn trust_and_watch() {
        let url = u("https://example.com:8443/a");
        assert_eq!(
            origin_to_trust(&url).as_deref(),
            Some("https://example.com:8443")
        );
        assert!(is_trusted(&url, &["https://example.com:8443".into()]));
        assert!(!is_trusted(&u("mailto:a@b.c"), &["null".into()]));
        assert!(is_watch_host("m.youtube.com"));
        assert!(!is_watch_host("notyoutube.com"));
        assert_eq!(
            web_page("https://app.zrzur.com/x", Some("https://app.zrzur.com")),
            None
        );
        assert_eq!(web_page("https://u:p@a.com/", None), None);
    }
}
