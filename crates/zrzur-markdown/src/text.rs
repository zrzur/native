//! Plain text of a message (notifications, search, reply previews) and the
//! mentions in it.

use crate::ast::{Block, Document, Inline};
use crate::sanitise::ZWSP;

/// Names for the tokens of a message, for plain text. Every method has a
/// fallback, so `&()` works when nothing is known.
pub trait Names {
    /// A person's display name, without `@`.
    fn user(&self, _id: &str) -> Option<String> {
        None
    }
    /// A role's name, without `@`.
    fn role(&self, _id: &str) -> Option<String> {
        None
    }
    /// A channel's name, without `#`.
    fn channel(&self, _id: &str) -> Option<String> {
        None
    }
    /// A server emoji's name, without colons.
    fn emoji(&self, _id: &str) -> Option<String> {
        None
    }
    /// A timestamp as the reader should see it.
    fn timestamp(&self, _unix: i64, _style: crate::TimestampStyle) -> Option<String> {
        None
    }
    /// What stands for hidden spoiler text; the text itself must not show in
    /// a notification.
    fn spoiler(&self) -> String {
        "▒▒▒▒".into()
    }
}

impl Names for () {}

impl Document {
    /// The message as plain text: formatting dropped, one line per line,
    /// blocks on their own lines, mentions and emoji as text, spoilers
    /// hidden. Unknown names keep their raw token (`<@ID>`).
    pub fn plain_text(&self) -> String {
        self.plain_text_with(&())
    }

    /// [`Document::plain_text`] with names for people, roles, channels and
    /// emoji.
    pub fn plain_text_with(&self, names: &dyn Names) -> String {
        let mut lines: Vec<String> = Vec::new();
        for block in &self.blocks {
            block_text(block, names, &mut lines);
        }
        // empty-line placeholders and blank edges are not text
        let text = lines.join("\n").replace(ZWSP, "");
        text.trim().to_string()
    }
}

fn block_text(block: &Block, names: &dyn Names, lines: &mut Vec<String>) {
    match block {
        // an empty-line placeholder is an empty line
        Block::Paragraph { content, .. } if content.as_slice() == [Inline::LineBreak] => {
            lines.push(String::new())
        }
        Block::Paragraph { content, .. }
        | Block::Subtext { content, .. }
        | Block::Heading { content, .. } => {
            let mut s = String::new();
            inline_text(content, names, &mut s);
            lines.push(s);
        }
        Block::Quote { blocks, .. } => blocks.iter().for_each(|b| block_text(b, names, lines)),
        Block::List { items, .. } => {
            for item in items {
                item.blocks.iter().for_each(|b| block_text(b, names, lines));
            }
        }
        Block::CodeBlock { text, .. } => lines.push(text.trim_end_matches('\n').to_string()),
        Block::MathBlock { tex } => lines.push(tex.clone()),
        Block::Table { header, rows, .. } => {
            for row in std::iter::once(header).chain(rows) {
                let cells: Vec<String> = row
                    .iter()
                    .map(|cell| {
                        let mut s = String::new();
                        inline_text(&cell.content, names, &mut s);
                        s
                    })
                    .collect();
                lines.push(cells.join(" | "));
            }
        }
        Block::ThematicBreak => {}
    }
}

