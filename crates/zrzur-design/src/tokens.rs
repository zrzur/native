//! The web's semantic `--z-*` tokens, computed the same way the web does:
//! `components/ui/themes/zrzurTheme.ts` (`ZRZUR_UNIFIED_DARK`, `ZRZUR_LIGHT`,
//! `ZRZUR_FEATHER`, `ZRZUR_WINGS`, `ZRZUR_FEATURES`, `contrastOn`,
//! `hoverOf`, `generateZrzurColourScheme`, `createZrzurSemanticVariables`)
//! with `themeLibrary.ts` `themeLibraryVariables` laid over it, and
//! `styles.css` (`--z-box-*`).
//!
//! [`ThemeSettings`] is the web's `SelectedTheme` (Appearance): mode,
//! accent, icon accent, surfaces, preset, corner radius, density. Every
//! theme, accent and preset the web's Appearance page offers resolves here.
//! Material You (`colourEngine: "material-you"`) is not ported: it needs
//! the HCT colour science of `@material/material-color-utilities`; the
//! Zrzur engine (the default and the only one Appearance offers) is.

use gpui::{Background, BoxShadow, Hsla, Rgba, linear_color_stop, linear_gradient, point, px};

use super::library::{LibraryTheme, active_library_theme};

// (lane infra) the named fixed scales live in `theme/scale.rs`
#[allow(unused_imports)] // the scales are for new code; old literals move later
pub use super::scale::{motion, radius, space};

/// `ZRZUR_UNIFIED_DARK` ("توت ليلي" / Midnight Pulse).
pub mod dark {
    pub const BG_APP: u32 = 0x0A0B12;
    pub const BG_RAIL: u32 = 0x0A0B12;
    pub const BG_SIDEBAR: u32 = 0x11121C;
    pub const BG_CHAT: u32 = 0x11121C;
    pub const BOX: u32 = 0x191B2A;
    pub const BOX_TOP: u32 = 0x1C1E2E;
    pub const BG_RAISED: u32 = 0x191B2A;
    pub const BG_INPUT: u32 = 0x0D0E17;
    pub const CARD: u32 = 0x141522;
    pub const CARD_HOVER: u32 = 0x181A28;
    pub const FIELD: u32 = 0x1D1F31;
    /// `button`: linear-gradient(180deg, #23253B, #1C1E30)
    pub const BUTTON: (u32, u32) = (0x23253B, 0x1C1E30);
    pub const BUTTON_HOVER: (u32, u32) = (0x2A2D45, 0x222439);
    /// `buttonLine`: rgb(160 170 255 / 0.12)
    pub const BUTTON_LINE: (u32, f32) = (0xA0AAFF, 0.12);
    pub const BG_FLOATING: u32 = 0x11121C;
    pub const FLOAT_BORDER: u32 = 0x212335;
    pub const FLOAT_CARD: u32 = 0x191B2A;
    pub const FLOAT_DIVIDER: u32 = 0x242739;
    pub const FLOAT_HOVER: u32 = 0x1F2234;
    pub const FLOAT_LABEL: u32 = 0x9095AE;
    pub const FLOAT_MUTED: u32 = 0x9AA0B8;
    pub const FLOAT_ICON: u32 = 0x7C82A0;
    pub const FLOAT_TILE: u32 = 0x191B2A;
    pub const FLOAT_BUTTON: u32 = 0x20233A;
    pub const FLOAT_BUTTON_HOVER: u32 = 0x292D45;
    pub const FLOAT_BUTTON_BORDER: u32 = 0x2E3249;
    pub const FLOAT_WARNING: u32 = 0xF07A9A;
    pub const HOVER: u32 = 0x181A27;
    pub const SELECTED: u32 = 0x1D1F31;
    pub const HEADER_PRIMARY: u32 = 0xF7F8FC;
    pub const FG_PRIMARY: u32 = 0xF0F1F8;
    pub const FG_SECONDARY: u32 = 0xA1A5B8;
    pub const FG_MUTED: u32 = 0x979BB1;
    pub const CHANNELS_DEFAULT: u32 = 0x9095AE;
    pub const ACCENT_DEFAULT: u32 = 0xE0195F;
    pub const ACCENT_STRONG: u32 = 0xE0195F;
    pub const ACCENT_HOVER: u32 = 0xC8155A;
    pub const ACCENT_PRESSED: u32 = 0xB0124F;
    pub const ACCENT_TEXT: u32 = 0xFF7AA8;
    pub const ACCENT_FOCUS: u32 = 0xF03C78;
    pub const LINK: u32 = 0x64A9FF;
    pub const ICON_DEFAULT: u32 = 0xA1A5B8;
    pub const HIGHLIGHT: u32 = 0xFF7AA8;
    pub const HIGHLIGHT_LIGHT: u32 = 0xFFC4DA;
    /// rgb(224 25 95 / 0.09)
    pub const MENTION_BG: (u32, f32) = (0xE0195F, 0.09);
    /// rgb(255 122 168 / 0.20)
    pub const MENTION_PILL: (u32, f32) = (0xFF7AA8, 0.20);
    pub const MENTION_TEXT: u32 = 0xFFC4DA;
    pub const MENTION_BADGE: u32 = 0xE0195F;
    pub const ON_MENTION_BADGE: u32 = 0xFFFFFF;
    pub const SLATE1: u32 = 0x20233A;
    pub const SLATE2: u32 = 0x2E3249;
    pub const SLATE3: u32 = 0x3A3F5C;
    pub const SUPPORT: u32 = 0x5E6390;
    pub const SLATE5: u32 = 0x7E82A6;
    pub const BORDER_SOFT: u32 = 0x22253A;
    pub const ACCENT_BRIGHT: u32 = 0xFF7AA8;
    pub const ACCENT_LIGHT: u32 = 0xFAD7E4;
    pub const LIVE: u32 = 0x55DCC8;
    pub const ERROR: u32 = 0xF27488;
    pub const ON_ERROR: u32 = 0x1A0A0E;
    pub const ERROR_CONTAINER: u32 = 0x3A1D2A;
    pub const ON_ERROR_CONTAINER: u32 = 0xFFD9DF;
    pub const DANGER: u32 = 0xD92D2D;
    pub const DANGER_HOVER: u32 = 0xBF2424;
    pub const DANGER_FILL: u32 = 0xD93A40;
    pub const DANGER_FILL_HOVER: u32 = 0xC4313A;
    pub const SUCCESS: u32 = 0x55DCC8;
    pub const WARNING: u32 = 0xF3B96B;
    pub const IDLE: u32 = 0xF3B96B;
    pub const DND: u32 = 0xF27488;
    pub const OFFLINE: u32 = 0x7E8299;
}

