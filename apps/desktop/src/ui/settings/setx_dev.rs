//! (lane setx) Dev commands to open the lane's dialogs in a test run:
//! `setx-age` (month and year of birth), `setx-program <program> [target]`
//! (the badge program dialog), `setx-discovery` (server settings →
//! Discovery of the first server you own, with Verified Server),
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
                st.update(cx, |s, cx| s.open_settings(crate::state::SettingsTarget::Server { server, page: "discovery".into() }, cx));
            }
        }
        _ => {}
    }
}
