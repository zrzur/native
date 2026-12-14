//! Coloured code blocks, as in Discord (`codeTones.ts`):
//!
//! - ```` ```ansi ```` colours text with ANSI codes (`ESC[31m…`)
//! - ```` ```fix ```` writes the block in yellow
//!
//! Syntax highlighting of other languages is left to the UI through
//! [`Highlighter`]; the web client uses highlight.js's ~37 common languages.

use std::sync::LazyLock;

use regex::Regex;

/// One run of text in an ANSI block, with its colours.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AnsiRun {
    pub text: String,
    /// Text colour, 30 to 37.
    pub fg: Option<u8>,
    /// Background colour, 40 to 47.
    pub bg: Option<u8>,
    pub bold: bool,
    pub underline: bool,
}

impl AnsiRun {
    /// Whether the run has any colour or style (or is plain text).
    pub fn is_styled(&self) -> bool {
        self.fg.is_some() || self.bg.is_some() || self.bold || self.underline
    }
}

/// The colours Discord draws for ANSI codes 30–37 and 40–47, as `0xRRGGBB`
/// (the web client's `Codeblock.tsx`).
pub fn ansi_colour(code: u8) -> Option<u32> {
    Some(match code {
        30 => 0x4f545c,
        31 => 0xdc322f,
        32 => 0x859900,
        33 => 0xb58900,
        34 => 0x268bd2,
        35 => 0xd33682,
        36 => 0x2aa198,
        37 => 0xffffff,
        40 => 0x002b36,
        41 => 0xcb4b16,
        42 => 0x586e75,
        43 => 0x657b83,
        44 => 0x839496,
        45 => 0x6c71c4,
        46 => 0x93a1a1,
        47 => 0xfdf6e3,
        _ => return None,
    })
}

/// The yellow of a ```` ```fix ```` block, `0xRRGGBB`.
pub const FIX_COLOUR: u32 = 0xe3b341;

/// ESC [ codes m; also the `\u001b` a person pastes as text from a generator
static ANSI: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:\x1b|\\u001b|\\x1b|\\e)\[([0-9;]*)m").unwrap());

#[derive(Clone, Copy, Default)]
struct AnsiState {
    fg: Option<u8>,
    bg: Option<u8>,
    bold: bool,
    underline: bool,
}

/// Cut ANSI text into runs. Only what Discord draws is kept: 0 resets, 1 is
/// bold, 4 underlines, 30–37 colour the text and 40–47 the background.
pub fn ansi_runs(text: &str) -> Vec<AnsiRun> {
    let mut runs = Vec::new();
    let mut state = AnsiState::default();
    let mut at = 0;
    let push = |runs: &mut Vec<AnsiRun>, part: &str, state: AnsiState| {
        if !part.is_empty() {
            runs.push(AnsiRun {
                text: part.to_string(),
                fg: state.fg,
                bg: state.bg,
                bold: state.bold,
                underline: state.underline,
            });
        }
    };
    for caps in ANSI.captures_iter(text) {
        let whole = caps.get(0).unwrap();
        push(&mut runs, &text[at..whole.start()], state);
        at = whole.end();
        let codes = &caps[1];
        let codes: Vec<u32> = if codes.is_empty() {
            vec![0]
        } else {
            // `Number("")` is 0 in JavaScript: an empty part resets too
            codes
                .split(';')
                .map(|c| {
                    if c.is_empty() {
                        0
                    } else {
                        c.parse().unwrap_or(u32::MAX)
                    }
                })
                .collect()
        };
        for code in codes {
            match code {
                0 => state = AnsiState::default(),
                1 => state.bold = true,
                4 => state.underline = true,
                30..=37 => state.fg = Some(code as u8),
                40..=47 => state.bg = Some(code as u8),
                _ => {}
            }
        }
    }
    push(&mut runs, &text[at..], state);
    runs
}

/// How a code block is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeTone {
    /// Plain, or highlighted for its language by a [`Highlighter`].
    Plain,
    /// ```` ```ansi ````: coloured runs.
    Ansi(Vec<AnsiRun>),
    /// ```` ```fix ````: all in [`FIX_COLOUR`].
    Fix,
}

/// The tone of a code block from its language (compared in lower case).
pub fn code_tone(lang: Option<&str>, text: &str) -> CodeTone {
    match lang.map(str::to_lowercase).as_deref() {
        Some("ansi") => CodeTone::Ansi(ansi_runs(text)),
        Some("fix") => CodeTone::Fix,
        _ => CodeTone::Plain,
    }
}

/// Whether a message needs maths or code highlighting (`needsRichMarkdown`):
/// `$$` maths, or a fenced code block with a language. A UI may load its
/// highlighter or maths renderer lazily on this.
pub fn needs_rich(content: &str) -> bool {
    static LANG_FENCE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"```[ \t]*[A-Za-z0-9_+#-]").unwrap());
    content.contains("$$") || LANG_FENCE.is_match(content)
}

/// A kind of token in highlighted code, named after highlight.js scopes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TokenKind {
    Keyword,
    BuiltIn,
    Type,
    Literal,
    Number,
    String,
    Comment,
    Function,
    Title,
    Variable,
    Attribute,
    Meta,
    Punctuation,
    Operator,
    Addition,
    Deletion,
    Other,
}

/// A highlighted piece of code: a byte range of the block's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HighlightSpan {
    pub range: std::ops::Range<usize>,
    pub kind: TokenKind,
}

/// The hook for syntax highlighting: the UI plugs in a highlighter (syntect,
/// tree-sitter…). `None` leaves the block plain, as the web client does for
/// languages it does not know.
pub trait Highlighter {
    fn highlight(&self, lang: &str, code: &str) -> Option<Vec<HighlightSpan>>;
}
