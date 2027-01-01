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

/// The smallest window (main.rs `window_min_size`, lane screens)
const MIN: (f32, f32) = crate::ui::screens::MIN_WINDOW;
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

/// (lane screens) `ZRZUR_WINDOW_SIZE=1280x800`: a size forced from outside
pub fn forced_size() -> Option<(f32, f32)> {
    let v = std::env::var("ZRZUR_WINDOW_SIZE").ok()?;
    let (w, h) = v.split_once(['x', 'X'])?;
    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
}

/// Whether the place may be written: not while a size is forced (the env
/// above, or the development command `win-size`), so a test's size never
/// becomes the next start's.
fn may_keep() -> bool {
    crate::desktop::current().remember_window && forced_size().is_none()
        && !crate::ui::screens::dev_sized()
        // the small voice window is never the whole app's next size
        && !crate::ui::voice_mode::on()
        // a test run in the person's data folder leaves their place alone
        && !crate::state::keep_place()
}

/// The bounds to open with: the kept ones when still on a screen, else
/// `fallback` (centred).
pub fn initial(fallback: Bounds<Pixels>, cx: &App) -> WindowBounds {
    // (lane toggles) Settings › Desktop: not kept, always centred
    // (lane screens) `ZRZUR_WINDOW_SIZE=WxH` (lanes, tests): that size,
    // centred, and nothing kept
    if let Some((w, h)) = forced_size() {
        return WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(w.max(MIN.0)), px(h.max(MIN.1))),
            cx,
        ));
    }
    // Zrzur Voice stayed on: its small window
    if crate::ui::voice_mode::on() {
        let (w, h) = crate::ui::voice_mode::SIZE;
        return WindowBounds::Windowed(Bounds::centered(None, size(px(w), px(h)), cx));
    }
    let kept = crate::desktop::current()
        .remember_window
        .then(|| crate::desktop::load().window)
        .flatten();
    let Some(place) = kept else {
        return WindowBounds::Windowed(fallback);
    };
    let screens: Vec<(f32, f32, f32, f32)> = cx
        .displays()
        .iter()
        .map(|d| {
            let b = d.visible_bounds();
            (
                f(b.origin.x),
                f(b.origin.y),
                f(b.size.width),
                f(b.size.height),
            )
        })
        .collect();
    if !place.width.is_finite() || !place.height.is_finite() || !on_a_screen(&place, &screens) {
        return WindowBounds::Windowed(fallback);
    }
    // (lane screens) a size kept on a bigger screen (or another scale)
    // shrinks to the screen it opens on, and stays inside it
    let place = fit(&place, &screens);
    let bounds = Bounds::new(
        point(px(place.x), px(place.y)),
        size(px(place.width.max(MIN.0)), px(place.height.max(MIN.1))),
    );
    if place.maximised {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    }
}

/// (lane screens) `place` made to fit the screen it shares most with.
pub fn fit(place: &WindowPlace, screens: &[(f32, f32, f32, f32)]) -> WindowPlace {
    let shared = |&(sx, sy, sw, sh): &(f32, f32, f32, f32)| {
        let w = ((place.x + place.width).min(sx + sw) - place.x.max(sx)).max(0.);
        let h = ((place.y + place.height).min(sy + sh) - place.y.max(sy)).max(0.);
        w * h
    };
    let Some(&(sx, sy, sw, sh)) = screens
        .iter()
        .max_by(|a, b| shared(a).total_cmp(&shared(b)))
    else {
        return *place;
    };
    let width = place.width.min(sw);
    let height = place.height.min(sh);
    WindowPlace {
        x: place.x.clamp(sx, sx + sw - width),
        y: place.y.clamp(sy, sy + sh - height),
        width,
        height,
        ..*place
    }
}

fn place_of(bounds: WindowBounds) -> Option<WindowPlace> {
    let (b, maximised) = match bounds {
        WindowBounds::Windowed(b) => (b, false),
        WindowBounds::Maximized(b) => (b, true),
        // full screen is not kept: the next start is windowed
        WindowBounds::Fullscreen(b) => (b, false),
    };
    let place = WindowPlace {
        x: f(b.origin.x),
        y: f(b.origin.y),
        width: f(b.size.width),
        height: f(b.size.height),
        maximised,
    };
    // a minimised window reports nonsense far off screen
    (place.width >= 200. && place.height >= 150. && place.x > -30000. && place.y > -30000.)
        .then_some(place)
}

