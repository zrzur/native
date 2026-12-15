//! (lane setx) Dev commands to open the lane's dialogs in a test run:
//! `setx-age` (month and year of birth), `setx-program <program> [target]`
//! (the badge program dialog), `setx-discovery` (server settings →
//! Discovery of the first server you own, with Verified Server; an
//! optional page id opens that page instead), `setx-dirty on|off` and
//! `setx-leave <page>` (the unsaved-changes guard, leave_guard.rs),
//! `setx-channel <text|voice|forum|category> [page]`, `setx-name <text>`,
//! `settings-scroll <px|bottom|top>` (scrolls the open settings page; any
//! lane may use it).

use std::rc::Rc;

use gpui::{App, Entity, ScrollHandle, point, px};

use crate::state::AppState;

thread_local! {
    static CONTENT: ScrollHandle = ScrollHandle::new();
}

/// The scroll of the settings page column (settings/mod.rs tracks it).
pub fn content_scroll() -> ScrollHandle {
    CONTENT.with(|h| h.clone())
}

pub fn dev(state: &Entity<AppState>, cmd: &str, rest: &str, cx: &mut App) {
    let Some(w) = cx.active_window().or_else(|| cx.windows().first().copied()) else { return };
    let st = state.clone();
    let rest = rest.to_owned();
    match cmd {
        "settings-scroll" => {
            let h = content_scroll();
            let max = h.max_offset().y;
            let y = match rest.as_str() {
                "bottom" => max,
                "top" | "" => px(0.),
                n => {
                    let v = px(n.parse::<f32>().unwrap_or(0.).max(0.));
                    if v > max { max } else { v }
                }
            };
            h.set_offset(point(px(0.), -y));
            cx.refresh_windows();
        }
        // `setx-dirty on|off`: a stand-in save bar with (or without) changes
        "setx-dirty" => {
            super::leave_guard::report("setx-dev-bar", rest == "on");
        }
        // `setx-leave <page>`: the sidebar's guarded move to a user page
        "setx-leave" => {
            if !super::leave_guard::hold_back(cx) {
                st.update(cx, |s, cx| s.open_settings(crate::state::SettingsTarget::User(rest.clone()), cx));
            }
        }
        // `setx-channel <text|voice|forum|category> [page]`: channel (or
        // category) settings of one in the first server you own
        "setx-channel" => {
            let mut parts = rest.split_whitespace();
            let kind = parts.next().unwrap_or("text").to_owned();
            let page = parts.next().unwrap_or("overview").to_owned();
            let found = {
                let s = st.read(cx);
                let me = s.store.me.clone();
                let mut owned: Vec<&zrzur_core::models::Server> = s.store.servers.values().filter(|sv| Some(&sv.owner) == me.as_ref()).collect();
                owned.sort_by(|a, b| a.id.cmp(&b.id));
                owned.first().and_then(|sv| {
                    if kind == "category" {
                        return sv.categories.as_ref()?.first().map(|c| c.id.clone());
                    }
                    sv.channels.iter().find(|id| {
                        let i = super::server::channel::info(s, id);
                        i.text && !i.thread && match kind.as_str() {
                            "voice" => i.voice,
                            "forum" => i.forum,
                            _ => !i.voice && !i.forum,
                        }
                    }).cloned()
                })
            };
            if let Some(channel) = found {
                st.update(cx, |s, cx| s.open_settings(crate::state::SettingsTarget::Channel { channel, page }, cx));
            }
        }
        "setx-age" => {
            let _ = w.update(cx, |_, window, cx| {
                let changed: Rc<dyn Fn(Option<String>, &mut App)> = Rc::new(|_, _| {});
                super::birth_month::open_age_dialog(&st, None, changed, window, cx);
            });
        }
        "setx-program" => {
            let mut parts = rest.split_whitespace();
            let program = parts.next().unwrap_or("verified_server").to_owned();
            let target = parts.next().map(str::to_owned);
            let _ = w.update(cx, |_, window, cx| {
                let changed: super::programs::Changed = Rc::new(|_| {});
                super::programs::open_program_dialog(&st, &program, None, target, changed, window, cx);
            });
        }
        "setx-discovery" => {
            let owned = {
                let s = st.read(cx);
                let me = s.store.me.clone();
                let mut ids: Vec<String> = s.store.servers.values().filter(|sv| Some(&sv.owner) == me.as_ref()).map(|sv| sv.id.clone()).collect();
                ids.sort();
                ids.into_iter().next()
            };
            if let Some(server) = owned {
                let page = if rest.is_empty() { "discovery".to_owned() } else { rest.clone() };
                st.update(cx, |s, cx| s.open_settings(crate::state::SettingsTarget::Server { server, page }, cx));
            }
        }
        // `setx-name <text>`: renames the first server you own (local test
        // data; for long right-to-left titles)
        "setx-name" => {
            let (owned, api) = {
                let s = st.read(cx);
                let me = s.store.me.clone();
                let mut ids: Vec<String> = s.store.servers.values().filter(|sv| Some(&sv.owner) == me.as_ref()).map(|sv| sv.id.clone()).collect();
                ids.sort();
                (ids.into_iter().next(), s.api.clone())
            };
            if let (Some(server), Some(api)) = (owned, api) {
                let name = rest.trim().to_owned();
                cx.spawn(async move |_| {
                    let _ = crate::runtime::run(async move { api.setx_patch(&format!("/servers/{server}"), serde_json::json!({ "name": name })).await }).await;
                })
                .detach();
            }
        }
        _ => {}
    }
}
