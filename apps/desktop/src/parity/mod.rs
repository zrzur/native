//! Desktop polish the web gets from the browser or the Tauri shell, and
//! Discord's desktop app has (lane parity, `native-test/inv/discord-parity.md`):
//!
//! - [`history`]: back and forward through the places visited (Alt+Left,
//!   Alt+Right, the mouse's side buttons)
//! - [`zoom`]: Ctrl+= / Ctrl+- / Ctrl+0 (the text size of Appearance)
//! - [`window_place`]: the window's size, place and maximised state, kept
//! - [`toast`]: notifications that open their conversation, take a reply
//!   and show the sender's picture; [`taskbar`]: the flash and the unread
//!   badge on the taskbar button
//! - [`idle`]: Idle after ten minutes without input, Online again on return
//! - [`crash_notice`]: after a crash, a notice that offers the crash log
//! - [`popout`]: the call in a window of its own
//!
//! `main` calls [`init`] before the window opens and [`start`] after.

pub mod crash_notice;
#[cfg(debug_assertions)]
#[cfg(debug_assertions)]
mod dev;
pub mod history;
pub mod idle;
pub mod popout;
pub mod shortcuts;
pub mod taskbar;
pub mod toast;
#[cfg(windows)]
pub mod toast_activator;
pub mod window_place;
pub mod zoom;

use gpui::{AnyWindowHandle, App, Entity, KeyBinding};

use crate::state::AppState;

gpui::actions!(
    zrzur_parity,
    [ZoomIn, ZoomOut, ZoomReset, GoBack, GoForward]
);

/// The keys (before the first window): zoom, back and forward. They are
/// not in the changeable keymap (as in Discord and the browser).
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-=", ZoomIn, None),
        KeyBinding::new("ctrl-+", ZoomIn, None),
        KeyBinding::new("ctrl-shift-=", ZoomIn, None),
        KeyBinding::new("ctrl--", ZoomOut, None),
        KeyBinding::new("ctrl-0", ZoomReset, None),
    ]);
    // a Mac's own keys: Command zooms; Option+arrows move the caret by words
    // there, so back and forward are Command+[ and Command+], as in Safari
    if cfg!(target_os = "macos") {
        cx.bind_keys([
            KeyBinding::new("cmd-=", ZoomIn, None),
            KeyBinding::new("cmd-+", ZoomIn, None),
            KeyBinding::new("cmd-shift-=", ZoomIn, None),
            KeyBinding::new("cmd--", ZoomOut, None),
            KeyBinding::new("cmd-0", ZoomReset, None),
            KeyBinding::new("cmd-[", GoBack, None),
            KeyBinding::new("cmd-]", GoForward, None),
        ]);
    } else {
        cx.bind_keys([
            KeyBinding::new("alt-left", GoBack, None),
            KeyBinding::new("alt-right", GoForward, None),
        ]);
    }
}

/// After the main window opened.
pub fn start(state: Entity<AppState>, window: AnyWindowHandle, cx: &mut App) {
    {
        let st = state.clone();
        cx.on_action(move |_: &ZoomIn, cx| zoom::step(&st, 1, cx));
        let st = state.clone();
        cx.on_action(move |_: &ZoomOut, cx| zoom::step(&st, -1, cx));
        let st = state.clone();
        cx.on_action(move |_: &ZoomReset, cx| zoom::step(&st, 0, cx));
        let st = state.clone();
        cx.on_action(move |_: &GoBack, cx| history::back(&st, cx));
        let st = state.clone();
        cx.on_action(move |_: &GoForward, cx| history::forward(&st, cx));
    }
    window_place::watch(window, cx);
    taskbar::start(state.clone(), window, cx);
    toast::start(state.clone(), window, cx);
    #[cfg(debug_assertions)]
    let state_for_dev = state.clone();
    // (release 27, B1) the installer replaced the 26.5 app: one note
    crate::platform::moved::notice(cx);
    crash_notice::start(state.clone(), window, cx);
    idle::start(state, cx);
    #[cfg(debug_assertions)]
    dev::start(state_for_dev, window, cx);
}