/// Where the window is now
pub fn now(window: &gpui::Window) -> Option<WindowPlace> {
    place_of(window.window_bounds())
}

/// Moves the window back to a kept place (its size is set apart)
pub fn go_to(place: &WindowPlace, window: &gpui::Window) {
    let k = window.scale_factor();
    crate::ui::screens::monitors::move_to(
        crate::overlay::win::hwnd_of(window),
        (place.x * k) as i32,
        (place.y * k) as i32,
    );
}

/// Writes the place when it changes (looked at every half minute, and once
/// more when the app quits).
pub fn watch(window: AnyWindowHandle, cx: &mut App) {
    let read = move |cx: &mut App| {
        window
            .update(cx, |_, w, _| place_of(w.window_bounds()))
            .ok()
            .flatten()
    };
    cx.set_global(Watch { window, task: None });
    set_enabled(crate::desktop::current().remember_window, cx);
    cx.on_app_quit(move |cx| {
        if let Some(now) = read(cx).filter(|_| may_keep()) {
            crate::desktop::save_window(now);
        }
        async {}
    })
    .detach();
}

/// The main window and the look while it runs (lane toggles)
struct Watch {
    window: AnyWindowHandle,
    #[allow(dead_code)]
    task: Option<gpui::Task<()>>,
}
impl gpui::Global for Watch {}

/// (lane toggles) Settings › Desktop: on keeps the place (looked at every
/// half minute: the quit saves it anyway, this only covers a crash; it was
/// every two seconds, a wake for nothing), off drops the look at once.
pub fn set_enabled(on: bool, cx: &mut App) {
    let Some(window) = cx.try_global::<Watch>().map(|w| w.window) else {
        return;
    };
    if !on {
        cx.global_mut::<Watch>().task = None;
        return;
    }
    if cx.global::<Watch>().task.is_some() {
        return;
    }
    let read = move |cx: &mut App| {
        window
            .update(cx, |_, w, _| place_of(w.window_bounds()))
            .ok()
            .flatten()
    };
    let mut last = crate::desktop::load().window;
    let task = cx.spawn(async move |cx: &mut AsyncApp| {
        loop {
            cx.background_executor()
                .timer(Duration::from_secs(30))
                .await;
            let Some(now) = cx.update(|cx| read(cx)) else {
                continue;
            };
            if Some(now) != last && may_keep() {
                last = Some(now);
                crate::desktop::save_window(now);
            }
        }
    });
    cx.global_mut::<Watch>().task = Some(task);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_off_every_screen_is_dropped() {
        let screens = [(0., 0., 1920., 1040.)];
        let on = WindowPlace {
            x: 100.,
            y: 100.,
            width: 1280.,
            height: 800.,
            maximised: false,
        };
        assert!(on_a_screen(&on, &screens));
        let gone = WindowPlace { x: 2000., ..on };
        assert!(!on_a_screen(&gone, &screens));
        let title_above = WindowPlace { y: -300., ..on };
        assert!(!on_a_screen(&title_above, &screens));
        let second = [(0., 0., 1920., 1040.), (1920., 0., 2560., 1400.)];
        assert!(on_a_screen(&gone, &second));
    }

    #[test]
    fn a_big_kept_window_fits_a_smaller_screen() {
        let screens = [(0., 0., 1920., 1040.)];
        let big = WindowPlace {
            x: 200.,
            y: 50.,
            width: 2560.,
            height: 1400.,
            maximised: false,
        };
        let f = fit(&big, &screens);
        assert_eq!((f.x, f.y, f.width, f.height), (0., 0., 1920., 1040.));
        let small = WindowPlace {
            x: 1700.,
            y: 900.,
            width: 400.,
            height: 600.,
            maximised: false,
        };
        let f = fit(&small, &screens);
        assert_eq!((f.x, f.y), (1520., 440.));
    }
}
