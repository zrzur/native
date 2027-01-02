//! A display name in the person's own style (`nameStyle` in the web's
//! `features/profiles/userStyle.ts`): their font, their colours (one, a
//! gradient, or a spectrum that runs round), and an effect.
//!
//! GPUI text has no gradient fill, shadow or stroke, so this element shapes
//! the name itself and paints it:
//! - colours: one colour per letter, sampled from the web's gradient at the
//!   letter's middle;
//! - edge: eight copies in the ring colour under the letters (the web's
//!   eight `text-shadow` offsets);
//! - halo: copies in two rings at 1–2 px with falling alpha (the web blurs
//!   6 px and 14 px);
//! - lifted: two dark copies 1 and 2 px down and a faint shade under them;
//! - sheen: the bright band of the web's `z-name-sheen` passing over the
//!   letters, and the spectrum's `z-name-flow`, only where motion is asked
//!   for (a profile, the editor) and Animations are on; lists stay still.
//!
//! Fonts: the web's open fonts are bundled cut down (assets/fonts/names,
//! OFL) and handed to the text system the first time a name uses one;
//! letters a font does not have (Arabic in most, CJK in all) are drawn in
//! Zrzur Sans, as the web falls back to IBM Plex Sans Arabic. GPUI keeps
//! shaped lines in its line layout cache from frame to frame.
//!
//! One helper for chat author names, the profile card and full profile, and
//! the profile editor.

use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::Mutex;
use std::time::Instant;

use gpui::{
    App, Bounds, Element, ElementId, FontWeight, GlobalElementId, Hsla, InspectorElementId,
    LayoutId, Pixels, SharedString, Style, TextAlign, TextRun, Window, point, px, relative,
};
use serde_json::Value;

/// One choosable font: its id, the family it is drawn in, its weight, the
/// file to load (bundled ones), whether its letters are upper case and the
/// letter spacing in em, and the scripts it has
pub struct NameFont {
    pub id: &'static str,
    pub family: &'static str,
    pub weight: u16,
    file: Option<&'static [u8]>,
    upper: bool,
    spacing: f32,
    cyrillic: bool,
    arabic: bool,
}

const UI: &str = crate::theme::UI_FONT;

macro_rules! file {
    ($name:literal) => {
        Some(
            include_bytes!(concat!("../../../assets/fonts/names/name-", $name, ".ttf"))
                as &'static [u8],
        )
    };
}

