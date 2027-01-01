//! `components/state/stores/Theme.ts` (store "theme"), with the constants it
//! reads from `components/ui/themes/{fonts,zrzurTheme,savedThemes}.ts`
//! (font keys, the default palette's accent/icon/surfaces, the retired
//! default palettes, and the theme snapshot check).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::store::{StoreKind, read, to_value};

/// `FONTS` keys (`fonts.ts`), sorted like `FONT_KEYS`.
pub const FONT_KEYS: &[&str] = &[
    "Atkinson Hyperlegible",
    "Bitter",
    "Comic Neue",
    "DM Sans",
    "Figtree",
    "IBM Plex Sans Variable",
    "IBM Plex Serif",
    "Inter",
    "Karla",
    "Lato",
    "Lexend",
    "Manrope",
    "Montserrat",
    "Noto Sans",
    "Noto Sans Arabic",
    "Nunito",
    "Open Sans",
    "OpenDyslexic",
    "Outfit",
    "Plus Jakarta Sans Variable",
    "Poppins",
    "Raleway",
    "Roboto",
    "Rubik",
    "Ubuntu",
    "Work Sans",
];

/// `MONOSPACE_FONTS` keys, sorted like `MONOSPACE_FONT_KEYS`.
pub const MONOSPACE_FONT_KEYS: &[&str] = &[
    "Fira Code",
    "IBM Plex Mono",
    "JetBrains Mono",
    "Roboto Mono",
    "Source Code Pro",
    "Space Mono",
    "Ubuntu Mono",
];

/// `DEFAULT_FONT`.
pub const DEFAULT_FONT: &str = "IBM Plex Sans Variable";
/// `DEFAULT_MONO_FONT`.
pub const DEFAULT_MONO_FONT: &str = "IBM Plex Mono";
/// `ARABIC_FONT`: loaded for everyone for Arabic text.
pub const ARABIC_FONT: &str = "IBM Plex Sans Arabic";

/// `ZRZUR_UNIFIED_DARK.accentDefault` (Raspberry).
pub const ACCENT_DEFAULT: &str = "#E0195F";
/// `ZRZUR_UNIFIED_DARK.iconDefault`.
pub const ICON_DEFAULT: &str = "#A1A5B8";

/// The surface keys, in the web's order.
pub const SURFACE_KEYS: [&str; 5] = ["bgApp", "bgRail", "bgSidebar", "bgChat", "bgRaised"];

/// `m3Variant` values.
pub const M3_VARIANTS: &[&str] = &[
    "monochrome",
    "neutral",
    "tonal_spot",
    "vibrant",
    "expressive",
    "fidelity",
    "content",
    "rainbow",
    "fruit_salad",
];

/// `surfaces` (every key optional on the web).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Surfaces {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg_app: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg_rail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg_sidebar: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg_chat: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg_raised: Option<String>,
}

impl Surfaces {
    /// The default palette's surfaces (`ZRZUR_UNIFIED_DARK`).
    pub fn unified_dark() -> Self {
        Self::of(["#0A0B12", "#0A0B12", "#11121C", "#11121C", "#191B2A"])
    }

    /// From `[bgApp, bgRail, bgSidebar, bgChat, bgRaised]`.
    pub fn of(v: [&str; 5]) -> Self {
        Self {
            bg_app: Some(v[0].into()),
            bg_rail: Some(v[1].into()),
            bg_sidebar: Some(v[2].into()),
            bg_chat: Some(v[3].into()),
            bg_raised: Some(v[4].into()),
        }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        match key {
            "bgApp" => self.bg_app.as_deref(),
            "bgRail" => self.bg_rail.as_deref(),
            "bgSidebar" => self.bg_sidebar.as_deref(),
            "bgChat" => self.bg_chat.as_deref(),
            "bgRaised" => self.bg_raised.as_deref(),
            _ => None,
        }
    }

