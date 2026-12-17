//! The profile's own colours (`profileTheme.ts`: `createProfileTheme` with
//! the colours the person chose, `readableTheme`, `mixColours`, `contrast`).
//! A themed profile paints its gradient and every text, line and chip on it
//! in light ink that reads on that gradient (WCAG AA); an unthemed one uses
//! the app's colours. The parts of the profile ask here for their colours.

use std::cell::Cell;

use gpui::{Hsla, Rgba};

use crate::ui::frame::tok;

/// `ReadableTheme`, as colours
#[derive(Clone, Copy)]
pub struct Theme {
    pub top: Hsla,
    pub bottom: Hsla,
    ink: Hsla,
    secondary: Hsla,
    muted: Hsla,
    line: Hsla,
    chip: Hsla,
    chip_hover: Hsla,
}

thread_local! {
    static CURRENT: Cell<Option<Theme>> = const { Cell::new(None) };
}

const AA: f32 = 4.5;
const SECONDARY: f32 = 0.92;
const MUTED: f32 = 0.84;
const CHIP: f32 = 0.24;
const INK: [f32; 3] = [255., 255., 255.];
const DEEPEN_TO: [f32; 3] = [0x11 as f32, 0x12 as f32, 0x1c as f32];
const DEEPEN: f32 = 0.22;

fn parse(colour: &str) -> Option<[f32; 3]> {
    let hex = colour.trim().strip_prefix('#')?;
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let n = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok().map(f32::from);
    Some([n(0)?, n(2)?, n(4)?])
}

/// `mixColours`: `amount` of `to` over `from`
fn mix(from: [f32; 3], to: [f32; 3], amount: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| (from[i] + (to[i] - from[i]) * amount).round())
}

