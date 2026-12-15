//! (lane setx) Dev commands to open the lane's dialogs in a test run:
//! `setx-age` (month and year of birth), `setx-program <program> [target]`
//! (the badge program dialog), `setx-discovery` (server settings →
//! Discovery of the first server you own, with Verified Server).

use std::rc::Rc;

use gpui::{App, Entity};

use crate::state::AppState;

pub fn dev(state: &Entity<AppState>, cmd: &str, rest: &str, cx: &mut App) {
    let Some(w) = cx.active_window().or_else(|| cx.windows().first().copied()) else { return };
    let st = state.clone();
    let rest = rest.to_owned();
    match cmd {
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
