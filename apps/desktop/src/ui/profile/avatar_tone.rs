//! The colour of a person's picture, for a profile with no banner
//! (`features/profiles/avatarTone.ts`: `toneOfPixels`, `avatarTone`,
//! `toneBanner`; owner, 2026-12-07: "each person's profile takes its colour
//! from their picture when they chose none").
//!
//! Native only reads pictures it has already decoded to draw the profile's
//! avatar (GPUI's asset store): no second download, no extra full-size
//! decode. The 24 × 24 box average the web gets from a canvas is worked out
//! straight from those pixels. Answers are kept per picture in a small
//! in-memory list (64) and in the account's encrypted local cache, so a
//! profile opened again (or after a restart) has its colour at once.
//!
//! On top of the web's banner, the card's surface takes a little of the
//! colour too (Maher, 2026-12-15: "the whole card is tinted to match the
//! picture"); spec in `native-test/inv/profile.md` for the web to follow.

use std::cell::RefCell;
use std::sync::Arc;

use gpui::{App, Entity, Hsla, Resource, Rgba, SharedString, Window};

use crate::state::AppState;

/// `#rrggbb` as numbers
pub type Rgb = [u8; 3];

/// Pictures whose colour is remembered in memory (most recent last)
const KEEP: usize = 64;
/// The web's canvas: 24 × 24
const GRID: usize = 24;

thread_local! {
    static MEMO: RefCell<Vec<(SharedString, Option<Rgb>)>> = const { RefCell::new(Vec::new()) };
}

/// The default pictures (`public/avatars/catalog.json`): what `toneOfPixels`
/// gives for each, their background (the face's white and near-black do not
/// count). Midnight's background is near-black: its raspberry face counts.
const DEFAULTS: [(&str, Rgb); 20] = [
    ("avatar-01-raspberry", [0xE0, 0x19, 0x5F]),
    ("avatar-02-cherry", [0xC9, 0x2A, 0x46]),
    ("avatar-03-coral", [0xF2, 0x8A, 0x78]),
    ("avatar-04-tangerine", [0xF4, 0xA2, 0x61]),
    ("avatar-05-amber", [0xF6, 0xC6, 0x5B]),
    ("avatar-06-lemon", [0xE5, 0xD5, 0x66]),
    ("avatar-07-lime", [0xB9, 0xD8, 0x74]),
    ("avatar-08-leaf", [0x4A, 0x95, 0x60]),
    ("avatar-09-mint", [0x83, 0xD7, 0xB9]),
    ("avatar-10-teal", [0x28, 0x7F, 0x83]),
    ("avatar-11-cyan", [0x6C, 0xC9, 0xDE]),
    ("avatar-12-ocean", [0x32, 0x79, 0xBE]),
    ("avatar-13-royal", [0x43, 0x5C, 0xC8]),
    ("avatar-14-indigo", [0x5A, 0x4C, 0xA4]),
    ("avatar-15-violet", [0x9B, 0x88, 0xD4]),
    ("avatar-16-lavender", [0xCE, 0xC1, 0xE9]),
    ("avatar-17-rose", [0xE6, 0xA5, 0xBE]),
    ("avatar-18-berry", [0x9D, 0x3B, 0x73]),
    ("avatar-19-slate", [0x81, 0x91, 0xAA]),
    ("avatar-20-midnight", [0xE0, 0x19, 0x5F]),
];

/// `toneOfPixels`: the weighted colour of RGBA pixels. Vivid, mid-light
/// pixels count most; near-black, near-white and see-through ones not at
/// all. `None` when nothing counts.
pub fn tone_of_pixels(rgba: &[[u8; 4]]) -> Option<Rgb> {
    let (mut r, mut g, mut b, mut total) = (0f64, 0f64, 0f64, 0f64);
    for px in rgba {
        if px[3] < 200 {
            continue;
        }
        let (pr, pg, pb) = (
            px[0] as f64 / 255.,
            px[1] as f64 / 255.,
            px[2] as f64 / 255.,
        );
        let max = pr.max(pg).max(pb);
        let min = pr.min(pg).min(pb);
        let light = (max + min) / 2.;
        if !(0.12..=0.92).contains(&light) {
            continue;
        }
        let chroma = max - min;
        let saturation = if chroma == 0. {
            0.
        } else {
            chroma / (1. - (2. * light - 1.).abs())
        };
        let weight = saturation * (1. - (light - 0.5).abs()) + 0.05;
        r += px[0] as f64 * weight;
        g += px[1] as f64 * weight;
        b += px[2] as f64 * weight;
        total += weight;
    }
    if total == 0. {
        return None;
    }
    let ch = |v: f64| (v / total).round().clamp(0., 255.) as u8;
    Some([ch(r), ch(g), ch(b)])
}

