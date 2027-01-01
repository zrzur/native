//! Port of `components/common/lib/initials.ts`: initials as the app draws
//! them for anything without a picture (a server, a group, a team): the
//! letter each word is known by, at most two.

use super::js::is_js_space;

/// `ARABIC_LETTER`: `[\u0620-\u064A\u066E-\u06D3\u06FA-\u06FF]`
pub fn is_arabic_letter(c: char) -> bool {
    matches!(c as u32, 0x0620..=0x064A | 0x066E..=0x06D3 | 0x06FA..=0x06FF)
}

/// `MARKS`: vowel marks, Quranic marks, tatweel, zero-width and direction marks
fn is_mark(c: char) -> bool {
    matches!(
        c as u32,
        0x0300..=0x036F
            | 0x0610..=0x061A
            | 0x064B..=0x065F
            | 0x0670
            | 0x06D6..=0x06ED
            | 0x0640
            | 0x200B..=0x200F
            | 0x202A..=0x202E
            | 0x2060..=0x2069
    )
}

/// The letter a word is known by: its first letter as one whole character;
/// an Arabic word by the letter after its definite article («الأصدقاء» → «أ»).
fn first_letter(word: &str) -> Option<char> {
    let letters: Vec<char> = word.chars().filter(|c| !is_mark(*c)).collect();
    if letters.len() > 3 && letters[0] == 'ا' && letters[1] == 'ل' && is_arabic_letter(letters[2])
    {
        return Some(letters[2]);
    }
    letters.first().copied()
}

/// `toInitials`: the initials of `input`, at most `max_length` (web default 2)
pub fn to_initials(input: &str, max_length: usize) -> Vec<char> {
    let mut letters: Vec<char> = input
        .split(is_js_space)
        .filter_map(first_letter)
        .take(max_length)
        .collect();
    // Arabic beside Latin reads as neither, and runs both ways
    if let Some(arabic) = letters.first().map(|c| is_arabic_letter(*c)) {
        letters.retain(|c| is_arabic_letter(*c) == arabic);
    }
    letters
}

/// `initialsText`: the initials as drawn. Arabic letters would join into a
/// word, so a zero-width non-joiner keeps each one standing alone.
pub fn initials_text(input: &str, max_length: usize) -> String {
    let letters = to_initials(input, max_length);
    let joiner = if letters.iter().any(|c| is_arabic_letter(*c)) {
        "\u{200C}"
    } else {
        ""
    };
    letters
        .iter()
        .map(char::to_string)
        .collect::<Vec<_>>()
        .join(joiner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latin_and_emoji() {
        assert_eq!(initials_text("Zrzur Team Chat", 2), "ZT");
        assert_eq!(initials_text("  hello   world ", 2), "hw");
        assert_eq!(initials_text("😀 party", 2), "😀p");
        assert_eq!(initials_text("", 2), "");
    }

    #[test]
    fn one_script_only() {
        assert_eq!(initials_text("سيرفر adam", 2), "س");
        assert_eq!(initials_text("Team الشمال", 2), "T");
    }

    #[test]
    fn arabic_article_and_marks() {
        assert_eq!(to_initials("مكتبة الأصدقاء", 2), vec!['م', 'أ']);
        assert_eq!(initials_text("مكتبة الأصدقاء", 2), "م\u{200C}أ");
        assert_eq!(to_initials("ـمُحمد", 2), vec!['م']);
        // «ال» alone is a word, not an article
        assert_eq!(to_initials("ال", 2), vec!['ا']);
    }
}