/// `ZRZUR_LIGHT`
pub mod light {
    pub const BG_APP: u32 = 0xF1F2F8;
    pub const BG_RAIL: u32 = 0xE4E6F0;
    pub const BG_SIDEBAR: u32 = 0xF3F4FA;
    pub const BG_CHAT: u32 = 0xFFFFFF;
    pub const BG_RAISED: u32 = 0xEEF0F7;
    pub const BG_INPUT: u32 = 0xE8EAF3;
    pub const BG_DOCK: u32 = 0xEFF0F7;
    pub const FG_PRIMARY: u32 = 0x171925;
    pub const FG_SECONDARY: u32 = 0x454A62;
    pub const FG_MUTED: u32 = 0x5E6379;
    pub const SLATE1: u32 = 0xE7E8F2;
    pub const SLATE2: u32 = 0xDADCEA;
    pub const SLATE3: u32 = 0xC5C8DB;
    pub const SUPPORT: u32 = 0x8A8EA5;
    pub const SLATE5: u32 = 0x6C7088;
    /// under a row the pointer is on, and the chosen one
    pub const NAV_TINT: u32 = 0x2E3566;
    pub const ACCENT_FILL: u32 = 0xC8155A;
    pub const ACCENT_HOVER: u32 = 0xB0124F;
    pub const ACCENT_PRESSED: u32 = 0x9C0F46;
    pub const ACCENT_TEXT: u32 = 0xB0124F;
    pub const LINK: u32 = 0x3F6BA4;
    /// rgb(255 91 168 / 0.08)
    pub const MENTION_BG: (u32, f32) = (0xFF5BA8, 0.08);
    pub const MENTION_PILL: (u32, f32) = (0xFF5BA8, 0.16);
    pub const MENTION_TEXT: u32 = 0xB03C73;
    pub const MENTION_BADGE: u32 = 0xB03C73;
    pub const ON_MENTION_BADGE: u32 = 0xFFFFFF;
    pub const LIVE: u32 = 0x1C8577;
    pub const DANGER: u32 = 0xB4233B;
    pub const SUCCESS: u32 = 0x1C8577;
    pub const WARNING: u32 = 0x926400;
}

/// `ZRZUR_FEATHER` (Plus and paid promotion)
pub mod feather {
    pub const SOLID: u32 = 0xD92654;
    pub const GLOW: u32 = 0xF2455A;
    pub const TEXT: u32 = 0xFF9B8A;
    pub const LIGHT: u32 = 0xFFB3C6;
    pub const DEEP: u32 = 0x2A0E17;
    pub const END: u32 = 0xAD1A40;
}

/// `ZRZUR_WINGS` (server boosts, levels)
pub mod wings {
    pub const SOLID: u32 = 0xFFD66B;
    pub const TEXT: u32 = 0xFFD66B;
    pub const LIGHT: u32 = 0xFFF0C2;
    pub const DEEP: u32 = 0x241C08;
}

/// `ZRZUR_LAYOUT`
pub mod layout {
    pub const RAIL_WIDTH: f32 = 72.;
    pub const SIDEBAR_WIDTH: f32 = 260.;
    pub const MEMBER_WIDTH: f32 = 260.;
    pub const HEADER_HEIGHT: f32 = 56.;
    pub const ACCOUNT_BAR_HEIGHT: f32 = 60.;
    pub const COMPOSER_MIN_HEIGHT: f32 = 56.;
}

/// `ZRZUR_SPACING`
pub const SPACING: [f32; 10] = [4., 8., 12., 16., 20., 24., 32., 40., 48., 64.];

// ------------------------------------------------------------ colour math

fn rgb_of(hex: u32) -> [f32; 3] {
    [
        ((hex >> 16) & 255) as f32,
        ((hex >> 8) & 255) as f32,
        (hex & 255) as f32,
    ]
}

/// `mix(hex, toward, amount)` of zrzurTheme.ts: rounded to whole channels.
pub fn mix_hex(hex: u32, toward: u32, amount: f32) -> u32 {
    let (a, b) = (rgb_of(hex), rgb_of(toward));
    let t = amount.clamp(0., 1.);
    let m = |i: usize| (a[i] + (b[i] - a[i]) * t).round() as u32;
    (m(0) << 16) | (m(1) << 8) | m(2)
}

fn luminance(hex: u32) -> f32 {
    let c = rgb_of(hex).map(|c| {
        let s = c / 255.;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// `contrastOn(accent)`: white on saturated accents when it reads (4.5:1),
/// the dark ink on pale ones.
pub fn contrast_on(accent: u32) -> u32 {
    let ink = dark::BG_APP;
    let paper = 0xFFFFFF;
    let v = luminance(accent);
    let light = (luminance(paper) + 0.05) / (v + 0.05);
    if light >= 4.5 {
        return paper;
    }
    let darkc = (v + 0.05) / (luminance(ink) + 0.05);
    if darkc >= light { ink } else { paper }
}

fn ratio(a: u32, b: u32) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    let (hi, lo) = if x > y { (x, y) } else { (y, x) };
    (hi + 0.05) / (lo + 0.05)
}

/// `hoverOf(accent, dark)`
pub fn hover_of(accent: u32, is_dark: bool) -> u32 {
    let on = contrast_on(accent);
    if is_dark {
        for amount in [0.1, 0.07, 0.04] {
            let shade = mix_hex(accent, 0xFFFFFF, amount);
            if ratio(shade, on) >= 4.5 {
                return shade;
            }
        }
        if on == 0xFFFFFF {
            return mix_hex(accent, 0x000000, 0.08);
        }
    }
    mix_hex(accent, 0x000000, 0.1)
}

/// An opaque colour from 0xRRGGBB.
pub fn hex(c: u32) -> Hsla {
    Hsla::from(Rgba::from(gpui::rgb(c)))
}

/// `rgb(r g b / a)` from 0xRRGGBB and an alpha.
pub fn hexa(c: u32, a: f32) -> Hsla {
    hex(c).opacity(a)
}

/// (lane infra) `#rrggbb` text (spaces around allowed) as a colour;
/// anything else is None.
pub fn parse_hex(s: &str) -> Option<Hsla> {
    let h = s.trim().strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    u32::from_str_radix(h, 16).ok().map(hex)
}

/// (lane infra) `#rrggbb` of a colour (alpha dropped), for SVG and CSS text.
pub fn css_hex(c: Hsla) -> String {
    let c: Rgba = c.into();
    let b = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c.r), b(c.g), b(c.b))
}

/// (lane infra) `#rrggbb` and the alpha apart (`fill` + `fill-opacity`).
pub fn css_hex_alpha(c: Hsla) -> (String, f32) {
    (css_hex(c), Rgba::from(c).a)
}

/// (lane infra) `color-mix(in srgb, a share, b)` on the colour channels
/// only, alpha set to 1 (both colours taken as opaque). `share` is a's part.
pub fn mix_opaque(a: Hsla, b: Hsla, share: f32) -> Hsla {
    let (a, b): (Rgba, Rgba) = (a.into(), b.into());
    let m = |x: f32, y: f32| x * share + y * (1. - share);
    Rgba {
        r: m(a.r, b.r),
        g: m(a.g, b.g),
        b: m(a.b, b.b),
        a: 1.,
    }
    .into()
}

/// (lane infra) From `a` toward `b` by `t` (0 = a, 1 = b, clamped), alpha
/// too: gradient stops.
pub fn lerp(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (a, b): (Rgba, Rgba) = (a.into(), b.into());
    let m = |x: f32, y: f32| x + (y - x) * t.clamp(0., 1.);
    Rgba {
        r: m(a.r, b.r),
        g: m(a.g, b.g),
        b: m(a.b, b.b),
        a: m(a.a, b.a),
    }
    .into()
}

/// (lane infra) `a` mixed into `b` by `share`, alpha mixed like the
/// channels (not premultiplied; [`mix`] is the browser's premultiplied one).
pub fn mix_straight(a: Hsla, b: Hsla, share: f32) -> Hsla {
    let (a, b): (Rgba, Rgba) = (a.into(), b.into());
    let m = |x: f32, y: f32| x * share + y * (1. - share);
    Rgba {
        r: m(a.r, b.r),
        g: m(a.g, b.g),
        b: m(a.b, b.b),
        a: m(a.a, b.a),
    }
    .into()
}

