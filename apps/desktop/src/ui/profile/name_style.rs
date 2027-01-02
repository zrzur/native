//! A display name in the person's own style (`nameStyle` in the web's
//! `features/profiles/userStyle.ts`): their font, their colours (one, a
//! gradient, or a spectrum that runs round), and an effect.
//!
//! GPUI text has no gradient fill, shadow or stroke, so this element shapes
//! the name itself and paints it:
//! - colours: one colour per letter, sampled from the web's gradient at the
//!   letter's middle;
//! - halo (neon): pale letters over rings of faint copies in their colour,
//!   dense at the letters and thinning out (the web's four blurs);
//! - edge (cartoon) and jelly: a fill from the top of the letters to their
//!   foot, painted in bands one pixel high, in a ring of copies;
//! - lifted (pop): three solid copies, down and to the right;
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
        id: "bubble",
        family: "Zrzur Name Bubble",
        weight: 700,
        file: file!("bubble"),
        upper: false,
        spacing: 0.,
        cyrillic: false,
        arabic: true,
    },
    NameFont {
        id: "hero",
        family: "Zrzur Name Hero",
        weight: 700,
        file: file!("hero"),
        upper: false,
        spacing: 0.,
        cyrillic: false,
        arabic: true,
    },
    NameFont {
        id: "castle",
        family: "Zrzur Name Castle",
        weight: 700,
        file: file!("castle"),
        upper: false,
        spacing: 0.,
        cyrillic: false,
        arabic: true,
    },
    NameFont {
        id: "rocker",
        family: "Zrzur Name Rocker",
        weight: 700,
        file: file!("rocker"),
        upper: false,
        spacing: 0.,
        cyrillic: false,
        arabic: true,
    },
    NameFont {
        id: "spooky",
        family: "Zrzur Name Spooky",
        weight: 700,
        file: file!("spooky"),
        upper: false,
        spacing: 0.,
        cyrillic: false,
        arabic: true,
    },
    NameFont {
        id: "orbit",
        family: "Zrzur Name Orbit",
        weight: 700,
        file: file!("orbit"),
        upper: false,
        spacing: 0.,
        cyrillic: false,
        arabic: true,
    },
    NameFont {
        id: "journal",
        family: "Zrzur Name Journal",
        weight: 700,
        file: file!("journal"),
        upper: false,
        spacing: 0.,
        cyrillic: false,
        arabic: true,
    },
    NameFont {
        id: "block",
        family: "Zrzur Name Block",
        weight: 700,
        file: file!("block"),
        upper: false,
        spacing: 0.,
        cyrillic: false,
        arabic: true,
    },
    NameFont {
        id: "royal",
        family: "Zrzur Name Royal",
        weight: 700,
        file: file!("royal"),
        upper: false,
        spacing: 0.,
        cyrillic: false,
        arabic: true,
    },
    NameFont {
        id: "jolly",
        family: "Zrzur Name Jolly",
        weight: 700,
        file: file!("jolly"),
        upper: false,
        spacing: 0.,
        cyrillic: false,
        arabic: true,
    },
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
        family: "Zrzur Name Script",
        weight: 700,
        file: file!("script"),
        upper: false,
        spacing: 0.,
        cyrillic: true,
        arabic: true,
    },
    NameFont {
        id: "pixel",
        family: "Zrzur Name Pixel",
        weight: 700,
        file: file!("pixel"),
        upper: false,
        spacing: 0.,
        cyrillic: true,
        arabic: true,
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
    Jelly,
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
    /// the colours as chosen, before they were made readable on the page;
    /// empty: the same as `inks`
    pub chosen: Vec<Hsla>,
    /// on a dark plate, whatever the theme
    pub plate: bool,
}

use crate::theme::tokens::parse_hex as hex; // (lane infra) `#rrggbb`

