//! The compiled-in message tables (see `build.rs`).

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::Locale;

macro_rules! table {
    ($code:literal) => {
        include_str!(concat!(env!("OUT_DIR"), "/", $code, ".table"))
    };
}

/// Raw tables, in the order of [`Locale::ALL`]
static TABLES: [&str; 7] = [
    table!("en"),
    table!("ar"),
    table!("de"),
    table!("fr"),
    table!("es"),
    table!("ru"),
    table!("zh-Hans"),
];

type Index = HashMap<&'static str, &'static str>;

static INDEXES: [OnceLock<Index>; 7] = [const { OnceLock::new() }; 7];

/// The key of an entry with a context: gettext's `msgctxt \u{4} msgid`
pub(crate) fn context_key(context: &str, msgid: &str) -> String {
    let mut key = String::with_capacity(context.len() + 1 + msgid.len());
    key.push_str(context);
    key.push('\u{4}');
    key.push_str(msgid);
    key
}

/// The table of one language, indexed on first use
pub(crate) fn index(locale: Locale) -> &'static Index {
    INDEXES[locale.index()].get_or_init(|| {
        let mut parts = TABLES[locale.index()].split('\0');
        let mut map = HashMap::with_capacity(10_000);
        while let (Some(key), Some(message)) = (parts.next(), parts.next()) {
            map.insert(key, message);
        }
        map
    })
}

/// The message stored for `key` in exactly this language
pub(crate) fn get(locale: Locale, key: &str) -> Option<&'static str> {
    index(locale).get(key).copied()
}
