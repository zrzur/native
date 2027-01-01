//! (lane pagesx) `src/interface/designs/FlockStage.tsx` with the flock of
//! `components/ui/components/design/Sky.tsx` and `flock.ts`: the top of the
//! gallery, the app's calm flock of dots with the page's title on the lower
//! part of the sky; one lit bird per maker.
//!
//! The flock is one SVG drawn the web's way (the same seeded birds, the
//! same few strengths of grey, the lit birds in the online colour), mirrored
//! in right-to-left. The flight in becomes a 560 ms fade (each bird's own
//! move is not drawn); with reduced motion it is still.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, FontWeight, Image, ImageFormat, IntoElement,
    ObjectFit, ParentElement, Styled, StyledImage, div, img, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;

use super::super::super::home_kit::tok;

const SKY_WIDTH: f64 = 1200.;
const SKY_HEIGHT: f64 = 320.;
/// the top of the sky, under the tabs and the search field: no birds there
/// (they fly between those and the title, a flat ribbon)
const SKY_CLEAR: f64 = 104.;
const COUNT: usize = 200;

#[derive(Clone, Copy)]
struct Bird {
    x: f64,
    y: f64,
    r: f64,
    o: f64,
}

/// `seededRandom` (mulberry32)
fn seeded(seed: u32) -> impl FnMut() -> f64 {
    let mut n = seed;
    move || {
        n = n.wrapping_add(0x6d2b_79f5);
        let mut t = n;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        f64::from(t ^ (t >> 14)) / 4_294_967_296.
    }
}

fn bell(random: &mut impl FnMut() -> f64) -> f64 {
    let a = (-2. * (1. - random()).ln()).sqrt();
    a * (std::f64::consts::PI * 2. * random()).cos()
}

/// `skyFlock`
fn flock(count: usize, seed: u32) -> Vec<Bird> {
    let mut random = seeded(seed);
    (0..count)
        .map(|_| {
            let u = random();
            let phase = u * std::f64::consts::PI * 2.4 + 0.5;
            let belly = 0.2 + 0.8 * phase.cos().abs();
            let spread = (10. + 30. * (std::f64::consts::PI * u).sin().powi(2)) * belly;
            let near = random();
            let x = (20. + (SKY_WIDTH - 40.) * u + bell(&mut random) * spread)
                .clamp(8., SKY_WIDTH - 8.);
            let y = (SKY_HEIGHT * 0.34
                + phase.sin() * SKY_HEIGHT * 0.2
                + bell(&mut random) * spread * 0.7)
                .clamp(8., SKY_HEIGHT - 8.);
            let y = SKY_CLEAR + y * 0.42;
            Bird {
                x,
                y,
                r: 1.25 + near * near * 2.25,
                o: 0.3 + near * 0.6,
            }
        })
        .collect()
}

fn round(v: f64) -> f64 {
    (v * 100.).round() / 100.
}

/// `skyPath`: birds as one path of small wings.
fn path(birds: &[Bird]) -> String {
    let mut out = String::new();
    for b in birds {
        let size = b.r * 2.1;
        let turn = -0.45 + 0.8 * (b.x * 0.011 + b.y * 0.07).sin();
        let (hx, hy) = (turn.cos() * size, turn.sin() * size);
        let p = |back: f64, side: f64| {
            format!(
                "{} {}",
                round(b.x + hx * back - hy * side),
                round(b.y + hy * back + hx * side)
            )
        };
        out.push_str(&format!(
            "M{}L{}L{}L{}Z",
            p(0.55, 0.),
            p(-0.75, 0.85),
            p(-0.2, 0.),
            p(-0.75, -0.85)
        ));
    }
    out
}

use crate::theme::tokens::css_hex as hex; // (lane infra)

/// `Sky` as one SVG: the glow at the top, the resting layers, the lit birds.
fn sky_svg(lit: usize, rtl: bool) -> String {
    let birds = flock(COUNT, 5);
    let lit = lit.min(24);
    // `skyLayers`: a few strengths of grey
    let mut layers: Vec<(f64, Vec<Bird>)> = Vec::new();
    for b in &birds {
        let o = (b.o * 5.).round() / 5.;
        match layers.iter_mut().find(|(k, _)| (*k - o).abs() < 1e-9) {
            Some((_, l)) => l.push(*b),
            None => layers.push((o, vec![*b])),
        }
    }
    let lit_birds: Vec<Bird> = birds
        .iter()
        .enumerate()
        .filter(|(i, _)| (i * 7) % COUNT < lit)
        .map(|(_, b)| Bird { r: b.r + 1.5, ..*b })
        .collect();
    let muted = hex(tok::fg_muted());
    let online = "#55dcc8";
    let glow = hex(tok::accent());
    let mut g = String::new();
    for (o, list) in &layers {
        g.push_str(&format!(
            "<path d=\"{}\" fill=\"{muted}\" fill-opacity=\"{o}\"/>",
            path(list)
        ));
    }
    if !lit_birds.is_empty() {
        g.push_str(&format!(
            "<path d=\"{}\" fill=\"{online}\"/>",
            path(&lit_birds)
        ));
    }
    let flip = if rtl {
        format!(" transform=\"translate({SKY_WIDTH} 0) scale(-1 1)\"")
    } else {
        String::new()
    };
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {SKY_WIDTH} {SKY_HEIGHT}\" width=\"{w}\" height=\"{h}\" preserveAspectRatio=\"xMidYMid slice\">\
<defs><radialGradient id=\"g\" cx=\"50%\" cy=\"-20%\" r=\"90%\" gradientUnits=\"objectBoundingBox\"><stop offset=\"0\" stop-color=\"{glow}\" stop-opacity=\"0.16\"/><stop offset=\"0.7\" stop-color=\"{glow}\" stop-opacity=\"0\"/></radialGradient></defs>\
<rect width=\"{SKY_WIDTH}\" height=\"{SKY_HEIGHT}\" fill=\"url(#g)\"/><g{flip}>{g}</g></svg>",
        // GPUI rasterises an SVG at 2x its own size already (perf: at 4x the
        // sky was a 25 MB bitmap, one per `lit` value seen)
        w = SKY_WIDTH,
        h = SKY_HEIGHT,
    )
}