/// Plain text of inline content.
pub fn inline_text(content: &[Inline], names: &dyn Names, out: &mut String) {
    for inline in content {
        match inline {
            Inline::Text(t) | Inline::Code(t) | Inline::Math(t) => out.push_str(t),
            Inline::Strong(c) | Inline::Emphasis(c) | Inline::Underline(c) | Inline::Strike(c) => {
                inline_text(c, names, out)
            }
            Inline::Link { children, .. } => inline_text(children, names, out),
            Inline::Spoiler(_) => out.push_str(&names.spoiler()),
            Inline::UserMention(id) => match names.user(id) {
                Some(name) => {
                    out.push('@');
                    out.push_str(&name);
                }
                None => out.push_str(&format!("<@{id}>")),
            },
            Inline::RoleMention(id) => match names.role(id) {
                Some(name) => {
                    out.push('@');
                    out.push_str(&name);
                }
                None => out.push_str(&format!("<%{id}>")),
            },
            Inline::EveryoneMention => out.push_str("@everyone"),
            Inline::HereMention => out.push_str("@here"),
            Inline::ChannelMention(id) => match names.channel(id) {
                Some(name) => {
                    out.push('#');
                    out.push_str(&name);
                }
                None => out.push_str(&format!("<#{id}>")),
            },
            Inline::CommandMention { name, .. } => {
                out.push('/');
                out.push_str(name);
            }
            Inline::Timestamp { unix, style } => match names.timestamp(*unix, *style) {
                Some(text) => out.push_str(&text),
                None => out.push_str(&format!("<t:{unix}:{}>", style.letter())),
            },
            Inline::Emoji(e) => out.push_str(e),
            Inline::CustomEmoji(id) => {
                out.push(':');
                out.push_str(&names.emoji(id).unwrap_or_else(|| id.clone()));
                out.push(':');
            }
            Inline::LineBreak => out.push('\n'),
        }
    }
}

/// Everyone and everything a message mentions, each once, in order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Mentions {
    pub users: Vec<String>,
    pub roles: Vec<String>,
    pub channels: Vec<String>,
    pub everyone: bool,
    /// `@here` / `@online`
    pub here: bool,
}

impl Mentions {
    pub fn is_empty(&self) -> bool {
        self.users.is_empty()
            && self.roles.is_empty()
            && self.channels.is_empty()
            && !self.everyone
            && !self.here
    }
}

fn add(list: &mut Vec<String>, id: &str) {
    if !list.iter().any(|x| x == id) {
        list.push(id.to_string());
    }
}

impl Document {
    /// The mentions in the message (not in code, where they are only text).
    pub fn mentions(&self) -> Mentions {
        let mut found = Mentions::default();
        for inline in self.inlines() {
            match inline {
                Inline::UserMention(id) => add(&mut found.users, id),
                Inline::RoleMention(id) => add(&mut found.roles, id),
                Inline::ChannelMention(id) => add(&mut found.channels, id),
                Inline::EveryoneMention => found.everyone = true,
                Inline::HereMention => found.here = true,
                _ => {}
            }
        }
        found
    }

    /// Every inline node of the message, depth first.
    pub fn inlines(&self) -> Vec<&Inline> {
        let mut out = Vec::new();
        for block in &self.blocks {
            collect_block(block, &mut out);
        }
        out
    }
}

fn collect_block<'a>(block: &'a Block, out: &mut Vec<&'a Inline>) {
    match block {
        Block::Paragraph { content, .. }
        | Block::Subtext { content, .. }
        | Block::Heading { content, .. } => collect_inlines(content, out),
        Block::Quote { blocks, .. } => blocks.iter().for_each(|b| collect_block(b, out)),
        Block::List { items, .. } => items
            .iter()
            .flat_map(|i| &i.blocks)
            .for_each(|b| collect_block(b, out)),
        Block::Table { header, rows, .. } => header
            .iter()
            .chain(rows.iter().flatten())
            .for_each(|c| collect_inlines(&c.content, out)),
        Block::CodeBlock { .. } | Block::MathBlock { .. } | Block::ThematicBreak => {}
    }
}

fn collect_inlines<'a>(content: &'a [Inline], out: &mut Vec<&'a Inline>) {
    for inline in content {
        out.push(inline);
        match inline {
            Inline::Strong(c)
            | Inline::Emphasis(c)
            | Inline::Underline(c)
            | Inline::Strike(c)
            | Inline::Spoiler(c)
            | Inline::Link { children: c, .. } => collect_inlines(c, out),
            _ => {}
        }
    }
}
