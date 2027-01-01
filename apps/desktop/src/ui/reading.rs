//! What makes the app easier to read, chosen on this computer: the
//! interface and code fonts (Appearance) and high contrast (Accessibility).

use std::sync::Mutex;

use gpui::{App, SharedString};
use serde::{Deserialize, Serialize};

use crate::theme::{MONO_FONT, UI_FONT};

/// The preset High Contrast is (`zrzur_design::library`)
pub const HIGH_CONTRAST: &str = "high-contrast";
/// Messages are at least this large in high contrast
const LARGER: f32 = 18.;

/// Offered when the computer has them; the names are the makers' own
const UI_FONTS: [&str; 34] = [
    "Aptos",
    "Arial",
    "Atkinson Hyperlegible",
    "Calibri",
    "Cairo",
    "Cantarell",
    "Comic Sans MS",
    "DejaVu Sans",
    "DM Sans",
    "Figtree",
    "Helvetica Neue",
    "Inter",
    "Lato",
    "Lexend",
    "Manrope",
    "Microsoft YaHei UI",
    "Montserrat",
    "Noto Sans",
    "Noto Sans Arabic",
    "Nunito",
    "Open Sans",
    "OpenDyslexic",
    "Outfit",
    "PingFang SC",
    "Poppins",
    "Roboto",
    "Rubik",
    "Segoe UI",
    "Segoe UI Variable Text",
    "SF Pro Text",
    "Tahoma",
    "Tajawal",
    "Ubuntu",
    "Verdana",
];
const CODE_FONTS: [&str; 14] = [
    "Cascadia Code",
    "Cascadia Mono",
    "Consolas",
    "Courier New",
    "DejaVu Sans Mono",
    "Fira Code",
    "JetBrains Mono",
    "Menlo",
    "Monaco",
    "Roboto Mono",
    "SF Mono",
    "Source Code Pro",
    "Space Mono",
    "Ubuntu Mono",
];

/// What was set before high contrast, to go back to
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Before {
    preset: String,
    dark: bool,
    accent: Option<u32>,
    text_size: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Reading {
    /// `None`: the app's own font
    ui: Option<String>,
    code: Option<String>,
    before: Option<Before>,
}

static NOW: Mutex<Option<Reading>> = Mutex::new(None);

fn file() -> std::path::PathBuf {
    crate::session::data_dir().join("reading.json")
}

fn with<R>(f: impl FnOnce(&mut Reading) -> R) -> R {
    let mut now = NOW.lock().unwrap_or_else(|e| e.into_inner());
    f(now.get_or_insert_with(|| {
        std::fs::read_to_string(file())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }))
}

fn change(f: impl FnOnce(&mut Reading)) {
    let text = with(|r| {
        f(r);
        serde_json::to_string(r)
    });
    if let Ok(text) = text {
        let _ = std::fs::write(file(), text);
    }
}

/// The font the app is drawn in
pub fn ui_font() -> SharedString {
    with(|r| r.ui.clone()).map_or_else(|| SharedString::from(UI_FONT), SharedString::from)
}

/// The font of code, ids and keys
pub fn code_font() -> SharedString {
    with(|r| r.code.clone()).map_or_else(|| SharedString::from(MONO_FONT), SharedString::from)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Interface,
    Code,
}

impl Kind {
    /// The app's own font under the name its makers gave it
    pub fn own_name(self) -> &'static str {
        match self {
            Kind::Interface => "IBM Plex Sans",
            Kind::Code => "IBM Plex Mono",
        }
    }

    pub fn chosen(self) -> Option<String> {
        with(|r| match self {
            Kind::Interface => r.ui.clone(),
            Kind::Code => r.code.clone(),
        })
    }

    /// The fonts of the list this computer has
    pub fn offered(self, cx: &App) -> Vec<&'static str> {
        let list: &[&'static str] = match self {
            Kind::Interface => &UI_FONTS,
            Kind::Code => &CODE_FONTS,
        };
        installed(list, &cx.text_system().all_font_names())
    }

    /// Takes a font (`None`: the app's own) and draws every window in it
    pub fn choose(self, font: Option<&str>, cx: &mut App) {
        let font = font.map(str::to_owned);
        change(|r| match self {
            Kind::Interface => r.ui = font,
            Kind::Code => r.code = font,
        });
        redraw(cx);
    }
}

