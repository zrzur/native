//! The app-wide shortcuts of the web's keymap that the shell did not handle
//! yet (`Shell::shortcut` calls these): Ctrl+Shift+9 events, Ctrl+Shift+L
//! streamer mode, Ctrl+Shift+3 save a clip. The composer's own keys
//! (Ctrl+E, Ctrl+Shift+U, Ctrl+Shift+8, Ctrl+F) are in `ui/chat/parity_keys.rs`.

use gpui::{App, Entity, Window};
use gpui_component::WindowExt as _;
use zrzur_i18n::t;

use crate::state::{AppState, Route};

/// `EventsLink.tsx` `onKey`: the open server's events, when the server has
/// events on (not with a dialog open: the shell checks)
pub fn open_events(state: &Entity<AppState>, cx: &mut App) -> bool {
    let s = state.read(cx);
    let Some(server) = s.current_server().map(str::to_owned) else { return false };
    if !crate::ui::pages::events::server_events_on(s, &server) {
        return false;
    }
    state.update(cx, |s, cx| s.navigate(Route::ServerEvents { server, event: None }, cx));
    true
}

/// `rtc/state.tsx`: `state.settings.streamerMode = !state.settings.streamerMode`
pub fn toggle_streamer(cx: &mut App) {
    let on = crate::ui::voice::streamer::on();
    crate::logic::stores().lock().update("settings", |s| s.settings.set_streamer_mode(!on));
    cx.refresh_windows();
}

/// `rtc/state.tsx` `save_clip`: only in a call. Clips (the web's capture
/// engine) are not in the desktop app yet, so the key says where it works
/// instead of doing nothing.
pub fn save_clip(window: &mut Window, cx: &mut App) {
    let _ = window;
    crate::ui::kit::snackbar::notify(t("In a voice room where clips are on.").into_owned(), cx);
}
