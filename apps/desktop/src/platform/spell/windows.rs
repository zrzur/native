//! Windows' spell checker (`ISpellCheckerFactory`, Windows 8 and later).

use std::collections::HashMap;

use windows::Win32::Globalization::{
    CORRECTIVE_ACTION_NONE, IEnumSpellingError, ISpellChecker, ISpellCheckerFactory,
    ISpellingError, SpellCheckerFactory,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IEnumString,
};
use windows::core::{HSTRING, PCWSTR, PWSTR};
use zrzur_core::platform_spell::SpellEngine;

pub struct Engine {
    factory: ISpellCheckerFactory,
    /// language tags Windows has a dictionary for ("en-US", "ar-SA", …)
    supported: Vec<String>,
    /// a checker per language tag, made on first use
    checkers: HashMap<String, Option<ISpellChecker>>,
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
    /// `None` when Windows has no spell checker.
    pub fn new() -> Option<Engine> {
        // SAFETY: COM is initialised on the UI thread (GPUI's OleInitialize)
        let factory: ISpellCheckerFactory =
            unsafe { CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER) }.ok()?;
        let supported = unsafe { factory.SupportedLanguages() }
            .map(strings)
            .unwrap_or_default();
        Some(Engine {
            factory,
            supported,
            checkers: HashMap::new(),
        })
    }

    fn checker(&mut self, tag: &str) -> Option<ISpellChecker> {
        if !self.checkers.contains_key(tag) {
            let made = wide(tag, |t| unsafe { self.factory.CreateSpellChecker(t) }).ok();
            self.checkers.insert(tag.to_owned(), made);
        }
        self.checkers.get(tag).cloned().flatten()
    }
}

impl SpellEngine for Engine {
    fn languages(&self) -> Vec<String> {
        self.supported.clone()
    }

    fn misspelled(&mut self, tag: &str, word: &str) -> Option<bool> {
        let checker = self.checker(tag)?;
        let errors: IEnumSpellingError = wide(word, |w| unsafe { checker.Check(w) }).ok()?;
        let mut error: Option<ISpellingError> = None;
        // SAFETY: one out slot; S_FALSE (no more) leaves it empty
        let hr = unsafe { errors.Next(&mut error) };
        Some(
            hr.is_ok()
                && error.is_some_and(|e| {
                    unsafe { e.CorrectiveAction() }.is_ok_and(|a| a != CORRECTIVE_ACTION_NONE)
                }),
        )
    }

    fn suggest(&mut self, tag: &str, word: &str) -> Vec<String> {
        let Some(checker) = self.checker(tag) else {
            return Vec::new();
        };
        wide(word, |w| unsafe { checker.Suggest(w) })
            .map(strings)
            .unwrap_or_default()
    }

    /// Windows keeps it in the user's dictionary, for every app.
    fn learn(&mut self, tag: &str, word: &str) {
        if let Some(checker) = self.checker(tag) {
            let _ = wide(word, |w| unsafe { checker.Add(w) });
        }
    }
}