/// `NAME_FONTS`
pub const FONTS: &[NameFont] = &[
    NameFont {
        id: "bold",
        family: UI,
        weight: 800,
        file: None,
        upper: false,
        spacing: 0.,
        cyrillic: true,
        arabic: true,
    },
    NameFont {
        id: "serif",
        family: "Georgia",
        weight: 700,
        file: None,
        upper: false,
        spacing: 0.,
        cyrillic: true,
        arabic: false,
    },
    NameFont {
        id: "mono",
        family: "Zrzur Name Mono",
        weight: 700,
        file: file!("mono"),
        upper: false,
        spacing: 0.,
        cyrillic: true,
        arabic: false,
    },
    NameFont {
        id: "script",
        family: "Segoe Script",
        weight: 700,
        file: None,
        upper: false,
        spacing: 0.,
        cyrillic: true,
        arabic: false,
    },
    NameFont {
        id: "pixel",
        family: "Courier New",
        weight: 800,
        file: None,
        upper: true,
        spacing: 0.08,
        cyrillic: true,
        arabic: false,
    },
    NameFont {
        id: "wide",
        family: UI,
        weight: 800,
        file: None,
        upper: true,
        spacing: 0.14,
        cyrillic: true,
        arabic: true,
    },
    NameFont {
        id: "rounded",
        family: "Zrzur Name Rounded",
        weight: 800,
        file: file!("rounded"),
        upper: false,
        spacing: 0.,
        cyrillic: true,
        arabic: false,
    },
    NameFont {
        id: "geo",
        family: "Zrzur Name Geo",
        weight: 700,
        file: file!("geo"),
        upper: false,
        spacing: 0.,
        cyrillic: false,
        arabic: false,
    },
    NameFont {
        id: "modern",
        family: "Zrzur Name Modern",
        weight: 700,
        file: file!("modern"),
        upper: false,
        spacing: 0.,
        cyrillic: false,
        arabic: false,
    },
    NameFont {
        id: "elegant",
        family: "Zrzur Name Elegant",
        weight: 700,
        file: file!("elegant"),
        upper: false,
        spacing: 0.02,
        cyrillic: true,
        arabic: false,
    },
    NameFont {
        id: "strong",
        family: "Zrzur Name Strong",
        weight: 800,
        file: file!("strong"),
        upper: false,
        spacing: 0.,
        cyrillic: true,
        arabic: false,
    },
    NameFont {
        id: "clear",
        family: "Zrzur Name Clear",
        weight: 700,
        file: file!("clear"),
        upper: false,
        spacing: 0.,
        cyrillic: false,
        arabic: false,
    },
    NameFont {
        id: "soft",
        family: "Zrzur Name Soft",
        weight: 700,
        file: file!("soft"),
        upper: false,
        spacing: 0.,
        cyrillic: true,
        arabic: true,
    },
    NameFont {
        id: "slab",
        family: "Zrzur Name Slab",
        weight: 700,
        file: file!("slab"),
        upper: false,
        spacing: 0.,
        cyrillic: true,
        arabic: false,
    },
    NameFont {
        id: "classic",
        family: "Zrzur Name Classic",
        weight: 700,
        file: file!("classic"),
        upper: false,
        spacing: 0.,
        cyrillic: true,
        arabic: false,
    },
    NameFont {
        id: "comic",
        family: "Zrzur Name Comic",
        weight: 700,
        file: file!("comic"),
        upper: false,
        spacing: 0.,
        cyrillic: false,
        arabic: false,
    },
    NameFont {
        id: "typewriter",
        family: "Zrzur Name Typewriter",
        weight: 700,
        file: file!("typewriter"),
        upper: false,
        spacing: 0.,
        cyrillic: false,
        arabic: false,
    },
    NameFont {
        id: "code",
        family: "Zrzur Name Code",
        weight: 700,
        file: file!("code"),
        upper: false,
        spacing: 0.,
        cyrillic: true,
        arabic: false,
    },
    NameFont {
        id: "kufi",
        family: "Zrzur Name Kufi",
        weight: 700,
        file: file!("kufi"),
        upper: false,
        spacing: 0.,
        cyrillic: false,
        arabic: true,
    },
];

pub fn font(id: &str) -> Option<&'static NameFont> {
    FONTS.iter().find(|f| f.id == id)
}

static LOADED: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);

/// Hands a bundled font to the text system the first time it is used
fn ensure(f: &'static NameFont, cx: &App) {
    let Some(bytes) = f.file else { return };
    let mut loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    let set = loaded.get_or_insert_with(HashSet::new);
    if set.insert(f.id)
        && let Err(e) = cx.text_system().add_fonts(vec![Cow::Borrowed(bytes)])
    {
        log::warn!("name font {}: {e}", f.id);
    }
}

/// The bundled name fonts loaded so far (for the RAM check)
pub fn loaded_count() -> usize {
    LOADED
        .lock()
        .map(|l| l.as_ref().map_or(0, |s| s.len()))
        .unwrap_or(0)
}

/// Whether the font has this letter; else Zrzur Sans draws it
fn covers(f: &NameFont, c: char) -> bool {
    let u = c as u32;
    match u {
        0x0000..=0x024F | 0x1E00..=0x1EFF | 0x2000..=0x206F | 0x20A0..=0x20BF | 0x2100..=0x214F => {
            true
        }
        0x0400..=0x04FF => f.cyrillic,
        0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => {
            f.arabic
        }
        _ => f.family == UI,
    }
}

fn is_rtl_char(c: char) -> bool {
    matches!(c as u32, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF)
}

