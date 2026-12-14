//! The render tree: what a message looks like, without any UI.

/// Reading direction of a block, from its first letter (Unicode's "first
/// strong character" rule, as `textDirection` in the web client).
///
/// `Auto` means the block holds no letter at all (only emoji, numbers,
/// mentions…): the renderer lays it out in the interface's direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Direction {
    Ltr,
    Rtl,
    #[default]
    Auto,
}

/// A parsed message.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Document {
    pub blocks: Vec<Block>,
    /// Big ("jumbo") emoji: set when the message is nothing but emoji and big
    /// emoji are allowed (`injectEmojiSize` in the web client).
    pub emoji_size: Option<EmojiSize>,
}

/// Size of the emoji in a message that holds nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EmojiSize {
    /// Exactly one emoji.
    Large,
    /// Two or more.
    Medium,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Paragraph {
        dir: Direction,
        content: Vec<Inline>,
    },
    /// `-# text`: small, muted text (Discord's subtext).
    Subtext {
        dir: Direction,
        content: Vec<Inline>,
    },
    Heading {
        dir: Direction,
        /// 1 to 6.
        level: u8,
        content: Vec<Inline>,
    },
    Quote {
        dir: Direction,
        blocks: Vec<Block>,
    },
    List {
        dir: Direction,
        ordered: bool,
        /// First number of an ordered list.
        start: Option<u32>,
        /// A tight list shows its items without paragraph spacing.
        tight: bool,
        items: Vec<ListItem>,
    },
    /// Fenced or indented code. Always left to right.
    CodeBlock {
        /// The info string's first word, as written (`rust`, `ansi`, `fix`).
        lang: Option<String>,
        text: String,
    },
    Table {
        dir: Direction,
        align: Vec<Align>,
        header: Vec<TableCell>,
        rows: Vec<Vec<TableCell>>,
    },
    /// `$$ … $$` on lines of its own: TeX source for a maths renderer.
    MathBlock {
        tex: String,
    },
    /// `---`
    ThematicBreak,
}

impl Block {
    /// The block's reading direction. Code and maths are always left to right.
    pub fn direction(&self) -> Direction {
        match self {
            Block::Paragraph { dir, .. }
            | Block::Subtext { dir, .. }
            | Block::Heading { dir, .. }
            | Block::Quote { dir, .. }
            | Block::List { dir, .. }
            | Block::Table { dir, .. } => *dir,
            Block::CodeBlock { .. } | Block::MathBlock { .. } => Direction::Ltr,
            Block::ThematicBreak => Direction::Auto,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ListItem {
    pub dir: Direction,
    /// Task list item: `Some(true)` for `- [x]`, `Some(false)` for `- [ ]`.
    pub checked: Option<bool>,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TableCell {
    pub dir: Direction,
    pub content: Vec<Inline>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Align {
    None,
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Inline {
    /// Text as written. The web draws it with CSS `white-space: normal`
    /// (runs of spaces shown as one); a zero-width space may lead a line
    /// that started with `+` or an HTML tag (from `sanitise`).
    Text(String),
    Strong(Vec<Inline>),
    Emphasis(Vec<Inline>),
    /// `__text__` (Markdown would make it bold).
    Underline(Vec<Inline>),
    /// `~~text~~` or `~text~`.
    Strike(Vec<Inline>),
    /// `||text||`: hidden until pressed.
    Spoiler(Vec<Inline>),
    /// Inline code: shown as written, left to right.
    Code(String),
    /// A link the reader may follow: only `http`, `https`, `mailto` and
    /// `tel` (any other target is left as its text, as `RenderAnchor` does).
    Link {
        /// The target, as written (`www.` links get `http://`, e-mail
        /// addresses `mailto:`, as remark does).
        url: String,
        title: Option<String>,
        children: Vec<Inline>,
    },
    /// `<@ULID>`
    UserMention(String),
    /// `<%ULID>`
    RoleMention(String),
    /// `@everyone`
    EveryoneMention,
    /// `@here` or the older `@online`: the members who are online.
    HereMention,
    /// `<#ULID>`
    ChannelMention(String),
    /// `</name sub:ULID>`: a slash command the reader can press.
    CommandMention {
        /// One to three words (`emoji add`).
        name: String,
        /// The command's id.
        id: String,
    },
    /// `<t:SECONDS>` or `<t:SECONDS:STYLE>`
    Timestamp {
        unix: i64,
        style: TimestampStyle,
    },
    /// A Unicode emoji (one grapheme, without the old emoji-pack mark).
    Emoji(String),
    /// `:ULID:`
    CustomEmoji(String),
    /// `$$x^2$$` inside a line: TeX source.
    Math(String),
    /// A line break: every new line in a paragraph is one (remark-breaks),
    /// and a paragraph holding only this stands for an empty line.
    LineBreak,
}

/// How a timestamp is written (`<t:SECONDS:LETTER>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TimestampStyle {
    /// `t`: short time (16:20)
    ShortTime,
    /// `T`: long time (16:20:30)
    LongTime,
    /// `d`: short date (20/04/2021)
    ShortDate,
    /// `D`: long date (20 April 2021)
    LongDate,
    /// `f`: date and time, the default
    #[default]
    ShortDateTime,
    /// `F`: date and time with the weekday
    LongDateTime,
    /// `s`: short date and short time (20/04/2021 16:20)
    ShortDateShortTime,
    /// `S`: short date and long time (20/04/2021 16:20:30)
    ShortDateLongTime,
    /// `R`: relative (in 2 hours, 3 days ago)
    Relative,
}

impl TimestampStyle {
    /// The style of a format letter; a missing or unknown letter is the
    /// default `f` (as `timestampFormat`).
    pub fn from_letter(letter: Option<&str>) -> Self {
        match letter {
            Some("t") => Self::ShortTime,
            Some("T") => Self::LongTime,
            Some("d") => Self::ShortDate,
            Some("D") => Self::LongDate,
            Some("F") => Self::LongDateTime,
            Some("s") => Self::ShortDateShortTime,
            Some("S") => Self::ShortDateLongTime,
            Some("R") => Self::Relative,
            _ => Self::ShortDateTime,
        }
    }

    /// The format letter.
    pub fn letter(self) -> char {
        match self {
            Self::ShortTime => 't',
            Self::LongTime => 'T',
            Self::ShortDate => 'd',
            Self::LongDate => 'D',
            Self::ShortDateTime => 'f',
            Self::LongDateTime => 'F',
            Self::ShortDateShortTime => 's',
            Self::ShortDateLongTime => 'S',
            Self::Relative => 'R',
        }
    }

    /// Whether the shown text changes with the clock (the web client ticks
    /// relative times every 30 s while they are on screen).
    pub fn is_relative(self) -> bool {
        self == Self::Relative
    }
}
