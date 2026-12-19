//! (lane routes) Our own links opened inside the app, as the web's
//! `components/markdown/plugins/anchors.tsx` (`RenderAnchor`) does with
//! `parseOwnLink` (`components/modal/modals/ownLink.ts`) and `inAppScope` +
//! `paramsFromPathname`: an invite, bot, gift or event link opens its
//! dialog or page, and a link to a server, channel, conversation, Friends or
//! Home goes there, instead of leaving for the browser.
//!
//! [`open_in_app`] answers whether it took the link; any other address goes
//! on to the system browser (with the link warning) as before.

use gpui::{App, Entity, Window};
use url::Url;

use crate::state::{AppState, Route};

/// `RE_BOT_ID` (also the ULID shape of every id)
fn is_id(s: &str) -> bool {
    s.len() == 26
        && s.chars().all(|c| c.is_ascii_digit() || (c.is_ascii_uppercase() && !matches!(c, 'I' | 'L' | 'O' | 'U')))
}

fn plain_host(host: &str) -> String {
    let h = host.to_ascii_lowercase();
    let h = h.trim_end_matches('.');
    h.strip_prefix("www.").unwrap_or(h).to_owned()
}

fn host_of(origin: &str) -> Option<String> {
    Url::parse(origin.trim()).ok().and_then(|u| {
        let host = u.host_str()?.to_owned();
        Some(plain_host(&match u.port() {
            Some(p) => format!("{host}:{p}"),
            None => host,
        }))
    })
}

/// `inAppScope` origins: the app's own and the ones the web lists.
fn app_hosts() -> Vec<String> {
    [
        crate::ui::modals::app_origin(),
        "https://zrzur.cc".to_owned(),
        "https://app.zrzur.com".to_owned(),
        "https://beta.zrzur.com".to_owned(),
    ]
    .iter()
    .filter_map(|o| host_of(o))
    .collect()
}

/// `botLink`: `/bot/<id>` or `/b/<id>`, with `?permissions=<n>`.
pub fn bot_link(url: &Url, segments: &[&str]) -> Option<(String, Option<i64>)> {
    let short = host_of("https://zrzur.cc").zip(host_of(&crate::ui::modals::invite_origin()));
    let host = plain_host(&match url.port() {
        Some(p) => format!("{}:{p}", url.host_str()?),
        None => url.host_str()?.to_owned(),
    });
    let is_short = short.is_some_and(|(a, b)| a == host || b == host);
    let ok = segments.len() == 2
        && ((is_short && segments[0] == "b") || (app_hosts().contains(&host) && matches!(segments[0], "bot" | "b")));
    if !ok || !is_id(segments[1]) {
        return None;
    }
    let permissions = url
        .query_pairs()
        .find(|(k, _)| k == "permissions")
        .and_then(|(_, v)| v.parse::<i64>().ok())
        .filter(|p| *p > 0);
    Some((segments[1].to_owned(), permissions))
}

