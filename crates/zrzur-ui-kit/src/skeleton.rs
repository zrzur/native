//! Loading placeholders, ported from the web's
//! `channels/text/history/Placeholders.tsx`: frames in the shape of what is
//! on its way (a 36 px round avatar, a name line, one to three text lines),
//! with the `skeletonShimmer` light passing over them (1.5 s, endless).
//!
//! The web paints each frame with one wide gradient fixed to the page
//! (`background-attachment: fixed`, 200 % of the page wide: base to 25 %,
//! light at 50 %, base again from 75 %), moving from `200%` to `-200%`, so
//! every frame on screen shows its own slice of the same light, in step.
//!
//! Here each frame paints itself ([`shimmer`]): the light's strength is
//! worked out at the frame's place in the window and drawn as the frame's own
//! rounded background. (An earlier port laid a square band over a rounded
//! frame; GPUI clips children to a rectangle, not to the rounded shape, so the
//! band drew square avatars with a notch where the circle showed.)
//!
//! The light runs left to right, and right to left when the interface reads
//! right to left. The device's reduced motion (and the app's own) stops it:
//! the frames stay in the base colour (`_motionReduce: animation none`).

use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, Corners, ElementId, Hsla, IntoElement, ParentElement, Pixels, Styled,
    Window, canvas, div, fill, linear_color_stop, linear_gradient, point,
    prelude::FluentBuilder as _, px, size,
};

/// `skeletonShimmer 1.5s` moves the 200 %-wide gradient 400 %: the light
/// crosses the page twice in one run, once every 750 ms.
const SWEEP_MS: f32 = 750.;

fn epoch() -> Instant {
    static E: OnceLock<Instant> = OnceLock::new();
    *E.get_or_init(Instant::now)
}

/// How far the light has come in its current crossing (0..1).
fn phase() -> f32 {
    let ms = epoch().elapsed().as_secs_f32() * 1000. / super::motion::slow(1) as f32;
    (ms % SWEEP_MS) / SWEEP_MS
}

/// The skeleton's two colours: the theme's slate steps (base, light), a
/// step above the conversation so the frames read as content on its way.
/// (The web's `surface-container-highest` is the rail, darker than the
/// conversation; on the native surfaces that left the frames as dark holes
/// that hardly showed, so the slate steps stay.)
pub fn colours(cx: &App) -> (Hsla, Hsla) {
    let t = super::tokens(cx);
    (t.slate1, t.slate2)
}

/// The light's strength (0..1) at `u`, a place along one period of the
/// web's gradient: 0 up to 25 %, up to 1 at 50 %, down to 0 at 75 %.
fn strength(u: f32) -> f32 {
    let u = u.rem_euclid(1.);
    if u <= 0.25 || u >= 0.75 {
        0.
    } else if u <= 0.5 {
        (u - 0.25) / 0.25
    } else {
        (0.75 - u) / 0.25
    }
}

/// Where `x` (window px) sits in the gradient's period, for a window `vw`
/// wide at `phase`. The period is two windows wide and moves one period per
/// crossing; in right to left the page is read from its right edge.
fn place(x: f32, vw: f32, phase: f32, rtl: bool) -> f32 {
    let x = if rtl { vw - x } else { x };
    let period = 2. * vw.max(1.);
    (x - phase * period) / period
}

/// The window x of every corner of the light (where it starts, peaks, ends)
/// strictly between `from` and `to`, in order.
fn bends(from: f32, to: f32, vw: f32, phase: f32, rtl: bool) -> Vec<f32> {
    let period = 2. * vw.max(1.);
    let mut out = Vec::new();
    for n in -3..=3 {
        for u in [0.25f32, 0.5, 0.75] {
            let along = phase * period + (n as f32 + u) * period;
            let x = if rtl { vw - along } else { along };
            if x > from && x < to {
                out.push(x);
            }
        }
    }
    out.sort_by(|a, b| a.total_cmp(b));
    out
}