// ---------------------------------------------------------------- the look

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Effect {
    Halo,
    Edge,
    Lifted,
    Sheen,
}

/// How a name is drawn
#[derive(Clone, Default)]
pub struct NameLook {
    pub font: Option<&'static NameFont>,
    /// their own colours (up to five), or none
    pub inks: Vec<Hsla>,
    pub effect: Option<Effect>,
    /// the inks are a role's gradient: left to right, still
    pub linear: bool,
}

use crate::theme::tokens::parse_hex as hex; // (lane infra) `#rrggbb`

fn effect_of(e: Option<&str>) -> Option<Effect> {
    match e? {
        "halo" => Some(Effect::Halo),
        "edge" => Some(Effect::Edge),
        "lifted" => Some(Effect::Lifted),
        "sheen" => Some(Effect::Sheen),
        _ => None,
    }
}

static SHOWN: Mutex<bool> = Mutex::new(false);

/// "Show name styles" (Accessibility): off draws every name plain
pub fn shown() -> bool {
    // (lane toggles) the saved choice (`appearance:name_styles`) at first use
    static LOADED: std::sync::Once = std::sync::Once::new();
    LOADED.call_once(|| set_shown(crate::logic::stores().lock().settings.name_styles));
    // Zrzur Voice is plain, whatever the choice (Maher 2026-12-23)
    SHOWN.lock().map(|s| *s).unwrap_or(false) && !crate::ui::voice_mode::on()
}

pub fn set_shown(on: bool) {
    if let Ok(mut s) = SHOWN.lock() {
        *s = on;
    }
}

impl NameLook {
    /// From a user's style; `own_colour: false` keeps someone else's colour
    /// (a server role), the font and effect stay
    pub fn of(style: Option<&zrzur_core::models::UserStyle>, own_colour: bool) -> Self {
        let Some(style) = style.filter(|_| shown()) else {
            return Self::default();
        };
        NameLook {
            font: style.name_font.as_deref().and_then(font),
            inks: if own_colour {
                style
                    .name_colour
                    .iter()
                    .filter_map(|c| hex(c))
                    .take(5)
                    .collect()
            } else {
                vec![]
            },
            effect: effect_of(style.name_effect.as_deref()),
            linear: false,
        }
        .readable()
    }

    /// From a style being edited (JSON), always drawn (`always: true`)
    pub fn of_value(style: &Value) -> Self {
        let inks = style
            .get("name_colour")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .filter_map(hex)
                    .take(5)
                    .collect()
            })
            .unwrap_or_default();
        NameLook {
            font: style
                .get("name_font")
                .and_then(Value::as_str)
                .and_then(font),
            inks,
            effect: effect_of(style.get("name_effect").and_then(Value::as_str)),
            linear: false,
        }
    }

    pub fn with_font(mut self, id: &str) -> Self {
        self.font = font(id);
        self
    }

    pub fn with_effect(mut self, e: Option<&str>) -> Self {
        self.effect = effect_of(e);
        self
    }

    /// A gradient role colour when the person has no colour of their own
    /// (theirs wins, as with a plain role colour)
    pub fn with_role_inks(mut self, inks: &[Hsla]) -> Self {
        if self.inks.is_empty() && inks.len() >= 2 {
            self.inks = inks.to_vec();
            self.linear = true;
        }
        self
    }

    /// Colours that would be lost on the page moved until they read there; an
    /// outlined name (`edge`) reads by its ring and stays as chosen
    fn readable(mut self) -> Self {
        if self.effect != Some(Effect::Edge) {
            for ink in &mut self.inks {
                *ink = super::tone::on_page(*ink);
            }
        }
        self
    }

    /// Nothing chosen: no font, colour or effect
    pub fn is_plain(&self) -> bool {
        self.font.is_none() && self.inks.is_empty() && self.effect.is_none()
    }

    /// On a dark plate over a picture, whatever the theme
    pub fn on_plate(mut self) -> Self {
        if self.effect != Some(Effect::Edge) {
            for ink in &mut self.inks {
                *ink = super::tone::on_plate(*ink);
            }
        }
        self
    }

    pub fn has_own_colour(&self) -> bool {
        !self.inks.is_empty()
    }
}

