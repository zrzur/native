//! (lane pagesx, lane motion) The start screen. Ported from
//! `components/ui/components/design/LoadingScreen.tsx` (the B mark in a
//! 72 px box at the centre), then changed on Maher's word (2026-12-15):
//! while the app starts it shows ONLY the Zrzur mark, centred, breathing
//! calmly (no quiet line, no title-bar content, no toasts, no half-drawn
//! page), and then fades into the app.
//!
//! - [`loading_screen`]: the mark alone; the breath runs off one clock, so
//!   it does not jump when the screen turns into the cover.
//! - [`cover`]: drawn over the app's body once it is ready. The app is laid
//!   out underneath for [`SETTLE`] ms (first layout, first pictures asked
//!   for), then the cover fades out over [`FADE`] ms, standard curve.
//!   Reduced motion: no breath, a 120 ms fade.
//! - [`covering`]: true until the fade starts; the title bar draws no
//!   signed-in content and the snackbars wait while it is.
//!
//! Frames are asked for only while the screen or the cover is drawn.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Hsla, InteractiveElement as _, IntoElement, ParentElement, Styled,
    Transformation, Window, div, px, size, svg,
};

use crate::ui::kit::motion;
use crate::ui::kit::presence::Curve;

/// The mark's box (`Spinner`: 72 x 72)
const BOX: f32 = 72.;
/// One breath (ms): calm, slower than a spinner
const BREATH: f32 = 2200.;
/// The app lays itself out under the cover this long before it fades (ms)
const SETTLE: u64 = 260;
/// The cover's fade (ms)
const FADE: u64 = 240;

static CLOCK: OnceLock<Instant> = OnceLock::new();
/// When the app below became ready (set by [`cover`])
static READY: OnceLock<Instant> = OnceLock::new();
/// The cover is gone for good (after the first fade)
static DONE: AtomicBool = AtomicBool::new(false);

fn clock() -> Instant {
    *CLOCK.get_or_init(Instant::now)
}

fn still(cx: &App) -> bool {
    motion::reduced(cx) || crate::ui::kit::presence::css_still()
}

/// The mark, breathing: opacity .72 → 1 and size 1 → 1.04, ease-in-out.
fn mark(fg: Hsla, still: bool, window: &mut Window) -> AnyElement {
    let (o, s) = if still {
        (1., 1.)
    } else {
        let t = (clock().elapsed().as_secs_f32() * 1000. % BREATH) / BREATH;
        // 0 → 1 → 0 over one breath, eased on each half
        let half = if t < 0.5 { t * 2. } else { 2. - t * 2. };
        let v = Curve::EaseInOut.ease(half);
        window.request_animation_frame();
        (0.72 + 0.28 * v, 1. + 0.04 * v)
    };
    div()
        .flex_none()
        .size(px(BOX))
        .flex()
        .items_center()
        .justify_center()
        .opacity(o)
        .child(
            svg()
                .path("frame/mark-white.svg")
                .size(px(BOX))
                .text_color(fg)
                .with_transformation(Transformation::scale(size(s, s))),
        )
        .into_any_element()
}

/// The start screen: `bg` the page, `fg` the mark.
pub fn loading_screen(bg: Hsla, fg: Hsla, window: &mut Window, cx: &App) -> impl IntoElement {
    let still = still(cx);
    div()
        .relative()
        .flex()
        .flex_1()
        .size_full()
        .min_h_0()
        .items_center()
        .justify_center()
        .bg(bg)
        .child(mark(fg, still, window))
}

/// Whether the start cover still hides the app (before its fade starts).
pub fn covering() -> bool {
    if DONE.load(Ordering::Relaxed) {
        return false;
    }
    READY
        .get()
        .is_none_or(|at| at.elapsed() < Duration::from_millis(motion::slow(SETTLE)))
}

/// The cover over the ready app's body: put it last in a `relative()` body.
/// None once it has faded.
pub fn cover(bg: Hsla, fg: Hsla, window: &mut Window, cx: &App) -> Option<AnyElement> {
    if DONE.load(Ordering::Relaxed) {
        return None;
    }
    let at = *READY.get_or_init(Instant::now);
    let reduced = still(cx);
    let fade = motion::slow(if reduced { 120 } else { FADE });
    let settle = motion::slow(SETTLE);
    let ms = at.elapsed().as_millis() as u64;
    if ms >= settle + fade {
        DONE.store(true, Ordering::Relaxed);
        // one more frame, so what waited on the cover (toasts) draws
        window.refresh();
        return None;
    }
    let o = if ms <= settle {
        1.
    } else {
        let t = (ms - settle) as f32 / fade as f32;
        1. - if reduced { t } else { Curve::Standard.ease(t) }
    };
    window.request_animation_frame();
    Some(
        div()
            .id("boot-cover")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            // the app below takes no clicks until it shows
            .occlude()
            .opacity(o)
            .child(loading_screen(bg, fg, window, cx))
            .into_any_element(),
    )
}
