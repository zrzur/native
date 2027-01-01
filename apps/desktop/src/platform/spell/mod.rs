//! The system's spell checker for `ui/spellcheck.rs`, behind
//! `zrzur_core::platform_spell::SpellEngine` (lane select):
//! - Windows: `ISpellCheckerFactory` (Windows 8 and later; the languages
//!   whose typing support is installed in Windows' settings);
//! - macOS: `NSSpellChecker` (the dictionaries in System Settings ›
//!   Keyboard › Text Input);
//! - Linux: Enchant 2 (`libenchant-2.so.2`, loaded at run time; Hunspell,
//!   Nuspell or Aspell dictionaries the distribution installed). Without
//!   Enchant nothing is checked.
//!
//! Each engine lives on the UI thread (COM apartment, AppKit main thread).

use zrzur_core::platform_spell::{NoSpelling, SpellEngine};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

/// This system's checker, or one that checks nothing.
pub fn system() -> Box<dyn SpellEngine> {
    #[cfg(windows)]
    let found: Option<Box<dyn SpellEngine>> =
        windows::Engine::new().map(|e| Box::new(e) as Box<dyn SpellEngine>);
    #[cfg(target_os = "macos")]
    let found: Option<Box<dyn SpellEngine>> =
        macos::Engine::new().map(|e| Box::new(e) as Box<dyn SpellEngine>);
    #[cfg(target_os = "linux")]
    let found: Option<Box<dyn SpellEngine>> =
        linux::Engine::new().map(|e| Box::new(e) as Box<dyn SpellEngine>);
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    let found: Option<Box<dyn SpellEngine>> = None;
    match found {
        Some(engine) => {
            log::info!("spell check: dictionaries {:?}", engine.languages());
            engine
        }
        None => {
            log::info!("spell check: no system spell checker");
            Box::new(NoSpelling)
        }
    }
}
