//! `components/state/stores/Locale.ts` (store "locale"), with the language
//! ids of `components/i18n/Languages.ts` and `browserPreferredLanguage`
//! (`components/i18n/catalog.ts`).
//!
//! The web's side effects (load the catalog, tell the desktop shell) are the
//! app's: [`Locale::hydrate`], [`Locale::switch`] and
//! [`Locale::switch_for_session`] return the language to show, and whether
//! the shell's own words should follow it.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::store::{StoreKind, read};

/// Every key of `Languages`, in the web's order.
pub const LANGUAGES: &[&str] = &[
    "en", "en-US", "ar", "as", "az", "be", "bg", "bn", "br", "ca", "ceb", "ckb", "cs", "da", "de",
    "el", "es", "et", "fi", "fil", "fr", "ga", "hi", "hr", "hu", "hy", "id", "is", "it", "ja",
    "ko", "lb", "lt", "lv", "mk", "ms", "nb-NO", "nl", "fa", "pl", "pt-BR", "pt-PT", "ro", "ru",
    "sk", "sl", "sq", "sr", "si", "sv", "ta", "th", "tr", "ur", "uk", "vec", "vi", "zh-Hans",
    "zh-Hant",
];

/// `OFFERED_LANGUAGES`: the seven languages Zrzur offers.
pub const OFFERED_LANGUAGES: &[&str] = &["en", "ar", "de", "fr", "es", "ru", "zh-Hans"];

/// `detectableLanguage(id)`: offered ones and English (US).
pub fn detectable_language(id: &str) -> bool {
    OFFERED_LANGUAGES.contains(&id) || id == "en-US"
}

/// Whether `id` is a key of `Languages` (`lang in Languages`).
pub fn is_language(id: &str) -> bool {
    LANGUAGES.contains(&id)
}

/// `/^zh(-(CN|SG|Hans(-.*)?))?$/i`: a Chinese device's report of Simplified.
fn is_simplified_chinese(lang: &str) -> bool {
    let l = lang.to_ascii_lowercase();
    let Some(rest) = l.strip_prefix("zh") else {
        return false;
    };
    rest.is_empty()
        || rest == "-cn"
        || rest == "-sg"
        || rest == "-hans"
        || rest.strip_prefix("-hans-").is_some()
}

/// `browserPreferredLanguage()` for the device's languages (`navigator.languages`,
/// most wanted first): an exact match among the detectable languages, then
/// a match of the base language, else "en".
pub fn browser_preferred_language(reported: &[impl AsRef<str>]) -> String {
    let languages: Vec<&str> = LANGUAGES
        .iter()
        .copied()
        .filter(|l| detectable_language(l))
        .collect();
    let reported: Vec<String> = reported
        .iter()
        .map(|l| {
            if is_simplified_chinese(l.as_ref()) {
                "zh-Hans".to_owned()
            } else {
                l.as_ref().to_owned()
            }
        })
        .collect();
    if let Some(l) = reported
        .iter()
        .find_map(|r| languages.iter().find(|l| l.replace('_', "-") == *r))
    {
        return (*l).to_owned();
    }
    if let Some(l) = reported
        .iter()
        .map(|r| r.split('-').next().unwrap_or(""))
        .find_map(|b| languages.iter().find(|l| **l == b))
    {
        return (*l).to_owned();
    }
    "en".to_owned()
}

/// `LocaleOptions`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocaleOptions {
    /// e.g. DD/MM/YYYY, MM/DD/YYYY, YYYY/MM/DD
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_format: Option<String>,
    /// e.g. h:mm A, hh:mm
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rtl: Option<bool>,
}

/// `TypeLocale`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Locale {
    pub lang: String,
    pub options: LocaleOptions,
}

/// What the app does after a locale change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocaleSwitch {
    /// Load and show this language (`loadAndSwitchLocale`).
    pub show: String,
    /// Tell the desktop shell (tray, start-up window) this language too
    /// (`tellDesktopShell`); never for a one-visit language.
    pub tell_shell: bool,
}

impl StoreKind for Locale {
    const KEY: &'static str = "locale";

    /// The device's language is not known here: "en". The app uses
    /// [`Locale::default_for`] / [`Locale::clean_with`] with the device's
    /// languages.
    fn default_value() -> Self {
        Self::default_for(&[] as &[&str])
    }

