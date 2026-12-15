//! Port of `components/common/lib/arabicFold.ts`: text folded for searching
//! and filtering, so a person finds a name or a word however it was typed.
//! Only the copy used for the comparison is folded; what is stored and shown
//! never changes.
//!
//! - case, and accents on Latin letters
//! - Arabic vowel marks (tashkeel), Quranic marks and the tatweel (ـ)
//! - every form of alef (أ إ آ ٱ ا), hamza on waw and ya (ؤ ئ)
//! - ta marbuta and ha (ة ه), alef maqsura and ya (ى ي)
//! - Persian and Urdu forms of kaf, ya and ha (ک ی ے ہ ھ)
//! - Arabic-Indic and Persian digits (٠-٩, ۰-۹) and Latin digits
//! - presentation forms and ligatures (ﻻ), invisible direction marks

use std::cmp::Ordering;

use icu_normalizer::DecomposingNormalizerBorrowed;

use super::js::{collapse_spaces, utf16_len};

/// `foldText`
pub fn fold_text(text: &str) -> String {
    let decomposed = DecomposingNormalizerBorrowed::new_nfkd().normalize(text);
    let mut out = String::with_capacity(decomposed.len());
    for ch in decomposed.chars() {
        let cp = ch as u32;
        let mapped = match cp {
            // combining marks: Latin accents, tashkeel and the hamza and
            // madda that NFKD splits off alef, waw and ya, Quranic marks
            0x0300..=0x036F | 0x0610..=0x061A | 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06ED => {
                continue;
            }
            // tatweel, and marks nobody sees: zero-width and direction controls
            0x0640 | 0x061C | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2069 | 0xFEFF => {
                continue;
            }
            0x0671..=0x0673 | 0x0675 => '\u{0627}',
            0x0649 | 0x06CC | 0x06D2 | 0x06D3 | 0x06CD | 0x06D0 => '\u{064A}',
            0x0629 | 0x06C0..=0x06C3 | 0x06BE | 0x06D5 => '\u{0647}',
            0x06A9 | 0x06AA | 0x063B | 0x063C => '\u{0643}',
            0x0660..=0x0669 => char::from_digit(cp - 0x0660, 10).unwrap_or(ch),
            0x06F0..=0x06F9 => char::from_digit(cp - 0x06F0, 10).unwrap_or(ch),
            _ => ch,
        };
        out.push(mapped);
    }
    // toLocaleLowerCase("en"): the default mapping, never a Turkish dotless i
    collapse_spaces(&out.to_lowercase())
}

const ARTICLE: &str = "\u{0627}\u{0644}";

/// The folded word without a leading definite article (ال), if it has one
fn without_article(word: &str) -> &str {
    if utf16_len(word) > 3 && word.starts_with(ARTICLE) {
        &word[ARTICLE.len()..]
    } else {
        word
    }
}

/// `textMatches`: whether what was typed is found in a text. Every word
/// typed has to be there; a word typed with the definite article also finds
/// the text without it.
pub fn text_matches(text: Option<&str>, query: &str) -> bool {
    let folded = fold_text(query);
    let words: Vec<&str> = folded.split(' ').filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        return true;
    }
    let haystack = fold_text(text.unwrap_or(""));
    words
        .iter()
        .all(|word| haystack.contains(word) || haystack.contains(without_article(word)))
}

/// `hasSearchText`: whether a query has anything left once folded
pub fn has_search_text(query: &str) -> bool {
    !fold_text(query).is_empty()
}

/// `anyTextMatches`: whether any of the texts has what was typed (an empty
/// or missing text never does)
pub fn any_text_matches(texts: &[Option<&str>], query: &str) -> bool {
    texts
        .iter()
        .any(|text| matches!(text, Some(t) if !t.is_empty() && text_matches(Some(t), query)))
}

