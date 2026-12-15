//! Pictures of the signed-out page, drawn from the web's own SVGs: the
//! Hugeicons drawings (`components/ui/icons/hugeicons`, MIT), the brand
//! mark (`public/brand/mark-white.svg`) and the GitHub mark of the footer.
//! Each one is coloured and sized here and handed to gpui as an SVG image,
//! so it needs no asset source.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{Hsla, Image, ImageFormat, Rgba};

macro_rules! drawing {
    ($name:literal) => {
        ($name, include_str!(concat!("../../assets/login/", $name, ".svg")))
    };
}

/// The web's icons used on this page, by their web name.
const DRAWINGS: &[(&str, &str)] = &[
    drawing!("chat-circle"),
    // the invite page (InvitePage.tsx)
    drawing!("link"),
    drawing!("wifi-slash"),
    drawing!("lock-simple"),
    drawing!("hash"),
    drawing!("users"),
    drawing!("game-controller"),
    drawing!("microphone"),
    drawing!("trophy"),
    drawing!("headphones"),
    drawing!("calendar"),
    drawing!("smiley"),
    drawing!("music-note"),
    drawing!("video-camera"),
    drawing!("users-three"),
    drawing!("heart"),
    drawing!("rocket-launch"),
    drawing!("speaker-high"),
    drawing!("star"),
    drawing!("confetti"),
    drawing!("sparkle"),
    drawing!("globe"),
    drawing!("caret-down"),
    drawing!("moon"),
    drawing!("eye"),
    drawing!("eye-slash"),
    drawing!("arrow-right"),
    drawing!("arrow-left"),
    drawing!("warning-circle"),
    drawing!("check"),
];

const MARK: &str = include_str!("../../assets/login/mark-white.svg");
const GITHUB: &str = include_str!("../../assets/login/github.svg");

/// The mark's outline, as `AuthPage.tsx`'s `MARK_PATH`.
const MARK_PATH: &str = "M84 78L172 78C181 78 187 81 193 88L226 124C237 136 237 148 226 159L210 175C199 186 185 186 175 176L166 167C162 163 157 161 150 161L106 161C99 161 94 163 90 167L81 176C71 186 57 186 46 175L30 159C19 148 19 136 30 124L63 88C69 81 75 78 84 78ZM68 126C70 113 78 104 89 104C102 103 112 112 115 125C117 132 112 135 107 131C101 126 96 122 91 122C85 122 80 126 75 131C70 135 67 132 68 126ZM188 126C186 113 178 104 167 104C154 103 144 112 141 125C139 132 144 135 149 131C155 126 160 122 165 122C171 122 176 126 181 131C186 135 189 132 188 126Z";

/// `#rrggbb` of a colour (alpha dropped: every colour here is opaque).
pub fn hex(c: Hsla) -> String {
    let c: Rgba = c.into();
    let b = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c.r), b(c.g), b(c.b))
}

/// `a` mixed into `b` by `share` (CSS `color-mix(in srgb, a share, b)`).
pub fn mix(a: Hsla, b: Hsla, share: f32) -> Hsla {
    let a: Rgba = a.into();
    let b: Rgba = b.into();
    let m = |x: f32, y: f32| x * share + y * (1. - share);
    Rgba { r: m(a.r, b.r), g: m(a.g, b.g), b: m(a.b, b.b), a: 1. }.into()
}

fn inner(svg: &str) -> &str {
    let start = svg.find("<svg").and_then(|i| svg[i..].find('>').map(|j| i + j + 1)).unwrap_or(0);
    let end = svg.rfind("</svg>").unwrap_or(svg.len());
    &svg[start..end]
}

fn image(svg: String) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()))
}

/// Builds the page's pictures once and keeps them.
#[derive(Default)]
pub struct Art {
    cache: HashMap<String, Arc<Image>>,
}

