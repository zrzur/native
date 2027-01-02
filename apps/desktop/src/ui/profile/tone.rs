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
/// WCAG AA for large bold text
const LARGE: f32 = 3.;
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
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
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
    Rgba {
        r: c[0] / 255.,
        g: c[1] / 255.,
        b: c[2] / 255.,
        a: alpha,
    }
    .into()
}

/// `themeColours(userStyleOf(user))` then `readableTheme`: the chosen
/// colours deepened until muted light text reads along the whole gradient.
pub fn of(user: &zrzur_core::models::User) -> Option<Theme> {
    of_style(user.style.as_ref()?)
}

/// [`of`] a look that is still being edited (the profile settings' preview)
pub fn of_style(style: &zrzur_core::models::UserStyle) -> Option<Theme> {
    let list: Vec<[f32; 3]> = style.theme.iter().filter_map(|c| parse(c)).collect();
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
    Rgba {
        r: c.r * k,
        g: c.g * k,
        b: c.b * k,
        a: 1.,
    }
    .into()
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
/// every surface of the gradient. A name is bold and 18 to 22 px: 3:1, so a
/// colour that reads is left as chosen (4.5:1 washed an orange name out).
fn readable_name(colour: [f32; 3], surfaces: &[[f32; 3]]) -> Option<[f32; 3]> {
    let mut lift = 0f32;
    while lift <= 1.0001 {
        let shade = mix(colour, INK, lift.min(1.));
        if surfaces.iter().all(|s| contrast(shade, *s) >= LARGE) {
            return Some(shade);
        }
        lift += 0.02;
    }
    None
}

/// A chosen name colour on the app's own surface: bold and 18 px or more, so
/// 3:1 is enough (WCAG large text); moved toward the ink that reads there
/// (white on dark, black on light) only as far as that takes.
fn on_surface(colour: [f32; 3], surface: [f32; 3]) -> [f32; 3] {
    on_surface_at(colour, surface, LARGE)
}

fn on_surface_at(colour: [f32; 3], surface: [f32; 3], least: f32) -> [f32; 3] {
    let ink = if contrast(INK, surface) >= contrast([0.; 3], surface) {
        INK
    } else {
        [0.; 3]
    };
    (0..=50)
        .map(|i| mix(colour, ink, i as f32 / 50.))
        .find(|shade| contrast(*shade, surface) >= least)
        .unwrap_or(ink)
}

/// A name colour in the lists and the chat, on the app's page colour. Names
/// there are 15 px: on a light page gold and pale ones were lost at 3:1, so
/// they reach 4.5:1 there; on a dark page 3:1 keeps them as chosen (lifted
/// to 4.5 an orange name washed out).
pub fn on_page(ink: Hsla) -> Hsla {
    let page = crate::ui::home_kit::tok::bg_page();
    on(ink, page, least_on(rgb255(page)))
}

/// A name colour on the dark plate of a call's tile, in a light theme too
pub fn on_plate(ink: Hsla) -> Hsla {
    let plate = gpui::hsla(0., 0., 0.1, 1.);
    on(ink, plate, LARGE)
}

/// The line round cartoon letters, or the shadow of a pop, in the colour the
/// person chose for it:
/// deepened only as far as it takes to set it off from the letters it lies on
pub fn outline(line: Hsla, letters: Hsla) -> Hsla {
    let (line_rgb, letters) = (rgb255(line), rgb255(letters));
    for k in 0..=8 {
        let shade = mix(line_rgb, [0x0a as f32, 0x06 as f32, 0x18 as f32], k as f32 / 10.);
        if contrast(shade, letters) >= 2.6 {
            return if k == 0 { line } else { hsla(shade, 1.) };
        }
    }
    hsla([0x0a as f32, 0x06 as f32, 0x18 as f32], 1.)
}

fn least_on(page: [f32; 3]) -> f32 {
    if luminance(page) > 0.5 { AA } else { LARGE }
}

/// The name of somebody who is offline: `ink` faded into the page, but never
/// below 3:1.
pub fn faded_on_page(ink: Hsla, amount: f32) -> Hsla {
    let page = crate::ui::home_kit::tok::bg_page();
    hsla(faded(rgb255(ink), rgb255(page), amount), 1.)
}

fn faded(ink: [f32; 3], page: [f32; 3], amount: f32) -> [f32; 3] {
    let shade = mix(page, ink, amount);
    if contrast(shade, page) >= LARGE {
        shade
    } else {
        on_surface(shade, page)
    }
}

fn on(ink: Hsla, surface: Hsla, least: f32) -> Hsla {
    let (c, s) = (rgb255(ink), rgb255(surface));
    // left exactly as it is when it reads already
    if contrast(c, s) >= least {
        ink
    } else {
        hsla(on_surface_at(c, s, least), ink.a)
    }
}

fn rgb255(h: Hsla) -> [f32; 3] {
    let c = Rgba::from(h);
    [c.r * 255., c.g * 255., c.b * 255.]
}

/// `profileNameStyle`: the name's colours, every one of a gradient too, each
/// made to read where it is drawn: along their theme's gradient, else the
/// theme's ink; with no theme, on `surface` (the card's own colour).
pub fn name_colours(
    user: &zrzur_core::models::User,
    theme: Option<&Theme>,
    surface: Hsla,
) -> Vec<Hsla> {
    user.style
        .as_ref()
        .map(|style| style_name_colours(style, theme, surface))
        .unwrap_or_default()
}

/// [`name_colours`] of a look that is still being edited
pub fn style_name_colours(
    style: &zrzur_core::models::UserStyle,
    theme: Option<&Theme>,
    surface: Hsla,
) -> Vec<Hsla> {
    let picked: Vec<[f32; 3]> = style.name_colour.iter().filter_map(|c| parse(c)).collect();
    readable_names(&picked, theme, surface)
}

fn readable_names(picked: &[[f32; 3]], theme: Option<&Theme>, surface: Hsla) -> Vec<Hsla> {
    let Some(t) = theme else {
        let surface = rgb255(surface);
        return picked
            .iter()
            .map(|c| hsla(on_surface(*c, surface), 1.))
            .collect();
    };
    let (top, bottom) = (rgb255(t.top), rgb255(t.bottom));
    let surfaces: Vec<[f32; 3]> = (0..=8).map(|i| mix(top, bottom, i as f32 / 8.)).collect();
    picked
        .iter()
        .map(|c| readable_name(*c, &surfaces).map_or(t.ink, |c| hsla(c, 1.)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 125 colours over the whole cube, with its corners (black, white, the
    /// pure colours)
    fn cube() -> Vec<[f32; 3]> {
        let steps = [0., 64., 128., 192., 255.];
        let mut out = vec![];
        for r in steps {
            for g in steps {
                for b in steps {
                    out.push([r, g, b]);
                }
            }
        }
        out
    }

    /// Every pair of theme colours: the quietest text reads on the gradient
    /// and on the glass over it, plain and hovered
    #[test]
    fn text_reads_on_every_theme() {
        for top in cube() {
            for bottom in [
                top,
                [0.; 3],
                [255.; 3],
                [255. - top[0], 255. - top[1], 255. - top[2]],
            ] {
                let t = readable(top, bottom);
                let (a, b) = (rgb255(t.top), rgb255(t.bottom));
                for i in 0..=8 {
                    let ground = mix(a, b, i as f32 / 8.);
                    for glass in [0., CHIP, CHIP * 1.5] {
                        let under = mix(ground, [0.; 3], glass);
                        let c = contrast(mix(under, INK, MUTED), under);
                        assert!(
                            c >= AA - 0.1,
                            "{top:?} {bottom:?} at {i}, glass {glass}: {c}"
                        );
                    }
                }
            }
        }
    }

    /// Names in the lists: 4.5:1 on a light page, 3:1 on a dark one, and
    /// somebody offline never below 3:1
    #[test]
    fn a_name_in_a_list_reads() {
        for page in [[255.; 3], [246., 244., 247.], [20., 18., 24.]] {
            let least = least_on(page);
            assert_eq!(least, if page[0] > 200. { AA } else { LARGE });
            for c in cube() {
                let name = on_surface_at(c, page, least);
                assert!(contrast(name, page) >= least - 0.1, "{c:?} on {page:?}");
                for amount in [0.6, 0.8] {
                    assert!(
                        contrast(faded(name, page, amount), page) >= LARGE - 0.1,
                        "{c:?} offline on {page:?}"
                    );
                }
            }
        }
    }

    /// Every colour of a gradient name, not only the first
    #[test]
    fn a_name_reads_in_every_colour() {
        let picked = cube();
        for theme in [
            [224., 25., 95.],
            [250., 240., 90.],
            [8., 8., 12.],
            [40., 200., 220.],
        ] {
            let t = readable(theme, mix(theme, DEEPEN_TO, 0.45));
            let shades = readable_names(&picked, Some(&t), gpui::black());
            assert_eq!(shades.len(), picked.len());
            for (c, shade) in picked.iter().zip(&shades) {
                for end in [t.top, t.bottom] {
                    let k = contrast(rgb255(*shade), rgb255(end));
                    assert!(k >= LARGE - 0.1, "{c:?} on {theme:?}: {k}");
                }
            }
        }
        for surface in [
            gpui::black(),
            gpui::white(),
            gpui::rgb(0x12131c).into(),
            gpui::rgb(0x8a8fa0).into(),
        ] {
            for (c, shade) in picked.iter().zip(readable_names(&picked, None, surface)) {
                let k = contrast(rgb255(shade), rgb255(surface));
                assert!(k >= LARGE - 0.1, "{c:?} on the app's own surface: {k}");
            }
        }
    }

    /// A colour that reads already is left as it was chosen
    #[test]
    fn a_readable_name_keeps_its_colour() {
        let pink = [255., 120., 180.];
        let out = readable_names(&[pink], None, gpui::rgb(0x12131c).into());
        assert_eq!(rgb255(out[0]).map(f32::round), pink);
        // orange on a teal profile
        let orange = [255., 160., 50.];
        let t = readable([20., 110., 100.], [40., 130., 80.]);
        assert_eq!(
            rgb255(readable_names(&[orange], Some(&t), gpui::black())[0]).map(f32::round),
            orange
        );
    }

    /// Near-black names were lost in the dark lists
    #[test]
    fn a_dark_name_reads_in_a_list() {
        let page: Hsla = gpui::rgb(0x12131c).into();
        for c in [0x000000, 0x2a2a2e, 0x3c3c44, 0x00007f] {
            let ink: Hsla = gpui::rgb(c).into();
            assert!(
                contrast(rgb255(on(ink, page, LARGE)), rgb255(page)) >= LARGE - 0.1,
                "{c:06x}"
            );
        }
        let red: Hsla = gpui::rgb(0xff4d6d).into();
        assert_eq!(on(red, page, LARGE), red);
    }

    /// The status bubble's white words over any banner, a white one too
    #[test]
    fn the_status_reads_over_any_banner() {
        for banner in cube() {
            let under = mix(banner, [0.; 3], super::super::glass::BUBBLE);
            assert!(contrast(INK, under) >= AA, "{banner:?}");
        }
    }
}
