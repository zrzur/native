//! The main window opens where it was: its size, its place and whether it
//! was maximised (Discord, and the Tauri app's window-state plugin), kept
//! in `desktop.json`. A place that is no longer on any screen (a monitor
//! unplugged) is dropped: the window opens centred instead.

use std::time::Duration;

use gpui::{AnyWindowHandle, App, AsyncApp, Bounds, Pixels, WindowBounds, point, px, size};
use serde::{Deserialize, Serialize};

/// What is kept, in window pixels (logical)
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowPlace {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub maximised: bool,
}

/// The smallest window (main.rs `window_min_size`)
const MIN: (f32, f32) = (940., 560.);
/// At least this much of the window must be on a screen
const VISIBLE: (f32, f32) = (160., 80.);

fn f(p: Pixels) -> f32 {
    f32::from(p)
}

/// Is enough of `place` on one of the screens (its top edge, where the
/// title bar is, included)?
pub fn on_a_screen(place: &WindowPlace, screens: &[(f32, f32, f32, f32)]) -> bool {
    screens.iter().any(|&(sx, sy, sw, sh)| {
        let w = (place.x + place.width).min(sx + sw) - place.x.max(sx);
        let h = (place.y + place.height).min(sy + sh) - place.y.max(sy);
        let top_inside = place.y >= sy - 8. && place.y < sy + sh - 40.;
        w >= VISIBLE.0 && h >= VISIBLE.1 && top_inside
    })
}

/// The bounds to open with: the kept ones when still on a screen, else
/// `fallback` (centred).
pub fn initial(fallback: Bounds<Pixels>, cx: &App) -> WindowBounds {
    let Some(place) = crate::desktop::load().window else {
        return WindowBounds::Windowed(fallback);
    };
    let screens: Vec<(f32, f32, f32, f32)> = cx
        .displays()
        .iter()
        .map(|d| {
            let b = d.visible_bounds();
            (f(b.origin.x), f(b.origin.y), f(b.size.width), f(b.size.height))
        })
        .collect();
    if !place.width.is_finite() || !place.height.is_finite() || !on_a_screen(&place, &screens) {
        return WindowBounds::Windowed(fallback);
    }
    let bounds = Bounds::new(point(px(place.x), px(place.y)), size(px(place.width.max(MIN.0)), px(place.height.max(MIN.1))));
    if place.maximised { WindowBounds::Maximized(bounds) } else { WindowBounds::Windowed(bounds) }
}

fn place_of(bounds: WindowBounds) -> Option<WindowPlace> {
    let (b, maximised) = match bounds {
        WindowBounds::Windowed(b) => (b, false),
        WindowBounds::Maximized(b) => (b, true),
        // full screen is not kept: the next start is windowed
        WindowBounds::Fullscreen(b) => (b, false),
    };
    let place = WindowPlace { x: f(b.origin.x), y: f(b.origin.y), width: f(b.size.width), height: f(b.size.height), maximised };
    // a minimised window reports nonsense far off screen
    (place.width >= 200. && place.height >= 150. && place.x > -30000. && place.y > -30000.).then_some(place)
}

/// Writes the place when it changes (looked at every two seconds, and once
/// more when the app quits).
pub fn watch(window: AnyWindowHandle, cx: &mut App) {
    let read = move |cx: &mut App| window.update(cx, |_, w, _| place_of(w.window_bounds())).ok().flatten();
    let mut last = crate::desktop::load().window;
    cx.spawn(async move |cx: &mut AsyncApp| {
        loop {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let Some(now) = cx.update(|cx| read(cx)) else { continue };
            if Some(now) != last {
                last = Some(now);
                crate::desktop::save_window(now);
            }
        }
    })
    .detach();
    cx.on_app_quit(move |cx| {
        if let Some(now) = read(cx) {
            crate::desktop::save_window(now);
        }
        async {}
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_off_every_screen_is_dropped() {
        let screens = [(0., 0., 1920., 1040.)];
        let on = WindowPlace { x: 100., y: 100., width: 1280., height: 800., maximised: false };
        assert!(on_a_screen(&on, &screens));
        let gone = WindowPlace { x: 2000., ..on };
        assert!(!on_a_screen(&gone, &screens));
        let title_above = WindowPlace { y: -300., ..on };
        assert!(!on_a_screen(&title_above, &screens));
        let second = [(0., 0., 1920., 1040.), (1920., 0., 2560., 1400.)];
        assert!(on_a_screen(&gone, &second));
    }
}