impl Art {
    /// A web icon: `size` px, outline weight 1.5 (the "outline" style the
    /// signed-out page uses), in `color`, turned by `turn` degrees. `pad`
    /// adds room around the drawing (in 24ths of the icon) so a turned icon
    /// is not cut; the picture is then `size * (24 + 2 pad) / 24` px.
    pub fn icon(&mut self, name: &str, size: f32, color: Hsla, turn: f32, pad: f32) -> Arc<Image> {
        let color = hex(color);
        let key = format!("{name}|{size}|{color}|{turn}|{pad}");
        self.cache
            .entry(key)
            .or_insert_with(|| {
                let drawing = DRAWINGS.iter().find(|(n, _)| *n == name).map(|(_, s)| *s).unwrap_or("<svg></svg>");
                let body = inner(drawing).replace("currentColor", &color);
                let full = size * (24. + 2. * pad) / 24.;
                image(format!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" width="{full}" height="{full}" viewBox="{o} {o} {v} {v}" fill="none"><g stroke-width="1.5" transform="rotate({turn} 12 12)">{body}</g></svg>"#,
                    o = -pad,
                    v = 24. + 2. * pad,
                ))
            })
            .clone()
    }

    /// The brand mark, white, `size` px square.
    pub fn mark(&mut self, size: f32) -> Arc<Image> {
        self.cache
            .entry(format!("mark|{size}"))
            .or_insert_with(|| {
                image(MARK.replacen("<svg ", &format!(r#"<svg width="{size}" height="{size}" "#), 1))
            })
            .clone()
    }

    /// The footer's GitHub mark in `color`, `size` px.
    pub fn github(&mut self, size: f32, color: Hsla) -> Arc<Image> {
        let color = hex(color);
        self.cache
            .entry(format!("github|{size}|{color}"))
            .or_insert_with(|| {
                let svg = GITHUB
                    .replace("currentColor", &color)
                    .replacen("<svg ", &format!(r#"<svg width="{size}" height="{size}" "#), 1);
                image(svg)
            })
            .clone()
    }

    /// The showcase's big white mark with its glow, as the web's
    /// `drop-shadow(0 0 48px accent 45%) drop-shadow(0 18px 32px #0008)`.
    /// Chromium blurs a drop-shadow with a standard deviation of the whole
    /// length (measured on the web page), not half of it as box-shadow.
    /// The picture is `width + 2 * SHOWCASE_GLOW` wide; the mark itself
    /// sits `SHOWCASE_GLOW` px in from the left and the top.
    pub fn showcase_mark(&mut self, width: f32, accent: Hsla) -> Arc<Image> {
        let accent = hex(accent);
        self.cache
            .entry(format!("showcase|{width}|{accent}"))
            .or_insert_with(|| {
                let k = width / 216.;
                let height = 112. * k;
                let m = SHOWCASE_GLOW / k;
                image(format!(
                    r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="{x} {y} {vw} {vh}"><defs><filter id="g" filterUnits="userSpaceOnUse" x="{x}" y="{y}" width="{vw}" height="{vh}" color-interpolation-filters="sRGB"><feDropShadow dx="0" dy="0" stdDeviation="{s1}" flood-color="{accent}" flood-opacity="0.45" result="a"/><feDropShadow in="a" dx="0" dy="{dy}" stdDeviation="{s2}" flood-color="#000000" flood-opacity="0.5"/></filter></defs><path filter="url(#g)" fill="#FFFFFF" fill-rule="evenodd" d="{MARK_PATH}"/></svg>"##,
                    w = width + 2. * SHOWCASE_GLOW,
                    h = height + 2. * SHOWCASE_GLOW,
                    x = 20. - m,
                    y = 76. - m,
                    vw = 216. + 2. * m,
                    vh = 112. + 2. * m,
                    s1 = 48. / k,
                    s2 = 32. / k,
                    dy = 18. / k,
                ))
            })
            .clone()
    }
}

/// Room around the showcase mark for its glow, px.
pub const SHOWCASE_GLOW: f32 = 170.;

/// What people do in Zrzur: the pattern's icons, as `PATTERN_ICONS`.
const PATTERN_ICONS: [&str; 16] = [
    "chat-circle",
    "game-controller",
    "microphone",
    "trophy",
    "headphones",
    "calendar",
    "smiley",
    "music-note",
    "video-camera",
    "users-three",
    "heart",
    "rocket-launch",
    "speaker-high",
    "star",
    "confetti",
    "sparkle",
];

fn halton(index: u32, base: u32) -> f64 {
    let mut result = 0.;
    let mut fraction = 1. / base as f64;
    let mut i = index;
    while i > 0 {
        result += fraction * (i % base) as f64;
        fraction /= base as f64;
        i /= base;
    }
    result
}

/// One icon of the showcase pattern: centre in % of the panel (x from the
/// inline start), size px, turn in degrees, strength of the accent.
pub struct Cell {
    pub icon: &'static str,
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub turn: f32,
    pub strength: f32,
}

/// The pattern, exactly as `PATTERN_CELLS` in `AuthPage.tsx`.
pub fn pattern() -> Vec<Cell> {
    const SIZES: [f32; 7] = [20., 24., 26., 30., 34., 38., 44.];
    const TURNS: [f32; 7] = [-24., -16., -8., 0., 8., 16., 24.];
    const STRENGTHS: [f32; 6] = [0.16, 0.18, 0.22, 0.26, 0.30, 0.40];
    (0..90u32)
        .filter_map(|i| {
            let x = 3. + halton(i + 1, 2) * 94.;
            let y = 3. + halton(i + 1, 3) * 94.;
            if ((x - 50.) / 30.).powi(2) + ((y - 50.) / 30.).powi(2) <= 1. {
                return None;
            }
            let pick = |base: u32, len: usize| ((halton(i + 1, base) * len as f64).floor() as usize).min(len - 1);
            // the web rounds the place to one decimal (`toFixed(1)`)
            let round = |v: f64| ((v * 10.).round() / 10.) as f32;
            Some(Cell {
                icon: PATTERN_ICONS[pick(7, PATTERN_ICONS.len())],
                x: round(x),
                y: round(y),
                size: SIZES[pick(5, SIZES.len())],
                turn: TURNS[pick(11, TURNS.len())],
                strength: STRENGTHS[pick(13, STRENGTHS.len())],
            })
        })
        .collect()
}