// ------------------------------------------------- in a server (proposal 0052)

use zrzur_logic::text::role_name_style::{self as rule, NameParts, RoleEntry};

/// A person's own name style as the rule reads it
fn own_parts(style: &zrzur_core::models::UserStyle) -> NameParts {
    NameParts {
        font: style
            .name_font
            .clone()
            .filter(|f| !f.is_empty() && f != "default"),
        colours: style
            .name_colour
            .iter()
            .filter(|c| hex(c).is_some())
            .take(rule::MAX_COLOURS)
            .cloned()
            .collect(),
        effect: style.name_effect.clone().filter(|e| !e.is_empty()),
    }
}

impl NameLook {
    /// A rule's answer as a look. With "Show name styles" off nothing chosen
    /// is drawn; a gradient role colour still runs across the name (the
    /// server's, not a name style).
    pub fn of_resolved(r: &rule::Resolved) -> Self {
        let role_inks: Vec<Hsla> = r
            .role_colour
            .as_deref()
            .map(crate::ui::chat::css_colours)
            .unwrap_or_default();
        if !shown() {
            return NameLook::default().with_role_inks(&role_inks);
        }
        NameLook {
            font: r.font.as_deref().and_then(font),
            inks: r
                .colours
                .iter()
                .filter_map(|c| hex(c))
                .take(rule::MAX_COLOURS)
                .collect(),
            effect: effect_of(r.effect.as_deref()),
            linear: false,
        }
        .readable()
        .with_role_inks(&role_inks)
    }
}

/// A member's name in a server (`server: None` outside one): the highest
/// role with a name style wins over their own style there, unless the
/// server switched role name styles off; else their own font and effect,
/// and their own colours when no role colour wins (the shared rule,
/// `zrzur_logic::text::role_name_style`). Used by every place that draws
/// a member's name in their style (message headers, the member list).
pub fn member_resolved(
    s: &crate::state::AppState,
    server: Option<&str>,
    user: &str,
) -> rule::Resolved {
    let own = s
        .store
        .user(user)
        .and_then(|u| u.style.as_ref())
        .map(own_parts);
    let mut styles: Vec<(i64, Option<String>, Option<NameParts>)> = Vec::new();
    if let Some(server) = server
        && let (Some(member), Some(srv)) =
            (s.store.member(server, user), s.store.servers.get(server))
    {
        for id in &member.roles {
            let Some(role) = srv.roles.get(id) else {
                continue;
            };
            let style = zrzur_core::role_name_style::role_style(server, id)
                .map(|v| NameParts::from_json(&v));
            styles.push((role.rank, role.colour.clone(), style));
        }
    }
    let entries: Vec<RoleEntry<'_>> = styles
        .iter()
        .map(|(rank, colour, style)| RoleEntry {
            rank: *rank,
            colour: colour.as_deref(),
            style: style.as_ref(),
        })
        .collect();
    let off = server.is_some_and(zrzur_core::role_name_style::switched_off);
    rule::resolve(own.as_ref(), &entries, off)
}

/// A message's author as a look: a masquerade or a webhook is nobody's name
pub fn author_look(
    s: &crate::state::AppState,
    server: Option<&str>,
    m: &zrzur_core::models::Message,
) -> NameLook {
    if m.masquerade.is_some() || m.webhook.is_some() {
        NameLook::default()
    } else {
        member_look(s, server, &m.author)
    }
}

/// A name in its look, on one line that gives way in a narrow place; a name
/// without a look stays plain text
pub fn name_in_look(
    text: impl Into<SharedString>,
    look: NameLook,
    size: f32,
    line_height: f32,
    weight: FontWeight,
    fallback: Hsla,
) -> gpui::AnyElement {
    use gpui::{IntoElement as _, ParentElement as _, Styled as _};
    let text = text.into();
    let line = gpui::div()
        .min_w(px(0.))
        .max_w_full()
        .text_size(px(size))
        .line_height(px(line_height))
        .font_weight(weight)
        .text_color(fallback);
    if look.is_plain() {
        line.truncate().child(text).into_any_element()
    } else {
        // the name starts where the line starts, on the right in Arabic
        let line = if crate::ui::is_rtl() {
            line.flex().flex_row_reverse()
        } else {
            line.flex()
        };
        line.child(styled_name(text, look, size, line_height, weight, fallback))
            .into_any_element()
    }
}

