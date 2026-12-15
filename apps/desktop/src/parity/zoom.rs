//! Ctrl+= / Ctrl+- / Ctrl+0: bigger, smaller, back to normal.
//!
//! In the browser and the Tauri app these zoom the whole page. GPUI has no
//! page zoom (the window's scale comes from the display, and the views are
//! laid out in fixed pixels), so the keys step the one size the app does
//! scale: the text size of Appearance ("Message text size", 12 to 20 px,
//! the web's slider), which also sets the interface's rem. Kept on this
//! device like the slider.

use gpui::{App, Entity};

use crate::state::AppState;

/// The web's `messageSize` slider: 12 to 20 px; 16 is the default
pub const MIN: f32 = 12.;
pub const MAX: f32 = 20.;
pub const DEFAULT: f32 = 16.;

/// The next size: `delta` steps of 1 px (0: the default)
pub fn next(current: f32, delta: i32) -> f32 {
    if delta == 0 {
        return DEFAULT;
    }
    (current.round() + delta as f32).clamp(MIN, MAX)
}

pub fn step(state: &Entity<AppState>, delta: i32, cx: &mut App) {
    let now = state.read(cx).text_size;
    let size = next(now, delta);
    if (size - now).abs() > 0.01 {
        state.update(cx, |s, cx| s.set_text_size(size, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_stay_in_the_sliders_range() {
        assert_eq!(next(16., 1), 17.);
        assert_eq!(next(20., 1), 20.);
        assert_eq!(next(12., -1), 12.);
        assert_eq!(next(18., 0), 16.);
        assert_eq!(next(15.6, -1), 15.);
    }
}
