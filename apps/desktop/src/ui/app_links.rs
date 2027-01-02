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
use crate::ui::own_links::OwnLink;

/// `RE_BOT_ID` (also the ULID shape of every id)
fn is_id(s: &str) -> bool {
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
        && ((is_short && segments[0] == "b")
            || (app_hosts().contains(&host) && matches!(segments[0], "bot" | "b")));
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

/// `paramsFromPathname` `exactChannel`: a link to one of our channels, and
/// the message when it names one (`exactMessage`). For the markdown pill.
pub fn channel_link(href: &str) -> Option<(String, Option<String>)> {
    // (fixP) the shared reader: every host we hand out or handed out
    match crate::ui::own_links::parse(href)? {
        OwnLink::Channel { channel, .. } => Some((channel, None)),
        OwnLink::Message { channel, message } => Some((channel, Some(message))),
        _ => None,
    }
}

/// (G-036) A channel mention's click (channels.tsx: a link to
/// `/channel/<id>`): the server channel, else the conversation.
pub fn open_channel(channel: &str, state: &Entity<AppState>, cx: &mut App) {
    if !is_id(channel) {
        return;
    }
    let route = {
        let s = state.read(cx);
        let server = s
            .store
            .servers
            .iter()
            .find(|(_, sv)| sv.channels.iter().any(|c| c == channel))
            .map(|(id, _)| id.clone());
        match server {
            Some(server) => Route::Channel {
                server,
                channel: channel.to_owned(),
            },
            None => Route::Conversation(channel.to_owned()),
        }
    };
    state.update(cx, |s, cx| s.navigate(route, cx));
}

/// A link in a dialog (a profile, for one) leads to a page: the dialogs and
/// the card go, so that the page shows.
pub fn to_the_page(window: &mut Window, cx: &mut App) {
    if gpui_component::WindowExt::has_active_dialog(window, cx) {
        gpui_component::WindowExt::close_all_dialogs(window, cx);
        crate::ui::profile::close_card(cx);
    }
}

/// Opens `href` in the app when it is one of our own links; false when the
/// caller should open it as an outside link.
pub fn open_in_app(
    href: &str,
    state: &Entity<AppState>,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    // (fixP) one reader for all our links (own_links.rs): zrzur.cc, the
    // app's hosts, old zrzur.com links and `zrzur://`
    let Some(link) = crate::ui::own_links::parse(href) else {
        return false;
    };
    if !matches!(
        link,
        OwnLink::Invite(_) | OwnLink::Bot { .. } | OwnLink::VoiceSignIn(_)
    ) {
        to_the_page(window, cx);
    }
    let route = match link {
        OwnLink::Invite(code) => {
            crate::ui::modals::invite_preview(window, cx, state, &code);
            return true;
        }
        OwnLink::Event(link) => {
            crate::ui::pages::event_links::open_event_link(state, &link, cx);
            return true;
        }
        OwnLink::Bot { id, permissions } => {
            // (B6) `?start`: the conversation with the bot, Start waiting
            if let Some(payload) = crate::ui::interactions::start_of(href) {
                crate::ui::interactions::open_bot_start(state, &id, payload, window, cx);
                return true;
            }
            crate::ui::modals::bots::open_add_bot(window, cx, state, &id, permissions);
            return true;
        }
        // `paramsFromPathname` with `exactMessage`: to the message (jump.rs)
        OwnLink::Message { channel, message } => {
            crate::ui::jump::jump_to(state, &channel, &message, cx);
            return true;
        }
        OwnLink::Channel {
            server: Some(server),
            channel,
        } => Route::Channel { server, channel },
        // a server channel opened by its bare address, else the conversation
        OwnLink::Channel {
            server: None,
            channel,
        } => {
            open_channel(&channel, state, cx);
            return true;
        }
        OwnLink::Server(server) => {
            state.update(cx, |s, cx| s.open_server(&server, cx));
            return true;
        }
        OwnLink::EventInvitation(code) => Route::EventInvitation { code },
        // (lane pagesx) `/t/:id`: a public tournament (members go on to their
        // server's tournament page); `/server/:s/tournaments/...`: that page
        OwnLink::Tournament(id) => Route::PublicTournament { id },
        OwnLink::ServerTournaments { server, path } => Route::ServerTournaments { server, path },
        // (lane gaps) `/discover/bots/:id`: that bot's listing page
        OwnLink::DiscoverBot(id) => {
            crate::ui::discover::open_bot_listing(state, &id, cx);
            return true;
        }
        OwnLink::Activity(link) => {
            crate::ui::room_apps::shelf::open_link(state, &link, window, cx);
            return true;
        }
        // (lane gaps) `/voice-sign-in?code=…`: approve a Zrzur Voice sign-in
        OwnLink::VoiceSignIn(code) => {
            crate::ui::modals::voice_sign_in::open(window, cx, state, code);
            return true;
        }
        OwnLink::Friends => Route::Friends,
        OwnLink::Home => Route::Home,
    };
    state.update(cx, |s, cx| s.navigate(route, cx));
    true
}
