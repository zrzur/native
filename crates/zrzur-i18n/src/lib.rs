//! Zrzur's translations for the native client: the web app's own Lingui
//! catalogues, compiled in and formatted the way Lingui formats them.
//!
//! # Where the strings come from
//!
//! `assets/i18n/<code>/messages.po` are verbatim copies of
//! `packages/client/components/i18n/catalogs/<code>/messages.po` in the web
//! repository (written by `lingui extract`, translated on Weblate). To update
//! them, copy the seven files again and rebuild; `build.rs` turns them into
//! compact tables that are embedded in the binary. Nothing is read from disk
//! at run time.
//!
//! # How a Rust caller names a string
//!
//! **By the same text the web source uses.** A `.po` entry is keyed by its
//! `msgid` (plus `msgctxt` when it has one), and that is exactly what the
//! web code writes:
//!
//! | Web (Solid + Lingui)                                   | Rust                                                |
//! |--------------------------------------------------------|-----------------------------------------------------|
//! | ``t`Settings` ``                                       | `t("Settings")`                                     |
//! | ``t`Hello ${name}` `` (`name` a plain identifier)      | `t_args("Hello {name}", &[("name", name.into())])`  |
//! | ``t`Joined ${user.name}` `` (any other expression)     | `t_args("Joined {0}", &[("0", …)])`                 |
//! | `` plural(count, { one: "# file", other: "# files" }) ``| `t_args("{count, plural, one {# file} other {# files}}", &[("count", n.into())])` |
//! | `msg({ message: "Accepted", context: "team request" })`| `t_ctx("team request", "Accepted")`                 |
//! | `i18n._("[Today at] LT")` (explicit id, `#. js-lingui-explicit-id`) | `t("[Today at] LT")`                   |
//! | `<Trans>Read the <a>rules</a></Trans>`                 | `t("Read the <0>rules</0>")`, then [`parse_rich`]   |
//!
//! In short: **copy the `msgid` line of the entry from `assets/i18n/en/messages.po`**
//! (the `#:` line above it names the web file it came from). Placeholders
//! are named as in that `msgid`: identifiers keep their name, other
//! expressions are numbered `{0}`, `{1}`, ... in order of appearance (the
//! `#. placeholder {0}: …` comment shows which expression each one was).
//! Explicit ids are used as they are; they are stored as the `msgid` too.
//!
//! The compiled web bundles (`messages.ts`) key entries by a 6-character
//! hash of `msgid` + context instead; that is a build artefact the web
//! source never names, so this crate does not use it.
//!
//! # Fallbacks
//!
//! Requested language → English → the key itself (the English source text).
//! Fuzzy, obsolete and empty translations count as missing.
//!
//! # Formatting
//!
//! Messages are ICU MessageFormat as Lingui interprets it: `{name}`,
//! `{n, plural, =0 {…} one {…} other {…}}` with `#` and `offset:`,
//! `{n, selectordinal, …}`, `{k, select, …}`, nested, with CLDR plural
//! rules (ICU4X) and the language's number format for `#`; the [`message`]
//! module lists the Lingui-specific details. A message Lingui would reject is
//! shown as written.
//!
//! # Example
//!
//! ```
//! use zrzur_i18n::{I18n, Locale};
//!
//! let ar = I18n::get(Locale::Ar);
//! assert_eq!(ar.t("Settings"), "الإعدادات");
//! assert_eq!(ar.t("A key nobody translated"), "A key nobody translated");
//!
//! // the app-wide language
//! zrzur_i18n::set_locale(Locale::De);
//! assert_eq!(zrzur_i18n::t("Settings"), "Einstellungen");
//! zrzur_i18n::set_locale(Locale::En);
//! ```

mod catalog;
mod locale;
pub mod message;
pub mod po;
mod rich;

use std::borrow::Cow;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

use fixed_decimal::{Decimal, FloatPrecision, SignedRoundingMode, UnsignedRoundingMode};
use icu_decimal::DecimalFormatter;
use icu_plurals::{PluralCategory, PluralOperands, PluralRules};

pub use locale::{Locale, UnknownLocale};
pub use message::Arg;
pub use rich::{RichNode, parse_rich};

use message::{Formats, Message, Num};

