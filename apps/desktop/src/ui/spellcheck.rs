//! Spell checking in text fields: the desktop app's "Spell check" setting
//! (`settings/user/Native.tsx`, `DesktopConfig.spellchecker`; Electron
//! checks with the system's dictionaries).
//!
//! `gpui_base`'s text fields underline the words a [`SpellChecker`] reports
//! (the red wavy error underline) and put its guesses and "Learn Spelling"
//! at the top of their context menu. The checker here asks the system's
//! spell checker (`platform/spell`: Windows `ISpellChecker`, macOS
//! `NSSpellChecker`, Linux Enchant), with the dictionaries installed there:
//! - Arabic words are checked in Arabic, Cyrillic ones in Russian;
//! - Latin words in the app's language (German, French, Spanish) and in
//!   English: a word is marked only when neither knows it, so English in a
//!   German message is not flagged;
//! - Chinese and words in languages the system has no dictionary for are left
//!   alone, as are links, mentions (`<@…>`, `@…`, `#…`), `:emoji:`, commands
//!   and words with digits.
//!
//! Each word's answer is remembered, so checking again after a key press
//! costs a lookup per word. Off when the setting is off.

use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{App, SharedString};
use gpui_component::input::SpellChecker;

static ENABLED: AtomicBool = AtomicBool::new(true);

/// Turns checking on or off (the "Spell check" setting).
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
    // (lane toggles) off: the system checker and its cache are let go (made
    // again on the next check once it is back on). Called on the UI thread,
    // where the engine lives.
    if !on {
        engine::unload();
    }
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

/// The text fields' own menu (spelling guesses, "Learn Spelling", Cut,
/// Copy, Paste, Select All) comes from gpui-component's translations
/// (`locales/ui.yml`, rust-i18n): follow the app's language. Call after
/// `zrzur_i18n::set_locale`. gpui-component has Arabic, Spanish, French,
/// Russian and Simplified Chinese ("zh-CN"); German falls back to English
/// there until gpui-component adds it.
pub fn sync_menu_locale() {
    let code = zrzur_i18n::locale().code();
    gpui_component::set_locale(if code == "zh-Hans" { "zh-CN" } else { code });
}

/// The checker to give a text field: `TextareaState::new(..).spell_checker(spellcheck::checker())`.
pub fn checker() -> SystemSpelling {
    SystemSpelling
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
        engine::with(|e| {
            words
                .into_iter()
                .filter(|r| e.is_misspelled(&text[r.clone()]))
                .collect()
        })
        .unwrap_or_default()
    }

    fn guesses(&self, word: &str, _: &App) -> Vec<SharedString> {
        if !enabled() {
            return Vec::new();
        }
        engine::with(|e| e.guesses(word)).unwrap_or_default()
    }

    fn learn(&self, word: &str, _: &mut App) {
        engine::with(|e| e.learn(word));
    }
}

use zrzur_core::platform_spell::script_of;

/// The words of `text` worth checking, as byte ranges.
fn words(text: &str) -> Vec<Range<usize>> {
    use unicode_segmentation::UnicodeSegmentation as _;
    let mut out = Vec::new();
    let mut in_code = false;
    for (start, token) in
        text.split_word_bound_indices()
            .fold(Vec::<(usize, &str)>::new(), |mut acc, (i, w)| {
                // whole whitespace-separated tokens, to skip links and mentions
                if w.chars().all(char::is_whitespace) {
                    acc.push((i, w));
                } else if let Some(last) = acc
                    .last_mut()
                    .filter(|(_, l)| !l.chars().all(char::is_whitespace))
                {
                    last.1 = &text[last.0..i + w.len()];
                } else {
                    acc.push((i, w));
                }
                acc
            })
    {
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
            if w.chars().count() < 2 || w.chars().any(|c| c.is_numeric()) || script_of(w).is_none()
            {
                continue;
            }
            out.push(start + i..start + i + w.len());
        }
    }
    out
}

/// The system's checker (`platform/spell`, one per OS behind
/// `zrzur_core::platform_spell`) with the choice of dictionaries and a
/// cache of answers; the same on every system.
mod engine {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use gpui::SharedString;
    use zrzur_core::platform_spell::{SpellEngine, pick_tags, script_of};

    /// At most this many words remembered; then it starts over.
    const CACHE_MAX: usize = 20_000;

    pub struct Engine {
        system: Box<dyn SpellEngine>,
        /// the dictionaries the system has
        supported: Vec<String>,
        /// (dictionary, word) → misspelled
        cache: HashMap<(String, String), bool>,
    }

    thread_local! {
        static ENGINE: RefCell<Option<Option<Engine>>> = const { RefCell::new(None) };
    }

    /// (lane toggles) Drops the engine of this thread, if one was made.
    pub fn unload() {
        let _ = ENGINE.try_with(|cell| {
            if let Ok(mut slot) = cell.try_borrow_mut() {
                *slot = None;
            }
        });
    }

    /// Runs `f` with the engine (made on first use, on the UI thread; `None`
    /// when the system has no dictionaries).
    pub fn with<R>(f: impl FnOnce(&mut Engine) -> R) -> Option<R> {
        ENGINE.with(|cell| {
            let mut slot = cell.borrow_mut();
            let engine = slot.get_or_insert_with(|| {
                let system = crate::platform::spell::system();
                let supported = system.languages();
                (!supported.is_empty()).then(|| Engine {
                    system,
                    supported,
                    cache: HashMap::new(),
                })
            });
            engine.as_mut().map(f)
        })
    }

    impl Engine {
        fn tags(&self, word: &str) -> Vec<String> {
            match script_of(word) {
                Some(script) => pick_tags(&self.supported, zrzur_i18n::locale().code(), script),
                None => Vec::new(),
            }
        }

        fn misspelled_in(&mut self, tag: &str, word: &str) -> bool {
            let key = (tag.to_owned(), word.to_owned());
            if let Some(found) = self.cache.get(&key) {
                return *found;
            }
            let wrong = self.system.misspelled(tag, word).unwrap_or(false);
            if self.cache.len() >= CACHE_MAX {
                self.cache.clear();
            }
            self.cache.insert(key, wrong);
            wrong
        }

        /// Misspelled in every dictionary it is checked against (and there is one).
        pub fn is_misspelled(&mut self, word: &str) -> bool {
            let tags = self.tags(word);
            !tags.is_empty() && tags.iter().all(|t| self.misspelled_in(t, word))
        }

        pub fn guesses(&mut self, word: &str) -> Vec<SharedString> {
            let mut out: Vec<SharedString> = Vec::new();
            for tag in self.tags(word) {
                for s in self.system.suggest(&tag, word) {
                    if !s.is_empty() && s != word && !out.iter().any(|o| o.as_ref() == s) {
                        out.push(s.into());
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
        /// language (the system keeps it, for every app).
        pub fn learn(&mut self, word: &str) {
            if let Some(tag) = self.tags(word).into_iter().next() {
                self.system.learn(&tag, word);
            }
            self.cache.retain(|(_, w), _| w != word);
        }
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
        assert_eq!(
            picked("مرحبا بالعالم, hello!"),
            vec!["مرحبا", "بالعالم", "hello"]
        );
        assert_eq!(picked("你好 hello"), vec!["hello"]);
    }
}