fn luminance(c: [f32; 3]) -> f32 {
    let lin = |n: f32| {
        let c = n / 255.;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

/// WCAG contrast ratio
fn contrast(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    let (high, low) = if x > y { (x, y) } else { (y, x) };
    (high + 0.05) / (low + 0.05)
}

fn hsla(c: [f32; 3], alpha: f32) -> Hsla {
    Rgba { r: c[0] / 255., g: c[1] / 255., b: c[2] / 255., a: alpha }.into()
}

/// `themeColours(userStyleOf(user))` then `readableTheme`: the chosen
/// colours deepened until muted light text reads along the whole gradient.
pub fn of(user: &zrzur_core::models::User) -> Option<Theme> {
    let list: Vec<[f32; 3]> = user.style.as_ref()?.theme.iter().filter_map(|c| parse(c)).collect();
    let chosen_top = *list.first()?;
    let chosen_bottom = *list.get(1).unwrap_or(&chosen_top);
    Some(readable(chosen_top, chosen_bottom))
}

/// `bannerTheme(colour)` then `readableTheme`: with no colours of their own
/// and no banner, the whole card takes their picture's colour, its chips
/// and fields the see-through tint over it (`createProfileTheme`'s
/// `picture`, UserCard / UserProfile / ProfilePreview).
pub fn from_picture(colour: [u8; 3]) -> Theme {
    let top = colour.map(f32::from);
    readable(top, mix(top, DEEPEN_TO, 0.45))
}

/// `readableTheme`
fn readable(chosen_top: [f32; 3], chosen_bottom: [f32; 3]) -> Theme {
    let mut top = chosen_top;
    let mut bottom = chosen_bottom;
    let mut deepen = DEEPEN;
    while deepen <= 1. {
        top = mix(chosen_top, DEEPEN_TO, deepen);
        bottom = mix(chosen_bottom, DEEPEN_TO, deepen);
        let weakest = (0..=8)
            .map(|i| mix(top, bottom, i as f32 / 8.))
            .map(|surface| contrast(mix(surface, INK, MUTED), surface))
            .fold(f32::INFINITY, f32::min);
        if weakest >= AA {
            break;
        }
        deepen += 0.02;
    }
    Theme {
        top: hsla(top, 1.),
        bottom: hsla(bottom, 1.),
        ink: hsla(INK, 1.),
        secondary: hsla(INK, SECONDARY),
        muted: hsla(INK, MUTED),
        line: hsla(INK, 0.12),
        chip: hsla([0., 0., 0.], CHIP),
        chip_hover: hsla([0., 0., 0.], CHIP * 1.5),
    }
}

/// The theme the profile is drawn with now (set around its render).
pub fn set(theme: Option<Theme>) {
    CURRENT.with(|c| c.set(theme));
}

/// (lane profile) `--z-btn-tonal-bg`: the chip's tint made solid
/// (`mixColours(top, away, chipAmount)`), for what floats out of a profile
pub fn chip_solid(t: &Theme) -> Hsla {
    let c: Rgba = t.top.into();
    let k = 1. - CHIP;
    Rgba { r: c.r * k, g: c.g * k, b: c.b * k, a: 1. }.into()
}

pub fn current() -> Option<Theme> {
    CURRENT.with(|c| c.get())
}

pub fn fg_primary() -> Hsla {
    current().map_or_else(tok::fg_primary, |t| t.ink)
}

pub fn fg_secondary() -> Hsla {
    current().map_or_else(tok::fg_secondary, |t| t.secondary)
}

/// `--profile-ink-2`: the second ink (bio, meta, facts). On a theme it is
/// the muted amount, not the secondary one (profileTheme.ts)
pub fn ink2() -> Hsla {
    current().map_or_else(tok::fg_secondary, |t| t.muted)
}

pub fn fg_muted() -> Hsla {
    current().map_or_else(tok::fg_muted, |t| t.muted)
}

pub fn border_subtle() -> Hsla {
    current().map_or_else(tok::border_subtle, |t| t.line)
}

/// Chips, fields and panels: `--profile-chip`, else `--z-bg-input`
pub fn bg_raised() -> Hsla {
    current().map_or_else(|| tok::current().bg_input, |t| t.chip)
}

/// `--profile-panel`, else `--z-dialog-card` (ProfileCard `panel`)
pub fn panel() -> Hsla {
    current().map_or_else(|| tok::current().dialog_card, |t| t.chip)
}

pub fn nav_hover() -> Hsla {
    current().map_or_else(tok::nav_hover, |t| t.chip_hover)
}

/// Links and the accent text: the ink on a theme
pub fn accent_text() -> Hsla {
    current().map_or_else(|| tok::current().accent_text, |t| t.ink)
}

/// `readableNameColour`: the colour lifted toward white until it reads on
/// every surface of the gradient.
fn readable_name(colour: [f32; 3], surfaces: &[[f32; 3]]) -> Option<[f32; 3]> {
    let mut lift = 0f32;
    while lift <= 1.0001 {
        let shade = mix(colour, INK, lift.min(1.));
        if surfaces.iter().all(|s| contrast(shade, *s) >= AA) {
            return Some(shade);
        }
        lift += 0.02;
    }
    None
}

/// `profileNameStyle`: the name in the person's colour (the first one: a
/// gradient or a spectrum cannot fill letters here). On their theme, only a
/// colour that reads there, else the theme's ink.
pub fn name_colour(user: &zrzur_core::models::User, theme: Option<&Theme>) -> Option<Hsla> {
    let style = user.style.as_ref()?;
    let picked: Vec<[f32; 3]> = style.name_colour.iter().filter_map(|c| parse(c)).collect();
    let first = *picked.first()?;
    match theme {
        None => Some(hsla(first, 1.)),
        Some(t) => {
            let rgb = |h: Hsla| {
                let c = Rgba::from(h);
                [c.r * 255., c.g * 255., c.b * 255.]
            };
            let (top, bottom) = (rgb(t.top), rgb(t.bottom));
            let surfaces: Vec<[f32; 3]> = (0..=8).map(|i| mix(top, bottom, i as f32 / 8.)).collect();
            let shades: Option<Vec<[f32; 3]>> = picked.iter().map(|c| readable_name(*c, &surfaces)).collect();
            Some(shades.map_or(t.ink, |list| hsla(list[0], 1.)))
        }
    }
}