fn installed(list: &[&'static str], have: &[String]) -> Vec<&'static str> {
    list.iter()
        .copied()
        .filter(|f| have.iter().any(|h| h.eq_ignore_ascii_case(f)))
        .collect()
}

fn redraw(cx: &mut App) {
    crate::ui::apply_theme(
        crate::ui::is_rtl(),
        crate::session::load_text_size().unwrap_or(16.),
        cx,
    );
    cx.refresh_windows();
}

/// Whether the colours of high contrast are in effect
pub fn high_contrast(cx: &App) -> bool {
    crate::ui::kit::theme_settings(cx).preset == HIGH_CONTRAST
}

/// Kept beside the theme: words are shaped where no `App` is at hand
static UNDERLINE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The theme was applied
pub(crate) fn theme_applied(cx: &App) {
    UNDERLINE.store(high_contrast(cx), std::sync::atomic::Ordering::Relaxed);
}

/// Links are underlined, not only coloured (high contrast)
pub fn links_underlined() -> bool {
    UNDERLINE.load(std::sync::atomic::Ordering::Relaxed)
}

/// High contrast on or off. Returns the size of the messages from now on.
pub fn set_high_contrast(on: bool, text_size: f32, cx: &mut App) -> f32 {
    if on == high_contrast(cx) {
        return text_size;
    }
    let mut next = crate::ui::kit::theme_settings(cx);
    let size;
    if on {
        let before = Before {
            preset: next.preset.clone(),
            dark: next.dark,
            accent: next.accent,
            text_size,
        };
        change(|r| r.before = Some(before));
        if let Some(preset) = crate::theme::library::appearance_preset(HIGH_CONTRAST) {
            next.apply_preset(&preset);
        }
        size = text_size.max(LARGER);
    } else {
        let before = with(|r| r.before.clone());
        let id = before
            .as_ref()
            .map_or("signature-dark", |b| b.preset.as_str());
        if let Some(preset) = crate::theme::library::appearance_preset(id)
            .or_else(|| crate::theme::library::appearance_preset("signature-dark"))
        {
            next.apply_preset(&preset);
        }
        if let Some(b) = &before {
            next.dark = b.dark;
            next.accent = b.accent;
        }
        size = size_after(before.as_ref(), text_size);
        change(|r| r.before = None);
    }
    crate::ui::settings::appearance::save_theme(&next, None);
    crate::ui::kit::set_theme(next, cx);
    size
}

/// The size to go back to: the one before, unless another was chosen since
fn size_after(before: Option<&Before>, now: f32) -> f32 {
    match before {
        Some(b) if (now - b.text_size.max(LARGER)).abs() < 0.1 => b.text_size,
        _ => now,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_fonts_of_this_computer_are_offered() {
        let have = [
            "Segoe UI".to_owned(),
            "arial".to_owned(),
            "Wingdings".to_owned(),
        ];
        assert_eq!(installed(&UI_FONTS, &have), ["Arial", "Segoe UI"]);
        assert!(installed(&CODE_FONTS, &have).is_empty());
    }

    #[test]
    fn high_contrast_is_a_theme_the_app_has() {
        let preset =
            crate::theme::library::appearance_preset(HIGH_CONTRAST).expect("high contrast");
        assert!(preset.dark);
    }

    #[test]
    fn the_size_before_comes_back_unless_changed_since() {
        let before = Before {
            preset: "graphite".into(),
            dark: true,
            accent: None,
            text_size: 16.,
        };
        assert_eq!(size_after(Some(&before), 18.), 16.);
        assert_eq!(size_after(Some(&before), 14.), 14.);
        assert_eq!(size_after(None, 18.), 18.);
    }
}
