//! Unicode and custom emoji: finding them in text, their Twemoji file names,
//! and the big-emoji rule.
//!
//! The web client finds emoji with `emoji-regex` (RGI emoji). Here a small
//! scanner over the Unicode `Emoji` properties does the same job: every
//! single code point with the `Emoji` property except `0-9 # *` and lone
//! regional indicators, an optional variation selector after a
//! text-presentation one, skin tones, keycaps, flags, tag sequences
//! (England, Scotland, Wales) and ZWJ sequences.

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;
use unicode_properties::{EmojiStatus, UnicodeEmoji};

use crate::ast::EmojiSize;

/// First and last of the old "emoji pack" marks (private use U+E0E0 to
/// U+E0E6): read and dropped, every reader sees their own emoji style.
const PACK_FIRST: char = '\u{E0E0}';
const PACK_LAST: char = '\u{E0E6}';
const ZWNJ: char = '\u{200C}';
const ZWJ: char = '\u{200D}';
const VS16: char = '\u{FE0F}';
const KEYCAP: char = '\u{20E3}';

fn is_regional_indicator(c: char) -> bool {
    ('\u{1F1E6}'..='\u{1F1FF}').contains(&c)
}

fn is_modifier(c: char) -> bool {
    ('\u{1F3FB}'..='\u{1F3FF}').contains(&c)
}

fn is_tag(c: char) -> bool {
    ('\u{E0020}'..='\u{E007E}').contains(&c)
}

fn has_emoji_presentation(c: char) -> bool {
    matches!(
        c.emoji_status(),
        EmojiStatus::EmojiPresentation
            | EmojiStatus::EmojiPresentationAndModifierBase
            | EmojiStatus::EmojiPresentationAndEmojiComponent
            | EmojiStatus::EmojiPresentationAndModifierAndEmojiComponent
    )
}

fn is_modifier_base(c: char) -> bool {
    matches!(
        c.emoji_status(),
        EmojiStatus::EmojiModifierBase | EmojiStatus::EmojiPresentationAndModifierBase
    )
}

/// One emoji element (no ZWJ): its length in bytes at the start of `s`.
fn element(s: &str) -> Option<usize> {
    let mut chars = s.char_indices();
    let (_, first) = chars.next()?;
    let mut end = first.len_utf8();
    let rest = &s[end..];

    // keycap: 1️⃣
    if first.is_ascii_digit() || first == '#' || first == '*' {
        let mut tail = rest.chars();
        let mut next = tail.next();
        let mut len = end;
        if next == Some(VS16) {
            len += VS16.len_utf8();
            next = tail.next();
        }
        return (next == Some(KEYCAP)).then_some(len + KEYCAP.len_utf8());
    }

    // flag: two regional indicators (a lone one is matched by the caller)
    if is_regional_indicator(first) {
        let second = rest.chars().next()?;
        return is_regional_indicator(second).then_some(end + second.len_utf8());
    }

    if !first.is_emoji_char() {
        return None;
    }

    // tag sequence: 🏴 + tags + cancel tag
    if first == '\u{1F3F4}' {
        let mut len = end;
        let mut tags = 0;
        for c in rest.chars() {
            if is_tag(c) {
                len += c.len_utf8();
                tags += 1;
            } else {
                if c == '\u{E007F}' && tags > 0 {
                    return Some(len + c.len_utf8());
                }
                break;
            }
        }
    }

    let mut tail = rest.chars();
    match tail.next() {
        Some(VS16) if !has_emoji_presentation(first) => end += VS16.len_utf8(),
        Some(c) if is_modifier(c) && is_modifier_base(first) => end += c.len_utf8(),
        _ => {}
    }
    Some(end)
}

/// The emoji at the start of `s` (with ZWJ sequences), its length in bytes.
fn sequence(s: &str) -> Option<usize> {
    let mut end = element(s)?;
    while s[end..].starts_with(ZWJ) {
        let after = end + ZWJ.len_utf8();
        let next = &s[after..];
        // a joined part must itself be an emoji (not a keycap or flag)
        match next.chars().next() {
            Some(c) if c.is_emoji_char() && !c.is_ascii() && !is_regional_indicator(c) => {}
            _ => break,
        }
        match element(next) {
            Some(len) => end = after + len,
            None => break,
        }
    }
    Some(end)
}

