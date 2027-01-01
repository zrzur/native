//! The crest picker's one long list (Maher 2026-12-22): every symbol in
//! sections (symbols, Syria's cities, the Ghouta, the flags and names of the
//! countries), seven to a row, with a search. Only the rows on show are drawn.

use std::borrow::Cow;

use zrzur_i18n::{t, t_ctx};

use super::crest::{marks, places};

/// Symbols in a row.
pub const COLUMNS: usize = 7;

/// The sections, in order.
pub const SECTIONS: &[&str] = &[
    "arabian",
    "syria",
    "damascus",
    "ghouta",
    "arab-flags",
    "arab-names",
    "world-flags",
    "world-names",
    "warriors",
    "beasts",
    "legends",
    "classic",
];

/// The badge symbols that stay.
const CLASSIC: &[&str] = &[
    "starling",
    "royal-crown",
    "cup",
    "lightning",
    "fire",
    "wings",
];

/// How a name can be written on a crest: Arabic, the other languages, and
/// the country's own.
pub fn writings() -> Vec<(&'static str, String)> {
    [
        ("ar", "العربية"),
        ("en", "English"),
        ("de", "Deutsch"),
        ("fr", "Français"),
        ("es", "Español"),
        ("ru", "Русский"),
    ]
    .into_iter()
    .map(|(id, name)| (id, name.to_owned()))
    .chain([(
        "own",
        t_ctx("crest writing", "Country's own language").into_owned(),
    )])
    .collect()
}

/// The writing a new crest starts with: the app's language, or English.
pub fn own_writing() -> &'static str {
    let code = zrzur_i18n::locale().code();
    writings()
        .into_iter()
        .map(|w| w.0)
        .find(|w| *w == code)
        .unwrap_or("en")
}

#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    Heading(&'static str),
    Symbols(Vec<&'static str>),
}

pub fn title(section: &str) -> Cow<'static, str> {
    match section {
        "arabian" => t_ctx("crest collection", "Arabian"),
        "syria" => t_ctx("crest collection", "Syria"),
        "damascus" => t_ctx("crest collection", "Damascus"),
        "ghouta" => t_ctx("crest collection", "Ghouta"),
        "arab-flags" => t_ctx("crest collection", "Arab flags"),
        "arab-names" => t_ctx("crest collection", "Arab countries"),
        "world-flags" => t_ctx("crest collection", "World flags"),
        "world-names" => t_ctx("crest collection", "World countries"),
        "warriors" => t_ctx("crest collection", "Warriors"),
        "beasts" => t_ctx("crest collection", "Beasts"),
        "legends" => t_ctx("crest collection", "Legends"),
        _ => t_ctx("crest collection", "Classic"),
    }
}

/// Where the app's language is in [`places::COUNTRIES`].
fn language() -> usize {
    ["en", "ar", "de", "fr", "es", "ru", "zh-Hans"]
        .iter()
        .position(|l| *l == zrzur_i18n::locale().code())
        .unwrap_or(0)
}

/// The symbols of a section. The countries of the world follow the
/// alphabet of the app's language.
pub fn symbols_of(section: &str) -> Vec<&'static str> {
    let countries = |arab: bool, flag: bool| {
        let mut all: Vec<_> = places::COUNTRIES.iter().filter(|c| c.3 == arab).collect();
        if !arab {
            let at = language();
            all.sort_by_key(|c| sort_key(c.5[at]));
        }
        all.into_iter()
            .map(|c| if flag { c.0 } else { c.1 })
            .collect()
    };
    match section {
        "arabian" => marks::ARABIAN.to_vec(),
        // the flag first, and Damascus among the cities too
        "syria" => ["flag-sy"]
            .into_iter()
            .chain(marks::SYRIA.iter().copied())
            .chain(["word-dimashq"])
            .collect(),
        "damascus" => marks::DAMASCUS.to_vec(),
        "ghouta" => marks::GHOUTA.to_vec(),
        "arab-flags" => countries(true, true),
        "arab-names" => countries(true, false),
        "world-flags" => countries(false, true),
        "world-names" => countries(false, false),
        "warriors" => marks::WARRIORS.to_vec(),
        "beasts" => marks::WILD.to_vec(),
        "legends" => marks::LEGENDS.to_vec(),
        _ => CLASSIC.to_vec(),
    }
}

/// `setOf`: the section a symbol is in.
pub fn section_of(symbol: &str) -> &'static str {
    let symbol = super::crest::base_of(symbol);
    SECTIONS
        .iter()
        .copied()
        .find(|s| symbols_of(s).contains(&symbol))
        .unwrap_or("classic")
}

/// A name without case, accents and the differences Arabic writing allows,
/// for searching and for the alphabet.
fn plain(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter_map(|c| match c {
            'أ' | 'إ' | 'آ' | 'ٱ' => Some('ا'),
            'ة' => Some('ه'),
            'ى' => Some('ي'),
            '\u{64B}'..='\u{652}' | 'ـ' | '\'' | '’' | '-' => None,
            'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => Some('a'),
            'è' | 'é' | 'ê' | 'ë' => Some('e'),
            'ì' | 'í' | 'î' | 'ï' => Some('i'),
            'ò' | 'ó' | 'ô' | 'ö' | 'õ' => Some('o'),
            'ù' | 'ú' | 'û' | 'ü' => Some('u'),
            'ç' => Some('c'),
            'ñ' => Some('n'),
            'ё' => Some('е'),
            c => Some(c),
        })
        .collect()
}

