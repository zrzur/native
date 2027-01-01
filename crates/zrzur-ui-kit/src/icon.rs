//! `components/ui/icons`: `<Icon>` (Hugeicons "Stroke Rounded" from the
//! registry, outline 1.5 / expressive 1.75 / filled 2, enclosed `z-shape`
//! parts tinted or filled), `BotIcon` (the Zrzur mark), `RulesIcon`,
//! `FeatherIcon`, `DrawnFeather` and `PremiumArt` (`FeatherField`,
//! `WaveEdge`), and the empty-state moods. Drawings become SVG pictures,
//! cached per name, size, colour and style.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use gpui::{
    AnyElement, Div, Hsla, Image, ImageFormat, Img, IntoElement, ParentElement, Rgba, SharedString,
    Styled, div, img, px, relative, svg,
};

use super::drawings::DRAWINGS;

thread_local! {
    static CACHE: RefCell<HashMap<String, Arc<Image>>> = RefCell::new(HashMap::new());
}

/// The icon style of the Appearance page (`iconStyle`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum IconStyle {
    #[default]
    Outline,
    Expressive,
    Filled,
}

/// `#rrggbb` and the alpha of a colour.
pub fn css_hex(c: Hsla) -> (String, f32) {
    let r: Rgba = c.into();
    let to = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    (
        format!("#{:02x}{:02x}{:02x}", to(r.r), to(r.g), to(r.b)),
        r.a,
    )
}

/// The most drawings one icon cache keeps.
pub const DRAWINGS_KEPT: usize = 600;

/// Room for one more drawing: an icon cache is emptied when full. Its keys
/// hold the colour, so an icon fading from one colour to another adds one
/// drawing a frame, for ever. Emptying is cheap: a picture's id is the hash
/// of its bytes, so the same drawing made again is the same picture on the
/// GPU. Only for `Image` (a `RenderImage` must be dropped by the app).
pub fn room<K>(cache: &mut HashMap<K, Arc<Image>>) {
    if cache.len() >= DRAWINGS_KEPT {
        cache.clear();
    }
}

/// A picture from SVG text, cached under `key`.
pub fn cached(key: String, make: impl FnOnce() -> String) -> Arc<Image> {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        room(&mut c);
        c.entry(key)
            .or_insert_with(|| Arc::new(Image::from_bytes(ImageFormat::Svg, make().into_bytes())))
            .clone()
    })
}

fn inner(svg: &str) -> &str {
    let start = svg
        .find("<svg")
        .and_then(|i| svg[i..].find('>').map(|j| i + j + 1))
        .unwrap_or(0);
    let end = svg.rfind("</svg>").unwrap_or(svg.len());
    &svg[start..end]
}

/// Whether the registry has this drawing.
pub fn exists(name: &str) -> bool {
    DRAWINGS.iter().any(|(n, _)| *n == name)
}

/// (lane icons) The SVG file of a drawing, as the web ships it.
pub fn drawing(name: &str) -> Option<&'static str> {
    DRAWINGS.iter().find(|(n, _)| *n == name).map(|(_, s)| *s)
}

/// Every icon name of the registry.
pub fn names() -> impl Iterator<Item = &'static str> {
    DRAWINGS.iter().map(|(n, _)| *n)
}