/// Paint one frame in `bounds`, rounded `radius`, at the light's current
/// place (or still in `base` when `phase` is `None`).
fn paint(
    bounds: Bounds<Pixels>,
    radius: f32,
    base: Hsla,
    light: Hsla,
    phase: Option<f32>,
    rtl: bool,
    window: &mut Window,
) {
    let (x0, w, h) = (
        f32::from(bounds.origin.x),
        f32::from(bounds.size.width),
        f32::from(bounds.size.height),
    );
    if w <= 0. || h <= 0. {
        return;
    }
    let r = radius.min(w / 2.).min(h / 2.).max(0.);
    let Some(phase) = phase else {
        window.paint_quad(fill(bounds, base).corner_radii(px(r)));
        return;
    };
    let vw = f32::from(window.viewport_size().width);
    let colour =
        |x: f32| zrzur_design::tokens::lerp(base, light, strength(place(x, vw, phase, rtl)));
    // Between two corners of the light its strength changes evenly, so each
    // piece is one two-stop gradient. Corners inside the rounded ends are
    // left out (a piece there would bend the frame's rounding).
    let mut cuts = vec![x0];
    cuts.extend(bends(x0 + r, x0 + w - r, vw, phase, rtl));
    cuts.push(x0 + w);
    let last = cuts.len() - 2;
    for (i, pair) in cuts.windows(2).enumerate() {
        let (a, b) = (pair[0], pair[1]);
        // each later piece starts a pixel early, over the one before, so no
        // seam of the surface behind shows between them
        let start = if i == 0 { a } else { a - 1. };
        let corners = Corners {
            top_left: px(if i == 0 { r } else { 0. }),
            bottom_left: px(if i == 0 { r } else { 0. }),
            top_right: px(if i == last { r } else { 0. }),
            bottom_right: px(if i == last { r } else { 0. }),
        };
        let piece = Bounds::new(
            point(px(start), bounds.origin.y),
            size(px(b - start), bounds.size.height),
        );
        let paint = linear_gradient(
            90.,
            linear_color_stop(colour(start), 0.),
            linear_color_stop(colour(b), 1.),
        );
        window.paint_quad(fill(piece, paint).corner_radii(corners));
    }
    window.request_animation_frame();
}

/// Hold the history's placeholders on screen (development: screenshots
/// of the loading state; the `skeleton-hold on|off` dev command).
static HOLD: AtomicBool = AtomicBool::new(false);

pub fn hold(on: bool) {
    HOLD.store(on, Ordering::Relaxed);
}

pub fn held() -> bool {
    HOLD.load(Ordering::Relaxed)
}

/// The light passes this long, then the placeholders stand still: what never
/// comes (no connection, a server that does not answer) must not keep the
/// processor busy, and every pass draws the whole window.
const LONGEST: Duration = Duration::from_secs(20);

thread_local! {
    /// since when placeholders are drawn without a break, and the last time
    static REST: Cell<Option<(Instant, Instant)>> = const { Cell::new(None) };
}

fn moves(rest: &Cell<Option<(Instant, Instant)>>, now: Instant) -> bool {
    // a second without any is a new wait; at rest a minute, as anything else
    // that is redrawn draws them once more
    let since = rest.get().filter(|(since, last)| {
        let gap = if last.saturating_duration_since(*since) < LONGEST {
            1
        } else {
            60
        };
        now.saturating_duration_since(*last) < Duration::from_secs(gap)
    });
    let since = since.map_or(now, |(since, _)| since);
    rest.set(Some((since, now)));
    now.saturating_duration_since(since) < LONGEST
}

/// One placeholder shape that fills the size it is given, rounded `radius`,
/// with the light passing over it. Size it like any element (`.w()`, `.h()`,
/// `.size_full()`, `.max_w_full()`).
pub fn shimmer(radius: f32, cx: &App) -> impl IntoElement + Styled {
    let (base, light) = colours(cx);
    let rtl = super::rtl();
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let phase = (!super::presence::css_still() && REST.with(|r| moves(r, Instant::now())))
                .then(phase);
            paint(bounds, radius, base, light, phase, rtl, window)
        },
    )
}

/// One placeholder frame `w` × `h` (px), rounded `radius`, with the light
/// passing over it. It never grows wider than its parent.
pub fn frame(_id: impl Into<ElementId>, w: f32, h: f32, radius: f32, cx: &App) -> AnyElement {
    shimmer(radius, cx)
        .flex_none()
        .w(px(w))
        .max_w_full()
        .h(px(h))
        .into_any_element()
}