/// CSS `color-mix(in srgb, a share, b)` (alpha included, premultiplied as
/// browsers do, so `color-mix(x 16%, transparent)` is x at 16%).
impl Tokens {
    /// generateZrzurColourScheme's `secondary` and `secondary-container`
    /// from the primary (the web's `mix(a, b, w)` is `mix(b, a, w)` here).
    /// Dark: mix(primary, fgMuted, .4), mix(bgRaised, primary, .18);
    /// light: mix(primary, muted, .35), mix(primary, #FFF, .88).
    fn derive_md_secondary(&mut self) {
        let white = gpui::Hsla::white();
        if self.dark {
            self.md_secondary = mix(self.fg_muted, self.md_primary, 0.4);
            self.md_secondary_container = mix(self.md_primary, self.bg_raised, 0.18);
        } else {
            self.md_secondary = mix(self.fg_muted, self.md_primary, 0.35);
            self.md_secondary_container = mix(white, self.md_primary, 0.88);
        }
    }
}

pub fn mix(a: Hsla, b: Hsla, share: f32) -> Hsla {
    let a: Rgba = a.into();
    let b: Rgba = b.into();
    let (p, q) = (share, 1. - share);
    let alpha = a.a * p + b.a * q;
    if alpha <= 0. {
        return Rgba {
            r: 0.,
            g: 0.,
            b: 0.,
            a: 0.,
        }
        .into();
    }
    let ch = |x: f32, y: f32| (x * a.a * p + y * b.a * q) / alpha;
    Rgba {
        r: ch(a.r, b.r),
        g: ch(a.g, b.g),
        b: ch(a.b, b.b),
        a: alpha,
    }
    .into()
}

/// A fill that may be the web's two-tone `linear-gradient(180deg, top, bottom)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    pub top: Hsla,
    pub bottom: Hsla,
}

impl Paint {
    pub fn solid(c: Hsla) -> Self {
        Self { top: c, bottom: c }
    }
    pub fn vertical(top: Hsla, bottom: Hsla) -> Self {
        Self { top, bottom }
    }
    /// The colour used where one flat value is needed (the bottom stop, as
    /// the web's `--z-box-solid`).
    pub fn flat(&self) -> Hsla {
        self.bottom
    }
}

impl From<Paint> for Background {
    fn from(p: Paint) -> Background {
        if p.top == p.bottom {
            p.top.into()
        } else {
            linear_gradient(
                180.,
                linear_color_stop(p.top, 0.),
                linear_color_stop(p.bottom, 1.),
            )
        }
    }
}

impl From<Paint> for gpui::Fill {
    fn from(p: Paint) -> gpui::Fill {
        gpui::Fill::Color(p.into())
    }
}

// ------------------------------------------------------------ settings

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Density {
    Compact,
    #[default]
    Comfortable,
    Spacious,
}

impl Density {
    pub fn key(self) -> &'static str {
        match self {
            Density::Compact => "compact",
            Density::Comfortable => "comfortable",
            Density::Spacious => "spacious",
        }
    }
    pub fn from_key(k: &str) -> Option<Self> {
        match k {
            "compact" => Some(Density::Compact),
            "comfortable" => Some(Density::Comfortable),
            "spacious" => Some(Density::Spacious),
            _ => None,
        }
    }
}

/// `ZrzurSurfaces` (the stored dark surfaces), 0xRRGGBB.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Surfaces {
    pub bg_app: Option<u32>,
    pub bg_rail: Option<u32>,
    pub bg_sidebar: Option<u32>,
    pub bg_chat: Option<u32>,
    pub bg_raised: Option<u32>,
}

impl Surfaces {
    /// `isDefaultSurfaces`
    pub fn is_default(&self) -> bool {
        let same = |v: Option<u32>, d: u32| v.is_none_or(|v| v == d);
        same(self.bg_app, dark::BG_APP)
            && same(self.bg_sidebar, dark::BG_SIDEBAR)
            && same(self.bg_chat, dark::BG_CHAT)
            && same(self.bg_raised, dark::BG_RAISED)
    }
    /// The surfaces a preset's swatches set (`applyAppearancePreset`).
    pub fn from_swatches(s: [u32; 4]) -> Self {
        Self {
            bg_app: Some(s[0]),
            bg_rail: Some(s[0]),
            bg_sidebar: Some(s[1]),
            bg_chat: Some(s[2]),
            bg_raised: Some(s[3]),
        }
    }
}

/// The Appearance settings the tokens are made from (the web's
/// `SelectedTheme` fields that `createZrzurSemanticVariables` reads).
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeSettings {
    pub dark: bool,
    /// `m3Accent` (None = the default raspberry)
    pub accent: Option<u32>,
    pub icon_accent: Option<u32>,
    pub surfaces: Surfaces,
    /// `appearancePreset` ("signature-dark", a library theme id, "custom")
    pub preset: String,
    pub radius: f32,
    pub density: Density,
    pub message_group_spacing: f32,
    pub icon_size: f32,
    pub rail_width: f32,
    pub sidebar_width: f32,
}

impl Default for ThemeSettings {
    fn default() -> Self {
        Self {
            dark: true,
            accent: None,
            icon_accent: None,
            surfaces: Surfaces::default(),
            preset: "signature-dark".into(),
            radius: 10.,
            density: Density::Comfortable,
            message_group_spacing: 12.,
            icon_size: 20.,
            rail_width: layout::RAIL_WIDTH,
            sidebar_width: layout::SIDEBAR_WIDTH,
        }
    }
}

impl ThemeSettings {
    /// `applyAppearancePreset`: accent, icon accent, mode and surfaces
    /// (a light preset keeps the default dark surfaces).
    pub fn apply_preset(&mut self, preset: &super::library::AppearancePreset) {
        self.preset = preset.id.to_owned();
        self.dark = preset.dark;
        self.accent = Some(preset.accent);
        self.icon_accent = Some(preset.icon_accent);
        self.surfaces = if preset.dark {
            Surfaces::from_swatches(preset.swatches)
        } else {
            Surfaces::default()
        };
        if let Some(r) = preset.radius {
            self.radius = r;
        }
        if let Some(d) = preset.density {
            self.density = d;
        }
    }
}

// ------------------------------------------------------------ tokens

/// One feature accent (`--z-<feature>`, `-text`, `-muted`, `--z-on-<feature>`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Feature {
    pub solid: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub on: Hsla,
}

/// Every `--z-*` token the design kit reads, resolved for one theme.
#[derive(Clone, Debug, PartialEq)]
pub struct Tokens {
    pub dark: bool,
    /// the default surfaces in dark mode ("brand shell")
    pub brand_shell: bool,
    /// the reading aids of the library theme in effect
    pub accessibility: Option<super::library::Accessibility>,

    // surfaces
    pub bg_app: Hsla,
    pub bg_rail: Hsla,
    pub bg_frame: Hsla,
    pub bg_sidebar: Hsla,
    pub bg_nav: Hsla,
    pub bg_chat: Hsla,
    pub bg_shell: Hsla,
    pub bg_members: Hsla,
    pub shell_gradient: Option<Paint>,
    pub bg_dock: Hsla,
    pub bg_raised: Hsla,
    pub bg_floating: Hsla,
    pub bg_input: Hsla,
    pub bg_modal: Hsla,
    pub bg_popover: Hsla,

    // buttons
    pub btn_surface_bg: Paint,
    pub btn_surface_hover: Paint,
    pub btn_surface_border: Hsla,
    pub btn_tonal_bg: Paint,
    pub btn_tonal_hover: Paint,
    pub btn_tonal_border: Hsla,
    /// `--z-btn-tonal-pressed` (falls back to slate 3)
    pub btn_tonal_pressed: Hsla,
    pub btn_outline_border: Hsla,

    // fields
    pub field_bg: Hsla,
    pub field_border: Hsla,
    pub field_border_hover: Hsla,
    pub scrim: Hsla,
    pub disabled_opacity: f32,

