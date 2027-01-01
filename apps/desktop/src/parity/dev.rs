//! Development commands of lane parity (debug builds; `devtools.rs` hands
//! unknown names to the views as `StateEvent::Dev`):
//!
//! - `key <keystroke>`: the key as if pressed (`key ctrl-e`, `key alt-left`)
//! - `parity-back`, `parity-forward`: the mouse's side buttons
//! - `parity-popout`: the call's own window
//! - `parity-toast`: the last message of the open conversation as a toast
//! - `parity-badge <n>`: the taskbar badge with n
//! - `parity-crash`: a panic (the crash log, and the notice at the next start)
//! - `parity-place`: logs the window's kept place
//! - `parity-update`: "Update" pressed (download and check, no install)

use gpui::{AnyWindowHandle, App, Entity, Keystroke};

use crate::state::{AppState, DevCommand, StateEvent};

pub fn start(state: Entity<AppState>, window: AnyWindowHandle, cx: &mut App) {
    cx.subscribe(&state, move |state, ev: &StateEvent, cx| {
        let StateEvent::Dev(DevCommand { name, arg }) = ev else {
            return;
        };
        let arg = arg.trim().to_owned();
        match name.as_str() {
            // streamer mode's reach (ui/stream_privacy.rs `dev`)
            "cast" => crate::ui::stream_privacy::dev(&arg, cx),
            #[cfg(debug_assertions)]
            "room-app" => crate::ui::room_apps::dev::dev(&state, &arg, cx),
            #[cfg(debug_assertions)]
            "activity" => crate::ui::activity::dev(&state, &arg, cx),
            "key" => {
                // (dev only) the parser wants a static text
                let parsed: Option<Keystroke> =
                    Keystroke::parse(Box::leak(arg.clone().into_boxed_str())).ok();
                if let Some(k) = parsed {
                    let label = arg.clone();
                    let _ = window.update(cx, move |_, w, cx| {
                        // a window in the background has nothing focused: the
                        // keys would reach only the root
                        if w.focused(cx).is_none() {
                            w.focus_next(cx);
                        }
                        let handled = w.dispatch_keystroke(k, cx);
                        log::warn!("dev key {label}: handled={handled}");
                    });
                }
            }
            // (lane kit) `key-press <keystroke>`: key down AND key up, as a real
            // press: GPUI clicks a focused button on Enter/Space key-up
            "key-press" => {
                let parsed: Option<Keystroke> =
                    Keystroke::parse(Box::leak(arg.clone().into_boxed_str())).ok();
                if let Some(k) = parsed {
                    let label = arg.clone();
                    let _ = window.update(cx, move |_, w, cx| {
                        if w.focused(cx).is_none() {
                            w.focus_next(cx);
                        }
                        let down = w.dispatch_event(
                            gpui::PlatformInput::KeyDown(gpui::KeyDownEvent {
                                keystroke: k.clone(),
                                is_held: false,
                                prefer_character_input: false,
                            }),
                            cx,
                        );
                        let up = w.dispatch_event(
                            gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke: k }),
                            cx,
                        );
                        log::warn!(
                            "dev key-press {label}: down propagate={} up propagate={}",
                            down.propagate,
                            up.propagate
                        );
                    });
                }
            }
            "parity-back" => super::history::back(&state, cx),
            "parity-forward" => super::history::forward(&state, cx),
            "parity-popout" => super::popout::open(&state, cx),
            "parity-badge" => super::taskbar::dev_badge(arg.parse().unwrap_or(0)),
            "parity-toast" => {
                let s = state.read(cx);
                let Some(channel) = s.current_channel() else {
                    return;
                };
                let Some(m) = s
                    .store
                    .messages
                    .get(&channel)
                    .and_then(|c| c.by_id.values().next_back().cloned())
                else {
                    return;
                };
                let author = s.store.display_name(&m.author, None);
                // (privacy lane) the "Message content" switch, as logic/notifications.rs
                let body = if crate::notify::show_content() {
                    m.content.clone().unwrap_or_default()
                } else {
                    zrzur_i18n::t("New message").into_owned()
                };
                super::toast::show(s, author, body, &m);
            }
            "parity-crash" => panic!("parity-crash dev command"),
            "parity-update" => crate::platform::update::dev_begin(cx),
            "parity-place" => log::warn!("dev place: {:?}", crate::desktop::load().window),
            _ => {}
        }
    })
    .detach();
}