    fn clean(input: &Value) -> Self {
        Self::clean_with(input, &[] as &[&str])
    }
}

impl Locale {
    /// `default()` with the device's languages.
    pub fn default_for(reported: &[impl AsRef<str>]) -> Self {
        Self {
            lang: browser_preferred_language(reported),
            options: LocaleOptions::default(),
        }
    }

    /// `clean(input)` with the device's languages (for an unknown language).
    pub fn clean_with(input: &Value, reported: &[impl AsRef<str>]) -> Self {
        let lang = match input.get("lang").and_then(Value::as_str) {
            Some(l) if is_language(l) => l.to_owned(),
            _ => browser_preferred_language(reported),
        };
        let o = input.get("options").cloned().unwrap_or(Value::Null);
        let options = LocaleOptions {
            date_format: read::opt_str(&o, "dateFormat"),
            time_format: read::opt_str(&o, "timeFormat"),
            rtl: o.get("rtl").and_then(Value::as_bool),
        };
        Self { lang, options }
    }

    /// `hydrate()`: show the saved language and tell the shell.
    pub fn hydrate(&self) -> LocaleSwitch {
        LocaleSwitch {
            show: self.lang.clone(),
            tell_shell: true,
        }
    }

    /// `switch(language)`: saved, shown and told to the shell.
    pub fn switch(&mut self, language: &str) -> LocaleSwitch {
        self.lang = language.to_owned();
        self.hydrate()
    }

    /// `switchForSession(language)`: shown for this visit only (a shared
    /// link's `?hl=`); the saved language and the shell are left alone.
    pub fn switch_for_session(&self, language: &str) -> LocaleSwitch {
        LocaleSwitch {
            show: language.to_owned(),
            tell_shell: false,
        }
    }

    /// `setDateFormat(dateFormat)`.
    pub fn set_date_format(&mut self, date_format: &str) {
        self.options.date_format = Some(date_format.to_owned());
    }

    /// `setTimeFormat(timeFormat)`.
    pub fn set_time_format(&mut self, time_format: &str) {
        self.options.time_format = Some(time_format.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fr() -> Locale {
        Locale::clean(&json!({"lang": "fr", "options": {}}))
    }

    // Locale.test.ts
    #[test]
    fn shell_is_told_saved_language_and_later_choices() {
        let mut locale = fr();
        assert_eq!(
            locale.hydrate(),
            LocaleSwitch {
                show: "fr".into(),
                tell_shell: true
            }
        );
        assert_eq!(
            locale.switch("zh-Hans"),
            LocaleSwitch {
                show: "zh-Hans".into(),
                tell_shell: true
            }
        );
        assert_eq!(locale.lang, "zh-Hans");
    }

    #[test]
    fn shell_not_told_one_visit_language() {
        let locale = fr();
        let s = locale.switch_for_session("en");
        assert!(!s.tell_shell);
        assert_eq!(s.show, "en");
        assert_eq!(locale.lang, "fr");
    }

    #[test]
    fn clean_keeps_known_and_typed_options() {
        let l = Locale::clean_with(
            &json!({"lang": "xx", "options": {"dateFormat": "DD/MM/YYYY", "timeFormat": 5, "rtl": true}}),
            &["de-AT"],
        );
        assert_eq!(l.lang, "de");
        assert_eq!(l.options.date_format.as_deref(), Some("DD/MM/YYYY"));
        assert_eq!(l.options.time_format, None);
        assert_eq!(l.options.rtl, Some(true));
        assert_eq!(
            serde_json::to_value(Locale::default_value()).unwrap(),
            json!({"lang": "en", "options": {}})
        );
    }

    #[test]
    fn preferred_language() {
        assert_eq!(browser_preferred_language(&["zh-CN"]), "zh-Hans");
        assert_eq!(browser_preferred_language(&["zh-TW"]), "en");
        assert_eq!(browser_preferred_language(&["en-US", "ar"]), "en-US");
        assert_eq!(browser_preferred_language(&["ja", "ar-EG"]), "ar");
        assert_eq!(browser_preferred_language(&["it"]), "en");
    }
}