    // floating (menus, dialogs, tooltips)
    /// `--z-float-sheen, --z-popover-bg`
    pub popover_bg: Paint,
    pub popover_border: Hsla,
    pub dialog_bg: Hsla,
    pub dialog_surface: Paint,
    pub dialog_card: Hsla,
    pub float_divider: Hsla,
    pub float_hover: Hsla,
    pub float_label: Hsla,
    pub float_muted: Hsla,
    pub float_icon: Hsla,
    pub float_tile: Hsla,
    pub float_button: Hsla,
    pub float_button_hover: Hsla,
    pub float_button_border: Hsla,
    pub float_warning: Hsla,

    // boxes
    pub card_solid: Hsla,
    pub card_bg: Paint,
    pub card_border: Hsla,
    pub card_bg_hover: Paint,
    pub card_border_hover: Hsla,
    pub tile_bg: Hsla,
    pub tile_border: Hsla,
    pub tab_active_bg: Hsla,

    // text
    pub header_primary: Hsla,
    pub fg_primary: Hsla,
    pub fg_secondary: Hsla,
    pub fg_muted: Hsla,
    pub fg_disabled: Hsla,
    pub channels_default: Hsla,

    // accent
    pub accent: Hsla,
    pub accent_fill: Hsla,
    pub accent_hover: Hsla,
    pub accent_pressed: Hsla,
    pub accent_muted: Hsla,
    pub accent_text: Hsla,
    pub accent_light: Hsla,
    pub accent_bright: Hsla,
    pub accent_deep: Hsla,
    pub on_accent: Hsla,
    pub link: Hsla,
    pub highlight: Hsla,
    pub highlight_text: Hsla,
    pub highlight_muted: Hsla,
    pub focus: Hsla,

    // lines and washes
    pub border_subtle: Hsla,
    pub border_soft: Hsla,
    pub border_strong: Hsla,
    pub nav_hover: Hsla,
    pub nav_selected: Hsla,
    pub message_hover: Hsla,
    pub box_selected: Hsla,

    // icons
    pub icon_accent: Hsla,
    pub icon_muted: Hsla,
    pub icon_neutral: Hsla,
    pub icon_hover: Hsla,
    pub icon_active: Hsla,
    pub icon_danger: Hsla,

    // ladder
    pub slate1: Hsla,
    pub slate2: Hsla,
    pub slate3: Hsla,
    pub support: Hsla,
    pub slate5: Hsla,

    // paid
    pub premium: Hsla,
    pub premium_fill: Hsla,
    pub premium_text: Hsla,
    pub premium_light: Hsla,
    pub premium_deep: Hsla,
    pub on_premium: Hsla,
    /// `--z-premium-gradient` (135deg, #D92654 → #AD1A40)
    pub premium_gradient: (Hsla, Hsla),
    pub wings_light: Hsla,
    pub wings_deep: Hsla,
    pub discover: Feature,
    pub wings: Feature,
    pub voice: Feature,
    pub invite: Feature,
    pub safety: Feature,

    // states
    pub danger: Hsla,
    pub danger_strong: Hsla,
    pub danger_hover: Hsla,
    pub on_danger: Hsla,
    pub danger_muted: Hsla,
    pub live: Hsla,
    pub live_badge: Hsla,
    pub live_muted: Hsla,
    pub presence_online: Hsla,
    pub presence_idle: Hsla,
    pub presence_dnd: Hsla,
    pub presence_focus: Hsla,
    pub presence_offline: Hsla,
    pub mention_bg: Hsla,
    pub mention_pill: Hsla,
    pub mention_text: Hsla,
    pub mention_bar: Hsla,
    pub mention_badge: Hsla,
    pub on_mention_badge: Hsla,
    pub unread: Hsla,
    pub plate_ink: Hsla,
    pub badge: Hsla,
    pub status_success: Hsla,
    pub on_success: Hsla,
    pub status_warning: Hsla,
    pub status_error: Hsla,

    // Material colour roles still read by older parts (Avatar fallback,
    // Breadcrumbs)
    pub md_primary: Hsla,
    pub md_on_primary: Hsla,
    pub md_surface_container_low: Hsla,
    pub md_on_surface: Hsla,
    pub md_outline: Hsla,
    /// (lane kit) `secondary` / `secondary-container` of
    /// generateZrzurColourScheme (markdown quotes: bar and fill)
    pub md_secondary: Hsla,
    pub md_secondary_container: Hsla,

    // measures
    /// `--z-radius` (Appearance corner setting, 10 by default)
    pub radius: f32,
    pub density_pad: f32,
    pub row_height: f32,
    pub group_spacing: f32,
    pub icon_size: f32,
    pub rail_width: f32,
    pub sidebar_width: f32,
}

impl Default for Tokens {
    fn default() -> Self {
        Tokens::compute(&ThemeSettings::default())
    }
}

impl Tokens {
    // fixed radius scale and shapes (`--z-radius-*`, `--z-shape-*`)
    pub const RADIUS_XS: f32 = 4.;
    pub const RADIUS_SM: f32 = 8.;
    pub const RADIUS_MD: f32 = 10.;
    pub const RADIUS_LG: f32 = 16.;
    pub const RADIUS_PILL: f32 = 9999.;
    /// `--z-control-xs` … `-xl`
    pub const CONTROL: [f32; 5] = [28., 32., 36., 40., 44.];
    pub const MOTION_FAST_MS: u64 = 120;
    pub const MOTION_BASE_MS: u64 = 220;
    pub const DOCK_HEIGHT: f32 = 56.;
    pub const ACCOUNT_HEIGHT: f32 = 64.;
    pub const DOCK_GAP: f32 = 8.;
    pub const DOCK_RADIUS: f32 = 12.;
    pub const HEADER_HEIGHT: f32 = 56.;
    pub const TITLEBAR_HEIGHT: f32 = 32.;
    pub const MEMBER_ROW_HEIGHT: f32 = 44.;
    pub const UI_TEXT_SIZE: f32 = 15.;
    pub const CAPTION_SIZE: f32 = 12.;

    pub fn shape_button(&self) -> f32 {
        self.radius
    }
    pub fn shape_chip(&self) -> f32 {
        Self::RADIUS_SM
    }
    pub fn shape_field(&self) -> f32 {
        self.radius
    }
    pub fn shape_track(&self) -> f32 {
        self.radius
    }
    pub fn shape_track_item(&self) -> f32 {
        self.radius - 3.
    }
    pub fn shape_card(&self) -> f32 {
        self.radius + 6.
    }
    pub fn shape_inner(&self) -> f32 {
        self.radius + 2.
    }
    pub fn shape_dialog(&self) -> f32 {
        self.radius + 6.
    }
    pub fn shape_menu(&self) -> f32 {
        self.radius + 2.
    }
    pub fn shape_row(&self) -> f32 {
        self.radius - 2.
    }
    pub const SHAPE_SHEET: f32 = 22.;
    pub const SHAPE_SEARCH: f32 = 16.;
    pub const SHAPE_SEARCH_SM: f32 = 14.;

    /// `--z-box-*` of styles.css: the one box surface.
    pub fn box_radius(&self) -> f32 {
        self.shape_card()
    }
    pub fn box_bg(&self) -> Paint {
        self.card_bg
    }
    pub fn box_solid(&self) -> Hsla {
        self.card_solid
    }
    pub fn box_border(&self) -> Hsla {
        self.card_border
    }

