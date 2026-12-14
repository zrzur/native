//! zrzur-markdown: Zrzur's message Markdown, parsed into a render tree that
//! any UI can draw.
//!
//! The dialect is the web client's (`packages/client/components/markdown`):
//! CommonMark with GitHub's tables, strikethrough, task lists and autolinks,
//! a line break at every new line, `$$maths$$`, and on top of it
//! `__underline__`, `||spoilers||`, `-# small text`, `>>> quote the rest`,
//! mentions (`<@id>`, `<%id>`, `@everyone`, `@here`), channels (`<#id>`),
//! slash commands (`</name:id>`), timestamps (`<t:unix:style>`), Unicode
//! and custom (`:id:`) emoji. Raw HTML is shown as text and only `http`,
//! `https`, `mailto` and `tel` links are links.
//!
//! ```
//! use zrzur_markdown::{parse, Block, Direction, Inline};
//!
//! let doc = parse("**مرحبا** <@01FD58YK5W7QRV5H3D64KTQYX3>");
//! let Block::Paragraph { dir, content } = &doc.blocks[0] else { panic!() };
//! assert_eq!(*dir, Direction::Rtl);
//! assert_eq!(content[2], Inline::UserMention("01FD58YK5W7QRV5H3D64KTQYX3".into()));
//! ```

mod ast;
mod autolink;
mod code;
mod direction;
mod emoji;
mod links;
mod parse;
mod sanitise;
mod text;

pub use ast::{
    Align, Block, Direction, Document, EmojiSize, Inline, ListItem, TableCell, TimestampStyle,
};
pub use code::{
    AnsiRun, CodeTone, FIX_COLOUR, HighlightSpan, Highlighter, TokenKind, ansi_colour, ansi_runs,
    code_tone, needs_rich,
};
pub use direction::text_direction;
pub use emoji::{emoji_size, flag_asset_key, is_emoji_only, to_codepoint, twemoji_key};
pub use links::{is_allowed_link, names_other_site};
pub use parse::timestamp_seconds;
pub use sanitise::sanitise;
pub use text::{Mentions, Names, inline_text};

/// How a message is parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// Show a message of nothing but emoji with big emoji (the web's
    /// `disallowBigEmoji` turned the other way). On by default.
    pub big_emoji: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self { big_emoji: true }
    }
}

/// Parse a message as the web client's `<Markdown>` does.
pub fn parse(content: &str) -> Document {
    parse_with(content, Options::default())
}

/// Parse a message with options.
pub fn parse_with(content: &str, options: Options) -> Document {
    let blocks = parse::parse_blocks(&sanitise(content));
    // as `injectEmojiSize`: it goes on the first block, if there is one
    let emoji_size = if options.big_emoji && !blocks.is_empty() {
        emoji_size(content)
    } else {
        None
    };
    Document { blocks, emoji_size }
}
