//! `ListingArt` (`discover/Art.tsx`, `discover/artPaths.ts`): a listing's
//! picture when it has no banner, its portrait in birds. Empty perches draw
//! the shape of its category; birds settle on them on a log scale of its
//! members (or servers, for a bot); the ones in the online colour are the
//! people here now. The same numbers and the same seeded generator as the
//! web, so a listing looks the same in both.
//!
//! Each dot becomes a small filled circle in one SVG (the web draws
//! zero-length round-capped lines, which some SVG renderers skip). The SVG is
//! built once per listing and number set and kept.

use std::cell::RefCell;
use std::collections::HashMap;
use std::f64::consts::PI;
use std::sync::Arc;

use gpui::{
    Image, ImageFormat, IntoElement, ObjectFit, ParentElement, Styled, StyledImage, div, img,
};

const ART_WIDTH: f64 = 320.;
const ART_HEIGHT: f64 = 180.;
const PERCHES: usize = 120;
const CX: f64 = ART_WIDTH / 2.;
const CY: f64 = ART_HEIGHT / 2.;

/// `ART_SKIES`: one rich sky per listing
const SKIES: [u32; 6] = [0x1E3A8A, 0x0F5E63, 0x4C2A85, 0x7A2348, 0x8A4B14, 0x1F6B45];
/// `ART_INK`
const INK: &str = "#F7F8FC";
/// `--z-live` (default dark theme)
const LIVE: &str = "#55DCC8";

type Point = (f64, f64);
type Stroke = Vec<Point>;

/// `hashId`: FNV-1a over code points, as unsigned 32 bits
pub fn hash_id(id: &str) -> u32 {
    let mut hash: u32 = 2166136261;
    for ch in id.chars() {
        hash ^= ch as u32;
        hash = hash.wrapping_mul(16777619);
    }
    hash
}

/// `seeded` (mulberry32), bit for bit the web's
struct Seeded(i32);

impl Seeded {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b79f5u32 as i32);
        let s = self.0;
        let mut t = ((s ^ ((s as u32) >> 15) as i32) as i32).wrapping_mul(1 | s);
        t = (t.wrapping_add(((t ^ ((t as u32) >> 7) as i32) as i32).wrapping_mul(61 | t))) ^ t;
        ((t ^ ((t as u32) >> 14) as i32) as u32) as f64 / 4294967296.
    }
}

/// Part of a circle or ellipse; angles in turns
fn arc(x: f64, y: f64, rx: f64, ry: f64, from: f64, to: f64, tilt: f64) -> Stroke {
    let steps = 8.max((48. * (to - from).abs()).round() as usize);
    (0..=steps)
        .map(|i| {
            let a = (from + (to - from) * i as f64 / steps as f64) * PI * 2.;
            let (px, py) = (a.cos() * rx, a.sin() * ry);
            (
                x + px * tilt.cos() - py * tilt.sin(),
                y + px * tilt.sin() + py * tilt.cos(),
            )
        })
        .collect()
}

fn circle(x: f64, y: f64, r: f64) -> Stroke {
    arc(x, y, r, r, 0., 1., 0.)
}

fn closed(mut points: Stroke) -> Stroke {
    let first = points[0];
    points.push(first);
    points
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Stroke {
    closed(vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)])
}

/// A game controller's body: a stadium `half_w` from the centre to each
/// end's middle, `r` the round ends' radius
fn controller(x: f64, y: f64, half_w: f64, r: f64) -> Stroke {
    let mut body = arc(x - half_w + r, y, r, r, 0.25, 0.75, 0.);
    body.extend(arc(x + half_w - r, y, r, r, 0.75, 1.25, 0.));
    closed(body)
}

/// The game pad's arrows (`plus` in the web); not drawn: a cross
#[allow(dead_code)]
fn pad(x: f64, y: f64, arm: f64, w: f64) -> Stroke {
    closed(vec![
        (x - w, y - arm),
        (x + w, y - arm),
        (x + w, y - w),
        (x + arm, y - w),
        (x + arm, y + w),
        (x + w, y + w),
        (x + w, y + arm),
        (x - w, y + arm),
        (x - w, y + w),
        (x - arm, y + w),
        (x - arm, y - w),
        (x - w, y - w),
    ])
}