/// A round placeholder (an avatar) `d` px across.
pub fn circle(d: f32, cx: &App) -> AnyElement {
    shimmer(d / 2., cx)
        .flex_none()
        .size(px(d))
        .into_any_element()
}

/// A small fixed "random" from `seed` (the web picks widths with
/// `Math.random()`; a seed keeps them still between frames).
fn pick(seed: u32, n: u32) -> u32 {
    let mut x = seed.wrapping_mul(2_654_435_761).wrapping_add(0x9E37_79B9);
    x ^= x >> 15;
    x % n
}

/// The geometry of a message row in the history (chat.rs `render_message`),
/// so the placeholders sit exactly where the messages will.
pub mod row {
    /// `margin-top: --message-group-spacing (12) + 4` above a group
    pub const GROUP_GAP: f32 = 16.;
    /// the row's padding above and below (a group's first message)
    pub const PAD_Y: f32 = 2.;
    /// the mention bar's room on the start side
    pub const BAR: f32 = 2.;
    /// the avatar column (the avatar centred in it) and the avatar's drop
    pub const INFO_W: f32 = 60.;
    pub const AVATAR: f32 = 36.;
    pub const AVATAR_TOP: f32 = 2.;
    /// between the avatar column and the text
    pub const GAP: f32 = 8.;
    /// the name row (`h 24`, the name 14 px)
    pub const NAME_ROW: f32 = 24.;
    /// the room kept free at the text's end
    pub const END_PAD: f32 = 16.;
    /// one line of message text: 24 px (26 in right to left), the text 16 px
    pub fn line(rtl: bool) -> f32 {
        if rtl { 26. } else { 24. }
    }
}

/// The widths (px) of one placeholder message: its name, and its one to
/// three lines (`Placeholders.tsx`: 5–9 em and 15–24 em, 1 em = 14 px).
pub fn message_shape(i: u32) -> (f32, Vec<f32>) {
    let em = 14.;
    let seed = i * 7 + 1;
    let name = (pick(seed, 5) + 5) as f32 * em;
    let lines = pick(seed + 3, 3) + 1;
    (
        name,
        (0..lines)
            .map(|l| (pick(seed + 11 + l, 10) + 15) as f32 * em)
            .collect(),
    )
}

/// `Placeholders`: rows of placeholder messages (avatar, name, 1–3 lines)
/// laid out like the messages that replace them (the same avatar column,
/// name row and line height), from the `end` (bottom, where the newest
/// messages sit) or the top. `rows`: how many (the web draws 30 and clips
/// them).
pub fn messages(_id: &str, rows: u32, end: bool, cx: &App) -> AnyElement {
    use row::*;
    let rtl = super::rtl();
    let line = row::line(rtl);
    // a bar's height: the name 0.8 em of 14 px, the text 16 px (`--message-size`)
    let (name_h, text_h) = (11., 16.);
    let list = (0..rows).map(|i| {
        let (name_w, lines) = message_shape(i);
        let avatar = div()
            .w(px(INFO_W))
            .flex_none()
            .flex()
            .justify_center()
            .pt(px(AVATAR_TOP))
            .child(circle(AVATAR, cx));
        // a bar on its line, at the line's start (the right in right to left)
        let bar = |w: f32, h: f32, room: f32| {
            div()
                .w_full()
                .h(px(room))
                .flex()
                .items_center()
                .when(rtl, |d| d.justify_end())
                .child(frame("", w, h, (h / 2.).min(6.), cx))
        };
        let text = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .when(!rtl, |d| d.pr(px(END_PAD)))
            .when(rtl, |d| d.pl(px(END_PAD)))
            .child(bar(name_w, name_h, NAME_ROW))
            .children(lines.into_iter().map(|w| bar(w, text_h, line)));
        div().w_full().pt(px(GROUP_GAP)).child(
            super::hrow()
                .w_full()
                .items_start()
                .py(px(PAD_Y))
                .when(!rtl, |d| d.pl(px(BAR)))
                .when(rtl, |d| d.pr(px(BAR)))
                .gap(px(GAP))
                .child(avatar)
                .child(text),
        )
    });
    div()
        .size_full()
        .overflow_hidden()
        .flex()
        .flex_col()
        .when(end, |d| d.justify_end())
        .children(list)
        .into_any_element()
}