fn sort_key(name: &str) -> String {
    let p = plain(name);
    // الهند is under ه
    p.strip_prefix("ال").map(str::to_owned).unwrap_or(p)
}

/// What a name or flag is called in the app's language; none for a drawing.
pub fn label(symbol: &str) -> Option<String> {
    if let Some(c) = places::COUNTRIES
        .iter()
        .find(|c| c.0 == symbol || c.1 == symbol)
    {
        return Some(c.5[language()].to_owned());
    }
    let town = places::TOWNS.iter().find(|t| t.0 == symbol)?;
    Some(if language() == 1 {
        town.1.to_owned()
    } else {
        town.2.to_owned()
    })
}

/// Whether a symbol answers a search (`query` is [`plain`] already): a
/// country in any of the seven languages, a town in Arabic or Latin, a
/// drawing by its id.
fn answers(symbol: &str, query: &str) -> bool {
    if let Some(c) = places::COUNTRIES
        .iter()
        .find(|c| c.0 == symbol || c.1 == symbol)
    {
        return c.2 == query || c.5.iter().any(|n| plain(n).contains(query));
    }
    if let Some(town) = places::TOWNS.iter().find(|t| t.0 == symbol) {
        return plain(town.1).contains(query) || plain(town.2).contains(query);
    }
    plain(symbol).contains(query)
}

/// The rows of the list. `keep` is the saved symbol of the team: when the
/// picker no longer offers it, it stays in Classic.
pub fn rows(query: &str, keep: Option<&'static str>) -> Vec<Row> {
    let query = plain(query.trim());
    let mut out = vec![];
    for section in SECTIONS {
        let mut symbols = symbols_of(section);
        if *section == "classic"
            && let Some(saved) = keep.filter(|s| section_of(s) == "classic" && !symbols.contains(s))
        {
            symbols.push(saved);
        }
        // the section's own name brings all of it
        if !query.is_empty() && !plain(&title(section)).contains(&query) {
            symbols.retain(|s| answers(s, &query));
        }
        if symbols.is_empty() {
            continue;
        }
        out.push(Row::Heading(section));
        out.extend(symbols.chunks(COLUMNS).map(|c| Row::Symbols(c.to_vec())));
    }
    out
}

/// The hint of the search field.
pub fn hint() -> String {
    t("Search").into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(query: &str) -> Vec<&'static str> {
        rows(query, None)
            .into_iter()
            .flat_map(|r| match r {
                Row::Symbols(s) => s,
                Row::Heading(_) => vec![],
            })
            .collect()
    }

    #[test]
    fn every_section_is_in_the_list() {
        let all = rows("", None);
        let headings: Vec<_> = all
            .iter()
            .filter_map(|r| {
                if let Row::Heading(h) = r {
                    Some(*h)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(headings, SECTIONS);
        assert!(
            all.iter()
                .all(|r| !matches!(r, Row::Symbols(s) if s.is_empty() || s.len() > COLUMNS))
        );
        assert_eq!(symbols_of("arab-flags").len(), 22);
        assert_eq!(
            symbols_of("arab-flags").len() + symbols_of("world-flags").len(),
            194
        );
        assert_eq!(
            symbols_of("arab-names").len() + symbols_of("world-names").len(),
            194
        );
    }

    #[test]
    fn the_core_knows_every_symbol() {
        for section in SECTIONS {
            for symbol in symbols_of(section) {
                assert!(
                    zrzur_logic::client::teams::team_crest_figures().any(|f| f == symbol)
                        || CLASSIC.contains(&symbol),
                    "{symbol} is not in the core's list"
                );
            }
        }
    }

    #[test]
    fn left_out_on_purpose() {
        for gone in [
            "flag-il",
            "name-il",
            "word-asad",
            "damask-rose",
            "three-stars",
            "free-eagle",
        ] {
            assert!(
                SECTIONS.iter().all(|s| !symbols_of(s).contains(&gone)),
                "{gone}"
            );
        }
        assert!(
            places::TOWNS
                .iter()
                .all(|t| !t.1.contains("أسد") && !t.1.contains("الأسد"))
        );
    }

    #[test]
    fn the_search_finds_names_in_any_writing() {
        assert_eq!(found("فلسطين"), ["flag-ps", "name-ps"]);
        assert_eq!(found("Deutschland"), ["flag-de", "name-de"]);
        // the grapes of Douma, then Douma
        assert_eq!(found("douma"), ["douma-grapes", "word-douma"]);
        // hamza and ta marbuta do not matter
        assert!(found("الامارات").contains(&"flag-ae") && found("حزه").contains(&"word-hazzeh"));
        assert!(found("falcon").contains(&"falcon-lord"));
        assert!(found("qqqq").is_empty());
    }

    #[test]
    fn a_saved_symbol_stays() {
        assert!(!found("").contains(&"palm"));
        let last = rows("", Some("palm"));
        assert!(matches!(last.last(), Some(Row::Symbols(s)) if s.contains(&"palm")));
        assert_eq!(section_of("word-douma"), "ghouta");
        assert_eq!(section_of("name-fr"), "world-names");
        assert_eq!(section_of("name-fr.de"), "world-names");
    }
}