fn bubble(x: f64, y: f64, w: f64, h: f64) -> Stroke {
    closed(vec![
        (x, y),
        (x + w, y),
        (x + w, y + h),
        (x + w * 0.34, y + h),
        (x + w * 0.16, y + h + 16.),
        (x + w * 0.18, y + h),
        (x, y + h),
    ])
}

/// `SHAPES`; unknown categories get the wave
fn shape(category: &str) -> Vec<Stroke> {
    match category {
        // (lane discover) no cross shapes in Zrzur art (Maher, 2026-12-11):
        // the web's plus d-pad is a controller outline with round parts
        // only: a stick on the left, two buttons on a slant on the right
        "gaming" => vec![
            controller(CX, CY, 104., 44.),
            circle(CX - 54., CY - 2., 16.),
            circle(CX + 40., CY + 12., 10.),
            circle(CX + 66., CY - 12., 10.),
        ],
        "community" => vec![
            circle(CX, CY - 28., 22.),
            arc(CX, CY + 54., 42., 40., 0.5, 1., 0.),
            circle(CX - 74., CY - 14., 16.),
            arc(CX - 74., CY + 48., 30., 30., 0.5, 1., 0.),
            circle(CX + 74., CY - 14., 16.),
            arc(CX + 74., CY + 48., 30., 30., 0.5, 1., 0.),
        ],
        "education" => vec![
            vec![(CX, CY - 40.), (CX, CY + 54.)],
            arc(CX - 50., CY - 16., 50., 24., 0.5, 1., 0.),
            arc(CX + 50., CY - 16., 50., 24., 0.5, 1., 0.),
            vec![(CX - 100., CY - 16.), (CX - 100., CY + 54.)],
            vec![(CX + 100., CY - 16.), (CX + 100., CY + 54.)],
            arc(CX - 50., CY + 54., 50., 20., 0.5, 1., 0.),
            arc(CX + 50., CY + 54., 50., 20., 0.5, 1., 0.),
        ],
        "technology" => vec![
            vec![(CX - 54., CY - 46.), (CX - 104., CY), (CX - 54., CY + 46.)],
            vec![(CX + 54., CY - 46.), (CX + 104., CY), (CX + 54., CY + 46.)],
            vec![(CX + 24., CY - 60.), (CX - 24., CY + 60.)],
        ],
        "art" => vec![
            arc(CX, CY, 92., 62., 0., 1., 0.),
            circle(CX + 52., CY + 24., 15.),
            circle(CX - 44., CY - 28., 10.),
            circle(CX + 6., CY - 40., 10.),
            circle(CX - 56., CY + 16., 10.),
            circle(CX - 10., CY + 36., 10.),
        ],
        "music" => vec![
            arc(CX - 52., CY + 44., 24., 18., 0., 1., 0.),
            arc(CX + 58., CY + 30., 24., 18., 0., 1., 0.),
            vec![
                (CX - 29., CY + 42.),
                (CX - 29., CY - 52.),
                (CX + 81., CY - 66.),
                (CX + 81., CY + 28.),
            ],
            vec![(CX - 29., CY - 26.), (CX + 81., CY - 40.)],
        ],
        "entertainment" => vec![
            circle(CX, CY, 72.),
            closed(vec![
                (CX - 22., CY - 36.),
                (CX + 40., CY),
                (CX - 22., CY + 36.),
            ]),
        ],
        "anime" => vec![
            arc(CX, CY - 56., 112., 92., 0.13, 0.37, 0.),
            arc(CX, CY + 56., 112., 92., 0.63, 0.87, 0.),
            circle(CX, CY, 32.),
            circle(CX + 10., CY - 10., 9.),
        ],
        "sports" => vec![
            circle(CX, CY, 72.),
            arc(CX - 96., CY, 72., 72., -0.13, 0.13, 0.),
            arc(CX + 96., CY, 72., 72., 0.37, 0.63, 0.),
            vec![(CX - 72., CY), (CX + 72., CY)],
        ],
        "science" => vec![
            arc(CX, CY, 92., 30., 0., 1., 0.),
            arc(CX, CY, 92., 30., 0., 1., PI / 3.),
            arc(CX, CY, 92., 30., 0., 1., -PI / 3.),
            circle(CX, CY, 11.),
        ],
        "languages" => vec![
            bubble(CX - 104., CY - 58., 118., 66.),
            bubble(CX - 8., CY - 18., 112., 62.),
        ],
        // bots
        "moderation" => vec![
            vec![
                (CX, CY - 68.),
                (CX + 62., CY - 44.),
                (CX + 62., CY + 2.),
                (CX + 36., CY + 44.),
                (CX, CY + 70.),
                (CX - 36., CY + 44.),
                (CX - 62., CY + 2.),
                (CX - 62., CY - 44.),
                (CX, CY - 68.),
            ],
            vec![(CX - 26., CY), (CX - 6., CY + 22.), (CX + 30., CY - 22.)],
        ],
        "utility" => {
            let teeth = (0..=96)
                .map(|i| {
                    let a = i as f64 / 96. * PI * 2.;
                    let r = if i % 12 < 6 { 72. } else { 56. };
                    (CX + a.cos() * r, CY + a.sin() * r)
                })
                .collect();
            vec![teeth, circle(CX, CY, 24.)]
        }
        "fun" => vec![
            circle(CX, CY, 74.),
            circle(CX - 26., CY - 22., 8.),
            circle(CX + 26., CY - 22., 8.),
            arc(CX, CY + 6., 42., 38., 0.06, 0.44, 0.),
        ],
        "games" => vec![
            rect(CX - 66., CY - 66., 132., 132.),
            circle(CX - 34., CY - 34., 9.),
            circle(CX + 34., CY - 34., 9.),
            circle(CX, CY, 9.),
            circle(CX - 34., CY + 34., 9.),
            circle(CX + 34., CY + 34., 9.),
        ],
        "social" => vec![
            bubble(CX - 92., CY - 56., 184., 96.),
            circle(CX - 38., CY - 8., 9.),
            circle(CX, CY - 8., 9.),
            circle(CX + 38., CY - 8., 9.),
        ],
        _ => {
            let mut wave = vec![];
            let mut x = 18.;
            while x <= ART_WIDTH - 18. {
                wave.push((x, CY + ((x / ART_WIDTH) * PI * 3.2).sin() * 46.));
                x += 6.;
            }
            vec![wave]
        }
    }
}