/// [`member_resolved`] as a look
pub fn member_look(s: &crate::state::AppState, server: Option<&str>, user: &str) -> NameLook {
    NameLook::of_resolved(&member_resolved(s, server, user))
}

// ------------------------------------------------------------------ colour

use crate::theme::tokens::lerp as mix; // (lane infra) a toward b by `at`

/// A colour on evenly spaced stops
fn along(stops: &[Hsla], u: f32) -> Hsla {
    match stops.len() {
        0 => gpui::white(),
        1 => stops[0],
        n => {
            let pos = u.clamp(0., 1.) * (n - 1) as f32;
            let k = (pos.floor() as usize).min(n - 2);
            mix(stops[k], stops[k + 1], pos - k as f32)
        }
    }
}

/// `color-mix(in srgb, c 30%, #fff)`
fn highlight(c: Hsla) -> Hsla {
    mix(gpui::white(), c, 0.30)
}

/// The fill colour at `f` (0..1 across the name) at time `t` seconds, or
/// `None` for a still frame
fn fill_at(look: &NameLook, fallback: Hsla, f: f32, t: Option<f32>) -> Hsla {
    let list = &look.inks;
    if look.linear && list.len() >= 2 {
        return along(list, f);
    }
    if look.effect == Some(Effect::Edge) && !list.is_empty() {
        return list[0];
    }
    if look.effect == Some(Effect::Sheen) && !list.is_empty() {
        let (a, b) = (list[0], *list.get(1).unwrap_or(&list[0]));
        // background 250 % wide; position 100 % -> 0 % between 60 % and 90 %
        // of five seconds; 55 % at rest
        let p = match t {
            None => 0.55,
            Some(t) => {
                let k = (t % 5.) / 5.;
                if k < 0.6 {
                    1.
                } else if k < 0.9 {
                    // `ease-in-out` between the two keyframes, as the web
                    1. - ease_in_out((k - 0.6) / 0.3)
                } else {
                    0.
                }
            }
        };
        let u = (f + 1.5 * p) / 2.5;
        return if u < 0.42 {
            a
        } else if u < 0.5 {
            mix(a, highlight(a), (u - 0.42) / 0.08)
        } else if u < 0.58 {
            mix(highlight(a), b, (u - 0.5) / 0.08)
        } else {
            b
        };
    }
    match list.len() {
        0 => fallback,
        1 => list[0],
        2 => along(list, f),
        _ => {
            // the colours run round once (200 % wide); 30 % at rest, else
            // the flow of nine seconds
            let mut ring = list.clone();
            ring.push(list[0]);
            let p = t.map_or(0.3, |t| (t % 9.) / 9. * 2.);
            // `background-position` 0 % -> -200 % moves the colours towards
            // the end of the line (to the right), as on the web
            let u = ((f - p) / 2.).rem_euclid(1.);
            along(&ring, u)
        }
    }
}

/// The glow is drawn from this letter size on
const HALO_FROM: f32 = 18.;

/// CSS `ease-in-out` (`cubic-bezier(0.42, 0, 0.58, 1)`) at `x` in 0..1
fn ease_in_out(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    let bez = |t: f32, a: f32, b: f32| {
        3. * (1. - t) * (1. - t) * t * a + 3. * (1. - t) * t * t * b + t * t * t
    };
    // the curve's t for this x (x(t) only grows): halving, 24 steps
    let (mut lo, mut hi) = (0f32, 1f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.;
        if bez(mid, 0.42, 0.58) < x {
            lo = mid
        } else {
            hi = mid
        }
    }
    bez((lo + hi) / 2., 0., 1.)
}

