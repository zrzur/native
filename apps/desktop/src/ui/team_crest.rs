//! A team's looks, as the web draws them everywhere (`TeamCrest.tsx`,
//! `TeamBadge.tsx`, `TeamAvatar.tsx`, `TeamArt.tsx`, `client/teams.ts`):
//! the ready-made crest (a flat frame and a glyph, two colours), the badge
//! symbols, the logo-or-crest-or-monogram square, and the drawn banner.
//! The art itself is generated from the web's sources ([`data`]).
//!
//! Every picture is an SVG built once per look and kept.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use gpui::{
    AnyElement, Hsla, Image, ImageFormat, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, Styled, StyledImage, div, img, linear_color_stop, linear_gradient, px,
};
use serde_json::Value;

use crate::state::AppState;
use crate::ui::home_kit::{self as kit, tok};

#[path = "team_crest_data.rs"]
pub mod data;
#[path = "team_crest_marks.rs"]
pub mod marks;
#[path = "team_crest_places.rs"]
pub mod places;

/// The frames, the first twelve and then the large library's.
pub fn shapes() -> impl Iterator<Item = &'static (&'static str, &'static str, f32, f32)> {
    data::SHAPE_PATHS.iter().chain(marks::MORE_SHAPES)
}

/// A crest as the API keeps it (`TeamCrest`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Crest {
    pub shape: String,
    pub symbol: String,
    pub colour: String,
    pub accent: Option<String>,
}

impl Crest {
    /// `EMPTY.crest` of the team form
    pub fn default_new() -> Crest {
        Crest {
            shape: "blade".into(),
            // (lane features) Maher's no-cross rule: the web's default
            // "crossed-swords" is a cross; a new team starts with the
            // starling (a shield in a shield says nothing, Maher 2026-12-22)
            symbol: "starling".into(),
            colour: "raspberry".into(),
            accent: None,
        }
    }

    pub fn from_value(v: &Value) -> Option<Crest> {
        if !v.is_object() {
            return None;
        }
        Some(Crest {
            shape: kit::js(v, "shape").unwrap_or_default().to_owned(),
            symbol: kit::js(v, "symbol").unwrap_or_default().to_owned(),
            colour: kit::js(v, "colour").unwrap_or_default().to_owned(),
            accent: kit::js(v, "accent")
                .filter(|a| !a.is_empty())
                .map(str::to_owned),
        })
    }

    pub fn to_value(&self) -> Value {
        let mut v = serde_json::json!({ "shape": self.shape, "symbol": self.symbol, "colour": self.colour });
        if let Some(a) = &self.accent {
            v["accent"] = Value::String(a.clone());
        }
        v
    }
}

/// `TEAM_CREST_CROSS_SYMBOLS`: crest symbols whose art has a cross or an X
/// in it (a + d-pad, crossed blades, a crossguard, a four-point star, an
/// arrow across a bow). Maher's rule: no cross shapes anywhere, so these are
/// never drawn: [`drawn_symbol`] puts the shield in their place, and the
/// picker leaves them out. Server data is not changed.
pub const CROSS_SYMBOLS: &[&str] = &[
    "gamepad",
    "crossed-swords",
    "bow",
    "sword-shield",
    "north-star",
    "khanjar",
    "sword",
    "controller",
];

/// The symbol a badge is drawn with: the shield for a cross shape. A crest
/// takes the starling instead ([`crest_svg`]).
#[allow(dead_code)] // the picker draws every symbol in its frame
pub fn drawn_symbol(symbol: &str) -> &str {
    if CROSS_SYMBOLS.contains(&symbol) {
        "shield"
    } else {
        symbol
    }
}

/// `teamBadgeOf`: a badge the app can draw, else the shield.
pub fn badge_of(value: &str) -> &'static str {
    data::TEAM_BADGES
        .iter()
        .find(|b| **b == value)
        .copied()
        .unwrap_or("shield")
}

fn tone(colour: &str) -> (&'static str, &'static str) {
    data::TONES
        .iter()
        .find(|t| t.0 == colour)
        .or_else(|| data::TONES.first())
        .map(|t| (t.1, t.2))
        .unwrap_or(("#d81b60", "#ffffff"))
}

/// A crest colour's plain fill (`CREST_COLOURS[c].flat`), for swatches.
pub fn colour_flat(colour: &str) -> Hsla {
    hex_colour(tone(colour).0)
}

