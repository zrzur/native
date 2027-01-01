//! (release 27, B1) Moving from the 26.5 desktop app (Tauri,
//! `cc.zrzur.ZrzurDesktop`). The Windows installer
//! (`packaging/windows/installer.nsi`, `MoveFromTauri`) removes that app,
//! takes over its shortcuts, its "open at login" and `zrzur://`, and leaves
//! the file `moved-from-tauri` in the data folder. Then:
//!
//! - [`import`], before the language is chosen: the few settings of the
//!   Tauri app's own file (`%APPDATA%\Zrzur\zrzur-desktop.json`, its
//!   `config.rs`) that mean the same here: the language, close to the tray,
//!   start in the tray, Zrzur's own title bar, spell check. Only where this
//!   app has none yet; never overwritten. The theme, notification choices
//!   and the sign-in lived in the old app's web page storage (WebView2) and
//!   are not read: the theme and notification choices come back with the
//!   account's synced settings after the sign-in.
//! - [`notice`], once the window is open: one note that the new app
//!   replaced the old one and asks for one sign-in; the file goes then.

use std::path::{Path, PathBuf};

use serde_json::Value;

/// Left by the installer when it replaced the Tauri app
const MARKER: &str = "moved-from-tauri";

fn marker() -> PathBuf {
    crate::session::data_dir().join(MARKER)
}

/// The Tauri app's settings file (its `config.rs` `path()`)
fn tauri_config() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("Zrzur").join("zrzur-desktop.json"))
}

/// Before GPUI: carry the old app's settings over, once the installer said
/// it replaced it (the marker stays for [`notice`]).
pub fn import() {
    if !marker().exists() {
        return;
    }
    let Some(old) = tauri_config()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
    else {
        return;
    };
    let done = import_into(&old, &crate::session::data_dir());
    if !done.is_empty() {
        log::info!("moved from the 26.5 app: carried over {}", done.join(", "));
    }
}

/// What of `old` was written into `data` (the names, for the log)
fn import_into(old: &Value, data: &Path) -> Vec<&'static str> {
    let mut done = vec![];
    // the language, when this app has not saved one (session.rs `locale`)
    let locale = data.join("locale");
    if !locale.exists()
        && let Some(l) = old["language"]
            .as_str()
            .and_then(zrzur_i18n::Locale::from_tag)
        && std::fs::write(&locale, l.code()).is_ok()
    {
        done.push("language");
    }
    // the window's settings, when this app has no settings file yet
    // (desktop/mod.rs `desktop.json`)
    let file = data.join("desktop.json");
    if !file.exists() {
        let mut c = crate::desktop::DesktopConfig::default();
        let mut any = false;
        let mut take = |key: &str, slot: &mut bool| {
            if let Some(v) = old[key].as_bool() {
                *slot = v;
                any = true;
            }
        };
        take("minimiseToTray", &mut c.minimise_to_tray);
        take("startMinimisedToTray", &mut c.start_minimised_to_tray);
        take("customFrame", &mut c.custom_frame);
        take("spellchecker", &mut c.spellchecker);
        if any
            && let Ok(text) = serde_json::to_string_pretty(&c)
            && std::fs::write(&file, text).is_ok()
        {
            done.push("desktop settings");
        }
    }
    done
}

/// After the window opened: the one note, then the marker goes.
pub fn notice(cx: &mut gpui::App) {
    let marker = marker();
    if !marker.exists() {
        return;
    }
    let _ = std::fs::remove_file(&marker);
    use zrzur_i18n::t;
    let note = crate::ui::kit::snackbar::SnackbarItem::new(t("Welcome to the new Zrzur app").into_owned())
        .content(|| {
            use gpui::{IntoElement as _, ParentElement as _, Styled as _};
            gpui_component::v_flex()
                .gap(gpui::px(2.))
                .child(crate::ui::dir_text::says(t("Welcome to the new Zrzur app")))
                .child(gpui::div().text_size(gpui::px(12.)).opacity(0.8).child(crate::ui::dir_text::says(t(
                    "It replaces the old desktop app. Your settings came along; sign in once more to continue.",
                ))))
                .into_any_element()
        })
        .closeable()
        .auto_close(30_000);
    crate::ui::kit::snackbar::Snackbars::show(note, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("zrzur-moved-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn carries_language_and_window_settings() {
        let dir = folder("carry");
        let old = serde_json::json!({
            "firstLaunch": false, "language": "ar", "minimiseToTray": false,
            "startMinimisedToTray": true, "customFrame": false, "spellchecker": false,
        });
        let done = import_into(&old, &dir);
        assert_eq!(done, vec!["language", "desktop settings"]);
        assert_eq!(std::fs::read_to_string(dir.join("locale")).unwrap(), "ar");
        let c: crate::desktop::DesktopConfig =
            serde_json::from_str(&std::fs::read_to_string(dir.join("desktop.json")).unwrap())
                .unwrap();
        assert!(
            !c.minimise_to_tray && c.start_minimised_to_tray && !c.custom_frame && !c.spellchecker
        );
        // the rest keeps this app's defaults (optional ones off since 27.0.1)
        assert!(!c.crash_notice && c.update_check && !c.crash_dumps);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn never_overwrites_and_skips_unknown_languages() {
        let dir = folder("keep");
        std::fs::write(dir.join("locale"), "de").unwrap();
        std::fs::write(dir.join("desktop.json"), "{}").unwrap();
        let old = serde_json::json!({ "language": "ar", "minimiseToTray": false });
        assert!(import_into(&old, &dir).is_empty());
        assert_eq!(std::fs::read_to_string(dir.join("locale")).unwrap(), "de");
        assert_eq!(
            std::fs::read_to_string(dir.join("desktop.json")).unwrap(),
            "{}"
        );

        let dir2 = folder("unknown");
        assert!(import_into(&serde_json::json!({ "language": "", "other": 1 }), &dir2).is_empty());
        assert!(!dir2.join("locale").exists() && !dir2.join("desktop.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }
}
