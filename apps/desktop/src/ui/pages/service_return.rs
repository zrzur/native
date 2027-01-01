//! (lane pagesx) Where a service's sign-in page sends people back, ported
//! from `src/interface/ServiceReturn.tsx` (Twitch, GitHub, Battle.net,
//! Spotify, Xbox, PlayStation) and `src/interface/SteamReturn.tsx`. On the
//! desktop the return arrives as a `zrzur://connections/<service>/return`
//! link (platform/links.rs). The fields go to the server, which finishes
//! the link, then Settings → Connections opens. The one-use code is kept
//! only until it is sent: never in the route, so it is not saved.

use crate::ui::side::Side as _;
use std::collections::BTreeMap;
use std::sync::Mutex;

use gpui::{
    App, AsyncApp, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement as _, Styled, Window, div, px,
};
use gpui_component::v_flex;
use zrzur_i18n::t;

use crate::state::{AppState, Route, SettingsTarget};
use crate::ui::home_kit::tok;
use crate::ui::kit::button::Button;

/// `SERVICE_IDS`
/// (lane dmove) `isSignInServiceId`: Discord too (proposal 0047)
const SERVICE_IDS: [&str; 7] = [
    "twitch",
    "github",
    "battlenet",
    "spotify",
    "xbox",
    "playstation",
    "discord",
];

#[derive(Clone, Debug, PartialEq)]
enum Status {
    /// `CircularProgress` and "Linking your account…"
    Working,
    /// the person said no on the service's page
    Denied,
    /// `TranslatedError`
    Failed(String),
}

struct Return {
    service: String,
    status: Status,
    /// where the person was (`getLastActivePath`)
    back: Route,
}

static CURRENT: Mutex<Option<Return>> = Mutex::new(None);

/// (secfix) How long a started sign-in waits for its return link.
const PENDING_FOR: std::time::Duration = std::time::Duration::from_secs(15 * 60);

/// (secfix) Sign-ins this device started (service, the flow's `state` when
/// the start address carried one, when): a return link is accepted only
/// for one of these, once, within [`PENDING_FOR`]. Kept in memory only.
static STARTED: Mutex<Vec<(String, Option<String>, std::time::Instant)>> = Mutex::new(Vec::new());

/// The `state` of a service's sign-in address: its own query, or (Steam's
/// OpenID) the query of the `openid.return_to` address inside it.
fn state_of(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    let pairs: Vec<(String, String)> = u
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if let Some((_, s)) = pairs.iter().find(|(k, _)| k == "state") {
        return Some(s.clone());
    }
    let inner = pairs
        .iter()
        .find(|(k, _)| k == "openid.return_to")
        .map(|(_, v)| v.clone())?;
    let inner = url::Url::parse(&inner).ok()?;
    inner
        .query_pairs()
        .find(|(k, _)| k == "state")
        .map(|(_, v)| v.into_owned())
}

/// (secfix) Settings → Connections opened `url` for `service`: its return
/// link may come back now.
pub fn started(service: &str, url: &str) {
    let mut list = STARTED.lock().unwrap_or_else(|e| e.into_inner());
    list.retain(|(s, _, at)| s != service && at.elapsed() < PENDING_FOR);
    list.push((service.to_owned(), state_of(url), std::time::Instant::now()));
}

/// (secfix) The return of a sign-in this device started (taken: once).
fn take_started(service: &str, link_state: &str) -> bool {
    let mut list = STARTED.lock().unwrap_or_else(|e| e.into_inner());
    list.retain(|(_, _, at)| at.elapsed() < PENDING_FOR);
    let Some(i) = list
        .iter()
        .position(|(s, st, _)| s == service && st.as_deref().is_none_or(|st| st == link_state))
    else {
        return false;
    };
    list.remove(i);
    true
}

