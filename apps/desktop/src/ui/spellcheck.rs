//! Spell checking in text fields: the desktop app's "Spell check" setting
//! (`settings/user/Native.tsx`, `DesktopConfig.spellchecker`; Electron
//! checks with the system's dictionaries).
//!
//! `gpui_base`'s text fields underline the words a [`SpellChecker`] reports
//! (the red wavy error underline) and put its guesses and "Learn Spelling"
//! at the top of their context menu. The checker here asks Windows'
//! spell checker (`ISpellCheckerFactory`, Windows 8 and later), which knows
//! the languages whose typing support is installed in Windows:
//! - Arabic words are checked in Arabic, Cyrillic ones in Russian;
//! - Latin words in the app's language (German, French, Spanish) and in
//!   English: a word is marked only when neither knows it, so English in a
//!   German message is not flagged;
//! - Chinese and words in languages Windows has no dictionary for are left
//!   alone, as are links, mentions (`<@…>`, `@…`, `#…`), `:emoji:`, commands
//!   and words with digits.
//!
//! Each word's answer is remembered, so checking again after a key press
//! costs a lookup per word. Off when the setting is off.

use std::ops::Range;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{App, SharedString};
use gpui_component::input::SpellChecker;

static ENABLED: AtomicBool = AtomicBool::new(true);

/// Turns checking on or off (the "Spell check" setting).
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

pub fn enabled() -> bool {
    // the saved setting, read once
    static LOADED: std::sync::Once = std::sync::Once::new();
    LOADED.call_once(|| {
        if !crate::desktop::load().spellchecker {
            ENABLED.store(false, Ordering::Relaxed);
        }
    });
    ENABLED.load(Ordering::Relaxed)
}

/// The checker to give a text field: `TextareaState::new(..).spell_checker(spellcheck::checker())`.
pub fn checker() -> SystemSpelling {
    SystemSpelling
}

/// The same, shared, for `set_spell_checker`.
pub fn shared() -> Rc<dyn SpellChecker> {
    Rc::new(SystemSpelling)
}

/// Checks with the system's dictionaries (see the module notes).
pub struct SystemSpelling;

impl SpellChecker for SystemSpelling {
    fn misspelled_words(&self, text: &str, _: &App) -> Vec<Range<usize>> {
        if !enabled() {
            return Vec::new();
        }
        let words = words(text);
        if words.is_empty() {
            return Vec::new();
        }
        engine::with(|e| words.into_iter().filter(|r| e.is_misspelled(&text[r.clone()])).collect()).unwrap_or_default()
    }

    fn guesses(&self, word: &str, _: &App) -> Vec<SharedString> {
        engine::with(|e| e.guesses(word)).unwrap_or_default()
    }

    fn learn(&self, word: &str, _: &mut App) {
        engine::with(|e| e.learn(word));
    }
}

/// Which dictionaries a word is checked against.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Script {
    Latin,
    Arabic,
    Cyrillic,
}

fn script_of(word: &str) -> Option<Script> {
    let c = word.chars().find(|c| c.is_alphabetic())?;
    match c as u32 {
        0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => Some(Script::Arabic),
        0x0400..=0x052F => Some(Script::Cyrillic),
        _ if c.is_ascii_alphabetic() || (0x00C0..=0x024F).contains(&(c as u32)) => Some(Script::Latin),
        _ => None,
    }
}

/// The words of `text` worth checking, as byte ranges.
fn words(text: &str) -> Vec<Range<usize>> {
    use unicode_segmentation::UnicodeSegmentation as _;
    let mut out = Vec::new();
    let mut in_code = false;
    for (start, token) in text.split_word_bound_indices().fold(Vec::<(usize, &str)>::new(), |mut acc, (i, w)| {
        // whole whitespace-separated tokens, to skip links and mentions
        if w.chars().all(char::is_whitespace) {
            acc.push((i, w));
        } else if let Some(last) = acc.last_mut().filter(|(_, l)| !l.chars().all(char::is_whitespace)) {
            last.1 = &text[last.0..i + w.len()];
        } else {
            acc.push((i, w));
        }
        acc
    }) {
        if token.chars().all(char::is_whitespace) {
            continue;
        }
        // `code` is not prose
        let ticks = token.matches('`').count();
        let was_code = in_code;
        if ticks % 2 == 1 {
            in_code = !in_code;
        }
        if was_code || ticks > 0 {
            continue;
        }
        if token.contains("://")
            || token.starts_with("www.")
            || token.contains('@')
            || token.starts_with(['<', '#', ':', '/', '!'])
            || token.contains(['_', '\\', '|'])
        {
            continue;
        }
        for (i, w) in token.unicode_word_indices() {
            if w.chars().count() < 2 || w.chars().any(|c| c.is_numeric()) || script_of(w).is_none() {
                continue;
            }
            out.push(start + i..start + i + w.len());
        }
    }
    out
}