    fn slot(&mut self, key: &str) -> Option<&mut Option<String>> {
        Some(match key {
            "bgApp" => &mut self.bg_app,
            "bgRail" => &mut self.bg_rail,
            "bgSidebar" => &mut self.bg_sidebar,
            "bgChat" => &mut self.bg_chat,
            "bgRaised" => &mut self.bg_raised,
            _ => return None,
        })
    }
}

/// One earlier default palette (`RetiredDefault`).
pub struct RetiredDefault {
    pub accents: &'static [&'static str],
    pub icons: &'static [&'static str],
    /// `[bgApp, bgRail, bgSidebar, bgChat, bgRaised]`
    pub surfaces: [&'static str; 5],
}

/// `RETIRED_DEFAULTS` (`zrzurTheme.ts`).
pub const RETIRED_DEFAULTS: &[RetiredDefault] = &[
    RetiredDefault {
        accents: &[],
        icons: &[],
        surfaces: ["#0D0E16", "#0D0E16", "#171925", "#171925", "#242638"],
    },
    RetiredDefault {
        accents: &[],
        icons: &[],
        surfaces: ["#0C0D17", "#0C0D17", "#15172A", "#15172A", "#22253F"],
    },
    RetiredDefault {
        accents: &[],
        icons: &[],
        surfaces: ["#0E0E10", "#0E0E10", "#0E0E10", "#151518", "#1F1F23"],
    },
    RetiredDefault {
        accents: &["#FF2D78"],
        icons: &["#FF2D78"],
        surfaces: ["#15111C", "#15111C", "#1C1724", "#231D2C", "#2A2334"],
    },
    RetiredDefault {
        accents: &["#7C8FE8"],
        icons: &[],
        surfaces: ["#101217", "#151820", "#1B1F28", "#20242E", "#292E39"],
    },
    RetiredDefault {
        accents: &["#4F5DFF", "#5D6CFF"],
        icons: &[],
        surfaces: ["#070B16", "#090E1B", "#0C1222", "#0E1528", "#18213D"],
    },
    RetiredDefault {
        accents: &["#5568CF", "#C8457F", "#5C6B91", "#5064BA", "#1D874B"],
        icons: &["#B9BDCC", "#8E99FF"],
        surfaces: ["#0C0F19", "#10131F", "#151926", "#1A1D2B", "#262A3B"],
    },
    RetiredDefault {
        accents: &["#B6B7BE"],
        icons: &[],
        surfaces: ["#111214", "#141517", "#18191C", "#1D1E22", "#2A2B30"],
    },
    RetiredDefault {
        accents: &["#9075FF"],
        icons: &[],
        surfaces: ["#0D0E16", "#0D0E16", "#171925", "#1D1F2D", "#242638"],
    },
    RetiredDefault {
        accents: &["#7C3AED", "#8B5CF6"],
        icons: &[],
        surfaces: ["#0D0B1A", "#110E21", "#161329", "#1B1731", "#2A2545"],
    },
];

/// The web's unanchored `/#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})/`
/// test: somewhere in `s` a `#` followed by at least three hex digits.
pub fn contains_hex_colour(s: &str) -> bool {
    let b = s.as_bytes();
    b.iter().enumerate().any(|(i, &c)| {
        c == b'#' && b.len() > i + 3 && b[i + 1..i + 4].iter().all(u8::is_ascii_hexdigit)
    })
}

/// `same(a, b)` of `clean()`: both set and equal ignoring case.
fn same(a: Option<&str>, b: Option<&str>) -> bool {
    matches!((a, b), (Some(a), Some(b)) if !a.is_empty() && !b.is_empty() && a.to_lowercase() == b.to_lowercase())
}