/// A `zrzur://connections/<service>/return` link arrived: show the page and
/// finish the link.
pub fn open(state: &Entity<AppState>, service: String, query: Vec<(String, String)>, cx: &mut App) {
    let back = match state.read(cx).route.clone() {
        Route::ConnectionReturn { .. } => Route::Home,
        r => r,
    };
    let get = |k: &str| {
        query
            .iter()
            .find(|(key, _)| key == k)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    let link_state = get("state");
    let code = get("code");
    // (secfix) only the return of a sign-in started here, once: a link
    // from a message or a page cannot finish someone else's connection
    let ours = take_started(&service, &link_state);
    let status = if !ours && !query.iter().any(|(k, _)| k == "error") {
        log::warn!("connections: a return link for a sign-in this device did not start; ignored");
        Status::Failed(t("Something went wrong").into_owned())
    } else if service == "steam" {
        Status::Working
    } else if !SERVICE_IDS.contains(&service.as_str()) {
        Status::Failed(t("Something went wrong").into_owned())
    } else if query.iter().any(|(k, _)| k == "error") || code.is_empty() || link_state.is_empty() {
        Status::Denied
    } else {
        Status::Working
    };
    let working = status == Status::Working;
    *CURRENT.lock().unwrap() = Some(Return {
        service: service.clone(),
        status,
        back,
    });
    state.update(cx, |s, cx| {
        s.navigate(
            Route::ConnectionReturn {
                service: service.clone(),
            },
            cx,
        )
    });
    if !working {
        return;
    }
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let state = state.clone();
    cx.spawn(async move |cx: &mut AsyncApp| {
        let result = if service == "steam" {
            // `steamReturnFields`: the state and every `openid.*` field unchanged
            let params: BTreeMap<String, String> = query
                .into_iter()
                .filter(|(k, _)| k.starts_with("openid."))
                .collect();
            crate::runtime::run(
                async move { api.steam_connection_finish(&link_state, &params).await },
            )
            .await
        } else {
            crate::runtime::run(async move {
                api.service_connection_finish(&service, &link_state, &code)
                    .await
            })
            .await
        };
        let error = match result {
            Ok(Ok(_)) => None,
            Ok(Err(e)) => Some(crate::errors::error_text(&e)),
            Err(e) => Some(e.to_string()),
        };
        cx.update(|cx| match error {
            None => open_connections(&state, cx),
            Some(e) => {
                if let Some(r) = CURRENT.lock().unwrap().as_mut() {
                    r.status = Status::Failed(e);
                }
                state.update(cx, |_, cx| cx.notify());
            }
        });
    })
    .detach();
}

/// `openConnections`: back to where the person was, Settings → Connections.
fn open_connections(state: &Entity<AppState>, cx: &mut App) {
    let back = CURRENT
        .lock()
        .unwrap()
        .take()
        .map(|r| r.back)
        .unwrap_or(Route::Home);
    state.update(cx, |s, cx| {
        s.navigate(back, cx);
        s.open_settings(SettingsTarget::User("connections".into()), cx);
    });
}

/// Development command `service-return <link>`: handle a return link as if
/// the system had passed it.
pub fn dev(state: &Entity<AppState>, arg: &str, cx: &mut App) {
    if let Some(crate::platform::links::Link::ConnectionReturn { service, query }) =
        crate::platform::links::parse(arg)
    {
        // the development command stands for a sign-in started here
        started(&service, "");
        open(state, service, query, cx);
    }
}

/// The page (`Base` and `Card`).
pub fn render(state: &Entity<AppState>, _window: &mut Window, cx: &mut App) -> impl IntoElement {
    let (steam, status) = CURRENT
        .lock()
        .unwrap()
        .as_ref()
        .map(|r| (r.service == "steam", r.status.clone()))
        .unwrap_or((
            false,
            Status::Failed(t("Something went wrong").into_owned()),
        ));

    let h1 = |text: SharedString| {
        div()
            .text_size(px(20.))
            .line_height(px(28.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(tok::fg_primary())
            .child(text)
    };
    let p = |text: SharedString| {
        div()
            .text_size(px(14.))
            .line_height(px(20.))
            .text_color(tok::fg_secondary())
            .child(text)
    };
    let back = {
        let state = state.clone();
        div().child(
            Button::new("connections-back")
                .label(t("Back to Connections"))
                .on_click(move |_, _, cx| open_connections(&state, cx)),
        )
    };

    let mut card = v_flex()
        .w_full()
        .max_w(px(460.))
        .h_auto()
        .items_on_start()
        .gap(px(12.))
        .p(px(24.))
        .rounded(px(crate::ui::kit::shape::card()))
        .bg(tok::box_bg())
        .border_1()
        .border_color(tok::card_border());
    card = match status {
        Status::Working => card
            .child(
                div()
                    .size(px(40.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(crate::ui::kit::progress::spinner(
                        "service-return-spin",
                        28.,
                        tok::accent(),
                        cx,
                    )),
            )
            .child(p(if steam {
                t("Linking your Steam account…")
            } else {
                t("Linking your account…")
            }
            .into_owned()
            .into())),
        Status::Denied => card
            .child(h1(t("Nothing was linked").into_owned().into()))
            .child(p(t("The sign-in was cancelled, so nothing was copied.")
                .into_owned()
                .into()))
            .child(back),
        Status::Failed(e) => card
            .child(h1(if steam {
                t("Steam was not linked")
            } else {
                t("The account was not linked")
            }
            .into_owned()
            .into()))
            .child(p(e.into()))
            .child(back),
    };

    div()
        .id("service-return")
        .size_full()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .justify_center()
        // `height: fit-content`: the card keeps its own height
        .items_start()
        .py(px(32.))
        .px(px(16.))
        .bg(tok::bg_page())
        .text_color(tok::fg_primary())
        .child(card)
}

#[cfg(test)]
mod tests {
    use super::*;

    // K46: a desktop sign-in starts with the web's origin; the state the
    // server marked (`d.`) is read from the service's page either way
    #[test]
    fn a_desktop_sign_in_state_is_read() {
        let twitch = "https://id.twitch.tv/oauth2/authorize?client_id=x&redirect_uri=https%3A%2F%2Fzrzur.com%2Fconnections%2Ftwitch%2Freturn&state=d.0123456789abcdef0123456789abcdef";
        assert_eq!(
            state_of(twitch).as_deref(),
            Some("d.0123456789abcdef0123456789abcdef")
        );
        let steam = "https://steamcommunity.com/openid/login?openid.mode=checkid_setup&openid.return_to=https%3A%2F%2Fzrzur.com%2Fconnections%2Fsteam%2Freturn%3Fstate%3Dd.abc0123456789abcdef&openid.realm=https%3A%2F%2Fzrzur.com";
        assert_eq!(state_of(steam).as_deref(), Some("d.abc0123456789abcdef"));
    }

    #[test]
    fn only_the_started_state_comes_back_once() {
        started(
            "battlenet",
            "https://oauth.battle.net/authorize?state=d.first0123456789abcd",
        );
        assert!(!take_started("battlenet", "d.other0123456789abcd"));
        assert!(take_started("battlenet", "d.first0123456789abcd"));
        assert!(!take_started("battlenet", "d.first0123456789abcd"));
    }
}