/// `#rrggbb` as a colour (a wrong one is the accent).
pub fn hex_colour(value: &str) -> Hsla {
    u32::from_str_radix(value.trim_start_matches('#'), 16)
        .map(tok::hex)
        .unwrap_or_else(|_| tok::accent())
}

/// A name without its writing: `name-de.fr` is `name-de`.
pub fn base_of(symbol: &str) -> &str {
    zrzur_logic::client::teams::team_crest_base(symbol)
}

/// The writing of a name on a crest: `ar`, or one of [`places::WRITINGS`];
/// none for a drawing or a flag.
pub fn writing_of(symbol: &str) -> Option<&'static str> {
    let (base, spelled) = places::SPELLED.iter().find(|s| s.0 == base_of(symbol))?;
    if symbol == *base {
        return Some("ar");
    }
    spelled
        .iter()
        .position(|s| *s == symbol)
        .map(|at| places::WRITINGS[at])
}

/// The symbol that draws a name in a writing. A drawing or a flag stays as it
/// is; a name not written in it comes in English.
pub fn spelled(symbol: &str, writing: &str) -> String {
    let base = base_of(symbol);
    let Some((_, all)) = places::SPELLED.iter().find(|s| s.0 == base) else {
        return symbol.to_owned();
    };
    match places::WRITINGS.iter().position(|w| *w == writing) {
        Some(at) => [all[at], all[0], base]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or(base)
            .to_owned(),
        None => base.to_owned(),
    }
}