/// Translations and formatting rules of one language
pub struct I18n {
    locale: Locale,
    cardinal: PluralRules,
    ordinal: PluralRules,
    decimal: DecimalFormatter,
}

impl std::fmt::Debug for I18n {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("I18n")
            .field("locale", &self.locale)
            .finish()
    }
}

static SHARED: [OnceLock<I18n>; 7] = [const { OnceLock::new() }; 7];

impl I18n {
    /// Builds the translator for `locale`. Prefer [`I18n::get`], which
    /// builds each language once and shares it.
    pub fn new(locale: Locale) -> I18n {
        let tag: icu_locale_core::Locale = locale
            .code()
            .parse()
            .expect("shipped locale codes are valid BCP 47");
        // CLDR data for all seven languages is compiled into ICU4X
        let cardinal = PluralRules::try_new_cardinal((&tag).into())
            .expect("ICU4X has cardinal plural rules for every shipped language");
        let ordinal = PluralRules::try_new_ordinal((&tag).into())
            .expect("ICU4X has ordinal plural rules for every shipped language");
        let decimal = DecimalFormatter::try_new((&tag).into(), Default::default())
            .expect("ICU4X has number symbols for every shipped language");
        I18n {
            locale,
            cardinal,
            ordinal,
            decimal,
        }
    }