    /// `--z-popover-lift`: 0 12px 32px black 45% (dark) / ink 16% (light)
    pub fn popover_lift(&self) -> Vec<BoxShadow> {
        let color = if self.dark {
            hexa(0x000000, 0.45)
        } else {
            hexa(0x1C1724, 0.16)
        };
        vec![BoxShadow {
            color,
            offset: point(px(0.), px(12.)),
            blur_radius: px(32.),
            spread_radius: px(0.),
            inset: false,
        }]
    }
    /// `--z-card-lift` (the inset top line is not drawn: GPUI has no inset
    /// shadows; `kit::surface::sheen` (zrzur-ui-kit) draws it as a hairline)
    pub fn card_lift(&self) -> Vec<BoxShadow> {
        if !self.dark {
            return vec![];
        }
        vec![BoxShadow {
            color: hexa(0x000000, 0.7),
            offset: point(px(0.), px(10.)),
            blur_radius: px(28.),
            spread_radius: px(-18.),
            inset: false,
        }]
    }
    /// `--z-shadow-md`
    pub fn shadow_md(&self) -> Vec<BoxShadow> {
        let color = if self.dark {
            hexa(0x000000, 0.4)
        } else {
            hexa(0x1C1724, 0.1)
        };
        vec![BoxShadow {
            color,
            offset: point(px(0.), px(4.)),
            blur_radius: px(16.),
            spread_radius: px(0.),
            inset: false,
        }]
    }
    /// `--z-shadow-sm`
    pub fn shadow_sm(&self) -> Vec<BoxShadow> {
        let color = if self.dark {
            hexa(0x000000, 0.35)
        } else {
            hexa(0x1C1724, 0.08)
        };
        vec![BoxShadow {
            color,
            offset: point(px(0.), px(1.)),
            blur_radius: px(2.),
            spread_radius: px(0.),
            inset: false,
        }]
    }
    /// `--z-focus-ring`: a 3px ring (accent 40%, or the focus colour 35%)
    pub fn focus_ring(&self) -> Vec<BoxShadow> {
        let color =
            if self.focus == hex(dark::ACCENT_FOCUS) || self.focus == hex(dark::ACCENT_STRONG) {
                hexa(0xE0195F, 0.4)
            } else {
                self.focus.opacity(0.35)
            };
        vec![BoxShadow {
            color,
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(3.),
            inset: false,
        }]
    }
    /// `--z-field-focus-shadow`: 0 0 0 1px accent
    pub fn field_focus_shadow(&self) -> Vec<BoxShadow> {
        vec![BoxShadow {
            color: self.accent,
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(1.),
            inset: false,
        }]
    }