/// A name in another writing, letter by letter, with the font's kerning.
fn lettered(symbol: &str, ink: &str) -> Option<String> {
    let at = marks::LETTERED.binary_search_by(|l| l.0.cmp(symbol)).ok()?;
    let mut o = String::new();
    for (text, scale, x, y) in marks::LETTERED[at].1 {
        let mut pen = 0;
        let mut before = None;
        for c in text.chars() {
            let Ok(at) = marks::LETTERS.binary_search_by(|l| l.0.cmp(&c)) else {
                continue;
            };
            let (_, advance, outline) = marks::LETTERS[at];
            if let Some(before) = before {
                let kern = marks::KERNS
                    .binary_search_by(|k| (k.0, k.1).cmp(&(before, c)))
                    .map_or(0, |i| marks::KERNS[i].2);
                pen += kern + marks::AIR;
            }
            before = Some(c);
            if !outline.is_empty() {
                let left = x + pen as f32 * scale;
                o.push_str(&format!(r#"<path transform="translate({left} {y}) scale({scale})" d="{outline}" fill="{ink}"/>"#));
            }
            pen += advance;
        }
    }
    Some(o)
}

/// Where a symbol sits on a frame (scale, x, y), so that it never leaves it.
fn place_of(symbol: &str, shape: &str) -> Option<(f32, f32, f32)> {
    let at = marks::FRAMES.iter().position(|f| *f == shape)?;
    marks::PLACES
        .iter()
        .find(|p| p.0 == symbol)
        .map(|p| p.1[at])
}

/// Whether a symbol looks right on a frame: the picker offers no other pair.
pub fn suits(symbol: &str, shape: &str) -> bool {
    !marks::TOO_SMALL
        .iter()
        .any(|(s, frames)| *s == symbol && frames.contains(&shape))
}

/// Whether a second colour can be seen on the first (WCAG contrast).
pub fn colours_suit(colour: &str, accent: &str) -> bool {
    let light = |c: &str| {
        let v = u32::from_str_radix(tone(c).0.trim_start_matches('#'), 16).unwrap_or(0);
        let part = |shift: u32| {
            let x = ((v >> shift) & 255) as f32 / 255.;
            if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0) + 0.05
    };
    let (a, b) = (light(colour), light(accent));
    a.max(b) / a.min(b) >= 1.6
}

/// A five-pointed star as a path.
fn star(cx: f32, cy: f32, r: f32) -> String {
    let points: Vec<String> = (0..10)
        .map(|i| {
            let r = if i % 2 == 0 { r } else { r * 0.382 };
            let a = std::f32::consts::PI * i as f32 / 5.;
            format!("{:.2} {:.2}", cx + r * a.sin(), cy - r * a.cos())
        })
        .collect();
    format!("M{}Z", points.join("L"))
}

/// A country's flag (`flag-sy`), cut to the frame and a little smaller than
/// it: the crest's colour is the rim. Syria's is drawn here (green, white,
/// black, three red stars); the others are the app's flag pictures (Twemoji).
fn flag_svg(symbol: &str, shape: &(&str, &str, f32, f32)) -> Option<String> {
    let (_, _, code, _, fill, _) = places::COUNTRIES.iter().find(|c| c.0 == symbol)?;
    let (name, outline, ..) = *shape;
    let art = if *code == "sy" {
        let stars: String = [18., 32., 46.]
            .iter()
            .map(|x| star(*x, 32.4, 6.4))
            .collect();
        format!(
            r##"<path d="M0 0H64V64H0Z" fill="#ffffff"/><path d="M0 0H64V22H0Z" fill="#007a3d"/><path d="M0 42H64V64H0Z" fill="#0b0c10"/><path d="{stars}" fill="#ce1126"/>"##
        )
    } else {
        let key: Vec<String> = code
            .bytes()
            .map(|b| format!("{:x}", 0x1f1e6 + (b - b'a') as u32))
            .collect();
        let svg = crate::ui::flag_emoji::svg(&key.join("-"))?;
        let inner = svg.get(svg.find('>')? + 1..svg.rfind("</svg>")?)?;
        // the picture is 36 x 26 at y 5; `c` keeps its middle, `l` its left
        // side, `f` all of it (stripes), `m` nearly all
        let (sx, x) = match (*code, *fill) {
            ("be", _) => (64. / 30., 3.),
            (_, 'c') => (64. / 26., 5.),
            (_, 'l') => (64. / 26., 0.4),
            (_, 'f') => (64. / 36., 0.),
            _ => (2., 2.),
        };
        let sy = 64. / 26.;
        format!(
            r#"<g transform="translate({} {}) scale({sx} {sy})">{inner}</g>"#,
            -x * sx,
            -5. * sy
        )
    };
    Some(format!(
        r##"<defs><clipPath id="f-{name}"><path d="{outline}"/></clipPath></defs><g transform="translate(3.2 3.2) scale(.9)"><g clip-path="url(#f-{name})">{art}</g></g>"##
    ))
}

/// The SVG of a crest on the 64 grid (`TeamCrest` with `crestOf`).
fn crest_svg(c: &Crest, size: f32) -> String {
    let shape = shapes()
        .find(|s| s.0 == c.shape)
        .unwrap_or(&data::SHAPE_PATHS[0]);
    let colour = if data::COLOURS.contains(&c.colour.as_str()) {
        c.colour.as_str()
    } else {
        data::COLOURS[0]
    };
    let accent = c.accent.as_deref().filter(|a| data::COLOURS.contains(a));
    let (frame, ink) = tone(colour);
    let glyph = match accent {
        Some(a) if a != colour => tone(a).0,
        _ => ink,
    };
    let (_, outline, y, scale) = *shape;
    let s = size; // GPUI draws an SVG picture at 2x its own size already
    let mut o = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{s}" height="{s}" viewBox="0 0 64 64"><path d="{outline}" fill="{frame}"/>"#
    );
    if matches!(colour, "obsidian" | "night") {
        // a fine edge, so a dark frame is not lost on a dark page
        o.push_str(&format!(r##"<path d="{outline}" fill="none" stroke="#ffffff" stroke-opacity=".2" stroke-width="1.2"/>"##));
    }
    match shape.0 {
        _ if c.symbol.starts_with("flag-") => {}
        "roundel" => o.push_str(&format!(
            r#"<circle cx="32" cy="32" r="25.5" fill="none" stroke="{glyph}" stroke-width="2.4"/>"#
        )),
        "royal" => {
            for (i, x) in [15.5, 32., 48.5].iter().enumerate() {
                let cy = if i == 1 { 6.5 } else { 8.6 };
                o.push_str(&format!(
                    r#"<circle cx="{x}" cy="{cy}" r="1.7" fill="{glyph}"/>"#
                ));
            }
        }
        "chevron" => o.push_str(&format!(
            r#"<path d="M7 44.6 32 61.5 57 44.6v-3.6L32 57.9 7 41z" fill="{glyph}"/>"#
        )),
        _ => {}
    }
    // a cross shape becomes the starling here: the shield would sit in a shield
    let symbol = if CROSS_SYMBOLS.contains(&c.symbol.as_str()) {
        "starling"
    } else {
        c.symbol.as_str()
    };
    let placed = place_of(symbol, shape.0);
    if let Some(flag) = flag_svg(symbol, shape) {
        o.push_str(&flag);
    } else if let (Some((_, d)), Some((k, x, y))) =
        (marks::WORDS.iter().find(|m| m.0 == symbol), placed)
    {
        o.push_str(&format!(
            r#"<path transform="translate({x} {y}) scale({k})" d="{d}" fill="{glyph}"/>"#
        ));
    } else if let (Some(letters), Some((k, x, y))) = (lettered(symbol, glyph), placed) {
        o.push_str(&format!(
            r#"<g transform="translate({x} {y}) scale({k})">{letters}</g>"#
        ));
    } else if let (Some((_, pieces)), Some((k, x, y))) =
        (marks::SYMBOLS.iter().find(|m| m.0 == symbol), placed)
    {
        o.push_str(&format!(r#"<g transform="translate({x} {y}) scale({k})">"#));
        for (cut, d) in *pieces {
            if *cut {
                o.push_str(&format!(r#"<path d="{d}" fill="{frame}"/>"#));
            } else {
                // the gap round a piece, then the piece
                o.push_str(&format!(
                    r#"<path d="{d}" fill="{frame}" stroke="{frame}" stroke-width="{}" stroke-linejoin="round"/><path d="{d}" fill="{glyph}"/>"#,
                    marks::GAP
                ));
            }
        }
        o.push_str("</g>");
    } else if let Some(e) = data::EMBLEMS.iter().find(|e| e.0 == symbol) {
        let k = 0.9 * scale;
        let (k, x, y) = placed.unwrap_or((k, 32. - 24. * k, y - 24. * k));
        o.push_str(&format!(r#"<g transform="translate({x} {y}) scale({k})">"#));
        for (d, w) in e.4 {
            o.push_str(&format!(
                r#"<path d="{d}" fill="none" stroke="{glyph}" stroke-width="{w}" stroke-linecap="round" stroke-linejoin="round"/>"#
            ));
        }
        o.push_str(&format!(r#"<path d="{}" fill="{glyph}"/>"#, e.1));
        if !e.2.is_empty() {
            o.push_str(&format!(r#"<path d="{}" fill="{frame}"/>"#, e.2));
        }
        for (d, w) in e.5 {
            o.push_str(&format!(
                r#"<path d="{d}" fill="none" stroke="{frame}" stroke-width="{w}" stroke-linecap="round" stroke-linejoin="round"/>"#
            ));
        }
        if !e.3.is_empty() {
            o.push_str(&format!(r#"<path d="{}" fill="{glyph}"/>"#, e.3));
        }
        o.push_str("</g>");
    } else {
        let name = badge_of(symbol);
        let b = data::BADGES
            .iter()
            .find(|b| b.0 == name)
            .unwrap_or(&data::BADGES[0]);
        let k = 1.18 * scale;
        o.push_str(&format!(
            r#"<g transform="translate({} {}) scale({k})" fill="{glyph}"><path d="{}" fill-rule="evenodd"/>"#,
            32. - 12. * k,
            y - 12. * k,
            b.1
        ));
        if !b.2.is_empty() {
            o.push_str(&format!(
                r#"<path d="{}" fill="none" stroke="{frame}" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#,
                b.2
            ));
        }
        if !b.3.is_empty() {
            o.push_str(&format!(
                r#"<path d="{}" fill="none" stroke="{glyph}" stroke-width="1.8" stroke-linecap="round"/>"#,
                b.3
            ));
        }
        o.push_str("</g>");
    }
    o.push_str("</svg>");
    o
}

/// A badge symbol alone (`TeamBadge`), in `color`, on the 24 grid.
#[allow(dead_code)] // the picker draws every symbol in its frame
fn badge_svg(name: &str, size: f32, color: &str) -> String {
    let b = data::BADGES
        .iter()
        .find(|b| b.0 == badge_of(drawn_symbol(name)))
        .unwrap_or(&data::BADGES[0]);
    let s = size; // GPUI draws an SVG picture at 2x its own size already
    let mut o = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{s}" height="{s}" viewBox="0 0 24 24" fill="{color}"><path d="{}" fill-rule="evenodd"/>"#,
        b.1
    );
    if !b.2.is_empty() {
        o.push_str(&format!(
            r#"<path d="{}" fill="none" stroke="rgba(0,0,0,0.35)" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/>"#,
            b.2
        ));
    }
    if !b.3.is_empty() {
        o.push_str(&format!(
            r#"<path d="{}" fill="none" stroke="{color}" stroke-width="2" stroke-linecap="round"/>"#,
            b.3
        ));
    }
    o.push_str("</svg>");
    o
}

thread_local! {
    static CACHE: RefCell<HashMap<String, Arc<Image>>> = RefCell::new(HashMap::new());
}

fn cached(key: String, make: impl FnOnce() -> String) -> Arc<Image> {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 600 {
            c.clear();
        }
        c.entry(key)
            .or_insert_with(|| Arc::new(Image::from_bytes(ImageFormat::Svg, make().into_bytes())))
            .clone()
    })
}

/// `TeamCrest`, `size` px.
pub fn crest(c: &Crest, size: f32) -> gpui::Img {
    let key = format!(
        "crest|{}|{}|{}|{:?}|{size}",
        c.shape, c.symbol, c.colour, c.accent
    );
    img(cached(key, || crest_svg(c, size)))
        .size(px(size))
        .flex_none()
}

/// `TeamBadge`, `size` px, in `color` (`#rrggbb`).
#[allow(dead_code)] // the picker draws every symbol in its frame
pub fn badge(name: &str, size: f32, color: &str) -> gpui::Img {
    let key = format!("badge|{name}|{size}|{color}");
    img(cached(key, || badge_svg(name, size, color)))
        .size(px(size))
        .flex_none()
}

// ------------------------------------------------------------ limits

/// `TeamLimits`
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    pub members: i64,
    pub cocaptains: i64,
    pub questions: i64,
    pub banner: bool,
    pub tag_colour: bool,
    pub animated_logo: bool,
    pub featured: bool,
}

/// `teamLevelLimits` (every look from the one team level, 2 Wings)
pub fn level_limits(level: i64) -> Limits {
    let at = level >= 1;
    Limits {
        members: if at { 50 } else { 10 },
        cocaptains: if at { 5 } else { 1 },
        questions: if at { 3 } else { 1 },
        banner: at,
        tag_colour: at,
        animated_logo: at,
        featured: at,
    }
}

/// `TOP_TEAM_LIMITS`
pub fn top_limits() -> Limits {
    level_limits(1)
}

/// `readTeamLimits`: the server's `{ team_members: …, team_banner: … }` over `base`.
pub fn read_limits(raw: Option<&Value>, mut base: Limits) -> Limits {
    let Some(raw) = raw.filter(|r| r.is_object()) else {
        return base;
    };
    let num = |k: &str| raw.get(k).and_then(|v| v.as_i64());
    let flag = |k: &str| raw.get(k).and_then(|v| v.as_bool());
    if let Some(v) = num("team_members").or_else(|| num("members")) {
        base.members = v;
    }
    if let Some(v) = num("team_cocaptains").or_else(|| num("cocaptains")) {
        base.cocaptains = v;
    }
    if let Some(v) = num("team_questions").or_else(|| num("questions")) {
        base.questions = v;
    }
    let banner = flag("team_banner").or_else(|| flag("banner"));
    if let Some(v) = banner {
        base.banner = v;
    }
    match flag("team_tag_colour").or_else(|| flag("tag_colour")) {
        Some(v) => base.tag_colour = v,
        None => {
            if let Some(v) = banner {
                base.tag_colour = v;
            }
        }
    }
    if let Some(v) = flag("team_animated_logo").or_else(|| flag("animated_logo")) {
        base.animated_logo = v;
    }
    if let Some(v) = flag("team_featured").or_else(|| flag("featured")) {
        base.featured = v;
    }
    base
}

/// `teamLevelOf`
pub fn level_of(team: &Value) -> Option<i64> {
    team.get("level").and_then(|l| l.as_i64()).or_else(|| {
        team.get("perks")
            .and_then(|p| p.get("level"))
            .and_then(|l| l.as_i64())
    })
}

/// `teamLimits`: what the server sent, else the defaults of its level.
pub fn limits_of(team: &Value) -> Limits {
    let perks = team.get("perks");
    let legacy_plus = perks
        .and_then(|p| p.get("plus"))
        .and_then(|v| v.as_bool())
        .or_else(|| team.get("plus").and_then(|v| v.as_bool()))
        .unwrap_or(false);
    let base = match level_of(team) {
        Some(level) => level_limits(level),
        None if legacy_plus => top_limits(),
        None => Limits {
            banner: true,
            tag_colour: true,
            ..level_limits(0)
        },
    };
    let nested = perks.map(|p| p.get("limits").filter(|l| l.is_object()).unwrap_or(p));
    let with_perks = read_limits(nested, base);
    read_limits(team.get("limits"), with_perks)
}

// ------------------------------------------------------------- looks

/// `TEAM_TONES` by the id's hash, or the tag colour while allowed (`teamColour`).
pub fn team_colour(team: &Value, colour_allowed: bool) -> Hsla {
    if colour_allowed
        && let Some(c) = kit::js(team, "tag_colour").filter(|c| {
            c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit())
        })
    {
        return hex_colour(c);
    }
    let key = kit::js(team, "_id")
        .filter(|i| !i.is_empty())
        .or_else(|| kit::js(team, "name"))
        .unwrap_or("");
    let mut h: u32 = 0;
    for ch in key.chars() {
        h = h.wrapping_mul(31).wrapping_add(ch as u32);
    }
    hex_colour(data::TEAM_TONES[(h as usize) % data::TEAM_TONES.len()])
}

/// A team's logo or banner address (`teamFileUrl`): an id or a file object.
pub fn team_file(s: &AppState, team: &Value, key: &str, bucket: &str) -> Option<String> {
    team.get(key)
        .filter(|v| !v.is_null())
        .and_then(|f| kit::file_url_of(s, f, bucket))
}

/// Whether a team is drawn by its crest (no logo, a crest): the crest is
/// its own shape, so it stands bare, without the frame a logo sits in.
pub fn draws_crest(s: &AppState, team: &Value) -> bool {
    team_file(s, team, "logo", "icons").is_none()
        && team.get("crest").and_then(Crest::from_value).is_some()
}

/// The team's picture over a banner's edge (`LogoRing` / `CardLogo`): a
/// logo or monogram in a rounded frame of `frame` colour (4 px around it);
/// a crest bare and as large as the frame would be, so it shows at its
/// full size and no frame corner peeks out behind its shape.
/// `hover`: the group name and frame colour of a card that lights up.
pub fn team_logo_over_banner(
    s: &AppState,
    team: &Value,
    size: f32,
    radius: f32,
    frame: Hsla,
    hover: Option<(&'static str, Hsla)>,
    colour_allowed: Option<bool>,
) -> AnyElement {
    if draws_crest(s, team) {
        return div()
            .flex_none()
            .child(team_avatar(s, team, size + 8., colour_allowed))
            .into_any_element();
    }
    let ring = div().flex_none().p(px(4.)).rounded(px(radius)).bg(frame);
    let ring = match hover {
        Some((group, lit)) => ring.group_hover(group, move |d| d.bg(lit)),
        None => ring,
    };
    ring.child(team_avatar(s, team, size, colour_allowed))
        .into_any_element()
}

/// Rounds a box's corners over what its children paint (GPUI clips
/// children square): a ring of the `outside` colour covers the corners
/// outside the rounding, and the box's border is drawn again on top.
/// `hover`: the group name and border colour of a box that lights up.
/// Put it last in a `relative` box with `overflow_hidden`.
pub fn corner_mask(
    radius: f32,
    outside: Hsla,
    border: Hsla,
    hover: Option<(&'static str, Hsla)>,
) -> AnyElement {
    const RING: f32 = 16.;
    let inner = (radius - 1.).max(0.);
    let line = div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .bottom_0()
        .rounded(px(radius))
        .border_1()
        .border_color(border);
    let line = match hover {
        Some((group, lit)) => line.group_hover(group, move |d| d.border_color(lit)),
        None => line,
    };
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .bottom_0()
        .child(
            div()
                .absolute()
                .top(px(1. - RING))
                .left(px(1. - RING))
                .right(px(1. - RING))
                .bottom(px(1. - RING))
                .rounded(px(inner + RING))
                .border(px(RING))
                .border_color(outside),
        )
        .child(line)
        .into_any_element()
}

/// `TeamAvatar`: the logo; else its crest; else the monogram on the team colour.
pub fn team_avatar(
    s: &AppState,
    team: &Value,
    size: f32,
    colour_allowed: Option<bool>,
) -> AnyElement {
    let name = kit::js(team, "name").unwrap_or("?");
    if let Some(url) = team_file(s, team, "logo", "icons") {
        return crate::ui::frame::square_avatar(Some(url), name, size);
    }
    if let Some(c) = team.get("crest").and_then(Crest::from_value) {
        return crest(&c, size).into_any_element();
    }
    let allowed = colour_allowed.unwrap_or_else(|| limits_of(team).tag_colour);
    let letters = {
        let l = crate::ui::frame::initials(name.trim()).to_uppercase();
        if l.is_empty() { "?".to_owned() } else { l }
    };
    let font = (size
        * if letters.chars().filter(|c| *c != '\u{200C}').count() > 1 {
            0.36
        } else {
            0.44
        })
    .round();
    div()
        .size(px(size))
        .flex_none()
        .rounded(px(8. * size / 32.))
        .overflow_hidden()
        .bg(team_colour(team, allowed))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(font))
        .line_height(px(font))
        .font_weight(gpui::FontWeight::EXTRA_BOLD)
        .text_color(gpui::white())
        .child(letters)
        .into_any_element()
}

/// `TeamArt`: the uploaded banner or, without one, the drawn one: a
/// two-stop gradient from the team colour with a fine grid of dots. Fills
/// its (relative) parent.
pub fn team_art(team: &Value, banner: Option<String>, colour_allowed: Option<bool>) -> AnyElement {
    let allowed = colour_allowed.unwrap_or_else(|| limits_of(team).tag_colour);
    let colour = team_colour(team, allowed);
    let deep = {
        let mut d = colour;
        d.l *= 0.55;
        d
    };
    let angle = if crate::ui::is_rtl() { 225. } else { 135. };
    let dots = cached("team-art-dots".into(), || {
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="2400" height="480" viewBox="0 0 2400 480"><defs><pattern id="d" width="12" height="12" patternUnits="userSpaceOnUse"><circle cx="6" cy="6" r="1.2" fill="#ffffff" fill-opacity="0.06"/></pattern></defs><rect width="2400" height="480" fill="url(#d)"/></svg>"##.to_owned()
    });
    let mut frame = div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .overflow_hidden()
        .bg(colour);
    match banner {
        Some(url) => frame = frame.child(img(url).size_full().object_fit(ObjectFit::Cover)),
        None => {
            frame = frame
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .bg(linear_gradient(
                            angle,
                            linear_color_stop(colour, 0.),
                            linear_color_stop(deep, 1.),
                        )),
                )
                .child(
                    img(dots)
                        .absolute()
                        .top_0()
                        .left_0()
                        .w(px(2400.))
                        .h(px(480.)),
                )
        }
    }
    frame.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crest_falls_back_to_known_parts() {
        let c = Crest {
            shape: "nope".into(),
            symbol: "nope".into(),
            colour: "nope".into(),
            accent: Some("nope".into()),
        };
        let svg = crest_svg(&c, 32.);
        assert!(svg.contains("#d81b60"));
        assert!(svg.starts_with("<svg"));
    }

    #[test]
    fn cross_symbols_are_never_drawn() {
        let shield = |symbol: &str| Crest {
            shape: "blade".into(),
            symbol: symbol.into(),
            colour: "raspberry".into(),
            accent: None,
        };
        let plain = crest_svg(&shield("starling"), 32.);
        for symbol in CROSS_SYMBOLS {
            assert_eq!(crest_svg(&shield(symbol), 32.), plain, "{symbol} is drawn");
            assert_eq!(
                badge_svg(symbol, 20., "#ffffff"),
                badge_svg("shield", 20., "#ffffff"),
                "{symbol} badge"
            );
        }
        let swords = data::EMBLEMS
            .iter()
            .find(|e| e.0 == "crossed-swords")
            .unwrap()
            .1;
        assert!(!crest_svg(&shield("crossed-swords"), 32.).contains(swords));
        // other emblems keep their own art
        assert_ne!(crest_svg(&shield("headset"), 32.), plain);
        assert_eq!(drawn_symbol("wolf-head"), "wolf-head");
    }

    /// The core's lists (what the server takes) and the art go together.
    #[test]
    fn every_symbol_and_frame_has_its_art() {
        use zrzur_logic::client::teams as lists;
        let new = || {
            marks::SYMBOLS
                .iter()
                .map(|m| m.0)
                .chain(marks::WORDS.iter().map(|m| m.0))
                .chain(places::COUNTRIES.iter().map(|c| c.0))
        };
        let drawn = |s: &str| new().any(|m| m == s) || data::EMBLEMS.iter().any(|e| e.0 == s);
        for symbol in lists::team_crest_figures() {
            assert!(drawn(symbol), "{symbol} has no art");
        }
        for symbol in new() {
            assert!(
                lists::team_crest_figures().any(|f| f == symbol),
                "{symbol} is not in the core's list"
            );
            assert!(!CROSS_SYMBOLS.contains(&symbol));
        }
        let frames: Vec<_> = shapes().map(|s| s.0).collect();
        assert_eq!(frames, lists::TEAM_CREST_SHAPES);
        assert_eq!(frames, marks::FRAMES);
        for symbol in new().filter(|s| !s.starts_with("flag-")) {
            assert!(
                frames.iter().all(|f| place_of(symbol, f).is_some()),
                "{symbol} has no place"
            );
        }
        for (symbol, small) in marks::TOO_SMALL {
            assert!(
                small.iter().all(|f| frames.contains(f)) && small.len() * 2 < frames.len(),
                "{symbol}"
            );
            assert!(suits(symbol, "heater") && !suits(symbol, small[0]));
        }
    }

    #[test]
    fn a_name_has_its_writings() {
        assert_eq!(
            places::WRITINGS,
            zrzur_logic::client::teams::TEAM_CREST_WRITINGS
        );
        assert!(marks::LETTERED.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(marks::LETTERS.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(
            marks::KERNS
                .windows(2)
                .all(|w| (w[0].0, w[0].1) < (w[1].0, w[1].1))
        );
        for (base, all) in places::SPELLED {
            assert!(
                marks::WORDS.iter().any(|w| w.0 == *base) && !all[0].is_empty(),
                "{base}"
            );
            for symbol in all.iter().filter(|s| !s.is_empty()) {
                assert_eq!(base_of(symbol), *base);
                assert!(
                    marks::FRAMES.iter().all(|f| place_of(symbol, f).is_some()),
                    "{symbol} has no place"
                );
                assert!(
                    symbol == base || lettered(symbol, "#fff").is_some_and(|s| s.contains("<path")),
                    "{symbol} is not drawn"
                );
            }
        }
        for (_, lines) in marks::LETTERED {
            for (text, ..) in *lines {
                assert!(
                    text.chars()
                        .all(|c| marks::LETTERS.iter().any(|l| l.0 == c)),
                    "{text}"
                );
            }
        }
        assert_eq!(spelled("name-de", "de"), "name-de.de");
        assert_eq!(spelled("name-de.ru", "own"), "name-de.de");
        assert_eq!(spelled("name-de.ru", "ar"), "name-de");
        // written the same in both: one drawing
        assert_eq!(spelled("name-ao", "de"), "name-ao.en");
        // the own language of Syria is Arabic; Japan's is not drawn
        assert_eq!(spelled("name-sy", "own"), "name-sy");
        assert_eq!(spelled("name-jp", "own"), "name-jp.en");
        assert_eq!(spelled("starling", "de"), "starling");
        assert_eq!(
            (
                writing_of("name-de"),
                writing_of("name-de.fr"),
                writing_of("flag-de")
            ),
            (Some("ar"), Some("fr"), None)
        );
    }

    #[test]
    fn a_second_colour_can_be_seen() {
        assert!(!colours_suit("obsidian", "night") && !colours_suit("crimson", "raspberry"));
        assert!(colours_suit("obsidian", "gold") && colours_suit("night", "silver"));
        for c in data::COLOURS {
            assert!(!colours_suit(c, c));
            assert!(
                data::COLOURS.iter().filter(|a| colours_suit(c, a)).count() >= 6,
                "{c}"
            );
        }
    }

    #[test]
    fn every_flag_is_cut_to_its_frame() {
        for (flag, name, code, ..) in places::COUNTRIES {
            assert!(flag.ends_with(code) && name.ends_with(code));
            let c = Crest {
                shape: "heater".into(),
                symbol: (*flag).into(),
                ..Crest::default_new()
            };
            let svg = crest_svg(&c, 48.);
            assert!(
                svg.contains("clip-path") && svg.len() > 600,
                "{flag} has no picture"
            );
        }
        let c = Crest {
            symbol: "flag-sy".into(),
            ..Crest::default_new()
        };
        assert!(crest_svg(&c, 48.).contains("#ce1126"));
    }

    #[test]
    fn limits_follow_the_level() {
        let t = serde_json::json!({ "level": 1 });
        assert_eq!(limits_of(&t).members, 50);
        let t = serde_json::json!({ "level": 0, "limits": { "members": 12 } });
        assert_eq!(limits_of(&t).members, 12);
    }
}