/// The picture drawn into 24 × 24 (the web's `drawImage` onto its canvas):
/// each cell the average of the BGRA pixels it covers, as RGBA.
pub fn grid_of_bgra(bgra: &[u8], width: usize, height: usize) -> Vec<[u8; 4]> {
    let mut out = Vec::with_capacity(GRID * GRID);
    if width == 0 || height == 0 || bgra.len() < width * height * 4 {
        return out;
    }
    for gy in 0..GRID {
        let (y0, y1) = (
            gy * height / GRID,
            ((gy + 1) * height / GRID)
                .max(gy * height / GRID + 1)
                .min(height),
        );
        for gx in 0..GRID {
            let (x0, x1) = (
                gx * width / GRID,
                ((gx + 1) * width / GRID)
                    .max(gx * width / GRID + 1)
                    .min(width),
            );
            let mut sum = [0u32; 4];
            let mut n = 0u32;
            for y in y0..y1 {
                let row = y * width;
                for x in x0..x1 {
                    let i = (row + x) * 4;
                    sum[0] += bgra[i + 2] as u32;
                    sum[1] += bgra[i + 1] as u32;
                    sum[2] += bgra[i] as u32;
                    sum[3] += bgra[i + 3] as u32;
                    n += 1;
                }
            }
            let n = n.max(1);
            out.push([
                (sum[0] / n) as u8,
                (sum[1] / n) as u8,
                (sum[2] / n) as u8,
                (sum[3] / n) as u8,
            ]);
        }
    }
    out
}

fn remember(key: &SharedString, tone: Option<Rgb>) {
    MEMO.with(|m| {
        let mut m = m.borrow_mut();
        m.retain(|(k, _)| k != key);
        if m.len() >= KEEP {
            m.remove(0);
        }
        m.push((key.clone(), tone));
    });
}

fn recall(key: &SharedString) -> Option<Option<Rgb>> {
    MEMO.with(|m| m.borrow().iter().find(|(k, _)| k == key).map(|(_, t)| *t))
}

fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn parse(s: &str) -> Option<Rgb> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let n = |at: usize| u8::from_str_radix(&h[at..at + 2], 16).ok();
    Some([n(0)?, n(2)?, n(4)?])
}

/// The picture a profile draws, and the key its colour is kept under: the
/// file's id, or the default picture's name. `None` for a picture from
/// elsewhere (a masquerade) or none.
pub fn picture_of(
    s: &AppState,
    user: &str,
    server: Option<&str>,
) -> Option<(SharedString, String)> {
    let member_file = server
        .and_then(|sv| s.store.member(sv, user))
        .and_then(|m| m.avatar.as_ref());
    let file = member_file.or_else(|| s.store.user(user).and_then(|u| u.avatar.as_ref()));
    let url = crate::ui::avatar::user_avatar(s, user, server)
        .map(crate::ui::avatar::with_default_avatar)?;
    let key = match file {
        Some(f) => f.id.clone(),
        None => url.rsplit('/').next()?.trim_end_matches(".webp").to_owned(),
    };
    Some((key.into(), url))
}