    /// `createZrzurSemanticVariables(theme)` then `themeLibraryVariables`.
    pub fn compute(s: &ThemeSettings) -> Tokens {
        use dark as d;
        use light as l;
        let is_dark = s.dark;
        let accent_hex = s.accent.unwrap_or(d::ACCENT_DEFAULT);
        let pink = accent_hex == d::ACCENT_DEFAULT;
        let raw_icon = s.icon_accent.filter(|&c| c != d::ACCENT_DEFAULT);
        let icon_accent_hex = raw_icon.unwrap_or(if is_dark {
            d::ICON_DEFAULT
        } else {
            l::FG_MUTED
        });
        let sf = s.surfaces;
        let brand = is_dark && sf.is_default();

        let fill_hex = if pink && !is_dark {
            l::ACCENT_FILL
        } else if pink {
            d::ACCENT_STRONG
        } else {
            accent_hex
        };
        let on_accent = contrast_on(fill_hex);
        let focus_hex = if pink {
            if is_dark {
                d::ACCENT_FOCUS
            } else {
                d::ACCENT_STRONG
            }
        } else if is_dark {
            mix_hex(accent_hex, 0xFFFFFF, 0.35)
        } else {
            accent_hex
        };
        let (density_pad, row_height) = match s.density {
            Density::Compact => (4., 30.),
            Density::Comfortable => (8., 34.),
            Density::Spacious => (12., 40.),
        };
        let base_gs = s.message_group_spacing;
        let group_spacing = match s.density {
            Density::Compact => (base_gs - 6.).max(2.),
            Density::Spacious => base_gs + 8.,
            Density::Comfortable => base_gs,
        };

        let bg_app_hex = if is_dark {
            sf.bg_app.unwrap_or(d::BG_APP)
        } else {
            l::BG_APP
        };
        let bg_sidebar_hex = if is_dark {
            sf.bg_sidebar.unwrap_or(d::BG_SIDEBAR)
        } else {
            l::BG_SIDEBAR
        };
        let bg_chat_hex = if is_dark {
            sf.bg_chat.unwrap_or(d::BG_CHAT)
        } else {
            l::BG_CHAT
        };
        let bg_raised_hex = if is_dark {
            sf.bg_raised.unwrap_or(d::BG_RAISED)
        } else {
            l::BG_RAISED
        };
        let bg_rail_hex = if is_dark {
            sf.bg_rail.unwrap_or(d::BG_RAIL)
        } else {
            l::BG_RAIL
        };
        let live = hex(if is_dark { d::LIVE } else { l::LIVE });

        let fg_primary = hex(if is_dark {
            d::FG_PRIMARY
        } else {
            l::FG_PRIMARY
        });
        let fg_secondary = hex(if is_dark {
            d::FG_SECONDARY
        } else {
            l::FG_SECONDARY
        });
        let fg_muted = hex(if is_dark { d::FG_MUTED } else { l::FG_MUTED });
        let slate1 = hex(if is_dark { d::SLATE1 } else { l::SLATE1 });
        let slate2 = hex(if is_dark { d::SLATE2 } else { l::SLATE2 });
        let slate3 = hex(if is_dark { d::SLATE3 } else { l::SLATE3 });
        let _clear = gpui::transparent_black();
        let white = hex(0xFFFFFF);
        let black = hex(0x000000);

        let bg_floating = if brand {
            hex(d::BG_FLOATING)
        } else if is_dark {
            mix(hex(bg_app_hex), hex(bg_sidebar_hex), 0.55)
        } else {
            white
        };
        let bg_chat = hex(bg_chat_hex);
        let bg_raised = hex(bg_raised_hex);
        let bg_input = if is_dark {
            if brand {
                hex(d::FIELD)
            } else {
                mix(white, bg_chat, 0.06)
            }
        } else {
            hex(l::BG_INPUT)
        };
        let card_solid = if brand {
            hex(d::CARD)
        } else if is_dark {
            hex(bg_sidebar_hex)
        } else {
            bg_raised
        };
        let card_bg = if brand {
            Paint::solid(hex(d::CARD))
        } else if is_dark {
            Paint::vertical(mix(white, card_solid, 0.03), card_solid)
        } else {
            Paint::solid(card_solid)
        };
        let card_bg_hover = if brand {
            Paint::solid(hex(d::CARD_HOVER))
        } else {
            let wash = if is_dark { 0.025 } else { -0.025 };
            let over = |c: Hsla| {
                if wash > 0. {
                    mix(white, c, wash)
                } else {
                    mix(black, c, -wash)
                }
            };
            Paint::vertical(over(card_bg.top), over(card_bg.bottom))
        };
        let btn_surface_bg = if brand {
            Paint::solid(hex(d::FLOAT_BUTTON))
        } else {
            Paint::solid(slate1)
        };
        let btn_surface_hover = if brand {
            Paint::solid(hex(d::FLOAT_BUTTON_HOVER))
        } else {
            Paint::solid(slate2)
        };
        let btn_surface_border = if brand {
            hex(d::FLOAT_BUTTON_BORDER)
        } else {
            fg_primary.opacity(0.10)
        };
        let nav_hover = if is_dark {
            if brand {
                hex(d::HOVER)
            } else {
                white.opacity(0.06)
            }
        } else {
            // the page's own blue, not black: black made a dull grey patch
            hex(l::NAV_TINT).opacity(0.06)
        };
        let nav_selected = if is_dark {
            if brand {
                hex(d::SELECTED)
            } else {
                white.opacity(0.09)
            }
        } else {
            hex(l::NAV_TINT).opacity(0.10)
        };
        let dialog_bg = bg_chat; // --z-bg-shell
        let bg_popover = if brand { bg_floating } else { dialog_bg };
        let sheen = |c: Hsla| {
            if is_dark {
                Paint::vertical(white.opacity(0.025).blend_over(c), c)
            } else {
                Paint::solid(c)
            }
        };
        let icon_accent = hex(icon_accent_hex);
        let accent = hex(accent_hex);
        let accent_text = if pink {
            hex(if is_dark {
                d::ACCENT_TEXT
            } else {
                l::ACCENT_TEXT
            })
        } else if is_dark {
            hex(mix_hex(accent_hex, 0xFFFFFF, 0.45))
        } else {
            accent
        };
        let fill = hex(fill_hex);
        let danger = hex(if is_dark { d::ERROR } else { l::DANGER });
        let feature = |solid: u32, on: u32, td: u32, tl: u32| Feature {
            solid: hex(solid),
            text: hex(if is_dark { td } else { tl }),
            muted: hexa(solid, 0.14),
            on: hex(on),
        };
        let mixed_pink = |pct_dark: f32, pct_light: f32| {
            accent.opacity(if is_dark { pct_dark } else { pct_light })
        };

        let mut t = Tokens {
            dark: is_dark,
            brand_shell: brand,
            accessibility: None,
            bg_app: hex(bg_app_hex),
            bg_rail: hex(bg_rail_hex),
            bg_frame: hex(if is_dark { bg_app_hex } else { l::BG_RAIL }),
            bg_sidebar: hex(bg_sidebar_hex),
            bg_nav: hex(bg_sidebar_hex),
            bg_chat,
            bg_shell: bg_chat,
            bg_members: bg_chat,
            shell_gradient: None,
            bg_dock: if brand {
                hex(0x161826)
            } else if is_dark {
                bg_raised
            } else {
                hex(l::BG_DOCK)
            },
            bg_raised,
            bg_floating,
            bg_input,
            bg_modal: bg_chat,
            bg_popover,
            btn_surface_bg,
            btn_surface_hover,
            btn_surface_border,
            btn_tonal_bg: btn_surface_bg,
            btn_tonal_hover: btn_surface_hover,
            btn_tonal_border: btn_surface_border,
            btn_tonal_pressed: slate3,
            btn_outline_border: fg_primary.opacity(0.16),
            field_bg: if brand { hex(d::FIELD) } else { bg_input },
            field_border: if brand {
                hexa(0xA0AAFF, 0.10)
            } else {
                fg_primary.opacity(0.09)
            },
            field_border_hover: if brand {
                hexa(0xA0AAFF, 0.16)
            } else {
                fg_primary.opacity(0.16)
            },
            scrim: if is_dark {
                hexa(0x030408, 0.72)
            } else {
                hexa(0x1C1724, 0.45)
            },
            disabled_opacity: 0.5,
            popover_bg: sheen(bg_popover),
            popover_border: if brand {
                hex(d::FLOAT_BORDER)
            } else {
                fg_primary.opacity(0.11)
            },
            dialog_bg,
            dialog_surface: if brand {
                Paint::solid(hex(d::BG_FLOATING))
            } else if is_dark {
                card_bg
            } else {
                Paint::solid(dialog_bg)
            },
            dialog_card: if brand {
                hex(d::FLOAT_CARD)
            } else if is_dark {
                mix(white, bg_floating, 0.035)
            } else {
                hex(bg_sidebar_hex)
            },
            float_divider: if brand {
                hex(d::FLOAT_DIVIDER)
            } else if is_dark {
                mix(white, bg_floating, 0.09)
            } else {
                hexa(0x1C1724, 0.09)
            },
            float_hover: if brand {
                hex(d::FLOAT_HOVER)
            } else if is_dark {
                mix(white, bg_floating, 0.06)
            } else {
                black.opacity(0.045)
            },
            float_label: if brand { hex(d::FLOAT_LABEL) } else { fg_muted },
            float_muted: if brand { hex(d::FLOAT_MUTED) } else { fg_muted },
            float_icon: hex(d::FLOAT_ICON), // fixed below for non-brand
            float_tile: if brand { hex(d::FLOAT_TILE) } else { bg_raised },
            float_button: if brand {
                hex(d::FLOAT_BUTTON)
            } else {
                btn_surface_bg.flat()
            },
            float_button_hover: if brand {
                hex(d::FLOAT_BUTTON_HOVER)
            } else {
                btn_surface_hover.flat()
            },
            float_button_border: if brand {
                hex(d::FLOAT_BUTTON_BORDER)
            } else {
                btn_surface_border
            },
            float_warning: if brand { hex(d::FLOAT_WARNING) } else { danger },
            card_solid,
            card_bg,
            card_border: if brand {
                hexa(0xA0AAFF, 0.08)
            } else {
                fg_primary.opacity(0.08)
            },
            card_bg_hover,
            card_border_hover: if brand {
                hexa(0xA0AAFF, 0.14)
            } else {
                fg_primary.opacity(0.14)
            },
            tile_bg: bg_input,
            tile_border: fg_primary.opacity(0.08),
            // (light) a box is `bg_raised` there: the chosen one did not show
            tab_active_bg: if brand {
                slate1
            } else if is_dark {
                bg_raised
            } else {
                // white, lifted off a tinted box, was lost on a white page
                hex(l::SLATE2)
            },
            header_primary: hex(if is_dark {
                d::HEADER_PRIMARY
            } else {
                l::FG_PRIMARY
            }),
            fg_primary,
            fg_secondary,
            fg_muted,
            fg_disabled: if is_dark {
                hexa(0xE6E1EE, 0.32)
            } else {
                hexa(0x1C1724, 0.35)
            },
            channels_default: hex(if is_dark {
                d::CHANNELS_DEFAULT
            } else {
                l::FG_MUTED
            }),
            accent,
            accent_fill: fill,
            accent_hover: hex(if pink {
                if is_dark {
                    d::ACCENT_HOVER
                } else {
                    l::ACCENT_HOVER
                }
            } else {
                hover_of(accent_hex, is_dark)
            }),
            accent_pressed: hex(if pink {
                if is_dark {
                    d::ACCENT_PRESSED
                } else {
                    l::ACCENT_PRESSED
                }
            } else {
                mix_hex(accent_hex, 0x000000, 0.15)
            }),
            accent_muted: accent.opacity(0.16),
            accent_text,
            accent_light: hex(if pink {
                d::ACCENT_LIGHT
            } else {
                mix_hex(accent_hex, 0xFFFFFF, 0.55)
            }),
            accent_bright: hex(if pink {
                if is_dark {
                    d::ACCENT_BRIGHT
                } else {
                    l::ACCENT_TEXT
                }
            } else {
                mix_hex(accent_hex, 0xFFFFFF, 0.3)
            }),
            accent_deep: hex(mix_hex(accent_hex, d::BG_FLOATING, 0.72)),
            on_accent: hex(on_accent),
            link: if pink {
                hex(if is_dark { d::LINK } else { l::LINK })
            } else {
                accent_text
            },
            highlight: hex(if is_dark {
                d::HIGHLIGHT
            } else {
                l::MENTION_TEXT
            }),
            highlight_text: hex(if is_dark {
                d::HIGHLIGHT_LIGHT
            } else {
                l::MENTION_TEXT
            }),
            highlight_muted: hexa(d::HIGHLIGHT, 0.14),
            focus: hex(focus_hex),
            border_subtle: if is_dark {
                white.opacity(0.06)
            } else {
                hexa(0x1C1724, 0.09)
            },
            border_soft: hex(if is_dark { d::BORDER_SOFT } else { l::SLATE2 }),
            border_strong: if is_dark {
                hex(d::SLATE2)
            } else {
                hexa(0x1C1724, 0.17)
            },
            nav_hover,
            nav_selected,
            message_hover: if is_dark {
                hexa(0xA9B0E8, 0.05)
            } else {
                black.opacity(0.03)
            },
            box_selected: if brand { slate1 } else { nav_selected },
            icon_accent,
            icon_muted: mix(fg_muted, icon_accent, 0.88),
            icon_neutral: mix(fg_secondary, icon_accent, 0.90),
            icon_hover: mix(fg_primary, icon_accent, 0.86),
            icon_active: if pink {
                hex(if is_dark {
                    d::ACCENT_TEXT
                } else {
                    l::ACCENT_TEXT
                })
            } else {
                accent_text
            },
            icon_danger: danger,
            slate1,
            slate2,
            slate3,
            support: hex(if is_dark { d::SUPPORT } else { l::SUPPORT }),
            slate5: hex(if is_dark { d::SLATE5 } else { l::SLATE5 }),
            premium: hex(feather::GLOW),
            premium_fill: hex(feather::SOLID),
            premium_text: hex(if is_dark {
                feather::TEXT
            } else {
                l::ACCENT_TEXT
            }),
            premium_light: hex(feather::LIGHT),
            premium_deep: hex(feather::DEEP),
            on_premium: white,
            premium_gradient: (hex(feather::SOLID), hex(feather::END)),
            wings_light: hex(wings::LIGHT),
            wings_deep: hex(wings::DEEP),
            discover: feature(0x245FC7, 0xFFFFFF, 0x8DB4FF, 0x1D4FB0),
            wings: feature(wings::SOLID, 0x191B27, wings::TEXT, 0x8A5A00),
            voice: feature(0x55DCC8, 0x191B27, 0x55DCC8, 0x0B7A5C),
            invite: feature(0xFF5BA8, 0x191B27, 0xFF5BA8, 0xB03C73),
            safety: feature(0x3A3F55, 0xFFFFFF, 0xB4B9CC, 0x4A5068),
            danger,
            danger_strong: hex(if brand {
                d::DANGER_FILL
            } else if is_dark {
                d::DANGER
            } else {
                l::DANGER
            }),
            danger_hover: hex(if brand {
                d::DANGER_FILL_HOVER
            } else {
                d::DANGER_HOVER
            }),
            on_danger: white,
            danger_muted: if is_dark {
                hexa(0xDA373C, 0.16)
            } else {
                hexa(0xB4233B, 0.1)
            },
            live,
            live_badge: hex(0xD62C36),
            live_muted: live.opacity(0.16),
            presence_online: live,
            presence_idle: hex(d::IDLE),
            presence_dnd: hex(d::DND),
            presence_focus: hex(0x5B9BFF),
            presence_offline: hex(d::OFFLINE),
            mention_bg: if pink {
                let (c, a) = if is_dark {
                    d::MENTION_BG
                } else {
                    l::MENTION_BG
                };
                hexa(c, a)
            } else {
                mixed_pink(0.10, 0.08)
            },
            mention_pill: if pink {
                let (c, a) = if is_dark {
                    d::MENTION_PILL
                } else {
                    l::MENTION_PILL
                };
                hexa(c, a)
            } else {
                mixed_pink(0.28, 0.16)
            },
            mention_text: if pink {
                hex(if is_dark {
                    d::MENTION_TEXT
                } else {
                    l::MENTION_TEXT
                })
            } else {
                accent_text
            },
            mention_bar: if pink {
                if is_dark {
                    hex(d::MENTION_BADGE)
                } else {
                    hex(l::MENTION_TEXT)
                }
            } else if is_dark {
                accent
            } else {
                fill
            },
            mention_badge: if pink {
                hex(if is_dark {
                    d::MENTION_BADGE
                } else {
                    l::MENTION_BADGE
                })
            } else {
                fill
            },
            on_mention_badge: if pink {
                hex(if is_dark {
                    d::ON_MENTION_BADGE
                } else {
                    l::ON_MENTION_BADGE
                })
            } else {
                hex(on_accent)
            },
            unread: hex(if is_dark {
                d::HEADER_PRIMARY
            } else {
                l::FG_PRIMARY
            }),
            plate_ink: if is_dark { white } else { hex(l::FG_PRIMARY) },
            badge: hex(if is_dark { d::DANGER } else { l::DANGER }),
            status_success: hex(if is_dark { d::SUCCESS } else { l::SUCCESS }),
            on_success: hex(contrast_on(if is_dark { d::SUCCESS } else { l::SUCCESS })),
            status_warning: hex(if is_dark { d::WARNING } else { l::WARNING }),
            status_error: hex(if is_dark { d::ERROR } else { l::DANGER }),
            md_primary: fill,
            md_on_primary: hex(on_accent),
            md_surface_container_low: hex(bg_sidebar_hex),
            md_on_surface: fg_primary,
            md_outline: fg_muted,
            md_secondary: fg_muted,
            md_secondary_container: fg_muted,
            radius: s.radius,
            density_pad,
            row_height,
            group_spacing,
            icon_size: s.icon_size,
            rail_width: s.rail_width,
            sidebar_width: s.sidebar_width,
        };
        if !brand {
            t.float_icon = t.icon_neutral;
        }
        if is_dark {
            // generateZrzurColourScheme: primary is the accent itself
            t.md_primary = accent;
            t.md_on_primary = hex(contrast_on(accent_hex));
        }
        t.derive_md_secondary();
        if let Some(lib) = active_library_theme(&s.preset, is_dark) {
            t.apply_library(lib);
        }
        t
    }

