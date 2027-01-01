//! Development commands for the menus (debug runs with
//! `ZRZUR_DEV_COMMANDS`), so each menu can be opened and looked at:
//!
//! - `menu-server <server> [x y]`, `menu-sidebar <server>`,
//!   `menu-folder <folder>`, `menu-category <server> <category>`
//! - `menu-channel <channel>`, `menu-message <channel> <message>`,
//!   `menu-draft <channel> <nonce>`
//! - `menu-user <user> [server] [channel]`, `menu-voice <channel> <user> [stream]`
//! - ids may be `me`, `someone` (another member already loaded), `call` (the
//!   call's channel), `first` (the first folder, or category of the server)
//! - `menu-sub <row>`: opens the submenu of that row; `menu-close`

use gpui::{App, Entity, point, px};

use super::*;
use crate::state::AppState;

pub fn dev(state: &Entity<AppState>, cmd: &str, rest: &str, cx: &mut App) {
    let args: Vec<&str> = rest.split_whitespace().collect();
    let arg = |i: usize| args.get(i).map(|s| (*s).to_owned()).unwrap_or_default();
    match cmd {
        "menu-sub" => return pin_sub(arg(0).parse().unwrap_or(0), cx),
        "menu-close" => return close(cx),
        _ => {}
    }
    // a call's menus open in the pretend call's window (`voice-fake`), the newest one
    let call = matches!(cmd, "menu-call-more" | "menu-mic" | "menu-voice");
    let newest = if call {
        cx.windows().last().copied()
    } else {
        None
    };
    let Some(window) = newest
        .or_else(|| cx.active_window())
        .or_else(|| cx.windows().first().copied())
    else {
        return;
    };
    let state = state.clone();
    let cmd = cmd.to_owned();
    let args: Vec<String> = args
        .iter()
        .map(|s| real_id(&state, cmd.as_str(), &args, s, cx))
        .collect();
    let _ = window.update(cx, move |_, window, cx| {
        let a = |i: usize| args.get(i).cloned().unwrap_or_default();
        // a fixed place: the left of the window, under the title bar
        let at = point(
            px(a(1).parse().unwrap_or(320.)),
            px(a(2).parse().unwrap_or(120.)),
        );
        let at_fixed = point(px(320.), px(120.));
        match cmd.as_str() {
            "menu-server" => open_server_menu(&state, &a(0), None, at, window, cx),
            // `menu-account [open]`: the dock's account menu, `open` unfolds the accounts
            "menu-account" => {
                let at = super::account::card_corner(window);
                super::open_account_menu(&state, at, window, cx);
                if a(0) == "open" {
                    super::account::unfold(cx);
                }
            }
            "menu-sidebar" => open_server_sidebar_menu(&state, &a(0), at_fixed, window, cx),
            "menu-folder" => open_server_folder_menu(&state, &a(0), at_fixed, window, cx),
            "menu-category" => {
                let (server, category) = (a(0), a(1));
                let channels = state
                    .read(cx)
                    .store
                    .servers
                    .get(&server)
                    .and_then(|s| s.categories.as_ref())
                    .and_then(|c| c.iter().find(|c| c.id == category))
                    .map(|c| c.channels.clone())
                    .unwrap_or_default();
                open_category_menu(&state, &server, &category, channels, at_fixed, window, cx)
            }
            "menu-channel" => open_channel_menu(&state, &a(0), at_fixed, window, cx),
            // the call's "More" menu and the microphone menu, at `x y`
            "menu-call-more" => crate::ui::voice::room::more_menu(&state, at, window, cx),
            "menu-mic" => crate::ui::pages::device_menu::open(
                crate::ui::pages::device_menu::DeviceKind::Input,
                at,
                &state,
                window,
                cx,
            ),
            "menu-message" => {
                let target = MessageMenuTarget {
                    channel: a(0),
                    message: Some(a(1)),
                    reply: Some(std::rc::Rc::new(|_, _| {})),
                    react: Some(std::rc::Rc::new(|_, _| {})),
                    edit: Some(std::rc::Rc::new(|_, _| {})),
                    ..Default::default()
                };
                open_message_menu(&state, target, at_fixed, window, cx)
            }
            "menu-draft" => open_draft_message_menu(&state, &a(0), &a(1), at_fixed, window, cx),
            "menu-user" => {
                let server = Some(a(1)).filter(|s| !s.is_empty());
                let channel = Some(a(2)).filter(|s| !s.is_empty());
                let target = UserMenuTarget {
                    user: a(0),
                    server,
                    channel,
                    ..Default::default()
                };
                open_user_menu(&state, target, at_fixed, window, cx)
            }
            "menu-voice" => open_voice_participant_menu(
                &state,
                &a(0),
                &a(1),
                a(2) == "stream",
                at_fixed,
                window,
                cx,
            ),
            _ => {}
        }
    });
}

/// The id a word such as `someone` stands for; any other word as it is.
fn real_id(state: &Entity<AppState>, cmd: &str, args: &[&str], word: &str, cx: &App) -> String {
    let s = state.read(cx);
    let me = s.store.me().map(|u| u.id.clone()).unwrap_or_default();
    let found = match word {
        "me" => Some(me),
        "call" => crate::voice::current_channel(cx)
            .or_else(|| Some(crate::devtools::FAKE_CALL.lock().clone())),
        "someone" => {
            let server = args.get(1).copied().filter(|v| v.len() == 26);
            let mut ids: Vec<&String> = s
                .store
                .members
                .keys()
                .filter(|(sv, u)| *u != me && server.is_none_or(|v| v == sv))
                .map(|(_, u)| u)
                .collect();
            ids.sort();
            ids.first().map(|u| (*u).clone())
        }
        "first" if cmd == "menu-folder" => crate::logic::stores()
            .lock()
            .server_folders
            .list()
            .first()
            .map(|f| f.id.clone()),
        "first" if cmd == "menu-category" => args
            .first()
            .and_then(|v| s.store.servers.get(*v))
            .and_then(|v| v.categories.as_ref())
            .and_then(|c| c.first())
            .map(|c| c.id.clone()),
        _ => return word.to_owned(),
    };
    log::info!("{cmd}: {word} = {found:?}");
    found.unwrap_or_default()
}
