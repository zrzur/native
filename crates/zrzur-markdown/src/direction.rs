//! Text direction from the first letter (`textDirection` in the web client's
//! `i18n/bidi.ts`), and the direction of each block (`blockDirection.ts`).

use std::sync::LazyLock;

use regex::Regex;

use crate::ast::{Block, Direction, Inline};

/// Hebrew, Arabic, Syriac, Thaana, N'Ko, Samaritan, Mandaic and their forms
/// (the web's `RTL_LETTER`, surrogate pairs written out as code points).
fn is_rtl_letter(c: char) -> bool {
    matches!(c,
        '\u{0590}'..='\u{08FF}'
        | '\u{FB1D}'..='\u{FDFF}'
        | '\u{FE70}'..='\u{FEFF}'
        | '\u{10800}'..='\u{10BFF}'
        | '\u{10C00}'..='\u{10E7F}'
        | '\u{1E800}'..='\u{1EEFF}')
}

/// Mentions, channel links, custom emoji and timestamps in raw message text
static TOKENS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<[@#%&:!][^>\s]*>|:[A-Za-z0-9_~-]+:").unwrap());

/// A letter of any script (`\p{L}`)
static LETTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{L}").unwrap());

/// Direction of the first letter of a text, `None` when it has no letter.
/// Raw mention, emoji and timestamp tokens are skipped.
pub fn text_direction(text: &str) -> Option<Direction> {
    let text = TOKENS.replace_all(text, " ");
    for c in text.chars() {
        if is_rtl_letter(c) {
            return Some(Direction::Rtl);
        }
        if LETTER.is_match(c.encode_utf8(&mut [0; 4])) {
            return Some(Direction::Ltr);
        }
    }
    None
}

pub(crate) fn direction_of(text: &str) -> Direction {
    text_direction(text).unwrap_or(Direction::Auto)
}

/// The words of inline content that decide its direction: text and link
/// text, not code, mentions, emoji or timestamps (they carry their own).
pub(crate) fn inline_letters(content: &[Inline], out: &mut String) {
    for inline in content {
        match inline {
            Inline::Text(text) => {
                out.push_str(text);
                out.push(' ');
            }
            Inline::Strong(c)
            | Inline::Emphasis(c)
            | Inline::Underline(c)
            | Inline::Strike(c)
            | Inline::Spoiler(c)
            | Inline::Link { children: c, .. } => inline_letters(c, out),
            _ => {}
        }
    }
}

pub(crate) fn block_letters(block: &Block, out: &mut String) {
    match block {
        Block::Paragraph { content, .. }
        | Block::Subtext { content, .. }
        | Block::Heading { content, .. } => inline_letters(content, out),
        Block::Quote { blocks, .. } => blocks.iter().for_each(|b| block_letters(b, out)),
        Block::List { items, .. } => {
            for item in items {
                item.blocks.iter().for_each(|b| block_letters(b, out));
            }
        }
        Block::Table { header, rows, .. } => {
            for cell in header.iter().chain(rows.iter().flatten()) {
                inline_letters(&cell.content, out);
            }
        }
        Block::CodeBlock { .. } | Block::MathBlock { .. } | Block::ThematicBreak => {}
    }
}

pub(crate) fn inline_direction(content: &[Inline]) -> Direction {
    let mut text = String::new();
    inline_letters(content, &mut text);
    direction_of(&text)
}

pub(crate) fn blocks_direction(blocks: &[Block]) -> Direction {
    let mut text = String::new();
    blocks.iter().for_each(|b| block_letters(b, &mut text));
    direction_of(&text)
}