/// `TypeTheme`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Theme {
    /// "you" | "zrzur" (a stored "neutral" is kept, read as "zrzur").
    pub preset: String,
    /// "light" | "dark" | "system"
    pub mode: String,
    pub m3_accent: String,
    #[serde(serialize_with = "super::js_number::ser")]
    pub m3_contrast: f64,
    pub m3_variant: String,
    /// "zrzur" | "material-you"
    pub colour_engine: String,
    pub icon_accent: String,
    /// "outline" | "filled" | "expressive" (clean makes it "outline")
    pub icon_style: String,
    #[serde(serialize_with = "super::js_number::ser")]
    pub icon_size: f64,
    #[serde(serialize_with = "super::js_number::ser")]
    pub icon_fill: f64,
    #[serde(serialize_with = "super::js_number::ser")]
    pub icon_glow: f64,
    #[serde(serialize_with = "super::js_number::ser")]
    pub radius: f64,
    #[serde(serialize_with = "super::js_number::ser")]
    pub rail_width: f64,
    #[serde(serialize_with = "super::js_number::ser")]
    pub sidebar_width: f64,
    /// "compact" | "comfortable" | "spacious"
    pub density: String,
    pub appearance_preset: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surfaces: Option<Surfaces>,
    pub blur: bool,
    pub interface_font: String,
    pub monospace_font: String,
    #[serde(serialize_with = "super::js_number::ser")]
    pub message_size: f64,
    #[serde(serialize_with = "super::js_number::ser")]
    pub message_group_spacing: f64,
}

impl StoreKind for Theme {
    const KEY: &'static str = "theme";

    fn default_value() -> Self {
        Self {
            preset: "zrzur".into(),
            mode: "dark".into(),
            m3_accent: ACCENT_DEFAULT.into(),
            m3_contrast: 0.0,
            m3_variant: "tonal_spot".into(),
            colour_engine: "zrzur".into(),
            icon_accent: ICON_DEFAULT.into(),
            icon_style: "outline".into(),
            icon_size: 20.0,
            icon_fill: 0.22,
            icon_glow: 0.0,
            radius: 10.0,
            rail_width: 72.0,
            sidebar_width: 260.0,
            density: "comfortable".into(),
            appearance_preset: "signature-dark".into(),
            surfaces: Some(Surfaces::unified_dark()),
            interface_font: DEFAULT_FONT.into(),
            monospace_font: DEFAULT_MONO_FONT.into(),
            blur: false,
            message_size: 16.0,
            message_group_spacing: 12.0,
        }
    }

