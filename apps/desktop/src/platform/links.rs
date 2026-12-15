//! `zrzur://` links (the Tauri app's `deep_link.rs`): `zrzur://invite/<code>`
//! opens the invite, `zrzur://server/<id>` and
//! `zrzur://channel/<server>/<channel>` open that place. Anything else is
//! ignored; every part must be a short plain id (letters, digits, `-`, `_`).
//! The installer registers the scheme; a link reaches the app as a start
//! argument, or through the single-instance pipe when Zrzur already runs.

use futures::StreamExt as _;
use gpui::{AnyWindowHandle, App, AsyncApp, Entity};

use crate::state::{AppState, Route};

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
            let query = url::form_urlencoded::parse(query.as_bytes()).into_owned().collect();
            Some(Link::ConnectionReturn { service: (*service).to_owned(), query })
        }
        _ => None,
    }
}

/// The link this process was started with, if any
pub fn from_args() -> Option<String> {
    std::env::args().skip(1).find(|a| a.starts_with("zrzur://")).filter(|a| parse(a).is_some())
}

/// (lane xplat) Links the system hands over itself (macOS sends `zrzur://`
/// as an Apple Event, not as a start argument): main.rs passes
/// `Application::on_open_urls` here; kept until [`start`] takes them.
type Pending = (Vec<String>, Option<futures::channel::mpsc::UnboundedSender<String>>);
static SYSTEM: std::sync::Mutex<Pending> = std::sync::Mutex::new((Vec::new(), None));

pub fn from_system(urls: Vec<String>) {
    let mut s = SYSTEM.lock().unwrap_or_else(|e| e.into_inner());
    for url in urls.into_iter().filter(|u| parse(u).is_some()) {
        let message = format!("open {url}");
        match &s.1 {
            Some(tx) => drop(tx.unbounded_send(message)),
            None => s.0.push(message),
        }
    }
}

fn open(link: &Link, state: &Entity<AppState>, window: AnyWindowHandle, cx: &mut App) {
    match link.clone() {
        Link::Invite(code) => {
            let state = state.clone();
            let _ = window.update(cx, move |_, window, cx| crate::ui::modals::server::invite_preview(window, cx, &state, &code));
        }
        Link::Server(id) => state.update(cx, |s, cx| s.open_server(&id, cx)),
        Link::Channel { server, channel } => state.update(cx, |s, cx| s.navigate(Route::Channel { server, channel }, cx)),
        Link::ConnectionReturn { service, query } => crate::ui::pages::service_return::open(state, service, query, cx),
        Link::Tournament(id) => state.update(cx, |s, cx| s.navigate(Route::PublicTournament { id }, cx)),
    }
}

fn bring_forward(window: AnyWindowHandle, cx: &mut App) {
    cx.activate(true);
    let _ = window.update(cx, |_, window, _| window.activate_window());
}

pub fn start(state: Entity<AppState>, window: AnyWindowHandle, cx: &mut App) {
    // a start link waits until the account is loaded
    if let Some(link) = from_args().and_then(|l| parse(&l)) {
        let state = state.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            for _ in 0..60 {
                cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                let ready = cx.update(|cx| state.read(cx).store.me.is_some());
                if ready {
                    cx.update(|cx| open(&link, &state, window, cx));
                    return;
                }
            }
        })
        .detach();
    }
    let (tx, system) = futures::channel::mpsc::unbounded::<String>();
    {
        let mut s = SYSTEM.lock().unwrap_or_else(|e| e.into_inner());
        for m in s.0.drain(..) {
            let _ = tx.unbounded_send(m);
        }
        s.1 = Some(tx);
    }
    let mut rx = match super::instance::listen() {
        Some(later_starts) => futures::stream::select(later_starts, system).boxed_local(),
        None => system.boxed_local(),
    };
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Some(message) = rx.next().await {
            let link = message.strip_prefix("open").map(str::trim).and_then(parse);
            cx.update(|cx| {
                bring_forward(window, cx);
                if let Some(link) = &link {
                    open(link, &state, window, cx);
                }
            });
        }
    })
    .detach();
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