/// The plus on whole pixels, as one shape in one colour (gpui's
/// `plus_path`), inside the drawings' 24 x 24 box.
pub fn plus(size: f32, color: &str) -> String {
    let (k, path) = (24. / size.max(1.), gpui::plus_path(size));
    format!(r#"<path transform="scale({k})" d="{path}" fill="{color}" stroke="none"/>"#)
}

/// The drawing in a style and colour, as a picture.
pub fn picture(
    name: &str,
    size: f32,
    color: Hsla,
    style: IconStyle,
    accent: Option<Hsla>,
) -> Arc<Image> {
    let (c, alpha) = css_hex(color);
    let (shape, shape_alpha) = match style {
        IconStyle::Outline => (String::new(), 0.),
        IconStyle::Filled => (c.clone(), 0.32),
        IconStyle::Expressive => {
            let (a, aa) = css_hex(accent.unwrap_or(color));
            (a, 0.22 * aa)
        }
    };
    let flip = mirrored(name);
    let key = format!("icon|{name}|{size}|{c}|{alpha}|{style:?}|{shape}|{flip}");
    cached(key, || {
        let drawing = DRAWINGS
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, s)| *s)
            .unwrap_or("<svg></svg>");
        let mut body = inner(drawing).replace("currentColor", &c);
        if style != IconStyle::Outline {
            body = body.replace(
                "class=\"z-shape\"",
                &format!("class=\"z-shape\" fill=\"{shape}\" fill-opacity=\"{shape_alpha}\""),
            );
        }
        let stroke = match style {
            IconStyle::Outline => 1.5,
            IconStyle::Expressive => 1.75,
            IconStyle::Filled => 2.,
        };
        // at its own size: GPUI draws SVG pictures at 2x (smooth edges)
        let s = size; // GPUI draws an SVG picture at 2x its own size already
        if name == "plus" {
            body = plus(s, &c);
        }
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{s}" height="{s}" viewBox="0 0 24 24" fill="none" opacity="{alpha}"><g stroke-width="{stroke}"{}>{body}</g></svg>"#,
            if flip { FLIP } else { "" }
        )
    })
}

/// (lane icons) `styles.css` `[dir="rtl"] .z-icon:is(...)`: icons that point
/// a direction mirror in Arabic. Carets and left/right arrows are swapped
/// by their callers (the other drawing), so only the drawings without a
/// mirrored twin are turned here: reply, forward, undo, send, sign-in,
/// sign-out and "open outside".
pub fn mirrored(name: &str) -> bool {
    crate::is_rtl()
        && matches!(
            name,
            "arrow-bend-up-left"
                | "arrow-bend-up-right"
                | "arrow-u-up-left"
                | "arrow-u-up-right"
                | "paper-plane-tilt"
                | "sign-in"
                | "sign-out"
                | "arrow-square-out"
        )
}

/// The SVG transform that mirrors a 24 px drawing.
pub const FLIP: &str = r#" transform="matrix(-1 0 0 1 24 0)""#;

/// `<Icon name size>` in the outline style, in `color` (the web's
/// `--z-icon-color` or the text colour). `robot` draws the Zrzur mark.
pub fn icon(name: &str, size: f32, color: Hsla) -> AnyElement {
    if name == "robot" {
        return bot_icon(size, color).into_any_element();
    }
    img(picture(name, size, color, IconStyle::Outline, None))
        .size(px(size))
        .flex_none()
        .into_any_element()
}

/// (lane icons) icon.css for an icon with no role colour:
/// `color-mix(in srgb, currentColor 82%, var(--z-icon-accent))`. Pass the
/// colour of the text the icon sits in. Never for role colours
/// (`--z-icon-muted/neutral/hover/active/danger`, status, brand): those are
/// set as `--z-icon-color` on the web and skip the mix.
pub fn tint(current: Hsla) -> Hsla {
    crate::mix(current, crate::tok::icon_accent(), 0.82)
}

/// `<Icon>` that inherits the text colour: [`icon`] in [`tint`]`(current)`.
pub fn tinted_icon(name: &str, size: f32, current: Hsla) -> AnyElement {
    icon(name, size, tint(current))
}

/// `<Icon filled>`
pub fn filled_icon(name: &str, size: f32, color: Hsla) -> Img {
    img(picture(name, size, color, IconStyle::Filled, None))
        .size(px(size))
        .flex_none()
}

/// `<Icon>` in one of the three Appearance styles.
pub fn styled_icon(name: &str, size: f32, color: Hsla, style: IconStyle, accent: Hsla) -> Img {
    img(picture(name, size, color, style, Some(accent)))
        .size(px(size))
        .flex_none()
}