    /// `themeLibraryVariables`: a library theme's own colours on top.
    fn apply_library(&mut self, th: &LibraryTheme) {
        let dark_mode = th.dark;
        let c = hex;
        self.accessibility = th.accessibility;
        self.bg_app = c(th.rail);
        self.bg_rail = c(th.rail);
        self.bg_frame = c(th.rail);
        self.bg_sidebar = c(th.nav);
        self.bg_chat = c(th.chat);
        self.bg_shell = c(th.chat);
        self.bg_nav = c(th.chat);
        self.bg_members = c(th.chat);
        self.bg_raised = c(th.raised);
        self.bg_input = c(th.input);
        self.bg_dock = c(th.input);
        self.bg_floating = c(th.floating);
        self.bg_modal = c(th.chat);
        self.shell_gradient = Some(Paint::vertical(c(th.gradient.0), c(th.gradient.1)));
        self.nav_hover = c(th.hover);
        self.nav_selected = c(th.selected);
        self.border_subtle = if dark_mode {
            hexa(0xFFFFFF, 0.06)
        } else {
            hexa(0x0F1B2D, 0.09)
        };
        self.border_soft = c(th.border_soft);
        self.border_strong = c(th.border_soft);
        self.header_primary = c(th.fg);
        self.fg_primary = c(th.fg);
        self.fg_secondary = c(th.fg2);
        self.fg_muted = c(th.muted);
        self.channels_default = c(th.muted);
        self.accent = c(th.accent);
        self.icon_accent = c(th.accent);
        self.accent_fill = c(th.fill);
        self.accent_hover = c(th.fill_hover);
        self.accent_pressed = c(th.fill_pressed);
        self.on_accent = c(th.on_fill.unwrap_or(0xFFFFFF));
        self.accent_text = c(th.accent_text);
        self.accent_muted = c(th.accent).opacity(0.16);
        self.focus = c(th.accent);
        self.link = c(th.link);
        self.highlight = c(th.highlight);
        self.highlight_text = c(th.highlight);
        self.highlight_muted = c(th.highlight).opacity(0.14);
        self.mention_bg = c(th.highlight).opacity(0.10);
        self.mention_pill = c(th.highlight).opacity(0.26);
        self.mention_text = c(th.highlight);
        self.mention_bar = c(th.highlight);
        self.slate1 = c(th.selected);
        self.slate2 = c(th.border_soft);
        self.slate3 = mix(c(th.border_soft), c(th.fg2), 0.70);
        self.btn_tonal_pressed = self.slate3;
        self.live = c(th.online);
        self.live_muted = c(th.online).opacity(0.16);
        self.presence_online = c(th.online);
        self.presence_idle = c(th.idle);
        self.presence_dnd = c(th.error);
        self.presence_offline = c(th.offline);
        self.status_success = c(th.online);
        self.on_success = c(contrast_on(th.online));
        self.status_warning = c(th.idle);
        self.status_error = c(th.error);
        self.danger = c(th.error);
        self.icon_danger = c(th.error);
        self.danger_strong = c(th.danger);
        self.danger_hover = mix(c(th.danger), hex(0x000000), 0.88);
        self.unread = c(th.fg);
        self.accent_light = mix(c(th.accent), hex(0xFFFFFF), 0.45);
        self.accent_bright = mix(c(th.accent), hex(0xFFFFFF), 0.70);
        self.accent_deep = mix(c(th.accent), c(th.floating), 0.28);
        self.field_border = c(th.fg).opacity(0.35);
        self.field_border_hover = c(th.fg).opacity(0.50);
        self.slate5 = mix(c(th.border_soft), c(th.fg2), 0.45);
        self.md_primary = c(th.accent);
        self.md_on_primary = c(contrast_on(th.accent));
        self.md_surface_container_low = c(th.nav);
        self.md_on_surface = c(th.fg);
        self.md_outline = c(th.muted);
        self.derive_md_secondary();
        // the tokens derived from the ones above (var() chains in the web)
        self.icon_muted = mix(self.fg_muted, self.icon_accent, 0.88);
        self.icon_neutral = mix(self.fg_secondary, self.icon_accent, 0.90);
        self.icon_hover = mix(self.fg_primary, self.icon_accent, 0.86);
        self.icon_active = self.accent_text;
        self.tab_active_bg = if dark_mode {
            self.bg_raised
        } else {
            mix(self.bg_raised, self.fg_primary, 0.88)
        };
        self.box_selected = self.nav_selected;
        self.dialog_bg = self.bg_shell;
        self.bg_popover = self.dialog_bg;
        let sheen = |c: Hsla| {
            if dark_mode {
                Paint::vertical(mix(hexa(0xFFFFFF, 1.), c, 0.025), c)
            } else {
                Paint::solid(c)
            }
        };
        self.popover_bg = sheen(self.bg_popover);
        self.tile_bg = self.bg_input;
        if !self.brand_shell {
            self.btn_surface_bg = Paint::solid(self.slate1);
            self.btn_surface_hover = Paint::solid(self.slate2);
            self.btn_tonal_bg = self.btn_surface_bg;
            self.btn_tonal_hover = self.btn_surface_hover;
            self.btn_surface_border = self.fg_primary.opacity(0.10);
            self.btn_tonal_border = self.btn_surface_border;
            self.btn_outline_border = self.fg_primary.opacity(0.16);
            self.field_bg = self.bg_input;
            self.card_solid = if dark_mode {
                self.bg_sidebar
            } else {
                self.bg_raised
            };
            self.card_bg = if dark_mode {
                Paint::vertical(mix(hex(0xFFFFFF), self.card_solid, 0.03), self.card_solid)
            } else {
                Paint::solid(self.card_solid)
            };
            self.card_border = self.fg_primary.opacity(0.08);
            self.dialog_card = if dark_mode {
                mix(hex(0xFFFFFF), self.bg_floating, 0.035)
            } else {
                self.bg_sidebar
            };
            self.float_divider = if dark_mode {
                mix(hex(0xFFFFFF), self.bg_floating, 0.09)
            } else {
                hexa(0x1C1724, 0.09)
            };
            self.float_hover = if dark_mode {
                mix(hex(0xFFFFFF), self.bg_floating, 0.06)
            } else {
                hexa(0x000000, 0.045)
            };
            self.float_label = self.fg_muted;
            self.float_muted = self.fg_muted;
            self.float_icon = self.icon_neutral;
            self.float_tile = self.bg_raised;
            self.float_button = self.btn_surface_bg.flat();
            self.float_button_hover = self.btn_surface_hover.flat();
            self.float_button_border = self.btn_surface_border;
            self.float_warning = self.danger;
            self.popover_border = self.fg_primary.opacity(0.11);
            self.dialog_surface = if dark_mode {
                self.card_bg
            } else {
                Paint::solid(self.dialog_bg)
            };
        }
    }