    fn clean(input: &Value) -> Self {
        let mut data = Self::default_value();
        let s = |k: &str| input.get(k).and_then(Value::as_str);
        let num = |k: &str| input.get(k).and_then(Value::as_f64);

        if let Some(m) = s("mode").filter(|m| ["light", "dark", "system"].contains(m)) {
            data.mode = m.into();
        }
        // dual-read the legacy id `zarzour`, write only `zrzur`
        let preset = s("preset").map(|p| if p == "zarzour" { "zrzur" } else { p });
        if let Some(p) = preset.filter(|p| ["you", "neutral", "zrzur"].contains(p)) {
            data.preset = p.into();
        }
        let engine = s("colourEngine").map(|p| if p == "zarzour" { "zrzur" } else { p });
        if let Some(e) = engine.filter(|e| ["zrzur", "material-you"].contains(e)) {
            data.colour_engine = e.into();
        }
        // product icons are Outline (Kontur) only
        data.icon_style = "outline".into();
        if let Some(d) = s("density").filter(|d| ["compact", "comfortable", "spacious"].contains(d))
        {
            data.density = d.into();
        }
        if let Some(n) = num("m3Contrast") {
            data.m3_contrast = n;
        }
        if let Some(a) = s("m3Accent").filter(|a| contains_hex_colour(a)) {
            data.m3_accent = a.into();
        }
        match s("iconAccent") {
            Some(a) if contains_hex_colour(a) => data.icon_accent = a.into(),
            // empty = follow the main accent (resolved in active_theme)
            Some("") => data.icon_accent = String::new(),
            _ => {}
        }
        for (key, slot) in [
            ("iconSize", &mut data.icon_size),
            ("iconFill", &mut data.icon_fill),
            ("iconGlow", &mut data.icon_glow),
            ("radius", &mut data.radius),
            ("railWidth", &mut data.rail_width),
            ("sidebarWidth", &mut data.sidebar_width),
        ] {
            if let Some(n) = num(key) {
                *slot = n;
            }
        }
        if let Some(v) = s("m3Variant").filter(|v| M3_VARIANTS.contains(v)) {
            data.m3_variant = v.into();
        }
        data.blur = read::bool_or(input, "blur", data.blur);
        if let Some(n) = num("messageSize") {
            data.message_size = n;
        }
        if let Some(n) = num("messageGroupSpacing") {
            data.message_group_spacing = n;
        }
        if let Some(f) = s("monospaceFont").filter(|f| MONOSPACE_FONT_KEYS.contains(f)) {
            data.monospace_font = f.into();
        }
        if let Some(f) = s("interfaceFont").filter(|f| FONT_KEYS.contains(f)) {
            data.interface_font = f.into();
        }
        if let Some(p) = s("appearancePreset") {
            data.appearance_preset = p.into();
        }
        if let Some(obj) = input
            .get("surfaces")
            .filter(|v| v.is_object() || v.is_array())
        {
            let mut next = data.surfaces.clone().unwrap_or_default();
            for key in SURFACE_KEYS {
                if let Some(v) = obj
                    .get(key)
                    .and_then(Value::as_str)
                    .filter(|v| contains_hex_colour(v))
                    && let Some(slot) = next.slot(key)
                {
                    *slot = Some(v.into());
                }
            }
            data.surfaces = Some(next);
        }

        // still on an earlier default palette? move to the current one
        for retired in RETIRED_DEFAULTS {
            if retired
                .accents
                .iter()
                .any(|a| same(Some(&data.m3_accent), Some(a)))
            {
                data.m3_accent = ACCENT_DEFAULT.into();
            }
            if retired
                .accents
                .iter()
                .chain(retired.icons)
                .any(|a| same(Some(&data.icon_accent), Some(a)))
            {
                data.icon_accent = ICON_DEFAULT.into();
            }
            // the rail is left out: a layout option keeps it flush with bgApp
            let all_same = SURFACE_KEYS
                .iter()
                .enumerate()
                .filter(|(_, k)| **k != "bgRail")
                .all(|(i, k)| {
                    same(
                        data.surfaces.as_ref().and_then(|s| s.get(k)),
                        Some(retired.surfaces[i]),
                    )
                });
            if all_same {
                data.surfaces = Self::default_value().surfaces;
            }
        }

        // a short-lived build switched untouched default themes to Plus
        // Jakarta Sans automatically; put those back on the default
        let defaults = Surfaces::unified_dark();
        if data.interface_font == "Plus Jakarta Sans Variable"
            && data.appearance_preset == "signature-dark"
            && SURFACE_KEYS.iter().all(|k| {
                same(
                    data.surfaces.as_ref().and_then(|s| s.get(k)),
                    defaults.get(k),
                )
            })
        {
            data.interface_font = DEFAULT_FONT.into();
        }
        data
    }
}

/// `SelectedTheme` (`activeTheme`).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectedTheme {
    pub blur: bool,
    pub interface_font: String,
    pub monospace_font: String,
    #[serde(serialize_with = "super::js_number::ser")]
    pub message_size: f64,
    #[serde(serialize_with = "super::js_number::ser")]
    pub message_group_spacing: f64,
    pub colour_engine: String,
    pub icon_accent: String,
    pub icon_style: String,
    #[serde(serialize_with = "super::js_number::ser")]
    pub icon_size: f64,
    #[serde(serialize_with = "super::js_number::ser")]
    pub icon_fill: f64,
    #[serde(serialize_with = "super::js_number::ser")]
    pub icon_glow: f64,
    #[serde(serialize_with = "super::js_number::ser")]
    pub radius: f64,
    #[serde(serialize_with = "super::js_number::ser")]
    pub rail_width: f64,
    #[serde(serialize_with = "super::js_number::ser")]
    pub sidebar_width: f64,
    pub density: String,
    pub appearance_preset: String,
    pub surfaces: Option<Surfaces>,
    /// "you" | "zrzur"
    pub preset: String,
    pub dark_mode: bool,
    pub accent: String,
    #[serde(serialize_with = "super::js_number::ser")]
    pub contrast: f64,
    pub variant: String,
}