/// The Zrzur mark on the app's own surfaces: white, in a light theme in the
/// text's colour (white on white did not show).
pub fn brand_mark(size: f32) -> gpui::Svg {
    let t = crate::tok::current();
    bot_icon(size, if t.dark { gpui::white() } else { t.fg_primary })
}

/// `BotIcon`: the Zrzur mark, tinted like an icon.
pub fn bot_icon(size: f32, color: Hsla) -> gpui::Svg {
    svg()
        .path("frame/mark-white.svg")
        .size(px(size))
        .flex_none()
        .text_color(color)
}

/// `RULES_PATH` of RulesIcon.tsx.
pub const RULES_PATH: &str = "M6 2H14A3 3 0 0 1 17 5V14.5A3 3 0 0 1 14 17.5H5V18A1.5 1.5 0 0 0 6.5 19.5H18.5A0.5 0.5 0 0 0 19 19V5A1 1 0 0 1 21 5V19A2.5 2.5 0 0 1 18.5 21.5H6.5A3.5 3.5 0 0 1 3 18V5A3 3 0 0 1 6 2ZM7.28 8.72L8.9 10.33L12.72 6.52A1.25 1.25 0 0 1 14.48 8.28L8.9 13.87L5.52 10.48A1.25 1.25 0 0 1 7.28 8.72Z";

/// `RulesIcon`: the rules book, one solid outline with the tick cut out.
pub fn rules_icon(size: f32, color: Hsla) -> Img {
    let (c, a) = css_hex(color);
    let s = size; // GPUI draws an SVG picture at 2x its own size already
    let pic = cached(format!("rules|{size}|{c}|{a}"), || {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{s}" height="{s}" viewBox="0 0 24 24" fill="none" opacity="{a}"><path fill="{c}" fill-rule="evenodd" d="{RULES_PATH}"/></svg>"#
        )
    });
    img(pic).size(px(size)).flex_none()
}

pub const FEATHER_VANE: &str = "M7.5 16.5C6.4 10.2 11 4.6 20.5 3.5C20.1 7.6 18.7 10.6 16.6 12.6L14.4 12.3L15 14C12.7 15.7 10.2 16.6 7.5 16.5Z";
pub const FEATHER_SHAFT: &str = "M3.5 20.5L7.5 16.5Q12.5 11.6 17 7";

/// `FeatherIcon tone`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeatherTone {
    /// the drawn gold feather
    Color,
    /// the silhouette in one colour
    Plain,
    /// the silhouette, muted (a level not reached)
    Dim,
}

/// `FeatherIcon`: `color` is the gold drawn feather, `plain` / `dim` the
/// silhouette (`dim` in `--z-fg-muted` at 55%).
pub fn feather_icon(size: f32, tone: FeatherTone, color: Hsla, muted: Hsla) -> AnyElement {
    if tone == FeatherTone::Color {
        return drawn_feather(DrawnTone::Gold, size, true).into_any_element();
    }
    let (c, a) = css_hex(if tone == FeatherTone::Dim {
        muted
    } else {
        color
    });
    let op = if tone == FeatherTone::Dim { 0.55 } else { 1. } * a;
    let s = size; // GPUI draws an SVG picture at 2x its own size already
    let pic = cached(format!("feather|{size}|{c}|{op}"), || {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{s}" height="{s}" viewBox="0 0 24 24"><g fill="{c}" stroke="{c}" stroke-linecap="round" stroke-linejoin="round" opacity="{op}"><path d="{FEATHER_VANE}" stroke-width="0.6"/><path d="{FEATHER_SHAFT}" fill="none" stroke-width="1.4"/></g><path d="{FEATHER_SHAFT}" fill="none" stroke="rgb(0,0,0)" stroke-opacity="0.35" stroke-width="0.7" stroke-linecap="round"/></svg>"#
        )
    });
    img(pic).size(px(size)).flex_none().into_any_element()
}

/// `DrawnFeatherTone`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawnTone {
    White,
    Gold,
    Crimson,
}

