//! macOS' spell checker (`NSSpellChecker`, AppKit). Called on the main
//! thread only (the UI thread GPUI runs on).
//!
//! Lane select wrote this on Windows: it is compiled by the macOS check
//! (`scripts/build.sh --check-mac`, lane xplat), not yet run on a Mac.

use objc2::rc::Retained;
use objc2_app_kit::NSSpellChecker;
use objc2_foundation::{NSArray, NSRange, NSString};
use zrzur_core::platform_spell::SpellEngine;

pub struct Engine {
    checker: Retained<NSSpellChecker>,
}

fn list(array: &NSArray<NSString>) -> Vec<String> {
    (0..array.count())
        .map(|i| array.objectAtIndex(i).to_string())
        .collect()
}

impl Engine {
    pub fn new() -> Option<Engine> {
        Some(Engine {
            checker: NSSpellChecker::sharedSpellChecker(),
        })
    }
}

impl SpellEngine for Engine {
    /// "en", "en_GB", "de", "ar" …
    fn languages(&self) -> Vec<String> {
        list(&self.checker.availableLanguages())
    }

    fn misspelled(&mut self, tag: &str, word: &str) -> Option<bool> {
        let word = NSString::from_str(word);
        let lang = NSString::from_str(tag);
        // SAFETY: word_count may be null
        let range = unsafe {
            self.checker
                .checkSpellingOfString_startingAt_language_wrap_inSpellDocumentWithTag_wordCount(
                    &word,
                    0,
                    Some(&lang),
                    false,
                    0,
                    std::ptr::null_mut(),
                )
        };
        Some(range.length > 0)
    }

    fn suggest(&mut self, tag: &str, word: &str) -> Vec<String> {
        let text = NSString::from_str(word);
        let lang = NSString::from_str(tag);
        let range = NSRange::new(0, text.length());
        self.checker
            .guessesForWordRange_inString_language_inSpellDocumentWithTag(
                range,
                &text,
                Some(&lang),
                0,
            )
            .map(|a| list(&a))
            .unwrap_or_default()
    }

    /// Into the user's dictionary (macOS keeps one for every language).
    fn learn(&mut self, _: &str, word: &str) {
        self.checker.learnWord(&NSString::from_str(word));
    }
}