/// The emoji match at the start of `s` (`RE_UNICODE_EMOJI`): an optional pack
/// mark, then an emoji, or a regional indicator with an optional ZWNJ.
fn match_at(s: &str) -> Option<usize> {
    let mut start = 0;
    if let Some(c) = s.chars().next()
        && (PACK_FIRST..=PACK_LAST).contains(&c)
    {
        start = c.len_utf8();
    }
    let body = &s[start..];
    if let Some(len) = sequence(body) {
        return Some(start + len);
    }
    let mut chars = body.chars();
    let mut len = 0;
    let mut c = chars.next()?;
    if c == ZWNJ {
        len += c.len_utf8();
        c = chars.next()?;
    }
    is_regional_indicator(c).then_some(start + len + c.len_utf8())
}

/// Unicode emoji in text, as byte ranges, left to right.
pub(crate) fn find_emoji(text: &str) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut at = 0;
    while at < text.len() {
        if let Some(len) = match_at(&text[at..]) {
            found.push((at, at + len));
            at += len;
        } else {
            at += text[at..].chars().next().map_or(1, char::len_utf8);
        }
    }
    found
}

/// The emoji a match stands for: without the pack mark, and without the
/// ZWNJ before a lone regional indicator (`parseUnicodeEmoji`).
pub(crate) fn clean_emoji(matched: &str) -> String {
    let s = match matched.chars().next() {
        Some(c) if (PACK_FIRST..=PACK_LAST).contains(&c) => &matched[c.len_utf8()..],
        _ => matched,
    };
    if let Some(rest) = s.strip_prefix(ZWNJ) {
        let mut chars = rest.chars();
        if chars.next().is_some_and(is_regional_indicator) && chars.next().is_none() {
            return rest.to_string();
        }
    }
    s.to_string()
}

/// Custom emoji: `:ULID:`
pub(crate) static RE_CUSTOM_EMOJI: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r":([ABCDEFGHJKMNPQRSTVWXYZ0-9]{26}):").unwrap());

/// Number of emoji in `content` if it holds nothing else but white space
/// (`isOnlyEmoji`, counted as `RE_ANY_EMOJI` does: custom first, then Unicode).
fn only_emoji_count(content: &str) -> Option<usize> {
    let mut count = 0;
    let mut leftover = String::new();
    let mut at = 0;
    while at < content.len() {
        let rest = &content[at..];
        if let Some(len) = custom_at(rest).or_else(|| match_at(rest)) {
            count += 1;
            at += len;
        } else {
            let c = rest.chars().next().unwrap_or(' ');
            leftover.push(c);
            at += c.len_utf8();
        }
    }
    leftover
        .trim_matches(is_js_whitespace)
        .is_empty()
        .then_some(count)
}

/// A custom emoji `:ULID:` at the start of `s`, its length in bytes.
fn custom_at(s: &str) -> Option<usize> {
    const LEN: usize = 28;
    let bytes = s.as_bytes();
    (bytes.len() >= LEN
        && bytes[0] == b':'
        && bytes[LEN - 1] == b':'
        && bytes[1..LEN - 1].iter().all(|b| is_ulid_byte(*b)))
    .then_some(LEN)
}

/// A letter of a ULID as the web's patterns write it: digits and capitals
/// without I, L, O and U.
pub(crate) fn is_ulid_byte(b: u8) -> bool {
    b.is_ascii_digit() || (b.is_ascii_uppercase() && !matches!(b, b'I' | b'L' | b'O' | b'U'))
}

/// JavaScript's `trim()` white space (Unicode `White_Space` plus U+FEFF).
fn is_js_whitespace(c: char) -> bool {
    c.is_whitespace() || c == '\u{FEFF}'
}

/// Whether a message is nothing but emoji (and white space), at least one.
pub fn is_emoji_only(content: &str) -> bool {
    only_emoji_count(content).is_some_and(|n| n > 0)
}

/// Size of big emoji for a message, `None` when it holds anything else
/// (or no emoji at all).
pub fn emoji_size(content: &str) -> Option<EmojiSize> {
    match only_emoji_count(content)? {
        0 => None,
        1 => Some(EmojiSize::Large),
        _ => Some(EmojiSize::Medium),
    }
}

/// Code points of an emoji in hex, joined by `-` (`toCodepoint`).
pub fn to_codepoint(text: &str) -> String {
    text.chars()
        .map(|c| format!("{:x}", c as u32))
        .collect::<Vec<_>>()
        .join("-")
}

static TWEMOJI: LazyLock<HashSet<&'static str>> =
    LazyLock::new(|| include_str!("../data/twemoji-keys.txt").lines().collect());

static FLAGS: LazyLock<HashSet<&'static str>> =
    LazyLock::new(|| include_str!("../data/bundled-flags.txt").lines().collect());

