//! Direction from content: the same cases as the web client's
//! `components/i18n/bidi.test.ts`.

use zrzur_bidi::{
    Direction, FSI, PDI, RLI, block_direction, direction_of, first_strong_direction, isolate,
    isolated_for_shaping,
};

use Direction::{Ltr, Rtl};

#[test]
fn takes_the_first_letter() {
    assert_eq!(first_strong_direction("مرحبا Quran"), Some(Rtl));
    assert_eq!(first_strong_direction("Quran القرآن"), Some(Ltr));
    assert_eq!(first_strong_direction("שלום"), Some(Rtl));
    assert_eq!(first_strong_direction("Привет"), Some(Ltr));
    assert_eq!(first_strong_direction("你好"), Some(Ltr));
    assert_eq!(first_strong_direction("ܫܠܡܐ"), Some(Rtl)); // Syriac
    assert_eq!(first_strong_direction("ހެލޯ"), Some(Rtl)); // Thaana
}

#[test]
fn skips_markup_numbers_and_punctuation() {
    assert_eq!(first_strong_direction("> **١٢٣ - آية**"), Some(Rtl));
    assert_eq!(first_strong_direction("- 42. مرحبا"), Some(Rtl));
    assert_eq!(first_strong_direction("123 !?"), None);
    assert_eq!(first_strong_direction(""), None);
    assert_eq!(first_strong_direction("🎮 👍 تمام"), Some(Rtl));
    assert_eq!(first_strong_direction("(2026) hello"), Some(Ltr));
}

#[test]
fn arabic_digits_count_as_rtl_like_the_web() {
    // The web's RTL_LETTER range holds U+0660..U+0669.
    assert_eq!(first_strong_direction("١٢٣ hello"), Some(Rtl));
    assert_eq!(first_strong_direction("123 hello"), Some(Ltr));
}

#[test]
fn mentions_channels_and_emoji_codes_do_not_decide() {
    assert_eq!(first_strong_direction("<@01HZXABCDEF> أهلاً"), Some(Rtl));
    assert_eq!(first_strong_direction("<#01HZXABCDEF> مرحبا"), Some(Rtl));
    assert_eq!(first_strong_direction(":smile: مرحبا"), Some(Rtl));
    assert_eq!(first_strong_direction("<:01HZXEMOJI:> مرحبا"), Some(Rtl));
    // Not tokens: an unclosed mention and a lone colon keep their letters.
    assert_eq!(first_strong_direction("<@abc مرحبا"), Some(Ltr));
    assert_eq!(first_strong_direction(":smile مرحبا"), Some(Ltr));
    assert_eq!(first_strong_direction("< @x> مرحبا"), Some(Ltr));
}

#[test]
fn combining_marks_are_not_letters() {
    // A stray combining acute accent before Arabic does not make it LTR.
    assert_eq!(first_strong_direction("\u{0301}مرحبا"), Some(Rtl));
}

#[test]
fn direction_of_falls_back_to_ltr() {
    assert_eq!(direction_of("123"), Ltr);
    assert_eq!(direction_of(""), Ltr);
    assert_eq!(direction_of("٣ مرحبا"), Rtl);
}

#[test]
fn block_direction_takes_the_first_part_with_a_letter() {
    assert_eq!(block_direction(["", "42.", "مرحبا", "hello"]), Some(Rtl));
    assert_eq!(block_direction(["- ", "hello", "مرحبا"]), Some(Ltr));
    assert_eq!(block_direction(["1.", "2."]), None);
    assert_eq!(block_direction(std::iter::empty::<&str>()), None);
}

#[test]
fn isolates_a_name_in_the_other_direction_only() {
    assert_eq!(isolate("آية-اليوم", Ltr), format!("{FSI}آية-اليوم{PDI}"));
    assert_eq!(isolate("general", Rtl), format!("{FSI}general{PDI}"));
    assert_eq!(
        isolate("القرآن على مدار الساعة / Quran", Ltr),
        format!("{FSI}القرآن على مدار الساعة / Quran{PDI}")
    );
    assert_eq!(isolate("general", Ltr), "general");
    assert_eq!(isolate("عام", Rtl), "عام");
    assert_eq!(isolate("12:30", Rtl), "12:30");
}

#[test]
fn never_isolates_twice() {
    let once = isolate("عام", Ltr).into_owned();
    assert_eq!(isolate(&once, Ltr), once);
}

#[test]
fn shaping_text_wraps_in_the_run_direction() {
    assert_eq!(
        isolated_for_shaping("مرحبا", Rtl),
        format!("{RLI}مرحبا{PDI}")
    );
    assert_eq!(isolated_for_shaping("abc", Ltr), "\u{2066}abc\u{2069}");
}
