//! Dev commands of lane msgx (`ZRZUR_DEV_COMMANDS`), for checking the
//! message pieces in a running app:
//!
//! - `msgx-open`: the first text channel of the first server
//! - `msgx-gif`, `msgx-sticker`: the media picker on that side
//! - `msgx-rec`: the voice recorder; `msgx-close`: close picker + recorder
//! - `msgx-type <text>`: put text in the message box (autocomplete)

use gpui::{App, Entity};
use zrzur_core::models as v0;

use crate::state::{AppState, Route};

pub fn dev(state: &Entity<AppState>, cmd: &str, rest: &str, cx: &mut App) {
    match cmd {
        "msgx-open" => {
            let target = {
                let s = state.read(cx);
                let mut servers: Vec<&v0::Server> = s.store.servers.values().collect();
                servers.sort_by(|a, b| a.id.cmp(&b.id));
                servers.iter().find_map(|sv| {
                    sv.channels
                        .iter()
                        .find(|c| matches!(s.store.channels.get(*c), Some(v0::Channel::TextChannel { .. })))
                        .map(|c| (sv.id.clone(), c.clone()))
                })
            };
            if let Some((server, channel)) = target {
                state.update(cx, |s, cx| s.navigate(Route::Channel { server, channel }, cx));
            }
        }
        "msgx-gif" | "msgx-sticker" => {
            let Some(channel) = state.read(cx).current_channel() else { return };
            let side = if cmd == "msgx-gif" { super::media_picker::Side::Gif } else { super::media_picker::Side::Sticker };
            let st = state.clone();
            if let Some(w) = cx.active_window().or_else(|| cx.windows().first().copied()) {
                let _ = w.update(cx, |_, window, cx| super::media_picker::toggle(&st, &channel, side, window, cx));
            }
        }
        "msgx-rec" => {
            if let Some(channel) = state.read(cx).current_channel() {
                super::recorder::open(&channel, cx);
            }
        }
        "msgx-close" => {
            super::media_picker::close(cx);
            super::recorder::close(cx);
        }
        "msgx-type" => {
            let Some(composer) = super::autocomplete::composer(cx) else {
                log::warn!("msgx-type: no message box yet");
                return;
            };
            let text = rest.to_owned();
            // the window that holds the message box
            let target = cx.windows().into_iter().find(|w| w.downcast::<gpui_component::Root>().is_some());
            if let Some(w) = cx.active_window().or(target) {
                let r = w.update(cx, |_, window, cx| {
                    composer.update(cx, |c, cx| {
                        c.set_value(text.clone(), window, cx);
                        c.focus(window, cx);
                        // the caret at the end, as after typing
                        let end = text.len();
                        c.set_selected_range(end..end, cx);
                    })
                });
                log::warn!("msgx-type: {}", if r.is_ok() { "set" } else { "window gone" });
            }
        }
        _ => {}
    }
    cx.refresh_windows();
}