#[cfg(windows)]
mod engine {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use gpui::SharedString;
    use windows::Win32::Globalization::{
        CORRECTIVE_ACTION_NONE, IEnumSpellingError, ISpellChecker, ISpellCheckerFactory, ISpellingError,
        SpellCheckerFactory,
    };
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IEnumString};
    use windows::core::{HSTRING, PCWSTR, PWSTR};

    use super::Script;

    /// At most this many words remembered; then it starts over.
    const CACHE_MAX: usize = 20_000;

    pub struct Engine {
        factory: ISpellCheckerFactory,
        /// language tags Windows has a dictionary for ("en-US", "ar-SA", …)
        supported: Vec<String>,
        /// a checker per language tag, made on first use
        checkers: HashMap<String, Option<ISpellChecker>>,
        /// (language tag, word) → misspelled
        cache: HashMap<(String, String), bool>,
    }

    thread_local! {
        static ENGINE: RefCell<Option<Option<Engine>>> = const { RefCell::new(None) };
    }

    /// Runs `f` with the engine (made on first use, on this thread; `None`
    /// when Windows has no spell checker).
    pub fn with<R>(f: impl FnOnce(&mut Engine) -> R) -> Option<R> {
        ENGINE.with(|cell| {
            let mut slot = cell.borrow_mut();
            let engine = slot.get_or_insert_with(Engine::new);
            engine.as_mut().map(f)
        })
    }

    /// A wide, NUL-terminated copy of `s`, alive while `f` runs.
    fn wide<R>(s: &str, f: impl FnOnce(PCWSTR) -> R) -> R {
        let h = HSTRING::from(s);
        f(PCWSTR(h.as_ptr()))
    }

    fn take_string(p: PWSTR) -> String {
        if p.is_null() {
            return String::new();
        }
        // SAFETY: a string the spell checker allocated with CoTaskMemAlloc
        let s = unsafe { p.to_string() }.unwrap_or_default();
        unsafe { CoTaskMemFree(Some(p.0 as *const _)) };
        s
    }

    fn strings(list: IEnumString) -> Vec<String> {
        let mut out = Vec::new();
        loop {
            let mut item = [PWSTR::null()];
            let mut fetched = 0u32;
            // SAFETY: one slot, filled with a CoTaskMemAlloc'd string
            let hr = unsafe { list.Next(&mut item, Some(&mut fetched)) };
            if hr.is_err() || fetched == 0 {
                break;
            }
            out.push(take_string(item[0]));
        }
        out
    }

    impl Engine {
        fn new() -> Option<Engine> {
            // SAFETY: COM is initialised on the UI thread (GPUI's OleInitialize)
            let factory: ISpellCheckerFactory = unsafe { CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER) }.ok()?;
            let supported = unsafe { factory.SupportedLanguages() }.map(strings).unwrap_or_default();
            log::info!("spell check: dictionaries {supported:?}");
            Some(Engine { factory, supported, checkers: HashMap::new(), cache: HashMap::new() })
        }

        /// The tag of an installed dictionary for `lang` ("de"), the one of
        /// the app's region first.
        fn tag_for(&self, lang: &str, preferred: &[&str]) -> Option<String> {
            preferred
                .iter()
                .find(|p| self.supported.iter().any(|s| s.eq_ignore_ascii_case(p)))
                .map(|p| p.to_string())
                .or_else(|| {
                    self.supported
                        .iter()
                        .find(|s| s.split('-').next().is_some_and(|l| l.eq_ignore_ascii_case(lang)))
                        .cloned()
                })
        }

        /// The dictionaries a word in `script` is checked against, the
        /// app's language first.
        fn tags(&self, script: Script) -> Vec<String> {
            let app = zrzur_i18n::locale().code().to_ascii_lowercase();
            let app_lang = app.split(['-', '_']).next().unwrap_or("en").to_owned();
            match script {
                Script::Arabic => self.tag_for("ar", &["ar-SA", "ar-EG", "ar-AE"]).into_iter().collect(),
                Script::Cyrillic => self.tag_for("ru", &["ru-RU"]).into_iter().collect(),
                Script::Latin => {
                    let mut out = Vec::new();
                    if matches!(app_lang.as_str(), "de" | "fr" | "es") {
                        let pref: &[&str] = match app_lang.as_str() {
                            "de" => &["de-DE", "de-AT", "de-CH"],
                            "fr" => &["fr-FR"],
                            _ => &["es-ES", "es-MX"],
                        };
                        out.extend(self.tag_for(&app_lang, pref));
                    }
                    // British and American spellings both pass
                    for en in ["en-GB", "en-US"] {
                        if self.supported.iter().any(|s| s.eq_ignore_ascii_case(en)) {
                            out.push(en.to_owned());
                        }
                    }
                    if out.is_empty() {
                        out.extend(self.tag_for("en", &[]));
                    }
                    // no English or app-language dictionary in Windows: the
                    // Latin one it has (as Electron checks in the system's)
                    if out.is_empty() {
                        let latin = |t: &&String| {
                            let l = t.split('-').next().unwrap_or("").to_ascii_lowercase();
                            !matches!(l.as_str(), "ar" | "fa" | "ur" | "he" | "ru" | "uk" | "bg" | "sr" | "el" | "zh" | "ja" | "ko" | "th" | "hi")
                        };
                        let main = |t: &&String| {
                            let mut p = t.split('-');
                            matches!((p.next(), p.next()), (Some(l), Some(r)) if l.eq_ignore_ascii_case(r))
                        };
                        out.extend(
                            self.supported.iter().filter(latin).find(main).or_else(|| self.supported.iter().find(latin)).cloned(),
                        );
                    }
                    out.dedup();
                    out
                }
            }
        }

        fn checker(&mut self, tag: &str) -> Option<ISpellChecker> {
            if !self.checkers.contains_key(tag) {
                let made = wide(tag, |t| unsafe { self.factory.CreateSpellChecker(t) }).ok();
                self.checkers.insert(tag.to_owned(), made);
            }
            self.checkers.get(tag).cloned().flatten()
        }

        fn misspelled_in(&mut self, tag: &str, word: &str) -> bool {
            let key = (tag.to_owned(), word.to_owned());
            if let Some(found) = self.cache.get(&key) {
                return *found;
            }
            let Some(checker) = self.checker(tag) else { return false };
            let wrong = wide(word, |w| unsafe { checker.Check(w) }).ok().is_some_and(|errors: IEnumSpellingError| {
                let mut error: Option<ISpellingError> = None;
                // SAFETY: one out slot; S_FALSE (no more) leaves it empty
                let hr = unsafe { errors.Next(&mut error) };
                hr.is_ok()
                    && error.is_some_and(|e| unsafe { e.CorrectiveAction() }.is_ok_and(|a| a != CORRECTIVE_ACTION_NONE))
            });
            if self.cache.len() >= CACHE_MAX {
                self.cache.clear();
            }
            self.cache.insert(key, wrong);
            wrong
        }

        /// Misspelled in every dictionary it is checked against (and there is one).
        pub fn is_misspelled(&mut self, word: &str) -> bool {
            let Some(script) = super::script_of(word) else { return false };
            let tags = self.tags(script);
            !tags.is_empty() && tags.iter().all(|t| self.misspelled_in(t, word))
        }

        pub fn guesses(&mut self, word: &str) -> Vec<SharedString> {
            let Some(script) = super::script_of(word) else { return Vec::new() };
            let mut out: Vec<SharedString> = Vec::new();
            for tag in self.tags(script) {
                let Some(checker) = self.checker(&tag) else { continue };
                if let Ok(list) = wide(word, |w| unsafe { checker.Suggest(w) }) {
                    for s in strings(list) {
                        if !s.is_empty() && s != word && !out.iter().any(|o| o.as_ref() == s) {
                            out.push(s.into());
                        }
                    }
                }
                if out.len() >= 6 {
                    break;
                }
            }
            out.truncate(6);
            out
        }

        /// "Learn Spelling": into the user's dictionary of the word's first
        /// language (Windows keeps it, for every app).
        pub fn learn(&mut self, word: &str) {
            let Some(script) = super::script_of(word) else { return };
            if let Some(tag) = self.tags(script).into_iter().next()
                && let Some(checker) = self.checker(&tag)
            {
                let _ = wide(word, |w| unsafe { checker.Add(w) });
            }
            self.cache.retain(|(_, w), _| w != word);
        }
    }
}