/// Evenly spaced places along the strokes, a little loose
fn perches(strokes: &[Stroke], count: usize, random: &mut Seeded) -> Vec<Point> {
    let segments: Vec<(Point, Point, f64)> = strokes
        .iter()
        .flat_map(|s| {
            s.windows(2)
                .map(|w| (w[0], w[1], (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)))
        })
        .collect();
    let total: f64 = segments.iter().map(|s| s.2).sum();
    let step = total / count as f64;
    let mut points = Vec::with_capacity(count);
    let (mut walked, mut next) = (0., 0.);
    for (a, b, length) in segments {
        while next <= walked + length && points.len() < count {
            let t = if length != 0. {
                (next - walked) / length
            } else {
                0.
            };
            let jx = (random.next() - 0.5) * 3.;
            let jy = (random.next() - 0.5) * 3.;
            points.push((a.0 + (b.0 - a.0) * t + jx, a.1 + (b.1 - a.1) * t + jy));
            next += step;
        }
        walked += length;
    }
    points
}

/// `fillShare`: 10 members a quarter, 10,000 all of it
fn fill_share(count: i64) -> f64 {
    ((count.max(0) as f64 + 1.).log10() / 4.).clamp(0.06, 1.)
}

fn dots(out: &mut String, points: &[Point], r: f64, color: &str, opacity: f64) {
    if points.is_empty() {
        return;
    }
    out.push_str(&format!("<g fill=\"{color}\" fill-opacity=\"{opacity}\">"));
    for (x, y) in points {
        out.push_str(&format!(
            "<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"{r}\"/>",
            x, y
        ));
    }
    out.push_str("</g>");
}