/// The input of `applyAppearancePreset` (an `AppearancePreset`).
#[derive(Clone, Debug, PartialEq)]
pub struct AppearancePresetInput {
    pub id: String,
    pub accent: String,
    pub icon_accent: String,
    /// "dark" | "light"
    pub mode: String,
    /// app / sidebar / chat / raised
    pub swatches: [String; 4],
    pub radius: Option<f64>,
    pub density: Option<String>,
}

/// `ThemeSnapshot` (`savedThemes.ts`): the checked shape of a saved theme.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeSnapshot {
    pub mode: String,
    pub m3_accent: String,
    pub icon_accent: String,
    pub icon_style: String,
    #[serde(serialize_with = "super::js_number::ser")]
    pub icon_size: f64,
    #[serde(serialize_with = "super::js_number::ser")]
    pub icon_fill: f64,
    #[serde(serialize_with = "super::js_number::ser")]
    pub radius: f64,
    #[serde(serialize_with = "super::js_number::ser")]
    pub rail_width: f64,
    #[serde(serialize_with = "super::js_number::ser")]
    pub sidebar_width: f64,
    pub density: String,
    pub blur: bool,
    pub interface_font: String,
    pub monospace_font: String,
    #[serde(serialize_with = "super::js_number::ser")]
    pub message_size: f64,
    #[serde(serialize_with = "super::js_number::ser")]
    pub message_group_spacing: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surfaces: Option<Surfaces>,
}

const SNAPSHOT_KEYS: &[&str] = &[
    "mode",
    "m3Accent",
    "iconAccent",
    "iconStyle",
    "iconSize",
    "iconFill",
    "radius",
    "railWidth",
    "sidebarWidth",
    "density",
    "blur",
    "interfaceFont",
    "monospaceFont",
    "messageSize",
    "messageGroupSpacing",
    "surfaces",
];

/// `themeSnapshotSchema.parse`: `Err(field)` names the first bad field (the
/// web throws `Invalid theme setting: <field>`).
pub fn parse_theme_snapshot(input: &Value) -> Result<ThemeSnapshot, String> {
    fn fail<T>(f: &str) -> Result<T, String> {
        Err(f.to_owned())
    }
    fn only_keys(v: &Map<String, Value>, keys: &[&str]) -> Result<(), String> {
        match v.keys().find(|k| !keys.contains(&k.as_str())) {
            Some(k) => fail(k),
            None => Ok(()),
        }
    }
    fn hex(v: Option<&Value>, f: &str) -> Result<String, String> {
        match v.and_then(Value::as_str) {
            Some(s)
                if s.len() == 7
                    && s.starts_with('#')
                    && s[1..].bytes().all(|b| b.is_ascii_hexdigit()) =>
            {
                Ok(s.to_owned())
            }
            _ => fail(f),
        }
    }
    fn one_of(v: Option<&Value>, options: &[&str], f: &str) -> Result<String, String> {
        match v.and_then(Value::as_str) {
            Some(s) if options.contains(&s) => Ok(s.to_owned()),
            _ => fail(f),
        }
    }
    fn number(
        v: Option<&Value>,
        min: f64,
        max: f64,
        f: &str,
        integer: bool,
    ) -> Result<f64, String> {
        match v.and_then(Value::as_f64) {
            Some(n) if n.is_finite() && n >= min && n <= max && (!integer || n.fract() == 0.0) => {
                Ok(n)
            }
            _ => fail(f),
        }
    }

    let Some(obj) = input.as_object() else {
        return fail("settings");
    };
    only_keys(obj, SNAPSHOT_KEYS)?;
    let Some(blur) = obj.get("blur").and_then(Value::as_bool) else {
        return fail("blur");
    };
    let g = |k: &str| obj.get(k);
    let mut snapshot = ThemeSnapshot {
        mode: one_of(g("mode"), &["dark", "light", "system"], "mode")?,
        m3_accent: hex(g("m3Accent"), "m3Accent")?,
        icon_accent: hex(g("iconAccent"), "iconAccent")?,
        icon_style: one_of(
            g("iconStyle"),
            &["outline", "filled", "expressive"],
            "iconStyle",
        )?,
        icon_size: number(g("iconSize"), 12.0, 32.0, "iconSize", true)?,
        icon_fill: number(g("iconFill"), 0.0, 1.0, "iconFill", false)?,
        radius: number(g("radius"), 0.0, 24.0, "radius", false)?,
        rail_width: number(g("railWidth"), 48.0, 100.0, "railWidth", false)?,
        sidebar_width: number(g("sidebarWidth"), 180.0, 360.0, "sidebarWidth", false)?,
        density: one_of(
            g("density"),
            &["compact", "comfortable", "spacious"],
            "density",
        )?,
        blur,
        interface_font: one_of(g("interfaceFont"), FONT_KEYS, "interfaceFont")?,
        monospace_font: one_of(g("monospaceFont"), MONOSPACE_FONT_KEYS, "monospaceFont")?,
        message_size: number(g("messageSize"), 12.0, 24.0, "messageSize", false)?,
        message_group_spacing: number(
            g("messageGroupSpacing"),
            0.0,
            64.0,
            "messageGroupSpacing",
            false,
        )?,
        surfaces: None,
    };
    if let Some(sv) = g("surfaces") {
        let Some(so) = sv.as_object() else {
            return fail("surfaces");
        };
        only_keys(so, &SURFACE_KEYS)?;
        let mut surfaces = Surfaces::default();
        for key in SURFACE_KEYS {
            if let Some(v) = so.get(key) {
                let checked = hex(Some(v), &format!("surfaces.{key}"))?;
                if let Some(slot) = surfaces.slot(key) {
                    *slot = Some(checked);
                }
            }
        }
        snapshot.surfaces = Some(surfaces);
    }
    Ok(snapshot)
}

