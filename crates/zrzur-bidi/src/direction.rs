//! Text direction from content: the web client's `textDirection` and
//! `isolate` (`packages/client/components/i18n/bidi.ts`), ported so the
//! native client decides every direction exactly like the browser build.

use std::borrow::Cow;
use std::ops::Range;

use unicode_bidi::{BidiClass, Level, bidi_class};

/// Direction a piece of text reads in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    /// Left to right (Latin, Cyrillic, Chinese, numbers only, ...).
    Ltr,
    /// Right to left (Arabic, Hebrew, ...).
    Rtl,
}

impl Direction {
    /// `true` for [`Direction::Rtl`].
    pub fn is_rtl(self) -> bool {
        self == Direction::Rtl
    }

    /// The value of an HTML `dir` attribute: `"ltr"` or `"rtl"`.
    pub fn as_str(self) -> &'static str {
        match self {
            Direction::Ltr => "ltr",
            Direction::Rtl => "rtl",
        }
    }

    /// The other direction.
    pub fn opposite(self) -> Direction {
        match self {
            Direction::Ltr => Direction::Rtl,
            Direction::Rtl => Direction::Ltr,
        }
    }

    /// Paragraph embedding level of this direction (0 or 1).
    pub(crate) fn level(self) -> Level {
        match self {
            Direction::Ltr => Level::ltr(),
            Direction::Rtl => Level::rtl(),
        }
    }
}

/// FIRST STRONG ISOLATE.
pub const FSI: char = '\u{2068}';
/// LEFT-TO-RIGHT ISOLATE.
pub const LRI: char = '\u{2066}';
/// RIGHT-TO-LEFT ISOLATE.
pub const RLI: char = '\u{2067}';
/// POP DIRECTIONAL ISOLATE.
pub const PDI: char = '\u{2069}';

/// A letter of a right-to-left script: Hebrew, Arabic, Syriac, Thaana, N'Ko,
/// Samaritan, Mandaic, their presentation forms and the RTL blocks of the
/// supplementary planes. The same ranges as the web's `RTL_LETTER`, so Arabic
/// digits (U+0660..U+0669) count as right to left there and here.
pub fn is_rtl_letter(c: char) -> bool {
    matches!(
        c as u32,
        0x0590..=0x08FF
            | 0xFB1D..=0xFDFF
            | 0xFE70..=0xFEFF
            | 0x10800..=0x10E7F
            | 0x1E800..=0x1EEFF
    )
}

/// A letter of any script (the web's `\p{L}`): alphabetic and not a
/// combining mark.
fn is_letter(c: char) -> bool {
    c.is_alphabetic() && bidi_class(c) != BidiClass::NSM
}

/// Direction of one character if it is a strong letter.
fn letter_direction(c: char) -> Option<Direction> {
    if is_rtl_letter(c) {
        Some(Direction::Rtl)
    } else if is_letter(c) {
        Some(Direction::Ltr)
    } else {
        None
    }
}

/// Length in bytes of a raw-markup token at the start of `s`: a mention,
/// channel link, role or custom emoji `<@id>`, `<#id>`, `<%id>`, `<&id>`,
/// `<:id>`, `<!id>`, or an emoji code `:smile:`. Such tokens never decide the
/// direction (web: `TOKENS`).
fn token_len(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    match bytes.first()? {
        b'<' => {
            if !matches!(bytes.get(1)?, b'@' | b'#' | b'%' | b'&' | b':' | b'!') {
                return None;
            }
            for (i, c) in s[2..].char_indices() {
                if c == '>' {
                    return Some(2 + i + 1);
                }
                if c.is_whitespace() {
                    return None;
                }
            }
            None
        }
        b':' => {
            let body = bytes[1..]
                .iter()
                .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'~' | b'-'))
                .count();
            (body > 0 && bytes.get(1 + body) == Some(&b':')).then_some(body + 2)
        }
        _ => None,
    }
}

/// First strong letter's direction, skipping markup tokens and the byte
/// ranges in `skip` (sorted, e.g. atoms). `None` when there is no letter.
pub(crate) fn first_strong_skipping(text: &str, skip: &[Range<usize>]) -> Option<Direction> {
    let mut i = 0;
    let mut skip = skip.iter().peekable();
    while i < text.len() {
        while skip.peek().is_some_and(|r| r.end <= i) {
            skip.next();
        }
        if let Some(r) = skip.peek()
            && r.start <= i
        {
            i = r.end.max(i + 1);
            while !text.is_char_boundary(i.min(text.len())) {
                i += 1;
            }
            continue;
        }
        let rest = &text[i..];
        if let Some(len) = token_len(rest) {
            i += len;
            continue;
        }
        let c = rest.chars().next().expect("non-empty");
        if let Some(dir) = letter_direction(c) {
            return Some(dir);
        }
        i += c.len_utf8();
    }
    None
}

/// Direction of the first strong (letter) character, like the web's
/// `textDirection`: markup, numbers, punctuation, emoji, mentions
/// (`<@id>`), channel links and emoji codes (`:smile:`) are skipped.
/// `None` when the text has no letter at all ("123 !?", "").
pub fn first_strong_direction(text: &str) -> Option<Direction> {
    first_strong_skipping(text, &[])
}

/// Direction of a paragraph, as HTML `dir="auto"` decides it: the first
/// strong letter, left to right when there is none.
pub fn direction_of(text: &str) -> Direction {
    first_strong_direction(text).unwrap_or(Direction::Ltr)
}

/// Direction of a block that holds other blocks (a list, quote or table),
/// from the first letter of its text parts in order. The caller leaves out
/// code (`code`, `pre`), which is always left to right: the web's
/// `rehypeBlockDirection`. `None` when no part has a letter (the web then
/// sets no `dir`, so the block inherits).
pub fn block_direction<'a>(parts: impl IntoIterator<Item = &'a str>) -> Option<Direction> {
    parts.into_iter().find_map(first_strong_direction)
}

/// Does the text hold a letter of the given direction anywhere?
pub fn has_letter_of(text: &str, dir: Direction) -> bool {
    text.chars().any(|c| match dir {
        Direction::Rtl => is_rtl_letter(c),
        Direction::Ltr => is_letter(c) && !is_rtl_letter(c),
    })
}

/// Isolate a value put into a translated sentence of direction `ui`
/// (FSI value PDI), only when it holds letters of the other direction, so
/// the common case stays byte for byte the same. Never isolates twice. The
/// web's `isolate`.
pub fn isolate(value: &str, ui: Direction) -> Cow<'_, str> {
    if value.starts_with(FSI) || !has_letter_of(value, ui.opposite()) {
        Cow::Borrowed(value)
    } else {
        Cow::Owned(format!("{FSI}{value}{PDI}"))
    }
}

/// Text to hand a shaper (GPUI `shape_line`) for one visual run, so the
/// platform shaper resolves it in the run's direction: RLI text PDI for a
/// right-to-left run, LRI text PDI otherwise. The isolate marks are 3 bytes
/// each, so byte offsets in the shaped line are shifted by 3.
pub fn isolated_for_shaping(text: &str, dir: Direction) -> String {
    let open = if dir.is_rtl() { RLI } else { LRI };
    format!("{open}{text}{PDI}")
}