#[cfg(not(windows))]
mod engine {
    use gpui::SharedString;

    pub struct Engine;

    impl Engine {
        pub fn is_misspelled(&mut self, _: &str) -> bool {
            false
        }
        pub fn guesses(&mut self, _: &str) -> Vec<SharedString> {
            Vec::new()
        }
        pub fn learn(&mut self, _: &str) {}
    }

    /// No system spell checker wired up here yet.
    pub fn with<R>(_: impl FnOnce(&mut Engine) -> R) -> Option<R> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picked(text: &str) -> Vec<&str> {
        words(text).into_iter().map(|r| &text[r]).collect()
    }

    #[test]
    fn skips_links_mentions_code_and_numbers() {
        assert_eq!(
            picked("helo https://x.com/abc <@01ABC> `codez` wrld2 :smile: #general ok"),
            vec!["helo", "ok"]
        );
    }

    #[test]
    fn arabic_and_mixed_words() {
        assert_eq!(picked("مرحبا بالعالم, hello!"), vec!["مرحبا", "بالعالم", "hello"]);
        assert_eq!(script_of("مرحبا"), Some(Script::Arabic));
        assert_eq!(script_of("привет"), Some(Script::Cyrillic));
        assert_eq!(script_of("größe"), Some(Script::Latin));
        assert_eq!(script_of("你好"), None);
    }
}