/// Whether this look moves when motion is asked for
fn moves(look: &NameLook) -> bool {
    !look.linear
        && ((look.effect == Some(Effect::Sheen) && !look.inks.is_empty())
            || (look.inks.len() >= 3 && look.effect != Some(Effect::Edge)))
}

// ----------------------------------------------------------------- element

/// The name element; build it with [`styled_name`]
pub struct StyledName {
    text: SharedString,
    look: NameLook,
    size: f32,
    line_height: f32,
    weight: FontWeight,
    fallback: Hsla,
    moving: bool,
    started: Instant,
}

/// `text` in `look`, `size`/`line_height` px, `weight` when the look has no
/// font, `fallback` as the colour when the look has none (the role colour,
/// or the ink)
pub fn styled_name(
    text: impl Into<SharedString>,
    look: NameLook,
    size: f32,
    line_height: f32,
    weight: FontWeight,
    fallback: Hsla,
) -> StyledName {
    StyledName {
        text: text.into(),
        look,
        size,
        line_height,
        weight,
        fallback,
        moving: false,
        started: Instant::now(),
    }
}

impl StyledName {
    /// Lets a spectrum flow and a sheen pass (single places only), when
    /// Animations are on
    pub fn moving(mut self, on: bool) -> Self {
        self.moving = on;
        self
    }
}

/// What request_layout found: the pieces to paint and their x
pub struct Prepared {
    pieces: Vec<(String, f32)>,
    width: f32,
}

impl StyledName {
    fn shown_text(&self) -> String {
        let s = match self.look.font {
            Some(f) if f.upper => self.text.to_uppercase(),
            _ => self.text.to_string(),
        };
        // (lane kit) dir="auto": a name mixing Latin and Arabic in visual order
        crate::ui::dir_text::auto_line(&s).to_string()
    }

    fn base_font(&self, window: &Window) -> (gpui::Font, gpui::Font) {
        let mut ui = window.text_style().font();
        ui.family = UI.into();
        ui.weight = self
            .look
            .font
            .map_or(self.weight, |f| FontWeight(f.weight as f32));
        let mut own = ui.clone();
        if let Some(f) = self.look.font {
            own.family = f.family.into();
        }
        (own, ui)
    }

    /// Runs over `text`: the chosen font where it has the letter, else the
    /// UI font; colours by `colour(byte index)`
    fn runs(
        &self,
        text: &str,
        own: &gpui::Font,
        ui: &gpui::Font,
        colour: &dyn Fn(usize) -> Hsla,
    ) -> Vec<TextRun> {
        let mut runs: Vec<TextRun> = Vec::new();
        for (i, c) in text.char_indices() {
            let f = match self.look.font {
                Some(nf) if covers(nf, c) => own,
                Some(_) => ui,
                None => own,
            };
            let col = colour(i);
            match runs.last_mut() {
                Some(r) if r.font == *f && r.color == col => r.len += c.len_utf8(),
                _ => runs.push(TextRun {
                    len: c.len_utf8(),
                    font: f.clone(),
                    color: col,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                }),
            }
        }
        runs
    }

    /// The pieces that fit in `room` px, with "…" after them
    fn shortened(
        &self,
        pieces: &[(String, f32)],
        room: f32,
        window: &Window,
    ) -> Vec<(String, f32)> {
        let fill = self.fallback;
        let dots = f32::from(self.shape(window, "…", &|_| fill).width());
        let room = (room - dots).max(0.);
        if let [(text, _)] = pieces {
            let line = self.shape(window, text, &|_| fill);
            let end = text
                .char_indices()
                .map(|(i, c)| i + c.len_utf8())
                .take_while(|i| f32::from(line.x_for_index(*i)) <= room)
                .last()
                .unwrap_or(0);
            return vec![(format!("{}…", text[..end].trim_end()), 0.)];
        }
        let fits = pieces
            .iter()
            .skip(1)
            .take_while(|(_, x)| *x <= room)
            .count();
        let mut out = pieces[..fits].to_vec();
        out.push(("…".to_owned(), pieces.get(fits).map_or(0., |p| p.1)));
        out
    }