impl Theme {
    /// `exportSnapshot()`: fails like the web when the value does not pass
    /// the snapshot check (for example an empty icon accent).
    pub fn export_snapshot(&self) -> Result<ThemeSnapshot, String> {
        let mut v = to_value(self);
        if let Some(m) = v.as_object_mut() {
            m.retain(|k, _| SNAPSHOT_KEYS.contains(&k.as_str()));
        }
        parse_theme_snapshot(&v)
    }

    /// `applySnapshot(input)`: checks it, then sets
    /// `clean({...current, ...snapshot, preset, colourEngine, appearancePreset: "custom"})`.
    pub fn apply_snapshot(&mut self, input: &Value) -> Result<(), String> {
        let validated = parse_theme_snapshot(input)?;
        let mut merged = to_value(self);
        if let (Some(m), Value::Object(snap)) = (merged.as_object_mut(), to_value(&validated)) {
            m.extend(snap);
            m.insert("preset".into(), "zrzur".into());
            m.insert("colourEngine".into(), "zrzur".into());
            m.insert("appearancePreset".into(), "custom".into());
        }
        *self = Self::clean(&merged);
        Ok(())
    }

    /// `activeTheme`: `prefers_dark` is the system's `prefers-color-scheme`.
    pub fn active_theme(&self, prefers_dark: bool) -> SelectedTheme {
        let dark_mode = self.mode == "dark" || (self.mode == "system" && prefers_dark);
        SelectedTheme {
            blur: self.blur,
            interface_font: self.interface_font.clone(),
            monospace_font: self.monospace_font.clone(),
            message_size: self.message_size,
            message_group_spacing: self.message_group_spacing,
            colour_engine: self.colour_engine.clone(),
            icon_accent: resolve_icon_accent(&self.icon_accent, &self.m3_accent),
            icon_style: "outline".into(),
            icon_size: self.icon_size,
            icon_fill: self.icon_fill,
            icon_glow: self.icon_glow,
            radius: self.radius,
            rail_width: self.rail_width,
            sidebar_width: self.sidebar_width,
            density: self.density.clone(),
            appearance_preset: self.appearance_preset.clone(),
            surfaces: self.surfaces.clone(),
            preset: if self.preset == "you" { "you" } else { "zrzur" }.into(),
            dark_mode,
            accent: self.m3_accent.clone(),
            contrast: self.m3_contrast,
            variant: self.m3_variant.clone(),
        }
    }