    /// The shared translator for `locale`, built on first use
    pub fn get(locale: Locale) -> &'static I18n {
        SHARED[locale.index()].get_or_init(|| I18n::new(locale))
    }

    /// The language of this translator
    pub fn locale(&self) -> Locale {
        self.locale
    }

    /// The stored message for `key` (with an optional context), following
    /// the fallback chain but without formatting. `None` means neither this
    /// language nor English has it, and callers would show the key.
    pub fn lookup(&self, context: Option<&str>, key: &str) -> Option<&'static str> {
        let owned;
        let full = match context {
            Some(ctx) => {
                owned = catalog::context_key(ctx, key);
                owned.as_str()
            }
            None => key,
        };
        resolve(self.locale, full, catalog::get)
    }

    /// Whether this exact language has its own translation for `key`
    pub fn is_translated(&self, context: Option<&str>, key: &str) -> bool {
        let owned;
        let full = match context {
            Some(ctx) => {
                owned = catalog::context_key(ctx, key);
                owned.as_str()
            }
            None => key,
        };
        if self.locale == Locale::FALLBACK {
            // English entries equal to their key are not stored
            return true;
        }
        catalog::get(self.locale, full).is_some()
    }

    /// Translates `key` (a `msgid` or explicit id) without arguments
    pub fn t<'a>(&self, key: &'a str) -> Cow<'a, str> {
        self.render(self.lookup(None, key), key)
    }

    /// Translates `key` within a Lingui `context` (`msgctxt`)
    pub fn t_ctx<'a>(&self, context: &str, key: &'a str) -> Cow<'a, str> {
        self.render(self.lookup(Some(context), key), key)
    }

    /// Translates `key` and fills in its placeholders, plurals and selects
    pub fn t_args(&self, key: &str, args: &[(&str, Arg<'_>)]) -> String {
        self.format(self.lookup(None, key).unwrap_or(key), args)
    }

    /// [`I18n::t_args`] within a Lingui `context`
    pub fn t_ctx_args(&self, context: &str, key: &str, args: &[(&str, Arg<'_>)]) -> String {
        self.format(self.lookup(Some(context), key).unwrap_or(key), args)
    }

    /// Formats any ICU message (already translated) in this language
    pub fn format(&self, message: &str, args: &[(&str, Arg<'_>)]) -> String {
        match Message::parse(message) {
            Some(parsed) => message::decode_escapes(parsed.format(args, self)),
            None => message.to_string(),
        }
    }

    /// A number as `Intl.NumberFormat(locale).format(n)` writes it
    pub fn format_number(&self, value: impl Into<Arg<'static>>) -> String {
        Formats::number(self, value.into().number())
    }

    fn render<'a>(&self, found: Option<&'static str>, key: &'a str) -> Cow<'a, str> {
        let message: Cow<'a, str> = found.map_or(Cow::Borrowed(key), Cow::Borrowed);
        if message::needs_formatting(&message) {
            Cow::Owned(self.format(&message, &[]))
        } else {
            message
        }
    }
}

/// The fallback chain: the language itself, then English (the caller falls
/// back to the key)
fn resolve(
    locale: Locale,
    key: &str,
    get: impl Fn(Locale, &str) -> Option<&'static str>,
) -> Option<&'static str> {
    get(locale, key).or_else(|| get(Locale::FALLBACK, key))
}

/// A finite number as a decimal with at most three fraction digits, the
/// default precision of `Intl.NumberFormat` and `Intl.PluralRules`
fn to_decimal(n: Num) -> Option<Decimal> {
    match n {
        Num::Int(i) => Some(Decimal::from(i)),
        Num::Float(f) if f.is_finite() => {
            let mut d = Decimal::try_from_f64(f, FloatPrecision::RoundTrip).ok()?;
            d.round_with_mode(
                -3,
                SignedRoundingMode::Unsigned(UnsignedRoundingMode::HalfExpand),
            );
            d.absolute.trim_end();
            Some(d)
        }
        Num::Float(_) => None,
    }
}

impl Formats for I18n {
    fn number(&self, n: Num) -> String {
        match to_decimal(n) {
            Some(d) => self.decimal.format(&d).to_string(),
            None => match n {
                Num::Float(f) if f == f64::INFINITY => "∞".into(),
                Num::Float(f) if f == f64::NEG_INFINITY => "-∞".into(),
                _ => "NaN".into(),
            },
        }
    }

    fn category(&self, n: Num, ordinal: bool) -> &'static str {
        let Some(d) = to_decimal(n) else {
            return "other";
        };
        let rules = if ordinal {
            &self.ordinal
        } else {
            &self.cardinal
        };
        match rules.category_for(PluralOperands::from(&d)) {
            PluralCategory::Zero => "zero",
            PluralCategory::One => "one",
            PluralCategory::Two => "two",
            PluralCategory::Few => "few",
            PluralCategory::Many => "many",
            PluralCategory::Other => "other",
        }
    }
}

/// The app-wide language, as an index into [`Locale::ALL`]
static CURRENT: AtomicU8 = AtomicU8::new(0);

/// Every language with a catalogue
pub fn available() -> &'static [Locale] {
    &Locale::ALL
}

/// Switches the app-wide language (thread-safe; UI code should re-render
/// after calling it)
pub fn set_locale(locale: Locale) {
    // build its rules now rather than inside the next frame
    let _ = I18n::get(locale);
    CURRENT.store(locale.index() as u8, Ordering::Relaxed);
}

/// The app-wide language
pub fn locale() -> Locale {
    Locale::ALL[usize::from(CURRENT.load(Ordering::Relaxed))]
}

/// The translator of the app-wide language: one atomic load, no lock
pub fn current() -> &'static I18n {
    I18n::get(locale())
}

/// [`I18n::t`] in the app-wide language
pub fn t(key: &str) -> Cow<'_, str> {
    current().t(key)
}

/// [`I18n::t_ctx`] in the app-wide language
pub fn t_ctx<'a>(context: &str, key: &'a str) -> Cow<'a, str> {
    current().t_ctx(context, key)
}

/// [`I18n::t_args`] in the app-wide language
pub fn t_args(key: &str, args: &[(&str, Arg<'_>)]) -> String {
    current().t_args(key, args)
}

/// [`I18n::t_ctx_args`] in the app-wide language
pub fn t_ctx_args(context: &str, key: &str, args: &[(&str, Arg<'_>)]) -> String {
    current().t_ctx_args(context, key, args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_chain_order() {
        let get = |locale: Locale, key: &str| -> Option<&'static str> {
            match (locale, key) {
                (Locale::Ar, "both") => Some("ar"),
                (Locale::En, "both" | "en-only") => Some("en"),
                _ => None,
            }
        };
        assert_eq!(resolve(Locale::Ar, "both", get), Some("ar"));
        assert_eq!(resolve(Locale::Ar, "en-only", get), Some("en"));
        assert_eq!(resolve(Locale::Ar, "none", get), None);
        assert_eq!(resolve(Locale::De, "both", get), Some("en"));
    }

    #[test]
    fn i18n_is_shareable() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<I18n>();
    }
}