/// The `pulse 1.6s ease-in-out infinite` loading cards (EventsPage
/// `SkeletonCard`, ApplicationsPage, …): opacity 1 → .5 → 1. Still with
/// reduced motion (lane motion).
pub fn pulse<E>(e: E, id: impl Into<gpui::ElementId>) -> gpui::AnyElement
where
    E: gpui::IntoElement + gpui::Styled + 'static,
{
    pulse_with(e, id, 1600, 0.5)
}

/// [`pulse`] with its own cycle and lowest opacity (`skeletonPulse` is
/// 1 → .55, 1.2–1.6 s).
pub fn pulse_with<E>(e: E, id: impl Into<gpui::ElementId>, ms: u64, low: f32) -> gpui::AnyElement
where
    E: gpui::IntoElement + gpui::Styled + 'static,
{
    super::presence::looping(
        e,
        id,
        ms,
        super::presence::Curve::Linear,
        0.,
        move |d, t| {
            let stops = [(0., 1.), (0.5, low), (1., 1.)];
            d.opacity(super::presence::keyframes_eased(
                &stops,
                t,
                super::presence::Curve::EaseInOut,
            ))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_light_rests() {
        let (rest, start) = (Cell::new(None), Instant::now());
        let at = |ms: u64| moves(&rest, start + Duration::from_millis(ms));
        assert!((0..200).all(|i| at(i * 100)));
        assert!(!at(20_000) && !at(20_100));
        assert!(!at(25_000), "one redraw does not wake it");
        assert!(at(90_000) && at(95_000), "new waits after a break");
    }

    #[test]
    fn light_is_a_soft_peak_in_the_middle_of_its_period() {
        assert_eq!(strength(0.1), 0.);
        assert_eq!(strength(0.25), 0.);
        assert!((strength(0.375) - 0.5).abs() < 1e-5);
        assert!((strength(0.5) - 1.).abs() < 1e-5);
        assert_eq!(strength(0.8), 0.);
        // one period on, the same
        assert!((strength(1.5) - 1.).abs() < 1e-5);
        assert!((strength(-0.5) - 1.).abs() < 1e-5);
    }

    #[test]
    fn light_moves_with_the_reading_direction() {
        // the pattern runs toward larger u as x grows; time moves it on
        // toward the reading direction's end (right, or left in rtl)
        assert!(place(510., 1000., 0., false) > place(500., 1000., 0., false));
        assert!(place(500., 1000., 0.1, false) < place(500., 1000., 0., false));
        assert!(place(510., 1000., 0., true) < place(500., 1000., 0., true));
        assert!(place(500., 1000., 0.1, true) < place(500., 1000., 0., true));
        // the peak (u = 0.5) a moment later is further right, or further left
        let peak = |phase: f32, rtl: bool| {
            bends(-5000., 5000., 1000., phase, rtl)
                .into_iter()
                .find(|x| {
                    (place(*x, 1000., phase, rtl).rem_euclid(1.) - 0.5).abs() < 1e-4
                        && *x > -500.
                        && *x < 1500.
                })
                .unwrap()
        };
        assert!(peak(0.1, false) > peak(0.0, false), "left to right");
        assert!(peak(0.1, true) < peak(0.0, true), "right to left");
    }

    #[test]
    fn bends_are_the_lights_corners_inside_the_span() {
        let b = bends(0., 4000., 1000., 0., false);
        // period 2000: corners at 500, 1000, 1500, 2500, 3000, 3500
        assert_eq!(b, vec![500., 1000., 1500., 2500., 3000., 3500.]);
        for x in b {
            let u = place(x, 1000., 0., false).rem_euclid(1.);
            assert!([0.25, 0.5, 0.75].iter().any(|c| (u - c).abs() < 1e-4));
        }
        assert!(bends(510., 990., 1000., 0., false).is_empty());
    }

    #[test]
    fn placeholder_messages_have_web_widths() {
        for i in 0..30 {
            let (name, lines) = message_shape(i);
            assert!((70. ..=126.).contains(&name));
            assert!((1..=3).contains(&lines.len()));
            assert!(lines.iter().all(|w| (210. ..=336.).contains(w)));
        }
    }
}