fn effect_of(e: Option<&str>) -> Option<Effect> {
    match e? {
        "halo" => Some(Effect::Halo),
        "edge" => Some(Effect::Edge),
        "lifted" => Some(Effect::Lifted),
        "jelly" => Some(Effect::Jelly),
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
            ..Self::default()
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
            ..Self::default()
        }
        .readable()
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
    /// outlined name with a ring of its own colour reads by that ring and
    /// stays as chosen
    pub fn readable(mut self) -> Self {
        self.chosen = self.inks.clone();
        if !self.ringed() {
            for ink in &mut self.inks {
                *ink = super::tone::on_page(*ink);
            }
        }
        self
    }

    /// A cartoon name whose second colour is its ring
    fn ringed(&self) -> bool {
        self.effect == Some(Effect::Edge) && self.inks.len() > 1
    }

    /// Nothing chosen: no font, colour or effect
    pub fn is_plain(&self) -> bool {
        self.font.is_none() && self.inks.is_empty() && self.effect.is_none()
    }

    /// On a dark plate over a picture, whatever the theme
    pub fn on_plate(mut self) -> Self {
        self.plate = true;
        if !self.ringed() {
            for ink in &mut self.inks {
                *ink = super::tone::on_plate(*ink);
            }
        }
        self
    }

    /// More than one colour along the letters
    fn blends(&self) -> bool {
        if self.linear {
            return self.inks.len() > 1;
        }
        match self.effect {
            Some(Effect::Edge | Effect::Jelly) => false,
            // the second of two colours is the shadow
            Some(Effect::Lifted) => self.inks.len() > 2,
            Some(Effect::Sheen) => !self.inks.is_empty(),
            _ => self.inks.len() > 1,
        }
    }

    /// Drawn on a light surface?
    fn on_light(&self) -> bool {
        !self.plate && crate::ui::home_kit::tok::bg_page().l > 0.5
    }

    /// The colour as chosen, else the one drawn
    fn chosen(&self, at: usize) -> Option<Hsla> {
        self.chosen.get(at).or(self.inks.get(at)).copied()
    }

    /// The fill of cartoon and jelly letters, from their top to their foot:
    /// (colour, em from the top of a line whose letters stand at 1.025 em)
    fn down(&self, light: bool) -> Option<Vec<(Hsla, f32)>> {
        if self.linear {
            return None;
        }
        let first = *self.inks.first()?;
        let lit = if light { self.chosen(0)? } else { first };
        // paler only as far as it reads: less on a light surface
        let pale = |c: Hsla, dark: f32, bright: f32| mix(gpui::white(), c, if light { bright } else { dark });
        match self.effect? {
            Effect::Edge => Some(vec![
                (pale(lit, 0.30, 0.60), 0.36),
                (lit, 0.74),
                (mix(gpui::black(), lit, 0.84), 1.06),
            ]),
            Effect::Jelly => {
                let foot = if light { self.chosen(1) } else { self.inks.get(1).copied() };
                Some(vec![
                    (pale(lit, 0.12, 0.45), 0.32),
                    (pale(lit, 0.62, 0.78), 0.60),
                    (lit, 0.64),
                    (lit, 0.82),
                    (pale(foot.unwrap_or(lit), 0.62, 0.78), 1.08),
                ])
            }
            _ => None,
        }
    }

    /// The copies under the letters, (dx, dy, colour), for letters `size`
    /// high in the one colour `plain` where they have one
    fn copies(&self, size: f32, fallback: Hsla, light: bool) -> Vec<(f32, f32, Hsla)> {
        let mut out = Vec::new();
        // light comes from the colour as chosen, not from darkened letters
        let shine = if light { self.chosen(0) } else { self.inks.first().copied() }.unwrap_or(fallback);
        let ring = |out: &mut Vec<(f32, f32, Hsla)>, w: f32, foot: f32, c: Hsla| {
            for (x, y) in [(1., 0.), (-1., 0.), (0., -1.), (0., 1.), (1., 1.), (-1., -1.), (1., -1.), (-1., 1.)] {
                out.push((x * w, y * w, c));
                if foot > 0. && y >= 0. {
                    out.push((x * w, y * w + foot, c));
                }
            }
        };
        match self.effect {
            Some(Effect::Halo) => {
                let last = if light { shine } else { self.inks.last().copied().unwrap_or(shine) };
                let dim = if light { 0.45 } else { 1. };
                for &(em, most, a, n) in NEON {
                    let r = (em * size).min(most);
                    let c = if r > 2. { last } else { shine };
                    for k in 0..n {
                        let ang = k as f32 / n as f32 * std::f32::consts::TAU;
                        out.push((r * ang.cos(), r * ang.sin(), c.opacity(a * dim)));
                    }
                }
            }
            Some(Effect::Edge) => {
                let own = if self.linear { None } else { self.chosen(1) }.map(|c| super::tone::outline(c, shine));
                let line = own.unwrap_or_else(|| mix(hex("#0a0618").unwrap_or_default(), shine, 0.40));
                ring(&mut out, (0.045 * size).max(0.8), 0.05 * size, line);
            }
            Some(Effect::Jelly) => {
                let share = if self.inks.is_empty() { 0.40 } else { 0.46 };
                ring(&mut out, (0.03 * size).max(0.7), 0., mix(gpui::black(), shine, share));
            }
            Some(Effect::Lifted) => {
                let under = if self.paired() && light {
                    // the letters are dark there, so the shadow is pale
                    mix(gpui::white(), self.chosen(1).unwrap_or(shine), 0.60)
                } else if self.paired() {
                    super::tone::outline(self.chosen(1).unwrap_or(shine), shine)
                } else if self.blends() {
                    mix(gpui::black(), shine, 0.45)
                } else if light {
                    mix(gpui::white(), shine, 0.50)
                } else {
                    shine
                };
                // the lowest first
                for at in [0.10, 0.07, 0.035] {
                    out.push((at * size, at * size, under));
                }
            }
            _ => {}
        }
        out
    }

    /// Two colours, of which the second is the shadow
    fn paired(&self) -> bool {
        !self.linear && self.effect == Some(Effect::Lifted) && self.inks.len() == 2
    }

    /// The letters of this fill under the effect: neon and a pop in one
    /// colour are paler than their light and their shadow
    fn paled(&self, c: Hsla, light: bool) -> Hsla {
        let share = match self.effect {
            _ if light => return c,
            Some(Effect::Halo) if self.inks.len() > 1 => 0.45,
            Some(Effect::Halo) => 0.22,
            Some(Effect::Lifted) if self.inks.len() < 2 => 0.18,
            _ => return c,
        };
        mix(gpui::white(), c, share)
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
            ..Self::default()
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

/// The bright band a sheen passes over the letters: nearly white, but on a
/// light surface the lightest tint that still reads (`sheenHighlight`)
fn highlight(c: Hsla, light: bool) -> Hsla {
    if light {
        super::tone::on_page(mix(gpui::white(), c, 0.50))
    } else {
        mix(gpui::white(), c, 0.30)
    }
}

/// The fill colour at `f` (0..1 across the name) at time `t` seconds, or
/// `None` for a still frame
fn fill_at(look: &NameLook, fallback: Hsla, f: f32, t: Option<f32>) -> Hsla {
    let list = &look.inks;
    if look.linear && list.len() >= 2 {
        return along(list, f);
    }
    if look.paired() {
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
            mix(a, highlight(a, look.on_light()), (u - 0.42) / 0.08)
        } else if u < 0.58 {
            mix(highlight(a, look.on_light()), b, (u - 0.5) / 0.08)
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
            // (at rest the picture, twice as wide, is moved back by 0.3 names)
            let p = t.map_or(-0.3, |t| (t % 9.) / 9. * 2.);
            // `background-position` 0 % -> -200 % moves the colours towards
            // the end of the line (to the right), as on the web
            let u = ((f - p) / 2.).rem_euclid(1.);
            along(&ring, u)
        }
    }
}

/// The light round neon letters: rings of faint copies (radius in em, the
/// most in pixels, strength, copies), the nearest a bright line at the letters
const NEON: &[(f32, f32, f32, usize)] = &[
    (0.56, 8., 0.022, 20),
    (0.40, 6., 0.034, 18),
    (0.26, 4.5, 0.055, 14),
    (0.14, 2.6, 0.10, 12),
    (0.06, 1.2, 0.26, 8),
];
/// How far an effect may reach past the letters
const EFFECT_ROOM: f32 = 10.;

/// The bands of a fill from the top down: (from, to, colour), in pixels from
/// the top of the box; none: as far as the letters reach. One device pixel
/// each, and one band where the colour stays the same.
fn bands(
    stops: &[(Hsla, f32)],
    top: f32,
    size: f32,
    scale: f32,
) -> Vec<(Option<f32>, Option<f32>, Hsla)> {
    let (Some(first), Some(last)) = (stops.first(), stops.last()) else {
        return Vec::new();
    };
    let at = |em: f32| top + em * size;
    let colour = |y: f32| -> Hsla {
        for w in stops.windows(2) {
            let (a, b) = (at(w[0].1), at(w[1].1));
            if y < b {
                return mix(w[0].0, w[1].0, ((y - a) / (b - a).max(0.01)).clamp(0., 1.));
            }
        }
        last.0
    };
    let step = (1. / scale).max(size / 48.);
    let n = ((at(last.1) - at(first.1)) / step).ceil().max(1.) as usize;
    let edge = |k: usize| ((at(first.1) + k as f32 * step) * scale).round() / scale;
    let mut out: Vec<(Option<f32>, Option<f32>, Hsla)> = vec![(None, Some(edge(0)), first.0)];
    for k in 0..n {
        let c = colour((edge(k) + edge(k + 1)) / 2.);
        if let Some(before) = out.last_mut()
            && before.2 == c
        {
            before.1 = Some(edge(k + 1));
        } else {
            out.push((Some(edge(k)), Some(edge(k + 1)), c));
        }
    }
    out.push((Some(edge(n)), None, last.0));
    out
}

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
            || (look.inks.len() >= 3
                && !matches!(look.effect, Some(Effect::Edge | Effect::Jelly))))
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

