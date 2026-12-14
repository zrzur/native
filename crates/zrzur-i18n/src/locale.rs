//! The languages Zrzur ships, as the web app lists them in
//! `components/i18n/Languages.ts`.

use std::fmt;
use std::str::FromStr;

/// A language with a full catalogue
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Locale {
    /// English, the source language (`en`, shown as "English (UK)")
    En,
    /// Arabic, Modern Standard (`ar`), right to left
    Ar,
    /// German (`de`)
    De,
    /// French (`fr`)
    Fr,
    /// Spanish (`es`)
    Es,
    /// Russian (`ru`)
    Ru,
    /// Chinese, simplified script (`zh-Hans`)
    ZhHans,
}

impl Locale {
    /// Every shipped language, in catalogue order
    pub const ALL: [Locale; 7] = [
        Locale::En,
        Locale::Ar,
        Locale::De,
        Locale::Fr,
        Locale::Es,
        Locale::Ru,
        Locale::ZhHans,
    ];

    /// The source language and the last translated fallback
    pub const FALLBACK: Locale = Locale::En;

    /// The catalogue code, as in `assets/i18n/<code>/` and the web app
    pub const fn code(self) -> &'static str {
        match self {
            Locale::En => "en",
            Locale::Ar => "ar",
            Locale::De => "de",
            Locale::Fr => "fr",
            Locale::Es => "es",
            Locale::Ru => "ru",
            Locale::ZhHans => "zh-Hans",
        }
    }

    /// The language's own name, as the web app's language picker shows it
    pub const fn native_name(self) -> &'static str {
        match self {
            Locale::En => "English (UK)",
            Locale::Ar => "العربية",
            Locale::De => "Deutsch",
            Locale::Fr => "Français",
            Locale::Es => "Español",
            Locale::Ru => "Русский",
            Locale::ZhHans => "简体中文",
        }
    }

    /// Whether the language is written right to left
    pub const fn is_rtl(self) -> bool {
        matches!(self, Locale::Ar)
    }

    /// Position in [`Locale::ALL`]
    pub(crate) const fn index(self) -> usize {
        self as usize
    }

    /// Finds the closest shipped language for a BCP 47 tag or POSIX name,
    /// such as `ar-SA`, `de_AT.UTF-8`, `zh-CN` or `zh-Hans-CN`.
    ///
    /// Traditional Chinese (`zh-Hant`, `zh-TW`, `zh-HK`, `zh-MO`) has no
    /// catalogue yet and gives `None`, as does any unknown language.
    pub fn from_tag(tag: &str) -> Option<Locale> {
        let tag = tag.split(['.', '@']).next().unwrap_or("").replace('_', "-");
        let mut parts = tag.split('-').filter(|p| !p.is_empty());
        let language = parts.next()?.to_ascii_lowercase();
        let rest: Vec<String> = parts.map(str::to_ascii_lowercase).collect();
        Some(match language.as_str() {
            "en" => Locale::En,
            "ar" => Locale::Ar,
            "de" => Locale::De,
            "fr" => Locale::Fr,
            "es" => Locale::Es,
            "ru" => Locale::Ru,
            "zh" => {
                let traditional = rest
                    .iter()
                    .any(|p| matches!(p.as_str(), "hant" | "tw" | "hk" | "mo"));
                let simplified = rest.iter().any(|p| p == "hans");
                if traditional && !simplified {
                    return None;
                }
                Locale::ZhHans
            }
            _ => return None,
        })
    }
}

impl Default for Locale {
    fn default() -> Self {
        Locale::FALLBACK
    }
}

impl fmt::Display for Locale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

/// The tag is not one of the shipped languages
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownLocale(pub String);

impl fmt::Display for UnknownLocale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "no catalogue for language `{}`", self.0)
    }
}

impl std::error::Error for UnknownLocale {}

impl FromStr for Locale {
    type Err = UnknownLocale;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Locale::from_tag(s).ok_or_else(|| UnknownLocale(s.to_string()))
    }
}