const FEATHER_ART: &[(&str, &str)] = &[
    (
        "plus",
        include_str!("../../../apps/desktop/assets/kit/feathers/plus.svg"),
    ),
    (
        "plus_3m",
        include_str!("../../../apps/desktop/assets/kit/feathers/plus_3m.svg"),
    ),
    (
        "plus_6m",
        include_str!("../../../apps/desktop/assets/kit/feathers/plus_6m.svg"),
    ),
    (
        "plus_12m",
        include_str!("../../../apps/desktop/assets/kit/feathers/plus_12m.svg"),
    ),
    (
        "plus_24m",
        include_str!("../../../apps/desktop/assets/kit/feathers/plus_24m.svg"),
    ),
    (
        "plus_36m",
        include_str!("../../../apps/desktop/assets/kit/feathers/plus_36m.svg"),
    ),
];

/// `DrawnFeather art`: a Plus badge drawing by name (plus, plus_3m … plus_36m).
pub fn drawn_feather_art(art: &str, size: f32, crop: bool) -> Img {
    let s = size; // GPUI draws an SVG picture at 2x its own size already
    let pic = cached(format!("drawn|{art}|{size}|{crop}"), || {
        let src = FEATHER_ART
            .iter()
            .find(|(n, _)| *n == art)
            .map(|(_, s)| *s)
            .unwrap_or("<svg></svg>");
        let view = if crop { "7 5 35 35" } else { "0 0 48 48" };
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{s}" height="{s}" viewBox="{view}">{}</svg>"#,
            inner(src)
        )
    });
    img(pic).size(px(size)).flex_none()
}

/// `DrawnFeather tone`: white (plus_6m), gold (plus_24m), crimson (plus).
pub fn drawn_feather(tone: DrawnTone, size: f32, crop: bool) -> Img {
    let art = match tone {
        DrawnTone::White => "plus_6m",
        DrawnTone::Gold => "plus_24m",
        DrawnTone::Crimson => "plus",
    };
    drawn_feather_art(art, size, crop)
}

/// A drawn feather turned by `deg` round the middle of its box (the web's
/// `rotate` with the default `transform-origin`), with an optional
/// `drop-shadow(0 dy blur rgb(0 0 0 / alpha))` drawn into the picture, as
/// GPUI turns and shadows no picture by itself. Uncropped 48 box, as the
/// web's `<DrawnFeather>` without `crop`.
pub fn drawn_feather_turned(
    tone: DrawnTone,
    size: f32,
    deg: f32,
    shadow: Option<(f32, f32, f32)>,
) -> Img {
    let art = match tone {
        DrawnTone::White => "plus_6m",
        DrawnTone::Gold => "plus_24m",
        DrawnTone::Crimson => "plus",
    };
    let s = size;
    let key = format!("turned|{art}|{size}|{deg}|{shadow:?}");
    let pic = cached(key, || {
        let src = FEATHER_ART
            .iter()
            .find(|(n, _)| *n == art)
            .map(|(_, s)| *s)
            .unwrap_or("<svg></svg>");
        // px of the picture are 48/size units of the box
        let k = 48. / size.max(1.);
        let (filter, use_filter) = match shadow {
            Some((dy, blur, alpha)) => (
                format!(
                    r##"<defs><filter id="zsh" x="-50%" y="-50%" width="200%" height="200%"><feDropShadow dx="0" dy="{}" stdDeviation="{}" flood-color="#000" flood-opacity="{alpha}"/></filter></defs>"##,
                    dy * k,
                    blur * k / 2.
                ),
                r#" filter="url(#zsh)""#,
            ),
            None => (String::new(), ""),
        };
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{s}" height="{s}" viewBox="0 0 48 48">{filter}<g{use_filter}><g transform="rotate({deg} 24 24)">{}</g></g></svg>"#,
            inner(src)
        )
    });
    img(pic).size(px(size)).flex_none()
}

