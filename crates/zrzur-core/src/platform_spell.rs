//! Spell checking as a platform service (lane select): the OS's own
//! dictionaries behind one trait, so the text fields' code is the same on
//! every system. The desktop app implements [`SpellEngine`] per OS
//! (`apps/desktop/src/platform/spell/`: Windows `ISpellChecker`, macOS
//! `NSSpellChecker`, Linux Enchant); phones check spelling in their own
//! native text fields and need nothing here.
//!
//! Not part of [`crate::platform::Platform`]: the checkers are tied to the
//! UI thread (COM, AppKit), so the app keeps its engine there.

/// One system's spell checker.
pub trait SpellEngine {
    /// The dictionaries it has, as the system names them ("en-US", "en_GB",
    /// "de", "ar-SA"). [`pick_tags`] chooses among these.
    fn languages(&self) -> Vec<String>;
    /// `Some(true)` when `word` is misspelled in `tag`'s dictionary,
    /// `Some(false)` when it is known, `None` when it cannot tell.
    fn misspelled(&mut self, tag: &str, word: &str) -> Option<bool>;
    /// Corrections, best first.
    fn suggest(&mut self, tag: &str, word: &str) -> Vec<String>;
    /// Adds `word` to the user's own dictionary for `tag`.
    fn learn(&mut self, tag: &str, word: &str);
}

/// Checks nothing: systems with no spell checker found.
pub struct NoSpelling;

impl SpellEngine for NoSpelling {
    fn languages(&self) -> Vec<String> {
        Vec::new()
    }
    fn misspelled(&mut self, _: &str, _: &str) -> Option<bool> {
        None
    }
    fn suggest(&mut self, _: &str, _: &str) -> Vec<String> {
        Vec::new()
    }
    fn learn(&mut self, _: &str, _: &str) {}
}

/// Which dictionaries a word is checked against.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Script {
    Latin,
    Arabic,
    Cyrillic,
}

/// The script of a word's first letter; `None` for scripts not checked
/// (Chinese, Japanese, …).
pub fn script_of(word: &str) -> Option<Script> {
    let c = word.chars().find(|c| c.is_alphabetic())?;
    match c as u32 {
        0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => {
            Some(Script::Arabic)
        }
        0x0400..=0x052F => Some(Script::Cyrillic),
        _ if c.is_ascii_alphabetic() || (0x00C0..=0x024F).contains(&(c as u32)) => {
            Some(Script::Latin)
        }
        _ => None,
    }
}

/// "en_GB" and "en-gb" are the same tag.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.chars()
            .zip(b.chars())
            .all(|(x, y)| x.eq_ignore_ascii_case(&y) || matches!((x, y), ('-', '_') | ('_', '-')))
}

fn lang_of(tag: &str) -> String {
    tag.split(['-', '_'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// The installed tag for `lang`: one of `preferred` first, then any of that
/// language.
fn tag_for(supported: &[String], lang: &str, preferred: &[&str]) -> Option<String> {
    preferred
        .iter()
        .find_map(|p| supported.iter().find(|s| same(s, p)))
        .or_else(|| supported.iter().find(|s| lang_of(s) == lang))
        .cloned()
}

/// The dictionaries (from `supported`) a word in `script` is checked
/// against, the app's language (`app_lang`, "de", "zh-Hans") first. A word
/// counts as misspelled only when every one of them flags it, so English in
/// a German message is not marked.
///
/// Latin words are checked only in the app's language and in English, as
/// the browser's checker follows its own language: never in another Latin
/// dictionary the system happens to have (an English app on a German
/// Windows with only German dictionaries marked every English word).
/// Without one of those, Latin words are left alone.
pub fn pick_tags(supported: &[String], app_lang: &str, script: Script) -> Vec<String> {
    let app = lang_of(app_lang);
    match script {
        Script::Arabic => tag_for(supported, "ar", &["ar-SA", "ar-EG", "ar-AE", "ar"])
            .into_iter()
            .collect(),
        Script::Cyrillic => tag_for(supported, "ru", &["ru-RU", "ru"])
            .into_iter()
            .collect(),
        Script::Latin => {
            let mut out = Vec::new();
            let pref: &[&str] = match app.as_str() {
                "de" => &["de-DE", "de-AT", "de-CH"],
                "fr" => &["fr-FR"],
                "es" => &["es-ES", "es-MX"],
                _ => &[],
            };
            if !pref.is_empty() {
                out.extend(tag_for(supported, &app, pref));
            }
            // British and American spellings both pass
            for en in ["en-GB", "en-US"] {
                if let Some(t) = supported.iter().find(|s| same(s, en)) {
                    out.push(t.clone());
                }
            }
            if !out.iter().any(|t| lang_of(t) == "en") {
                out.extend(tag_for(supported, "en", &[]));
            }
            out.dedup();
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn scripts() {
        assert_eq!(script_of("مرحبا"), Some(Script::Arabic));
        assert_eq!(script_of("привет"), Some(Script::Cyrillic));
        assert_eq!(script_of("größe"), Some(Script::Latin));
        assert_eq!(script_of("你好"), None);
    }

    #[test]
    fn picks_app_language_and_english() {
        let s = tags(&["en-US", "en-GB", "de-AT", "de-DE", "ar-SA"]);
        assert_eq!(
            pick_tags(&s, "de", Script::Latin),
            vec!["de-DE", "en-GB", "en-US"]
        );
        assert_eq!(pick_tags(&s, "en", Script::Latin), vec!["en-GB", "en-US"]);
        assert_eq!(pick_tags(&s, "ar", Script::Arabic), vec!["ar-SA"]);
        assert!(pick_tags(&s, "ar", Script::Cyrillic).is_empty());
    }

    #[test]
    fn mac_and_enchant_names() {
        let s = tags(&["en", "en_GB", "de", "ar"]);
        assert_eq!(pick_tags(&s, "de", Script::Latin), vec!["de", "en_GB"]);
        assert_eq!(pick_tags(&s, "fr", Script::Latin), vec!["en_GB"]);
        assert_eq!(pick_tags(&s, "ar", Script::Arabic), vec!["ar"]);
    }

    #[test]
    fn follows_the_app_language_only() {
        // a German Windows (only German dictionaries): an English, Arabic
        // or French app does not check English text in German
        let s = tags(&["de-AT", "de-CH", "de-DE", "de-LI", "de-LU"]);
        assert!(pick_tags(&s, "en", Script::Latin).is_empty());
        assert!(pick_tags(&s, "ar", Script::Latin).is_empty());
        assert!(pick_tags(&s, "fr", Script::Latin).is_empty());
        // a German app does
        assert_eq!(pick_tags(&s, "de", Script::Latin), vec!["de-DE"]);
        assert!(pick_tags(&tags(&["ar-SA"]), "en", Script::Latin).is_empty());
        // an English app with English: English only, never the German one
        let s = tags(&["de-DE", "en-US"]);
        assert_eq!(pick_tags(&s, "en", Script::Latin), vec!["en-US"]);
        assert_eq!(pick_tags(&s, "zh-Hans", Script::Latin), vec!["en-US"]);
    }
}