    /// `toggleBlur()`.
    pub fn toggle_blur(&mut self) {
        self.blur = !self.blur;
    }

    /// `setRailWidth`: clamped to 56..=88.
    pub fn set_rail_width(&mut self, value: f64) {
        self.rail_width = value.clamp(56.0, 88.0);
    }

    /// `setSidebarWidth`: clamped to 220..=360.
    pub fn set_sidebar_width(&mut self, value: f64) {
        self.sidebar_width = value.clamp(220.0, 360.0);
    }

    /// `setIconSize`: clamped to 16..=32.
    pub fn set_icon_size(&mut self, value: f64) {
        self.icon_size = value.clamp(16.0, 32.0);
    }

    /// `applyAppearancePreset(preset)`: accent, surfaces and chrome of a
    /// curated preset. A light preset keeps the default dark surfaces, so
    /// switching back to dark still looks right.
    pub fn apply_appearance_preset(&mut self, p: &AppearancePresetInput) {
        self.appearance_preset = p.id.clone();
        self.preset = "zrzur".into();
        self.colour_engine = "zrzur".into();
        self.mode = p.mode.clone();
        self.m3_accent = p.accent.clone();
        self.icon_accent = p.icon_accent.clone();
        self.surfaces = Some(if p.mode == "light" {
            Self::default_value().surfaces.unwrap_or_default()
        } else {
            let w = &p.swatches;
            Surfaces::of([&w[0], &w[0], &w[1], &w[2], &w[3]])
        });
        if let Some(r) = p.radius {
            self.radius = r;
        }
        if let Some(d) = p.density.as_ref().filter(|d| !d.is_empty()) {
            self.density = d.clone();
        }
    }
}