/// `DRIFT` of PremiumArt.tsx: x%, y%, size, rotation, opacity.
const DRIFT: [(f32, f32, f32, f32, f32); 8] = [
    (4., 10., 40., -12., 0.55),
    (2., 50., 20., 30., 0.32),
    (27., 5., 16., 70., 0.3),
    (73., 7., 30., 16., 0.5),
    (88., 30., 36., -28., 0.45),
    (83., 2., 15., -55., 0.3),
    (0., 76., 22., 44., 0.32),
    (94., 84., 18., -68., 0.3),
];

/// `FeatherField`: drawn feathers scattered over a header (absolute, fills
/// its parent), each turned as the web turns it.
pub fn feather_field(tone: DrawnTone, end_only: bool) -> Div {
    let mut d = div().absolute().inset_0().overflow_hidden();
    for (x, y, size, rot, opacity) in DRIFT
        .iter()
        .copied()
        .filter(|(x, ..)| !end_only || *x >= 45.)
    {
        d = d.child(
            div()
                .absolute()
                .left(relative(x / 100.))
                .top(relative(y / 100.))
                .opacity(opacity)
                .child(drawn_feather_turned(tone, size, rot, None)),
        );
    }
    d
}

/// `WaveEdge`: a wavy edge filled with `fill` below a white line, pinned to
/// the bottom of a positioned header.
pub fn wave_edge(fill: Hsla, height: f32, line: f32) -> Div {
    let (c, a) = css_hex(fill);
    let pic = cached(format!("wave|{c}|{a}|{line}"), || {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="80" viewBox="0 0 600 40" preserveAspectRatio="none"><path d="M0 18 C 90 4, 170 30, 260 18 S 430 2, 520 16 S 590 26, 600 20 L600 40 L0 40 Z" fill="{c}" fill-opacity="{a}"/><path d="M0 18 C 90 4, 170 30, 260 18 S 430 2, 520 16 S 590 26, 600 20" fill="none" stroke="#fff" stroke-width="1.6" opacity="{line}"/></svg>"##
        )
    });
    div()
        .absolute()
        .left_0()
        .bottom(px(-1.))
        .w_full()
        .h(px(height))
        .child(img(pic).w_full().h_full())
}

const MOODS: &[(&str, &str)] = &[
    (
        "alert",
        include_str!("../../../apps/desktop/assets/home/moods/alert.svg"),
    ),
    (
        "cheerful",
        include_str!("../../../apps/desktop/assets/home/moods/cheerful.svg"),
    ),
    (
        "excited",
        include_str!("../../../apps/desktop/assets/home/moods/excited.svg"),
    ),
    (
        "focused",
        include_str!("../../../apps/desktop/assets/home/moods/focused.svg"),
    ),
    (
        "look-down",
        include_str!("../../../apps/desktop/assets/home/moods/look-down.svg"),
    ),
    (
        "look-up",
        include_str!("../../../apps/desktop/assets/home/moods/look-up.svg"),
    ),
    (
        "relaxed",
        include_str!("../../../apps/desktop/assets/home/moods/relaxed.svg"),
    ),
    (
        "sleepy",
        include_str!("../../../apps/desktop/assets/home/moods/sleepy.svg"),
    ),
];

/// A brand mood (`brand/moods/<name>.svg`) as the web masks it: the shape
/// in one colour.
pub fn mood(name: &str, size: f32, color: Hsla) -> Img {
    let (c, a) = css_hex(color);
    let pic = cached(format!("mood|{name}|{size}|{c}|{a}"), || {
        let src = MOODS
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, s)| *s)
            .unwrap_or("<svg></svg>");
        let s = size; // GPUI draws an SVG picture at 2x its own size already
        src.replacen(
            "<svg ",
            &format!(r#"<svg width="{s}" height="{s}" opacity="{a}" "#),
            1,
        )
        .replace("#FFFFFF", &c)
        .replace("#ffffff", &c)
    });
    img(pic).size(px(size)).flex_none()
}

/// A label for an icon in a gallery or a list.
pub fn name_label(name: &str) -> SharedString {
    SharedString::from(name.to_owned())
}
