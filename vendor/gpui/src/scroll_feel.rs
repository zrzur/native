// Added by Zrzur (2026); not part of the upstream crate. See vendor/README.md.
//! (Zrzur) How a scroll moves content, the same in every scroll area.
//!
//! Upstream GPUI turns a wheel notch into pixels with the line height of the
//! element under the pointer: a `list` used a fixed 20 px a line, a `div` the
//! text style's line height where it was painted (13 px text scrolled slower
//! than 16 px text). The window now turns wheel lines into pixels once, with
//! one line length for the whole app, and scales every scroll (wheel and
//! touchpad) by the person's speed. With smooth scrolling a wheel notch is
//! played over a few frames instead of jumping; touchpads and touch pans,
//! which already arrive in small steps, are never smoothed.

use std::cell::Cell;
use std::time::Duration;

use crate::{Pixels, Point, ScrollDelta, ScrollEvent, ScrollSource, point, px};

/// How scrolling feels, for every window of the app.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollFeel {
    /// The length of one wheel line. Windows sends 3 lines a notch by
    /// default; browsers scroll 100 px a notch, so 33.3 px a line.
    pub line: Pixels,
    /// Multiplies every scroll distance (wheel and touchpad).
    pub speed: f32,
    /// Plays wheel notches over [`SMOOTH_TIME`] instead of jumping.
    pub smooth: bool,
}

impl Default for ScrollFeel {
    fn default() -> Self {
        Self {
            line: px(100. / 3.),
            speed: 1.,
            smooth: false,
        }
    }
}

thread_local! {
    static FEEL: Cell<ScrollFeel> = Cell::new(ScrollFeel::default());
    static SMOOTH_IN_FLIGHT: Cell<bool> = const { Cell::new(false) };
}

/// Whether the scroll event being dispatched is a step of a smooth wheel
/// scroll: its pixels are already the felt distance.
pub fn smooth_wheel_in_flight() -> bool {
    SMOOTH_IN_FLIGHT.with(|f| f.get())
}

pub(crate) fn set_smooth_wheel_in_flight(on: bool) {
    SMOOTH_IN_FLIGHT.with(|f| f.set(on));
}

/// Sets how scrolling feels from now on (all windows; main thread).
pub fn set_scroll_feel(feel: ScrollFeel) {
    FEEL.with(|f| f.set(feel));
}

/// How scrolling feels now.
pub fn scroll_feel() -> ScrollFeel {
    FEEL.with(|f| f.get())
}

impl ScrollEvent {
    /// (Zrzur) The distance this scroll moves content, as the person set it
    /// (scroll_feel.rs): wheel lines at the app's line length, and wheel and
    /// touchpad scrolls times the speed. A touch pan follows the finger and
    /// a smooth-scroll step is already scaled, so both pass as they are.
    pub fn felt_delta(&self) -> Point<Pixels> {
        let feel = scroll_feel();
        match self.delta {
            ScrollDelta::Pixels(d) if smooth_wheel_in_flight() || self.source == ScrollSource::Touch => d,
            ScrollDelta::Pixels(d) => point(d.x * feel.speed, d.y * feel.speed),
            ScrollDelta::Lines(l) => point(feel.line * (l.x * feel.speed), feel.line * (l.y * feel.speed)),
        }
    }
}

/// The time constant of a smooth wheel scroll: after it, about two thirds of
/// the distance is covered; after three of it, 95 %.
pub const SMOOTH_TIME: Duration = Duration::from_millis(30);

/// How much of the distance still to go a smooth scroll covers in a frame
/// that took `dt` (an exponential ease-out, so notches that arrive while one
/// still plays add up without a jolt).
pub fn smooth_portion(dt: Duration) -> f32 {
    let dt = dt.as_secs_f32().clamp(0.001, 0.1);
    1. - (-dt / SMOOTH_TIME.as_secs_f32()).exp()
}

/// The step of a smooth scroll in a frame: a part of what is left, or all of
/// it once less than half a pixel would remain.
pub fn smooth_step(remaining: f32, dt: Duration) -> f32 {
    let step = remaining * smooth_portion(dt);
    if (remaining - step).abs() < 0.5 { remaining } else { step }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_add_up_to_the_distance() {
        let mut left = 100.0f32;
        let mut frames = 0;
        while left != 0. {
            left -= smooth_step(left, Duration::from_millis(16));
            frames += 1;
            assert!(frames < 60);
        }
        // about 10 frames at 60 Hz: done in ~160 ms, most of it in the first 5
        assert!((5..=12).contains(&frames), "{frames}");
    }

    #[test]
    fn a_long_frame_covers_more() {
        assert!(smooth_portion(Duration::from_millis(33)) > smooth_portion(Duration::from_millis(8)));
        assert!(smooth_portion(Duration::from_secs(5)) <= 1.);
    }
}