/// For a box that cuts off what passes its edges, round a [`styled_name`]:
/// it grows by what an effect may reach past the letters and nothing moves
/// (the web's `nameRoom`), so no glow or edge ends in a straight line
pub fn room(d: gpui::Div) -> gpui::Div {
    use gpui::Styled as _;
    d.p(px(EFFECT_ROOM)).m(px(-EFFECT_ROOM))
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

    /// [`Self::shortened`] for a name with Arabic: cut where it ends, which
    /// is not where the line ends
    fn shortened_rtl(&self, room: f32, window: &Window) -> String {
        let fill = self.fallback;
        let letters: Vec<char> = self.text.chars().collect();
        let cut = |n: usize| {
            let head: String = letters[..n].iter().collect();
            crate::ui::dir_text::auto_line(&format!("{}…", head.trim_end())).to_string()
        };
        let (mut fits, mut over) = (0, letters.len());
        while fits + 1 < over {
            let mid = (fits + over) / 2;
            if f32::from(self.shape(window, &cut(mid), &|_| fill).width()) <= room {
                fits = mid
            } else {
                over = mid
            }
        }
        cut(fits)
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
        let light = self.look.on_light();
        let copies = self.look.copies(self.size, self.fallback, light);
        // a name too long is shortened below, so only its effect passes the box
        let squeezed = f32::from(bounds.size.width) + 0.5 < prep.width;
        let mask = Bounds {
            origin: bounds.origin - point(px(EFFECT_ROOM), px(EFFECT_ROOM)),
            size: bounds.size + gpui::size(px(2. * EFFECT_ROOM), px(2. * EFFECT_ROOM)),
        };
        let fallback = self.fallback;
        let look = self.look.clone();
        // no room for all of it: the letters that fit and "…", as plain names
        let room = f32::from(bounds.size.width);
        let rtl = self.text.chars().any(is_rtl_char);
        let shown = match (squeezed, rtl) {
            (true, true) => vec![(self.shortened_rtl(room, window), 0.)],
            (true, false) => self.shortened(&prep.pieces, room, window),
            _ => prep.pieces.clone(),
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
                // cartoon and jelly: bands of the fill from the top down
                if let Some(stops) = look.down(light) {
                    let line = self.shape(window, &text, &|_| fallback);
                    let top = (self.line_height - f32::from(line.ascent) - f32::from(line.descent)) / 2.
                        + f32::from(line.ascent)
                        - 1.025 * self.size;
                    for (from, to, col) in bands(&stops, top, self.size, window.scale_factor()) {
                        let y0 = from.map_or(mask.origin.y, |y| bounds.origin.y + px(y));
                        let y1 = to.map_or(mask.bottom(), |y| bounds.origin.y + px(y));
                        let band = Bounds {
                            origin: point(mask.origin.x, y0),
                            size: gpui::size(mask.size.width, y1 - y0),
                        };
                        let line = self.shape(window, &text, &|_| col);
                        window.with_content_mask(
                            Some(gpui::ContentMask { bounds: band }),
                            |window| {
                                let _ = line.paint(
                                    bounds.origin + point(px(x0), px(0.)),
                                    lh,
                                    TextAlign::Left,
                                    None,
                                    window,
                                    cx,
                                );
                            },
                        );
                    }
                    continue;
                }
                // Arabic letters join, and a colour change between two of them
                // would shape each on its own: the whole line is painted once
                // per narrow stripe instead, each stripe in its colour
                if rtl && look.blends() {
                    let scale = window.scale_factor();
                    let step = (2. / scale).max(0.5);
                    let from = (f32::from(bounds.origin.x) * scale).floor() / scale;
                    let last = ((width + 1.) / step).ceil() as usize;
                    for k in 0..=last {
                        let x = k as f32 * step;
                        let col = look.paled(
                            fill_at(&look, fallback, ((x + step / 2.) / width).min(1.), t),
                            light,
                        );
                        // the first and last reach out to what hangs over
                        let left = if k == 0 { x - EFFECT_ROOM } else { x };
                        let right = if k == last { x + EFFECT_ROOM } else { x + step };
                        let stripe = Bounds {
                            origin: point(px(from + left), mask.origin.y),
                            size: gpui::size(px(right - left), mask.size.height),
                        };
                        let line = self.shape(window, &text, &|_| col);
                        window.with_content_mask(
                            Some(gpui::ContentMask { bounds: stripe }),
                            |window| {
                                let _ = line.paint(
                                    bounds.origin + point(px(x0), px(0.)),
                                    lh,
                                    TextAlign::Left,
                                    None,
                                    window,
                                    cx,
                                );
                            },
                        );
                    }
                    continue;
                }
                // the letters: each letter's colour at its middle
                let plain = self.shape(window, &text, &|_| fallback);
                let at = |i: usize| -> Hsla {
                    let next = text[i..].chars().next().map_or(i, |c| i + c.len_utf8());
                    let mid =
                        (f32::from(plain.x_for_index(i)) + f32::from(plain.x_for_index(next))) / 2.;
                    look.paled(fill_at(&look, fallback, (x0 + mid) / width, t), light)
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
        // (and the still spectrum starts where the web's does)
        let red_to_blue: Vec<Hsla> = (0..5).map(|k| gpui::hsla(k as f32 / 10., 1., 0.5, 1.)).collect();
        let spectrum = NameLook { inks: red_to_blue.clone(), ..Default::default() };
        let first = fill_at(&spectrum, gpui::white(), 0., None);
        let mut ring = red_to_blue.clone();
        ring.push(red_to_blue[0]);
        assert_eq!(first, along(&ring, 0.15));
        // cubic-bezier(0.42, 0, 0.58, 1): symmetric, 0.5 at the middle;
        // at x = 0.25 the browser gives about 0.129
        assert!((ease_in_out(0.5) - 0.5).abs() < 1e-3);
        assert!((ease_in_out(0.25) - 0.129).abs() < 3e-3);
        assert!(ease_in_out(0.).abs() < 1e-4);
        assert!((ease_in_out(1.) - 1.).abs() < 1e-4);
    }

    #[test]
    fn bands_cover_the_letters_without_a_gap() {
        let look = NameLook {
            inks: vec![gpui::rgb(0xff5fa8).into()],
            effect: Some(Effect::Jelly),
            ..Default::default()
        };
        let bands = bands(&look.down(false).unwrap(), 0., 16., 1.25);
        assert_eq!((bands[0].0, bands.last().unwrap().1), (None, None));
        for pair in bands.windows(2) {
            assert_eq!(pair[0].1, pair[1].0);
        }
        assert!(bands.len() < 24);
    }

    #[test]
    fn the_second_colour_of_a_pop_is_its_shadow() {
        let (gold, blue): (Hsla, Hsla) = (gpui::rgb(0xffb03a).into(), gpui::rgb(0x3b2fd0).into());
        let pop = NameLook {
            inks: vec![gold, blue],
            effect: Some(Effect::Lifted),
            ..Default::default()
        };
        assert_eq!(fill_at(&pop, gpui::white(), 1., None), gold);
        assert!(pop.copies(20., gpui::white(), false).iter().all(|c| c.2 == blue));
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
            ..NameLook::default()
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