/// The SVG of a listing's portrait (`listingArt` plus the `Frame` styles)
fn svg(bot: bool, category: Option<&str>, id: &str, count: i64, online: i64) -> String {
    let kind = if bot { "bots" } else { "servers" };
    let mut random = Seeded(hash_id(&format!("{kind}:{}:{id}", category.unwrap_or(""))) as i32);
    let places = perches(&shape(category.unwrap_or("other")), PERCHES, &mut random);
    // birds settle in a different order on every listing
    let mut order: Vec<(Point, f64)> = places.into_iter().map(|p| (p, random.next())).collect();
    order.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    let shuffled: Vec<Point> = order.into_iter().map(|(p, _)| p).collect();

    let birds = 1
        .max((shuffled.len() as f64 * fill_share(count)).round() as usize)
        .min(shuffled.len());
    let lit = if online > 0 {
        birds.min(1.max(((birds as f64 * online as f64) / count.max(1) as f64).round() as usize))
    } else {
        0
    };
    // viewBox "0 4 320 172", meet; drawn on the card it is covered, like the web's `object-fit: cover`
    let mut out = String::from(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 4 320 172\" width=\"320\" height=\"172\">",
    ); // GPUI draws it at 2x already (perf)
    dots(&mut out, &shuffled[birds..], 1.25, INK, 0.45);
    dots(&mut out, &shuffled[lit..birds], 2., INK, 1.);
    dots(&mut out, &shuffled[..lit], 2.5, LIVE, 1.);
    out.push_str("</svg>");
    out
}

type Key = (bool, Option<String>, String, i64, i64);

thread_local! {
    static CACHE: RefCell<HashMap<Key, Arc<Image>>> = RefCell::new(HashMap::new());
}

/// The listing's sky (`ART_SKIES[hashId(id) % 6]`)
pub fn sky(id: &str) -> gpui::Hsla {
    gpui::rgb(SKIES[(hash_id(id) as usize) % SKIES.len()]).into()
}

/// `ListingArt` without a banner: the sky with the drawn flock, filling its parent.
/// `top`/`bottom`: the parent's corner radius on that edge (GPUI clips
/// children square, so the art takes the corners itself; lane detailA).
pub fn listing_art(
    bot: bool,
    category: Option<&str>,
    id: &str,
    count: i64,
    online: i64,
    top: f32,
    bottom: f32,
) -> impl IntoElement {
    let key: Key = (
        bot,
        category.map(str::to_owned),
        id.to_owned(),
        count,
        online,
    );
    let image = CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 400 {
            c.clear();
        }
        c.entry(key)
            .or_insert_with(|| {
                Arc::new(Image::from_bytes(
                    ImageFormat::Svg,
                    svg(bot, category, id, count, online).into_bytes(),
                ))
            })
            .clone()
    });
    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .rounded_t(gpui::px(top))
        .rounded_b(gpui::px(bottom))
        .bg(sky(id))
        .child(
            img(image)
                .size_full()
                .rounded_t(gpui::px(top))
                .rounded_b(gpui::px(bottom))
                .object_fit(ObjectFit::Cover),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_matches_the_web() {
        // FNV-1a 32 of "abc"
        assert_eq!(hash_id("abc"), 0x1A47E90B);
    }

    #[test]
    fn mulberry_matches_the_web() {
        // mulberry32(1) first value, as JavaScript gives it
        let mut r = Seeded(1);
        assert!((r.next() - 0.6270739405881613).abs() < 1e-12);
    }

    #[test]
    fn fills_on_a_log_scale() {
        assert!((fill_share(0) - 0.06).abs() < 1e-9);
        assert!((fill_share(9999) - 1.).abs() < 1e-9);
    }
}
