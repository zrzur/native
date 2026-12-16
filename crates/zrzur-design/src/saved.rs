//! Saved themes and theme files, one to one from the web's
//! `components/ui/themes/savedThemes.ts`: the same JSON shape
//! (`{ version: 1, name, settings }`), the same checks (only known keys,
//! colours `#rrggbb`, numbers in range, at most 32 themes, names 1–60
//! characters, files under 64 KB), so a theme exported from the web
//! imports here and back. Hand-written checks, no CSS or scripts.

use serde_json::{Map, Value};

use super::tokens::{Density, Surfaces, ThemeSettings};

pub const SAVED_THEME_KEY: &str = "zrzur.saved-themes.v1";

/// `FONT_KEYS` of fonts.ts (sorted as the web sorts them).
pub const FONT_KEYS: [&str; 26] = [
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

/// `MONOSPACE_FONT_KEYS`
pub const MONOSPACE_FONT_KEYS: [&str; 7] = [
    "Fira Code",
    "IBM Plex Mono",
    "JetBrains Mono",
    "Roboto Mono",
    "Source Code Pro",
    "Space Mono",
    "Ubuntu Mono",
];

/// `ThemeSnapshot`
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeSnapshot {
    /// "dark" | "light" | "system"
    pub mode: String,
    pub m3_accent: u32,
    pub icon_accent: u32,
    /// "outline" | "filled" | "expressive"
    pub icon_style: String,
    pub icon_size: f32,
    pub icon_fill: f32,
    pub radius: f32,
    pub rail_width: f32,
    pub sidebar_width: f32,
    pub density: Density,
    pub blur: bool,
    pub interface_font: String,
    pub monospace_font: String,
    pub message_size: f32,
    pub message_group_spacing: f32,
    pub surfaces: Option<Surfaces>,
}

/// `SavedTheme`
#[derive(Clone, Debug, PartialEq)]
pub struct SavedTheme {
    pub name: String,
    pub settings: ThemeSnapshot,
}

/// Why a theme was refused (`Invalid theme setting: <field>`).
#[derive(Clone, Debug, PartialEq)]
pub struct Invalid(pub String);

impl std::fmt::Display for Invalid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Invalid theme setting: {}", self.0)
    }
}

fn fail<T>(field: &str) -> Result<T, Invalid> {
    Err(Invalid(field.to_owned()))
}

fn only_keys(v: &Map<String, Value>, keys: &[&str]) -> Result<(), Invalid> {
    for k in v.keys() {
        if !keys.contains(&k.as_str()) {
            return fail(k);
        }
    }
    Ok(())
}

fn hex(v: Option<&Value>, field: &str) -> Result<u32, Invalid> {
    match v.and_then(Value::as_str) {
        Some(s)
            if s.len() == 7
                && s.starts_with('#')
                && s[1..].chars().all(|c| c.is_ascii_hexdigit()) =>
        {
            Ok(u32::from_str_radix(&s[1..], 16).unwrap_or(0))
        }
        _ => fail(field),
    }
}

fn one_of(v: Option<&Value>, options: &[&str], field: &str) -> Result<String, Invalid> {
    match v.and_then(Value::as_str) {
        Some(s) if options.contains(&s) => Ok(s.to_owned()),
        _ => fail(field),
    }
}

fn number(
    v: Option<&Value>,
    min: f64,
    max: f64,
    field: &str,
    integer: bool,
) -> Result<f32, Invalid> {
    match v.and_then(Value::as_f64) {
        Some(n) if n.is_finite() && n >= min && n <= max && (!integer || n.fract() == 0.) => {
            Ok(n as f32)
        }
        _ => fail(field),
    }
}