    fn shape(
        &self,
        window: &Window,
        text: &str,
        colour: &dyn Fn(usize) -> Hsla,
    ) -> gpui::ShapedLine {
        let (own, ui) = self.base_font(window);
        let runs = self.runs(text, &own, &ui, colour);
        window.text_system().shape_line(
            SharedString::from(text.to_owned()),
            px(self.size),
            &runs,
            None,
        )
    }
}

impl Element for StyledName {
    type RequestLayoutState = Prepared;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Prepared) {
        if let Some(f) = self.look.font {
            ensure(f, cx);
        }
        let text = self.shown_text();
        let spacing = self.look.font.map_or(0., |f| f.spacing) * self.size;
        let fill = self.fallback;
        // letter spacing: each letter on its own, unless the name is written
        // right to left (its letters join)
        let pieces: Vec<(String, f32)> = if spacing > 0. && !text.chars().any(is_rtl_char) {
            let mut x = 0.;
            let mut out = Vec::new();
            for c in text.chars() {
                let s = c.to_string();
                let w = f32::from(self.shape(window, &s, &|_| fill).width());
                out.push((s, x));
                x += w + spacing;
            }
            out
        } else {
            vec![(text.clone(), 0.)]
        };
        let width = match pieces.last() {
            Some((s, x)) if pieces.len() > 1 => {
                x + f32::from(self.shape(window, s, &|_| fill).width())
            }
            Some((s, _)) => f32::from(self.shape(window, s, &|_| fill).width()),
            None => 0.,
        };
        let mut style = Style::default();
        style.size.width = px(width.ceil()).into();
        style.size.height = px(self.line_height).into();
        style.min_size.width = px(0.).into();
        style.flex_shrink = 1.;
        style.max_size.width = relative(1.).into();
        (
            window.request_layout(style, [], cx),
            Prepared { pieces, width },
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _rl: &mut Prepared,
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        prep: &mut Prepared,
        _pp: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let moving = self.moving && moves(&self.look) && !crate::ui::kit::motion::reduced(cx);
        let t = moving.then(|| self.started.elapsed().as_secs_f32());
        let width = prep.width.max(1.);
        let lh = px(self.line_height);
        // the glow and the ring take the first own colour, else the fill
        let glow = self.look.inks.first().copied().unwrap_or(self.fallback);
        // copies under the letters: (dx, dy, colour)
        let mut copies: Vec<(f32, f32, Hsla)> = Vec::new();
        match self.look.effect {
            Some(Effect::Edge) => {
                let ring = self
                    .look
                    .inks
                    .get(1)
                    .copied()
                    .unwrap_or_else(|| mix(glow, gpui::black(), 0.6));
                for (x, y) in [
                    (1.5, 0.),
                    (-1.5, 0.),
                    (0., 1.5),
                    (0., -1.5),
                    (1., 1.),
                    (-1., -1.),
                    (1., -1.),
                    (-1., 1.),
                ] {
                    copies.push((x, y, ring));
                }
            }
            // small letters: the glow only smeared them (lists, chat)
            Some(Effect::Halo) if self.size < HALO_FROM => {}
            Some(Effect::Halo) => {
                for (r, a) in [(2.5, 0.10), (1.5, 0.16), (0.8, 0.22)] {
                    for k in 0..8 {
                        let ang = k as f32 * std::f32::consts::FRAC_PI_4;
                        copies.push((r * ang.cos(), r * ang.sin(), glow.opacity(a)));
                    }
                }
            }
            Some(Effect::Lifted) => {
                let under = mix(glow, gpui::black(), 0.55);
                let shade = gpui::black().opacity(0.18);
                for y in [4., 3.5, 3.] {
                    copies.push((0., y, shade));
                }
                copies.push((0., 2., under));
                copies.push((0., 1., under));
            }
            _ => {}
        }
        // clipped only when squeezed (the effect may pass the box a little)
        let squeezed = f32::from(bounds.size.width) + 0.5 < prep.width;
        let mask = if squeezed {
            bounds
        } else {
            Bounds {
                origin: bounds.origin - point(px(6.), px(6.)),
                size: bounds.size + gpui::size(px(12.), px(12.)),
            }
        };
        let fallback = self.fallback;
        let look = self.look.clone();
        // no room for all of it: the letters that fit and "…", as plain names
        // (a name with Arabic is already in visual order: clipped instead)
        let room = f32::from(bounds.size.width);
        let shown = if squeezed && !self.text.chars().any(is_rtl_char) {
            self.shortened(&prep.pieces, room, window)
        } else {
            prep.pieces.clone()
        };
        window.with_content_mask(Some(gpui::ContentMask { bounds: mask }), |window| {
            for (text, x0) in shown {
                // copies, each one colour
                for (dx, dy, col) in &copies {
                    let line = self.shape(window, &text, &|_| *col);
                    let _ = line.paint(
                        bounds.origin + point(px(x0 + dx), px(*dy)),
                        lh,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                }
                // the letters: each letter's colour at its middle
                let plain = self.shape(window, &text, &|_| fallback);
                let at = |i: usize| -> Hsla {
                    let next = text[i..].chars().next().map_or(i, |c| i + c.len_utf8());
                    let mid =
                        (f32::from(plain.x_for_index(i)) + f32::from(plain.x_for_index(next))) / 2.;
                    fill_at(&look, fallback, (x0 + mid) / width, t)
                };
                let line = self.shape(window, &text, &at);
                let _ = line.paint(
                    bounds.origin + point(px(x0), px(0.)),
                    lh,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
        });
        if moving {
            window.request_animation_frame();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheen_eases_like_css() {
        // cubic-bezier(0.42, 0, 0.58, 1): symmetric, 0.5 at the middle;
        // at x = 0.25 the browser gives about 0.129
        assert!((ease_in_out(0.5) - 0.5).abs() < 1e-3);
        assert!((ease_in_out(0.25) - 0.129).abs() < 3e-3);
        assert!(ease_in_out(0.).abs() < 1e-4);
        assert!((ease_in_out(1.) - 1.).abs() < 1e-4);
    }

    #[test]
    fn every_font_is_known() {
        for (id, _) in crate::ui::pages::designs::data::NAME_FONTS {
            assert!(font(id).is_some(), "{id}");
        }
    }

    #[test]
    fn colours_follow_the_web() {
        let red: Hsla = gpui::rgb(0xff0000).into();
        let blue: Hsla = gpui::rgb(0x0000ff).into();
        let look = NameLook {
            font: None,
            inks: vec![red, blue],
            effect: None,
            linear: false,
        };
        assert_eq!(fill_at(&look, gpui::white(), 0., None), red);
        assert_eq!(fill_at(&look, gpui::white(), 1., None), blue);
        let sheen = NameLook {
            effect: Some(Effect::Sheen),
            ..look.clone()
        };
        // at rest the band sits past the middle: the start is the first colour
        assert_eq!(fill_at(&sheen, gpui::white(), 0., None), red);
        // a role gradient of three colours runs left to right and stays still
        let green: Hsla = gpui::rgb(0x00ff00).into();
        let role = NameLook::default().with_role_inks(&[red, green, blue]);
        assert_eq!(fill_at(&role, gpui::white(), 0., Some(3.)), red);
        assert_eq!(fill_at(&role, gpui::white(), 0.5, Some(3.)), green);
        assert_eq!(fill_at(&role, gpui::white(), 1., Some(3.)), blue);
        assert!(!moves(&role));
        // the person's own colour wins over the role's
        assert_eq!(
            NameLook {
                inks: vec![red],
                ..NameLook::default()
            }
            .with_role_inks(&[green, blue])
            .inks,
            vec![red]
        );
        assert!(covers(font("kufi").unwrap(), 'ب'));
        assert!(!covers(font("geo").unwrap(), 'ж'));
    }
}
