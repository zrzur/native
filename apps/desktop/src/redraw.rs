//! Redraw only the main window. `cx.refresh_windows()` redraws every window
//! (the overlay over a game, call pop-outs) and skips their view caches; a
//! tick that only changes something in the main window uses this instead.

use gpui::{AnyWindowHandle, App, Global};

struct Main(AnyWindowHandle);
impl Global for Main {}

/// Called once with the main window (main.rs).
pub fn set_main(window: AnyWindowHandle, cx: &mut App) {
    cx.set_global(Main(window));
}

/// (lane screens) The main window, once open.
pub fn main_handle(cx: &App) -> Option<AnyWindowHandle> {
    cx.try_global::<Main>().map(|m| m.0)
}

/// Redraws the main window (all windows if it is not known yet).
pub fn main(cx: &mut App) {
    crate::startup::count("redraw::main (ticks)");
    match cx.try_global::<Main>().map(|m| m.0) {
        Some(handle) => {
            let _ = handle.update(cx, |_, window, _| window.refresh());
        }
        None => cx.refresh_windows(),
    }
}