const SNAPSHOT_KEYS: [&str; 16] = [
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
const SURFACE_KEYS: [&str; 5] = ["bgApp", "bgRail", "bgSidebar", "bgChat", "bgRaised"];

/// `parseSnapshot`
pub fn parse_snapshot(input: &Value) -> Result<ThemeSnapshot, Invalid> {
    let Some(o) = input.as_object() else {
        return fail("settings");
    };
    only_keys(o, &SNAPSHOT_KEYS)?;
    let Some(blur) = o.get("blur").and_then(Value::as_bool) else {
        return fail("blur");
    };
    let density = one_of(
        o.get("density"),
        &["compact", "comfortable", "spacious"],
        "density",
    )?;
    let mut snap = ThemeSnapshot {
        mode: one_of(o.get("mode"), &["dark", "light", "system"], "mode")?,
        m3_accent: hex(o.get("m3Accent"), "m3Accent")?,
        icon_accent: hex(o.get("iconAccent"), "iconAccent")?,
        icon_style: one_of(
            o.get("iconStyle"),
            &["outline", "filled", "expressive"],
            "iconStyle",
        )?,
        icon_size: number(o.get("iconSize"), 12., 32., "iconSize", true)?,
        icon_fill: number(o.get("iconFill"), 0., 1., "iconFill", false)?,
        radius: number(o.get("radius"), 0., 24., "radius", false)?,
        rail_width: number(o.get("railWidth"), 48., 100., "railWidth", false)?,
        sidebar_width: number(o.get("sidebarWidth"), 180., 360., "sidebarWidth", false)?,
        density: Density::from_key(&density).unwrap_or_default(),
        blur,
        interface_font: one_of(o.get("interfaceFont"), &FONT_KEYS, "interfaceFont")?,
        monospace_font: one_of(
            o.get("monospaceFont"),
            &MONOSPACE_FONT_KEYS,
            "monospaceFont",
        )?,
        message_size: number(o.get("messageSize"), 12., 24., "messageSize", false)?,
        message_group_spacing: number(
            o.get("messageGroupSpacing"),
            0.,
            64.,
            "messageGroupSpacing",
            false,
        )?,
        surfaces: None,
    };
    if let Some(sv) = o.get("surfaces") {
        let Some(so) = sv.as_object() else {
            return fail("surfaces");
        };
        only_keys(so, &SURFACE_KEYS)?;
        let get = |k: &str| -> Result<Option<u32>, Invalid> {
            match so.get(k) {
                None => Ok(None),
                v => hex(v, &format!("surfaces.{k}")).map(Some),
            }
        };
        snap.surfaces = Some(Surfaces {
            bg_app: get("bgApp")?,
            bg_rail: get("bgRail")?,
            bg_sidebar: get("bgSidebar")?,
            bg_chat: get("bgChat")?,
            bg_raised: get("bgRaised")?,
        });
    }
    Ok(snap)
}

/// `parseSavedTheme`
pub fn parse_saved_theme(input: &Value) -> Result<SavedTheme, Invalid> {
    let Some(o) = input.as_object() else {
        return fail("theme");
    };
    only_keys(o, &["version", "name", "settings"])?;
    if o.get("version").and_then(Value::as_i64) != Some(1) {
        return fail("version");
    }
    let name = o
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let len = name.chars().count();
    if !(1..=60).contains(&len) {
        return fail("name");
    }
    Ok(SavedTheme {
        name: name.to_owned(),
        settings: parse_snapshot(o.get("settings").unwrap_or(&Value::Null))?,
    })
}

/// `parseSavedThemes`
pub fn parse_saved_themes(input: &Value) -> Result<Vec<SavedTheme>, Invalid> {
    match input.as_array() {
        Some(a) if a.len() <= 32 => a.iter().map(parse_saved_theme).collect(),
        _ => fail("themes"),
    }
}

/// `parseThemeImport`: a theme file (refused at 64 KB or more).
pub fn parse_theme_import(source: &str) -> Result<SavedTheme, Invalid> {
    if source.len() > 65536 {
        return Err(Invalid("size".into()));
    }
    let v: Value = serde_json::from_str(source).map_err(|_| Invalid("theme".into()))?;
    parse_saved_theme(&v)
}

fn hex_str(c: u32) -> String {
    format!("#{c:06X}")
}

impl SavedTheme {
    /// The JSON the web writes (and exports as a file).
    pub fn to_json(&self) -> Value {
        let s = &self.settings;
        let mut settings = serde_json::json!({
            "mode": s.mode,
            "m3Accent": hex_str(s.m3_accent),
            "iconAccent": hex_str(s.icon_accent),
            "iconStyle": s.icon_style,
            "iconSize": s.icon_size,
            "iconFill": s.icon_fill,
            "radius": s.radius,
            "railWidth": s.rail_width,
            "sidebarWidth": s.sidebar_width,
            "density": s.density.key(),
            "blur": s.blur,
            "interfaceFont": s.interface_font,
            "monospaceFont": s.monospace_font,
            "messageSize": s.message_size,
            "messageGroupSpacing": s.message_group_spacing,
        });
        if let Some(sf) = s.surfaces {
            let mut m = Map::new();
            for (k, v) in [
                ("bgApp", sf.bg_app),
                ("bgRail", sf.bg_rail),
                ("bgSidebar", sf.bg_sidebar),
                ("bgChat", sf.bg_chat),
                ("bgRaised", sf.bg_raised),
            ] {
                if let Some(v) = v {
                    m.insert(k.into(), Value::String(hex_str(v)));
                }
            }
            settings["surfaces"] = Value::Object(m);
        }
        serde_json::json!({ "version": 1, "name": self.name, "settings": settings })
    }

    /// Apply to the Appearance settings ("system" follows `system_dark`).
    pub fn apply(&self, to: &mut ThemeSettings, system_dark: bool) {
        let s = &self.settings;
        to.dark = match s.mode.as_str() {
            "light" => false,
            "system" => system_dark,
            _ => true,
        };
        to.accent = Some(s.m3_accent);
        to.icon_accent = Some(s.icon_accent);
        to.icon_size = s.icon_size;
        to.radius = s.radius;
        to.rail_width = s.rail_width;
        to.sidebar_width = s.sidebar_width;
        to.density = s.density;
        to.message_group_spacing = s.message_group_spacing;
        to.surfaces = s.surfaces.unwrap_or_default();
        to.preset = "custom".into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let src = r##"{"version":1,"name":"Mine","settings":{"mode":"dark","m3Accent":"#E0195F","iconAccent":"#A1A5B8","iconStyle":"outline","iconSize":20,"iconFill":0.22,"radius":10,"railWidth":72,"sidebarWidth":260,"density":"comfortable","blur":false,"interfaceFont":"Inter","monospaceFont":"IBM Plex Mono","messageSize":15,"messageGroupSpacing":12,"surfaces":{"bgApp":"#0A0B12"}}}"##;
        let t = parse_theme_import(src).unwrap();
        assert_eq!(t.name, "Mine");
        assert_eq!(parse_saved_theme(&t.to_json()).unwrap(), t);
    }

    #[test]
    fn refuses_unknown_keys() {
        let src = r#"{"version":1,"name":"x","settings":{},"css":"x"}"#;
        assert!(parse_theme_import(src).is_err());
    }
}