/// The path of a link into the app (`inAppScope`), without the `/i/<host>`
/// prefix; None for any other address.
fn app_path<'a>(url: &Url, all: &'a [&'a str]) -> Option<&'a [&'a str]> {
    let h = url.host_str()?;
    let host = match url.port() {
        Some(p) => plain_host(&format!("{h}:{p}")),
        None => plain_host(h),
    };
    if !app_hosts().contains(&host) {
        return None;
    }
    // `/i/<host>/…`: this instance only (no multi-instance in the app)
    let mut rest = all;
    if rest.first() == Some(&"i") {
        let prefixed = rest.get(1).map(|h| plain_host(h)).unwrap_or_default();
        if prefixed != host && !app_hosts().contains(&prefixed) {
            return None;
        }
        rest = &rest[2.min(rest.len())..];
    }
    Some(rest)
}

/// `paramsFromPathname` `exactChannel`: a link to one of our channels, and
/// the message when it names one (`exactMessage`). For the markdown pill.
pub fn channel_link(href: &str) -> Option<(String, Option<String>)> {
    let url = Url::parse(href.trim()).ok()?;
    if !matches!(url.scheme(), "https" | "http") || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let all: Vec<&str> = url.path().split('/').filter(|s| !s.is_empty()).collect();
    let rest = app_path(&url, &all)?;
    let (channel, message) = match rest {
        ["server", s, "channel", c, rest @ ..] if is_id(s) => (*c, rest.first()),
        ["channel", c, rest @ ..] => (*c, rest.first()),
        _ => return None,
    };
    is_id(channel).then(|| (channel.to_owned(), message.filter(|m| is_id(m)).map(|m| (*m).to_owned())))
}

/// (G-036) A channel mention's click (channels.tsx: a link to
/// `/channel/<id>`): the server channel, else the conversation.
pub fn open_channel(channel: &str, state: &Entity<AppState>, cx: &mut App) {
    if !is_id(channel) {
        return;
    }
    let route = {
        let s = state.read(cx);
        let server = s.store.servers.iter().find(|(_, sv)| sv.channels.iter().any(|c| c == channel)).map(|(id, _)| id.clone());
        match server {
            Some(server) => Route::Channel { server, channel: channel.to_owned() },
            None => Route::Conversation(channel.to_owned()),
        }
    };
    state.update(cx, |s, cx| s.navigate(route, cx));
}

/// Opens `href` in the app when it is one of our own links; false when the
/// caller should open it as an outside link.
pub fn open_in_app(href: &str, state: &Entity<AppState>, window: &mut Window, cx: &mut App) -> bool {
    let Ok(url) = Url::parse(href.trim()) else { return false };
    if !matches!(url.scheme(), "https" | "http") || !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    // invites, events (parseOwnLink kinds); gifts are taken earlier
    if let Some(code) = crate::ui::modals::misc::own_invite_code(&url) {
        crate::ui::modals::invite_preview(window, cx, state, &code);
        return true;
    }
    if let Some(link) = crate::ui::pages::event_links::own_event_link(&url) {
        crate::ui::pages::event_links::open_event_link(state, &link, cx);
        return true;
    }
    let all: Vec<&str> = url.path().split('/').filter(|s| !s.is_empty()).collect();
    if let Some((bot, permissions)) = bot_link(&url, &all) {
        crate::ui::modals::bots::open_add_bot(window, cx, state, &bot, permissions);
        return true;
    }
    let Some(rest) = app_path(&url, &all) else { return false };
    // `paramsFromPathname` with `exactMessage`: to the message (jump.rs)
    if let ["server", _, "channel", channel, message] | ["channel", channel, message] = rest
        && is_id(channel)
        && is_id(message)
    {
        crate::ui::jump::jump_to(state, channel, message, cx);
        return true;
    }
    let route = match rest {
        ["server", server, "channel", channel, ..] if is_id(server) && is_id(channel) => {
            Some(Route::Channel { server: (*server).to_owned(), channel: (*channel).to_owned() })
        }
        ["channel", channel, ..] if is_id(channel) => {
            let s = state.read(cx);
            // a server channel opened by its bare address
            let server = s.store.servers.iter().find(|(_, sv)| sv.channels.iter().any(|c| c == channel)).map(|(id, _)| id.clone());
            Some(match server {
                Some(server) => Route::Channel { server, channel: (*channel).to_owned() },
                None => Route::Conversation((*channel).to_owned()),
            })
        }
        // (lane pagesx) `/t/:id`: a public tournament (members go on to their
        // server's tournament page); `/server/:s/tournaments/...`: that page
        ["t", id] if is_id(id) => Some(Route::PublicTournament { id: (*id).to_owned() }),
        ["server", server, "tournaments", path @ ..] if is_id(server) => Some(Route::ServerTournaments {
            server: (*server).to_owned(),
            path: path.iter().take(3).map(|p| (*p).to_owned()).collect(),
        }),
        ["server", server, ..] if is_id(server) => {
            let server = (*server).to_owned();
            state.update(cx, |s, cx| s.open_server(&server, cx));
            return true;
        }
        // (lane gaps) `/discover/bots/:id`: that bot's listing page
        ["discover", "bots", id] if is_id(id) => {
            crate::ui::discover::open_bot_listing(state, id, cx);
            return true;
        }
        // (lane gaps) `/voice-sign-in?code=…`: approve a Zrzur Voice sign-in
        ["voice-sign-in"] => {
            let code = crate::ui::modals::voice_sign_in::code_of(url.query().unwrap_or_default());
            crate::ui::modals::voice_sign_in::open(window, cx, state, code);
            return true;
        }
        ["friends"] => Some(Route::Friends),
        [] | ["app"] | ["home"] => Some(Route::Home),
        _ => None,
    };
    match route {
        Some(route) => {
            state.update(cx, |s, cx| s.navigate(route, cx));
            true
        }
        None => false,
    }
}