/// Whether a language orders Arabic script before Latin (`ar`, `fa`, `ur`…)
fn arabic_first(lang: &str) -> bool {
    let base = lang
        .split(['-', '_'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        base.as_str(),
        "ar" | "fa" | "ur" | "ps" | "ckb" | "sd" | "ug"
    )
}

fn is_arabic(c: char) -> bool {
    matches!(c as u32, 0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF)
}

/// Where a character sorts: digits and signs first, then (in Arabic) Arabic
/// letters before other letters
fn rank(c: char, arabic: bool) -> (u8, u32) {
    if !c.is_alphabetic() {
        (0, c as u32)
    } else if arabic && is_arabic(c) {
        (1, c as u32)
    } else if arabic {
        (2, c as u32)
    } else {
        (1, c as u32)
    }
}

/// Collator-like order (`Intl.Collator(lang, { numeric: true, sensitivity:
/// "base" })`) on folded text: case, accents, vowel marks and hamza forms do
/// not split names apart, digit runs count as numbers.
fn collate(a: &str, b: &str, arabic: bool) -> Ordering {
    let a: Vec<char> = fold_text(a).chars().collect();
    let b: Vec<char> = fold_text(b).chars().collect();
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let si = i;
            while i < a.len() && a[i].is_ascii_digit() {
                i += 1;
            }
            let sj = j;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let na: String = a[si..i].iter().collect();
            let nb: String = b[sj..j].iter().collect();
            let na = na.trim_start_matches('0');
            let nb = nb.trim_start_matches('0');
            let ord = na.len().cmp(&nb.len()).then_with(|| na.cmp(nb));
            if ord != Ordering::Equal {
                return ord;
            }
            continue;
        }
        let ord = rank(a[i], arabic).cmp(&rank(b[j], arabic));
        if ord != Ordering::Equal {
            return ord;
        }
        i += 1;
        j += 1;
    }
    (a.len() - i).cmp(&(b.len() - j))
}

/// `compareNames` in the interface language `lang` (`document.documentElement.lang`):
/// in Arabic, Arabic names come before Latin ones; hamza forms and vowel
/// marks do not split a letter's names apart; digits count as numbers.
///
/// The web uses `Intl.Collator`; this is the same order for the cases the
/// web's tests check, without an ICU collation table.
pub fn compare_names_in(lang: &str, a: &str, b: &str) -> Ordering {
    collate(a, b, arabic_first(lang)).then_with(|| a.cmp(b))
}

/// `compareNames` with an English interface
pub fn compare_names(a: &str, b: &str) -> Ordering {
    compare_names_in("en", a, b)
}