/// The sky picture, made once per (lit, direction, colours) and kept: a new
/// `Image` each render rebuilt 200 birds of SVG every frame of the fade.
pub(crate) fn sky_picture(lit: usize, rtl: bool) -> Arc<Image> {
    thread_local! {
        static LAST: std::cell::RefCell<Option<((usize, bool, String), Arc<Image>)>> = const { std::cell::RefCell::new(None) };
    }
    let key = (
        lit.min(24),
        rtl,
        format!("{}{}", hex(tok::fg_muted()), hex(tok::accent())),
    );
    LAST.with(|last| {
        let mut last = last.borrow_mut();
        if let Some((k, picture)) = last.as_ref()
            && *k == key
        {
            return picture.clone();
        }
        let picture = Arc::new(Image::from_bytes(
            ImageFormat::Svg,
            sky_svg(lit, rtl).into_bytes(),
        ));
        *last = Some((key, picture.clone()));
        picture
    })
}

/// `FlockStage`: the box's whole width `cw` (`100cqw`), 340 high (280 in a
/// box under 600), the sky behind, the words on its lower part: 24 from the
/// bottom, `inset` in from each side (where the pages under it start); the title
/// `clamp(30px, 3.8cqw, 48px)` / 1.15 (1.25 in Arabic) 700, at most 760
/// wide; the line 15/24, at most 48ch.
pub fn flock_stage(
    lit: usize,
    title: String,
    text: String,
    cw: f32,
    inset: f32,
    cx: &App,
) -> AnyElement {
    let rtl = crate::ui::is_rtl();
    let picture = sky_picture(lit, rtl);
    let still = crate::ui::kit::motion::reduced(cx);
    let sky = img(picture)
        .absolute()
        .inset_0()
        .size_full()
        .object_fit(ObjectFit::Cover);
    let sky: AnyElement = if still {
        sky.into_any_element()
    } else {
        sky.with_animation(
            "flock-in",
            Animation::new(Duration::from_millis(560))
                .with_easing(crate::ui::kit::motion::cubic_bezier(0.2, 0., 0., 1.)),
            |el, d| el.opacity(d),
        )
        .into_any_element()
    };
    let size = (cw * 0.038).clamp(30., 48.);
    div()
        .relative()
        .w_full()
        .h(px(if cw < 600. { 280. } else { 340. }))
        .overflow_hidden()
        .bg(super::designs_page())
        .child(sky)
        .child(
            v_flex()
                .absolute()
                .bottom(px(24.))
                .left(px(inset))
                .right(px(inset))
                .gap(px(8.))
                .when(rtl, |d| d.items_end())
                .child(
                    div()
                        .max_w(px(760.))
                        .text_size(px(size))
                        .line_height(px((size * if rtl { 1.25 } else { 1.15 }).round()))
                        .font_weight(FontWeight::BOLD)
                        .text_color(tok::fg_primary())
                        .when(rtl, |d| d.text_right())
                        .child(words("flock-title", title, rtl)),
                )
                .child(
                    div()
                        // 48ch of the 15 px text
                        .max_w(px(48. * 15. * 0.55))
                        .text_size(px(15.))
                        .line_height(px(24.))
                        .text_color(tok::fg_secondary())
                        .when(rtl, |d| d.text_right())
                        .child(words("flock-text", text, rtl)),
                ),
        )
        .into_any_element()
}

/// A sentence of the sky in the page's direction: GPUI laid a wrapped
/// Arabic sentence out left to right (its words in reverse).
fn words(id: &'static str, text: String, rtl: bool) -> AnyElement {
    if rtl {
        crate::ui::bidi_text::BidiText::new(id, text)
            .base(zrzur_bidi::BaseDirection::Fixed(zrzur_bidi::Direction::Rtl))
            .into_any_element()
    } else {
        text.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeded_like_the_web() {
        // seededRandom(5)() in the browser
        let mut r = seeded(5);
        assert!((r() - 0.6897749109193683).abs() < 1e-12);
        assert!((r() - 0.7727432732935995).abs() < 1e-12);
        assert_eq!(flock(3, 5).len(), 3);
    }
}