/// The colour of the picture at `url` (kept under `key`), once it is on
/// screen. `None` while it loads or when nothing in it counts.
pub fn tone(
    state: &Entity<AppState>,
    key: &SharedString,
    url: &str,
    window: &mut Window,
    cx: &mut App,
) -> Option<Rgb> {
    // a default picture: its known colour
    if let Some((_, c)) = DEFAULTS.iter().find(|(id, _)| url.contains(id)) {
        return Some(*c);
    }
    if let Some(known) = recall(key) {
        return known;
    }
    let cache_key = format!("avatar_tone:{key}");
    if let Some(saved) = state.read(cx).cached_value::<String>(&cache_key) {
        let tone = parse(&saved);
        remember(key, tone);
        return tone;
    }
    // the avatar the profile draws: the card and the profile dialog sit
    // outside the window's `image_cache(...)`, so their `img` keeps it in
    // GPUI's asset store; the same entry is read here (never a second load)
    let resource = if url.starts_with("http") {
        Resource::Uri(url.to_owned().into())
    } else {
        Resource::Embedded(SharedString::from(url.to_owned()))
    };
    let image: Arc<gpui::RenderImage> =
        match window.use_asset::<gpui::ImgResourceLoader>(&resource, cx) {
            Some(Ok(image)) => image,
            Some(Err(_)) => {
                remember(key, None);
                return None;
            }
            None => return None,
        };
    let size = image.size(0);
    let tone = image.as_bytes(0).and_then(|bytes| {
        tone_of_pixels(&grid_of_bgra(
            bytes,
            size.width.0.max(0) as usize,
            size.height.0.max(0) as usize,
        ))
    });
    remember(key, tone);
    let (state, value) = (state.clone(), tone.map(hex).unwrap_or_default());
    cx.defer(move |cx| {
        state.update(cx, |s, _| {
            s.set_cached_value(&cache_key, Some(&value));
        });
    });
    tone
}

fn to_hsla(c: [f32; 3]) -> Hsla {
    Rgba {
        r: c[0],
        g: c[1],
        b: c[2],
        a: 1.,
    }
    .into()
}

fn rgb(c: Rgb) -> [f32; 3] {
    [c[0] as f32 / 255., c[1] as f32 / 255., c[2] as f32 / 255.]
}

fn of(h: Hsla) -> [f32; 3] {
    let c: Rgba = h.into();
    [c.r, c.g, c.b]
}

fn mix(a: [f32; 3], b: [f32; 3], share: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] * share + b[i] * (1. - share))
}

fn luminance(c: [f32; 3]) -> f32 {
    let lin = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

fn contrast(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// `toneBanner`: `linear-gradient(160deg, color-mix(tone 88%, white),
/// color-mix(tone 62%, --z-bg-raised))` as its two stops.
pub fn banner(tone: Rgb) -> (Hsla, Hsla) {
    let t = rgb(tone);
    (
        to_hsla(mix(t, [1., 1., 1.], 0.88)),
        to_hsla(mix(t, of(crate::ui::frame::tok::bg_raised()), 0.62)),
    )
}

/// (native, Maher 2026-12-15) The card's surface with the picture's colour
/// in it: 14 % of the colour over the surface in the dark themes, 10 % in
/// the light ones, less where the muted text would no longer read at WCAG
/// AA (4.5:1) or as well as it did on the plain surface.
pub fn surface(tone: Rgb, base: Hsla) -> Hsla {
    let light = luminance(of(base)) > 0.4;
    surface_at(tone, base, if light { 0.10 } else { 0.14 })
}

/// (lane profile) [`surface`] with `share` of the colour at most (the glass
/// wash: more at the banner's edge, less at the foot), stepped down the
/// same way while the muted text would lose its contrast.
pub fn surface_at(tone: Rgb, base: Hsla, share: f32) -> Hsla {
    let (t, b) = (rgb(tone), of(base));
    let muted = of(crate::ui::frame::tok::fg_muted());
    let need = contrast(muted, b).min(4.5);
    let mut share = share;
    while share > 0. {
        let s = mix(t, b, share);
        if contrast(muted, s) >= need {
            return to_hsla(s);
        }
        share -= 0.02;
    }
    base
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_the_vivid_colour_and_skips_black_white_and_clear() {
        let px = [
            [0, 0, 0, 255],
            [255, 255, 255, 255],
            [40, 160, 220, 255],
            [40, 160, 220, 255],
            [255, 0, 0, 10],
        ];
        assert_eq!(tone_of_pixels(&px), Some([0x28, 0xA0, 0xDC]));
    }

    #[test]
    fn nothing_when_no_colour_counts() {
        assert_eq!(
            tone_of_pixels(&[[0, 0, 0, 255], [255, 255, 255, 255]]),
            None
        );
    }

    #[test]
    fn grid_averages_cells() {
        // 48 × 48 of one BGRA colour: every cell is that colour, as RGBA
        let bgra: Vec<u8> = std::iter::repeat([220u8, 160, 40, 255])
            .take(48 * 48)
            .flatten()
            .collect();
        let grid = grid_of_bgra(&bgra, 48, 48);
        assert_eq!(grid.len(), 24 * 24);
        assert!(grid.iter().all(|c| *c == [40, 160, 220, 255]));
    }
}