/// `pickByFold`: the items whose text holds what was typed, folded: those
/// that start with it first, then the others, each group in name order.
pub fn pick_by_fold<T: Clone>(
    items: &[T],
    typed: &str,
    lang: &str,
    text_of: impl Fn(&T) -> String,
    name_of: impl Fn(&T) -> String,
) -> Vec<T> {
    let wanted = fold_text(typed);
    if wanted.is_empty() {
        return Vec::new();
    }
    let bare = without_article(&wanted);
    let mut starts = Vec::new();
    let mut holds = Vec::new();
    for item in items {
        let text = fold_text(&text_of(item));
        if text.starts_with(&wanted) {
            starts.push(item.clone());
        } else if text.contains(&wanted) || text.contains(bare) {
            holds.push(item.clone());
        }
    }
    let by_name = |a: &T, b: &T| compare_names_in(lang, &name_of(a), &name_of(b));
    starts.sort_by(by_name);
    holds.sort_by(by_name);
    starts.extend(holds);
    starts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(a: &str, b: &str) {
        assert_eq!(fold_text(a), fold_text(b), "{a} / {b}");
    }

    #[test]
    fn letter_by_letter() {
        for (typed, folded) in [
            ("أ", "ا"),
            ("إ", "ا"),
            ("آ", "ا"),
            ("ٱ", "ا"),
            ("ٲ", "ا"),
            ("ة", "ه"),
            ("ى", "ي"),
            ("ی", "ي"),
            ("ے", "ي"),
            ("ئ", "ي"),
            ("ؤ", "و"),
            ("ک", "ك"),
            ("ڪ", "ك"),
            ("ہ", "ه"),
            ("ھ", "ه"),
            ("ە", "ه"),
        ] {
            assert_eq!(fold_text(typed), folded, "{typed}");
        }
    }

    #[test]
    fn marks_are_dropped() {
        for mark in [
            '\u{064B}', '\u{064C}', '\u{064D}', '\u{064E}', '\u{064F}', '\u{0650}', '\u{0651}',
            '\u{0652}', '\u{0653}', '\u{0654}', '\u{0655}', '\u{0670}', '\u{06D6}', '\u{06ED}',
            '\u{0640}', '\u{200C}', '\u{200D}', '\u{200E}', '\u{200F}', '\u{202E}', '\u{2067}',
            '\u{061C}',
        ] {
            assert_eq!(
                fold_text(&format!("كت{mark}اب")),
                "كتاب",
                "U+{:04X}",
                mark as u32
            );
        }
    }

    #[test]
    fn digits() {
        for (i, (a, p)) in "٠١٢٣٤٥٦٧٨٩".chars().zip("۰۱۲۳۴۵۶۷۸۹".chars()).enumerate()
        {
            assert_eq!(fold_text(&a.to_string()), i.to_string());
            assert_eq!(fold_text(&p.to_string()), i.to_string());
        }
    }

    #[test]
    fn keeps_different_letters() {
        for (a, b) in [
            ("ب", "ت"),
            ("ح", "خ"),
            ("ع", "غ"),
            ("ك", "گ"),
            ("ق", "ف"),
            ("ه", "ح"),
            ("ا", "ع"),
            ("ي", "ب"),
            ("ء", "ا"),
            ("ز", "ر"),
        ] {
            assert_ne!(fold_text(a), fold_text(b));
        }
    }

    #[test]
    fn whole_words() {
        same("أحمد", "احمد");
        same("إيمان", "ايمان");
        same("آمنة", "امنه");
        same("مدرسة", "مدرسه");
        same("مصطفى", "مصطفي");
        same("مُحَمَّدٌ", "محمد");
        same("مرحبـــــا", "مرحبا");
        same("کریم", "كريم");
        same("مسؤول", "مسوول");
        same("قائمة", "قايمه");
        same("غرفة ٢٠٢٤", "غرفه 2024");
        same("ﻻ", "لا");
        same("ﻣﺮﺣﺒﺎ", "مرحبا");
    }

    #[test]
    fn latin() {
        same("ZAID", "zaid");
        same("José", "jose");
        same("  two   words ", "two words");
        assert_eq!(fold_text("I"), "i");
    }

    #[test]
    fn matches() {
        assert!(text_matches(Some("الكتاب على الطاولة"), "كتاب"));
        assert!(text_matches(Some("كتاب جديد"), "الكتاب"));
        assert!(!text_matches(Some("م"), "الم"));
        assert!(text_matches(Some("أحمد الخطيب"), "احمد خطيب"));
        assert!(!text_matches(Some("أحمد الخطيب"), "احمد سالم"));
        assert!(text_matches(Some("أي شيء"), "  "));
        assert!(text_matches(Some("الموعد يوم ١٥"), "15"));
        assert!(text_matches(Some("الغرفة 2024"), "٢٠٢٤"));
        assert!(!text_matches(Some("سلمى"), "سلمان"));
        assert!(!text_matches(None, "سلمى"));
        assert!(any_text_matches(
            &[None, Some("arahmad"), Some("أحمد")],
            "احمد"
        ));
        assert!(!any_text_matches(&[None, Some("")], "احمد"));
    }

    #[test]
    fn order() {
        let mut names = vec!["باسل", "إيمان", "أحمد", "آمنة", "احسان"];
        names.sort_by(|a, b| compare_names(a, b));
        assert_eq!(*names.last().unwrap(), "باسل");
        let mut names = vec!["هُدى", "هبة", "هند"];
        names.sort_by(|a, b| compare_names(a, b));
        assert_eq!(names, ["هبة", "هُدى", "هند"]);
        let mut names = vec!["قناة 10", "قناة 2"];
        names.sort_by(|a, b| compare_names(a, b));
        assert_eq!(names, ["قناة 2", "قناة 10"]);
        // in Arabic, Arabic names first
        let mut names = vec!["Zaid", "أحمد"];
        names.sort_by(|a, b| compare_names_in("ar", a, b));
        assert_eq!(names, ["أحمد", "Zaid"]);
    }

    #[test]
    fn pick() {
        let people = [
            "سلمى الأحمد",
            "أحمد",
            "مصطفى",
            "هُدَى",
            "کریم",
            "فاطمة الزهراء",
            "Zaid",
        ];
        let pick =
            |typed: &str| pick_by_fold(&people, typed, "en", |n| n.to_string(), |n| n.to_string());
        assert_eq!(pick("مصطفي"), ["مصطفى"]);
        assert_eq!(pick("مصطف"), ["مصطفى"]);
        assert_eq!(pick("هدي"), ["هُدَى"]);
        assert_eq!(pick("هُد"), ["هُدَى"]);
        assert_eq!(pick("كريم"), ["کریم"]);
        assert_eq!(pick("فاطمه"), ["فاطمة الزهراء"]);
        assert_eq!(pick("احم"), ["أحمد", "سلمى الأحمد"]);
        assert!(pick("زرافة").is_empty());
        assert!(pick("").is_empty());
        let rooms = ["المكتبة-العامة", "نصوص-مختلطة"];
        assert_eq!(
            pick_by_fold(
                &rooms,
                "المكتبه",
                "en",
                |n| n.to_string(),
                |n| n.to_string()
            ),
            ["المكتبة-العامة"]
        );
    }

    #[test]
    fn nothing_to_search_for() {
        assert!(!has_search_text("ـــ"));
        assert!(!has_search_text("\u{064E}\u{0650}\u{0651}"));
        assert!(!has_search_text("\u{200B}\u{200F}\u{202B}\u{2066}"));
        assert!(!has_search_text("   "));
        assert!(!has_search_text(""));
        assert!(has_search_text("ـمـ"));
        assert!(has_search_text("a"));
        assert!(has_search_text("٣"));
    }
}
