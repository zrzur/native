//! Loading placeholders, ported from the web's
//! `channels/text/history/Placeholders.tsx`: grey frames in the shape of
//! what is on its way (a 36 px round avatar, a name line, one to three text
//! lines), in the theme's slate steps, with the `skeletonShimmer` light
//! passing over them (1.5 s, endless).
//!
//! GPUI 0.3 gradients have two stops, so the web's three-stop band
//! (slate-1 25%, slate-2 50%, slate-1 75%) is two halves side by side:
//! slate-1 → slate-2, then slate-2 → slate-1. All frames share one clock, as
//! the web's `background-attachment: fixed` keeps them in step. The device's
//! reduced motion stops the light (`_motionReduce: animation none`).

use std::sync::OnceLock;
use std::time::Instant;

use gpui::{
    AnyElement, App, ElementId, Hsla, IntoElement, ParentElement, Styled, div, linear_color_stop, linear_gradient,
    prelude::FluentBuilder as _, px, relative,
};

use super::presence::{Curve, looping};

/// `skeletonShimmer 1.5s`: the band crosses twice in one run (the gradient
/// is 200% wide and moves 400%).
const SWEEP_MS: f32 = 750.;

fn epoch() -> Instant {
    static E: OnceLock<Instant> = OnceLock::new();
    *E.get_or_init(Instant::now)
}

/// Where the band is now, -1 (before the start edge) to 1 (past the end).
fn band_at() -> f32 {
    let ms = epoch().elapsed().as_secs_f32() * 1000. / super::motion::slow(1) as f32;
    (ms % SWEEP_MS) / SWEEP_MS * 2. - 1.
}

/// One placeholder frame `w` × `h` (px), rounded `radius`, with the light
/// passing over it. `id` must be unique among the frames on screen.
pub fn frame(id: impl Into<ElementId>, w: f32, h: f32, radius: f32, cx: &App) -> AnyElement {
    let t = super::tokens(cx);
    let (base, light) = (t.slate1, t.slate2);
    let still = div().relative().flex_none().w(px(w)).h(px(h)).rounded(px(radius)).overflow_hidden().bg(base);
    looping(still, id, 1500, Curve::Linear, -2., move |d, rest| {
        // `rest` is -2 only when the device asks for less motion
        if rest <= -2. {
            return d;
        }
        d.child(band(band_at(), base, light))
    })
}

fn band(at: f32, base: Hsla, light: Hsla) -> impl IntoElement {
    div()
        .absolute()
        .top_0()
        .h_full()
        .w(relative(1.))
        .left(relative(at))
        .flex()
        .child(div().h_full().w(relative(0.5)).bg(linear_gradient(90., linear_color_stop(base, 0.), linear_color_stop(light, 1.))))
        .child(div().h_full().w(relative(0.5)).bg(linear_gradient(90., linear_color_stop(light, 0.), linear_color_stop(base, 1.))))
}

/// A small fixed "random" from `seed` (the web picks widths with
/// `Math.random()`; a seed keeps them still between frames).
fn pick(seed: u32, n: u32) -> u32 {
    let mut x = seed.wrapping_mul(2_654_435_761).wrapping_add(0x9E37_79B9);
    x ^= x >> 15;
    x % n
}

/// `Placeholders`: rows of placeholder messages (avatar, name, 1–3 lines),
/// laid out from the `end` (bottom, as the newest messages sit) or the top.
/// `rows`: how many (the web draws 30 and clips them).
pub fn messages(id: &str, rows: u32, end: bool, cx: &App) -> AnyElement {
    let rtl = super::rtl();
    // 1em = 14px (the message size); widths 5–9em and 15–24em
    let em = 14.;
    let list = (0..rows).map(|i| {
        let seed = i * 7 + 1;
        let name_w = (pick(seed, 5) + 5) as f32 * em;
        let lines = pick(seed + 3, 3) + 1;
        let avatar = div()
            .w(px(52.))
            .flex_none()
            .flex()
            .when(!rtl, |d| d.justify_end())
            .px(px(4.))
            .child(frame(ElementId::Name(format!("{id}-a{i}").into()), 36., 36., 18., cx));
        let mut text = div().flex().flex_col().gap(px(4.)).child(frame(
            ElementId::Name(format!("{id}-n{i}").into()),
            name_w,
            em * 0.8,
            4.,
            cx,
        ));
        for l in 0..lines {
            let w = (pick(seed + 11 + l, 10) + 15) as f32 * em;
            text = text.child(div().mt(px(4.)).child(frame(ElementId::Name(format!("{id}-c{i}-{l}").into()), w, 18., 4., cx)));
        }
        div().flex().when(rtl, |d| d.flex_row_reverse()).child(avatar).child(text)
    });
    div()
        .size_full()
        .overflow_hidden()
        .flex()
        .flex_col()
        .gap(px(14.))
        .py(px(12.))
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
    super::presence::looping(e, id, ms, super::presence::Curve::Linear, 0., move |d, t| {
        let stops = [(0., 1.), (0.5, low), (1., 1.)];
        d.opacity(super::presence::keyframes_eased(&stops, t, super::presence::Curve::EaseInOut))
    })
}