/// The Twemoji 14.0.2 file name of an emoji (without `.svg`), if there is
/// one. Twemoji leaves the variation selector out except in joined
/// sequences; both spellings are tried (`twemojiKey`).
pub fn twemoji_key(emoji: &str) -> Option<String> {
    let full = to_codepoint(emoji);
    if TWEMOJI.contains(full.as_str()) {
        return Some(full);
    }
    let bare = without_fe0f(&full);
    TWEMOJI.contains(bare.as_str()).then_some(bare)
}

/// The bundled flag image of a flag emoji, if there is one: flags are always
/// drawn as images, as Windows has no flag emoji (`flagAssetKey`).
pub fn flag_asset_key(emoji: &str) -> Option<String> {
    let mut text = emoji;
    if let Some(c) = text.chars().next()
        && (PACK_FIRST..=PACK_LAST).contains(&c)
    {
        text = &text[c.len_utf8()..];
    }
    let text = text.strip_prefix(ZWNJ).unwrap_or(text);
    let key = without_fe0f(&to_codepoint(text));
    FLAGS.contains(key.as_str()).then_some(key)
}

fn without_fe0f(key: &str) -> String {
    key.split('-')
        .filter(|part| *part != "fe0f")
        .collect::<Vec<_>>()
        .join("-")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(text: &str) -> Vec<&str> {
        find_emoji(text)
            .into_iter()
            .map(|(s, e)| &text[s..e])
            .collect()
    }

    #[test]
    fn matches_like_emoji_regex() {
        // single code points, text presentation included
        assert_eq!(matches("©"), ["©"]);
        assert_eq!(matches("©\u{FE0F}"), ["©\u{FE0F}"]);
        assert_eq!(matches("™ ↔"), ["™", "↔"]);
        assert_eq!(matches("❤"), ["❤"]);
        assert_eq!(matches("❤\u{FE0F}"), ["❤\u{FE0F}"]);
        assert_eq!(matches("😀"), ["😀"]);
        assert_eq!(matches("🏻"), ["🏻"]);
        // digits, # and * only as keycaps
        assert!(matches("1 # * 42").is_empty());
        assert_eq!(matches("1\u{FE0F}\u{20E3}"), ["1\u{FE0F}\u{20E3}"]);
        assert_eq!(matches("1\u{20E3}"), ["1\u{20E3}"]);
        // skin tones, flags, families, tag flags
        assert_eq!(matches("👍🏽"), ["👍🏽"]);
        assert_eq!(matches("☝🏽"), ["☝🏽"]);
        assert_eq!(matches("🇺🇸"), ["🇺🇸"]);
        assert_eq!(matches("👨‍👩‍👧"), ["👨‍👩‍👧"]);
        assert_eq!(matches("❤\u{FE0F}\u{200D}🔥"), ["❤\u{FE0F}\u{200D}🔥"]);
        assert_eq!(
            matches("🏴\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}").len(),
            1
        );
        assert_eq!(matches("🫨"), ["🫨"]);
        // plain text is not emoji
        assert!(matches("hello مرحبا 你好").is_empty());
    }

    #[test]
    fn lone_regional_indicator_and_pack_mark() {
        assert_eq!(matches("🇺"), ["🇺"]);
        assert_eq!(matches("\u{200C}🇺"), ["\u{200C}🇺"]);
        assert_eq!(clean_emoji("\u{200C}🇺"), "🇺");
        assert_eq!(matches("\u{E0E1}😀"), ["\u{E0E1}😀"]);
        assert_eq!(clean_emoji("\u{E0E1}😀"), "😀");
    }

    #[test]
    fn twemoji_files() {
        assert_eq!(twemoji_key("😀").as_deref(), Some("1f600"));
        assert_eq!(twemoji_key("❤\u{FE0F}").as_deref(), Some("2764"));
        assert_eq!(twemoji_key("🫨"), None); // newer than Twemoji 14
        assert_eq!(flag_asset_key("🇺🇸").as_deref(), Some("1f1fa-1f1f8"));
        assert_eq!(flag_asset_key("😀"), None);
    }

    #[test]
    fn big_emoji() {
        assert_eq!(emoji_size("😀"), Some(EmojiSize::Large));
        assert_eq!(emoji_size(" 😀 🎉 "), Some(EmojiSize::Medium));
        assert_eq!(
            emoji_size(":01FD58YK5W7QRV5H3D64KTQYX3:"),
            Some(EmojiSize::Large)
        );
        assert_eq!(
            emoji_size(":01FD58YK5W7QRV5H3D64KTQYX3:😀"),
            Some(EmojiSize::Medium)
        );
        assert_eq!(emoji_size("hi 😀"), None);
        assert_eq!(emoji_size(""), None);
        assert!(is_emoji_only("🇸🇦"));
        assert!(!is_emoji_only("123"));
    }
}
