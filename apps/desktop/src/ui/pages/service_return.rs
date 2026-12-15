//! (lane pagesx) Where a service's sign-in page sends people back, ported
//! from `src/interface/ServiceReturn.tsx` (Twitch, GitHub, Battle.net,
//! Spotify, Xbox, PlayStation) and `src/interface/SteamReturn.tsx`. On the
//! desktop the return arrives as a `zrzur://connections/<service>/return`
//! link (platform/links.rs). The fields go to the server, which finishes
//! the link, then Settings → Connections opens. The one-use code is kept
//! only until it is sent: never in the route, so it is not saved.

use std::collections::BTreeMap;
use std::sync::Mutex;

use gpui::{
    App, AsyncApp, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, Window, div, px,
};
use gpui_component::v_flex;
use zrzur_i18n::t;

use crate::state::{AppState, Route, SettingsTarget};
use crate::ui::home_kit::tok;
use crate::ui::kit::button::Button;

/// `SERVICE_IDS`
const SERVICE_IDS: [&str; 6] = ["twitch", "github", "battlenet", "spotify", "xbox", "playstation"];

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

/// A `zrzur://connections/<service>/return` link arrived: show the page and
/// finish the link.
pub fn open(state: &Entity<AppState>, service: String, query: Vec<(String, String)>, cx: &mut App) {
    let back = match state.read(cx).route.clone() {
        Route::ConnectionReturn { .. } => Route::Home,
        r => r,
    };
    let get = |k: &str| query.iter().find(|(key, _)| key == k).map(|(_, v)| v.clone()).unwrap_or_default();
    let link_state = get("state");
    let code = get("code");
    let status = if service == "steam" {
        Status::Working
    } else if !SERVICE_IDS.contains(&service.as_str()) {
        Status::Failed(t("Something went wrong").into_owned())
    } else if query.iter().any(|(k, _)| k == "error") || code.is_empty() || link_state.is_empty() {
        Status::Denied
    } else {
        Status::Working
    };
    let working = status == Status::Working;
    *CURRENT.lock().unwrap() = Some(Return { service: service.clone(), status, back });
    state.update(cx, |s, cx| s.navigate(Route::ConnectionReturn { service: service.clone() }, cx));
    if !working {
        return;
    }
    let Some(api) = state.read(cx).api.clone() else { return };
    let state = state.clone();
    cx.spawn(async move |cx: &mut AsyncApp| {
        let result = if service == "steam" {
            // `steamReturnFields`: the state and every `openid.*` field unchanged
            let params: BTreeMap<String, String> =
                query.into_iter().filter(|(k, _)| k.starts_with("openid.")).collect();
            crate::runtime::run(async move { api.steam_connection_finish(&link_state, &params).await }).await
        } else {
            crate::runtime::run(async move { api.service_connection_finish(&service, &link_state, &code).await }).await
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
    let back = CURRENT.lock().unwrap().take().map(|r| r.back).unwrap_or(Route::Home);
    state.update(cx, |s, cx| {
        s.navigate(back, cx);
        s.open_settings(SettingsTarget::User("connections".into()), cx);
    });
}

/// Development command `service-return <link>`: handle a return link as if
/// the system had passed it.
pub fn dev(state: &Entity<AppState>, arg: &str, cx: &mut App) {
    if let Some(crate::platform::links::Link::ConnectionReturn { service, query }) = crate::platform::links::parse(arg) {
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
        .unwrap_or((false, Status::Failed(t("Something went wrong").into_owned())));

    let h1 = |text: SharedString| {
        div().text_size(px(20.)).line_height(px(28.)).font_weight(FontWeight::SEMIBOLD).text_color(tok::fg_primary()).child(text)
    };
    let p = |text: SharedString| div().text_size(px(14.)).line_height(px(20.)).text_color(tok::fg_secondary()).child(text);
    let back = {
        let state = state.clone();
        div().child(Button::new("connections-back").label(t("Back to Connections")).on_click(move |_, _, cx| open_connections(&state, cx)))
    };

    let mut card = v_flex()
        .w_full()
        .max_w(px(460.))
        .h_auto()
        .items_start()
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
                    .child(crate::ui::kit::progress::spinner("service-return-spin", 28., tok::accent(), cx)),
            )
            .child(p(if steam { t("Linking your Steam account…") } else { t("Linking your account…") }.into_owned().into())),
        Status::Denied => card
            .child(h1(t("Nothing was linked").into_owned().into()))
            .child(p(t("The sign-in was cancelled, so nothing was copied.").into_owned().into()))
            .child(back),
        Status::Failed(e) => card
            .child(h1(if steam { t("Steam was not linked") } else { t("The account was not linked") }.into_owned().into()))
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