    /// The window's palette ([`super::Palette`]) for the views that read it.
    pub fn palette(&self) -> super::Palette {
        super::Palette {
            bg_app: self.bg_app,
            bg_rail: self.bg_rail,
            bg_sidebar: self.bg_sidebar,
            bg_chat: self.bg_chat,
            boxed: self.bg_raised,
            box_top: if self.brand_shell {
                hex(dark::BOX_TOP)
            } else {
                self.bg_raised
            },
            bg_input: self.bg_input,
            card: self.card_solid,
            card_hover: self.card_bg_hover.flat(),
            field: self.field_bg,
            float_border: self.popover_border,
            float_divider: self.float_divider,
            float_hover: self.float_hover,
            hover: self.nav_hover,
            selected: self.nav_selected,
            header_primary: self.header_primary,
            fg_primary: self.fg_primary,
            fg_secondary: self.fg_secondary,
            fg_muted: self.fg_muted,
            channels_default: self.channels_default,
            accent: self.accent_fill,
            accent_hover: self.accent_hover,
            accent_pressed: self.accent_pressed,
            accent_text: self.accent_text,
            accent_focus: self.focus,
            link: self.link,
            highlight: self.highlight,
            mention_text: self.mention_text,
            mention_badge: self.mention_badge,
            border_soft: self.border_soft,
            slate1: self.slate1,
            slate2: self.slate2,
            live: self.live,
            error: self.danger,
            danger: self.danger_strong,
            success: self.status_success,
            warning: self.status_warning,
            idle: self.presence_idle,
            dnd: self.presence_dnd,
            offline: self.presence_offline,
        }
    }
}

trait BlendOver {
    fn blend_over(self, under: Hsla) -> Hsla;
}

impl BlendOver for Hsla {
    /// `self` (translucent) painted over the opaque `under`.
    fn blend_over(self, under: Hsla) -> Hsla {
        let a: Rgba = self.into();
        let b: Rgba = under.into();
        let m = |x: f32, y: f32| x * a.a + y * (1. - a.a);
        Rgba {
            r: m(a.r, b.r),
            g: m(a.g, b.g),
            b: m(a.b, b.b),
            a: 1.,
        }
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_matches_the_web() {
        let t = Tokens::default();
        assert!(t.brand_shell);
        assert_eq!(t.accent_fill, hex(0xE0195F));
        assert_eq!(t.on_accent, hex(0xFFFFFF));
        assert_eq!(t.focus, hex(0xF03C78));
        assert_eq!(t.field_bg, hex(0x1D1F31));
        assert_eq!(t.bg_dock, hex(0x161826));
    }

    #[test]
    fn contrast_and_hover() {
        assert_eq!(contrast_on(0xE0195F), 0xFFFFFF);
        assert_eq!(contrast_on(0xE0995A), dark::BG_APP);
        assert_eq!(mix_hex(0x000000, 0xFFFFFF, 0.5), 0x808080);
    }

    #[test]
    fn every_library_theme_resolves() {
        for th in super::super::library::THEME_LIBRARY {
            let s = ThemeSettings {
                dark: th.dark,
                preset: th.id.into(),
                ..Default::default()
            };
            let t = Tokens::compute(&s);
            assert_eq!(t.accent, hex(th.accent));
        }
    }
}