/// The icon colour of `activeTheme`: the chosen icon accent, else follow
/// the accent (the default raspberry keeps the default icon grey).
pub fn resolve_icon_accent(icon_accent: &str, m3_accent: &str) -> String {
    if !icon_accent.is_empty() {
        icon_accent.to_owned()
    } else if m3_accent.to_lowercase() == ACCENT_DEFAULT.to_lowercase() {
        ICON_DEFAULT.to_owned()
    } else {
        m3_accent.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Theme.font.dom.test.tsx
    #[test]
    fn font_is_ibm_plex_until_picked() {
        assert_eq!(
            Theme::default_value().interface_font,
            "IBM Plex Sans Variable"
        );
        assert_eq!(
            Theme::clean(&json!({})).interface_font,
            "IBM Plex Sans Variable"
        );
        assert_eq!(Theme::clean(&json!({})).monospace_font, "IBM Plex Mono");
    }

    #[test]
    fn keeps_saved_font_on_untouched_theme() {
        for f in ["Inter", "Open Sans"] {
            let mut v = to_value(&Theme::default_value());
            v["interfaceFont"] = json!(f);
            assert_eq!(Theme::clean(&v).interface_font, f);
        }
        let mut v = to_value(&Theme::default_value());
        v["monospaceFont"] = json!("Fira Code");
        assert_eq!(Theme::clean(&v).monospace_font, "Fira Code");
    }

    #[test]
    fn default_round_trips() {
        let d = Theme::default_value();
        assert_eq!(Theme::clean(&to_value(&d)), d);
    }

    #[test]
    fn legacy_ids_and_forced_outline() {
        let t = Theme::clean(
            &json!({"preset": "zarzour", "colourEngine": "zarzour", "iconStyle": "filled"}),
        );
        assert_eq!(t.preset, "zrzur");
        assert_eq!(t.colour_engine, "zrzur");
        assert_eq!(t.icon_style, "outline");
        assert_eq!(
            Theme::clean(&json!({"preset": "neutral"}))
                .active_theme(false)
                .preset,
            "zrzur"
        );
    }

    #[test]
    fn retired_palettes_move_to_current() {
        let t = Theme::clean(&json!({
            "m3Accent": "#9075ff",
            "iconAccent": "#8E99FF",
            "surfaces": {"bgApp": "#0D0E16", "bgRail": "#123456", "bgSidebar": "#171925", "bgChat": "#1D1F2D", "bgRaised": "#242638"}
        }));
        assert_eq!(t.m3_accent, ACCENT_DEFAULT);
        assert_eq!(t.icon_accent, ICON_DEFAULT);
        assert_eq!(t.surfaces, Some(Surfaces::unified_dark()));
        // a hand-picked colour stays
        assert_eq!(
            Theme::clean(&json!({"m3Accent": "#123456"})).m3_accent,
            "#123456"
        );
    }

    #[test]
    fn plus_jakarta_on_untouched_default_goes_back() {
        assert_eq!(
            Theme::clean(&json!({"interfaceFont": "Plus Jakarta Sans Variable"})).interface_font,
            DEFAULT_FONT
        );
        let t = Theme::clean(
            &json!({"interfaceFont": "Plus Jakarta Sans Variable", "appearancePreset": "custom"}),
        );
        assert_eq!(t.interface_font, "Plus Jakarta Sans Variable");
    }

    #[test]
    fn hex_test_is_unanchored() {
        assert!(contains_hex_colour("#abc"));
        assert!(contains_hex_colour("x#abcz"));
        assert!(!contains_hex_colour("#ab"));
        assert!(!contains_hex_colour("abc"));
        assert_eq!(Theme::clean(&json!({"iconAccent": ""})).icon_accent, "");
    }

    #[test]
    fn icon_accent_follows_accent() {
        assert_eq!(resolve_icon_accent("", "#e0195f"), ICON_DEFAULT);
        assert_eq!(resolve_icon_accent("", "#112233"), "#112233");
        assert_eq!(resolve_icon_accent("#445566", "#112233"), "#445566");
        let mut t = Theme::default_value();
        t.mode = "system".into();
        assert!(t.active_theme(true).dark_mode);
        assert!(!t.active_theme(false).dark_mode);
    }

    #[test]
    fn snapshot_round_trip_and_checks() {
        // blur is off by default since 27.0.1: the snapshot carries it on
        let mut t = Theme::default_value();
        t.blur = true;
        let snap = t.export_snapshot().unwrap();
        let mut other = Theme::default_value();
        other.blur = false;
        other.apply_snapshot(&to_value(&snap)).unwrap();
        assert!(other.blur);
        assert_eq!(other.appearance_preset, "custom");
        let mut bad = to_value(&snap);
        bad["css"] = json!("x");
        assert_eq!(parse_theme_snapshot(&bad), Err("css".into()));
        let mut bad = to_value(&snap);
        bad["iconSize"] = json!(20.5);
        assert_eq!(parse_theme_snapshot(&bad), Err("iconSize".into()));
        let mut empty_icon = Theme::default_value();
        empty_icon.icon_accent.clear();
        assert_eq!(empty_icon.export_snapshot(), Err("iconAccent".into()));
    }

    #[test]
    fn clamps_and_presets() {
        let mut t = Theme::default_value();
        t.set_rail_width(10.0);
        t.set_sidebar_width(999.0);
        t.set_icon_size(40.0);
        assert_eq!(
            (t.rail_width, t.sidebar_width, t.icon_size),
            (56.0, 360.0, 32.0)
        );
        let sw = ["#000000", "#070708", "#0E0E10", "#18181C"].map(String::from);
        let p = AppearancePresetInput {
            id: "amoled".into(),
            accent: ACCENT_DEFAULT.into(),
            icon_accent: ICON_DEFAULT.into(),
            mode: "dark".into(),
            swatches: sw,
            radius: None,
            density: None,
        };
        t.apply_appearance_preset(&p);
        assert_eq!(
            t.surfaces.as_ref().unwrap().bg_rail.as_deref(),
            Some("#000000")
        );
        assert_eq!(t.appearance_preset, "amoled");
    }
}
