//! From Markdown source to the render tree: remark's mdast (through
//! markdown-rs) and the web client's plugins, in the order the web runs them:
//!
//! 1. remark-parse + remark-gfm + remark-math (`$$` only): markdown-rs
//! 2. remark-breaks: every line ending in a paragraph is a break
//! 3. `remarkUnderline`, `remarkSubtext`
//! 4. mentions, timestamps, command mentions, channels, Unicode emoji,
//!    custom emoji: text is split into tokens
//! 5. spoilers (`||…||`, among the direct children of a paragraph)
//! 6. linkify (addresses in text that is not in a link yet)
//! 7. raw HTML is shown as text; links other than http(s), mailto and tel
//!    are only their text; an empty-line placeholder becomes a break
//! 8. each block takes its direction from its first letter

use std::collections::HashMap;
use std::sync::LazyLock;

use markdown::mdast::{self, Node};
use markdown::{ParseOptions, to_mdast};
use regex::Regex;

use crate::ast::{Align, Block, Direction, Inline, ListItem, TableCell, TimestampStyle};
use crate::direction::{blocks_direction, direction_of, inline_direction};
use crate::emoji::{RE_CUSTOM_EMOJI, clean_emoji, find_emoji};
use crate::links::is_allowed_link;
use crate::sanitise::ZWSP;

/// Inline content while the plugins run: the public [`Inline`] plus what is
/// only there before the last step (raw HTML, links before their check).
#[derive(Debug, Clone)]
enum N {
    Text(String),
    /// Raw HTML: shown as its text, but no plugin looks into it.
    Html(String),
    Break,
    Strong {
        children: Vec<N>,
        underline: bool,
    },
    Emphasis(Vec<N>),
    Delete(Vec<N>),
    Link {
        url: String,
        title: Option<String>,
        children: Vec<N>,
    },
    Spoiler(Vec<N>),
    /// A finished leaf (code, maths, mention, emoji, timestamp…).
    Leaf(Inline),
}

/// Link reference definitions: identifier to (url, title), the first wins.
type Definitions = HashMap<String, (String, Option<String>)>;

struct Cx<'a> {
    source: &'a str,
    definitions: Definitions,
}

fn options() -> ParseOptions {
    let mut options = ParseOptions::gfm();
    // remark-math with `singleDollarTextMath: false`: `$$x$$` only
    options.constructs.math_flow = true;
    options.constructs.math_text = true;
    options.math_text_single_dollar = false;
    options
}

/// Parse already sanitised source into blocks.
pub(crate) fn parse_blocks(source: &str) -> Vec<Block> {
    // markdown-rs only fails for MDX, which is not turned on
    let Ok(Node::Root(root)) = to_mdast(source, &options()) else {
        return Vec::new();
    };
    let mut definitions = Definitions::new();
    collect_definitions(&root.children, &mut definitions);
    let cx = Cx {
        source,
        definitions,
    };
    blocks(&root.children, &cx)
}

fn collect_definitions(nodes: &[Node], out: &mut Definitions) {
    for node in nodes {
        match node {
            Node::Definition(d) => {
                out.entry(d.identifier.clone())
                    .or_insert_with(|| (d.url.clone(), d.title.clone()));
            }
            _ => {
                if let Some(children) = node.children() {
                    collect_definitions(children, out);
                }
            }
        }
    }
}

fn blocks(nodes: &[Node], cx: &Cx) -> Vec<Block> {
    let mut out = Vec::new();
    for node in nodes {
        block(node, cx, &mut out);
    }
    out
}

fn block(node: &Node, cx: &Cx, out: &mut Vec<Block>) {
    match node {
        Node::Paragraph(p) => paragraph(&p.children, cx, out),
        Node::Heading(h) => {
            let content = finish(run_text_plugins(inlines(&h.children, cx), false));
            out.push(Block::Heading {
                dir: inline_direction(&content),
                level: h.depth,
                content,
            });
        }
        Node::Blockquote(q) => {
            let inner = blocks(&q.children, cx);
            out.push(Block::Quote {
                dir: blocks_direction(&inner),
                blocks: inner,
            });
        }
        Node::List(list) => {
            let mut loose = list.spread;
            let items: Vec<ListItem> = list
                .children
                .iter()
                .filter_map(|child| match child {
                    Node::ListItem(item) => {
                        loose |= item.spread;
                        let inner = blocks(&item.children, cx);
                        Some(ListItem {
                            dir: blocks_direction(&inner),
                            checked: item.checked,
                            blocks: inner,
                        })
                    }
                    _ => None,
                })
                .collect();
            let mut text = String::new();
            for item in &items {
                item.blocks
                    .iter()
                    .for_each(|b| crate::direction::block_letters(b, &mut text));
            }
            out.push(Block::List {
                dir: direction_of(&text),
                ordered: list.ordered,
                start: if list.ordered { list.start } else { None },
                tight: !loose,
                items,
            });
        }
        Node::Code(code) => out.push(Block::CodeBlock {
            lang: code.lang.clone(),
            text: code.value.clone(),
        }),
        Node::Math(math) => out.push(Block::MathBlock {
            tex: math.value.clone(),
        }),
        Node::ThematicBreak(_) => out.push(Block::ThematicBreak),
        Node::Table(table) => out.push(self::table(table, cx)),
        // raw HTML on lines of its own is shown as text
        Node::Html(html) => {
            let content = finish(vec![N::Html(html.value.clone())]);
            if !content.is_empty() {
                out.push(Block::Paragraph {
                    dir: inline_direction(&content),
                    content,
                });
            }
        }
        // footnotes are shown as written: `[^1]: text`
        Node::FootnoteDefinition(def) => {
            let mut inner = blocks(&def.children, cx);
            let label = format!("[^{}]: ", def.label.as_deref().unwrap_or(&def.identifier));
            match inner.first_mut() {
                Some(Block::Paragraph { content, .. }) => content.insert(0, Inline::Text(label)),
                _ => inner.insert(
                    0,
                    Block::Paragraph {
                        dir: Direction::Auto,
                        content: vec![Inline::Text(label)],
                    },
                ),
            }
            out.extend(inner);
        }
        // definitions draw nothing; nothing else is turned on
        _ => {}
    }
}

fn table(table: &mdast::Table, cx: &Cx) -> Block {
    let mut rows: Vec<Vec<TableCell>> = table
        .children
        .iter()
        .filter_map(|row| match row {
            Node::TableRow(row) => Some(
                row.children
                    .iter()
                    .filter_map(|cell| match cell {
                        Node::TableCell(cell) => {
                            let content =
                                finish(run_text_plugins(inlines(&cell.children, cx), false));
                            Some(TableCell {
                                dir: inline_direction(&content),
                                content,
                            })
                        }
                        _ => None,
                    })
                    .collect(),
            ),
            _ => None,
        })
        .collect();
    let header = if rows.is_empty() {
        Vec::new()
    } else {
        rows.remove(0)
    };
    let align = table
        .align
        .iter()
        .map(|a| match a {
            mdast::AlignKind::Left => Align::Left,
            mdast::AlignKind::Center => Align::Center,
            mdast::AlignKind::Right => Align::Right,
            mdast::AlignKind::None => Align::None,
        })
        .collect();
    let mut text = String::new();
    for cell in header.iter().chain(rows.iter().flatten()) {
        crate::direction::inline_letters(&cell.content, &mut text);
    }
    Block::Table {
        dir: direction_of(&text),
        align,
        header,
        rows,
    }
}

/// A paragraph, cut where `-# ` lines start and end (`remarkSubtext`).
fn paragraph(children: &[Node], cx: &Cx, out: &mut Vec<Block>) {
    let nodes = inlines(children, cx);

    // the lines of the paragraph, without the breaks between them
    let mut lines: Vec<Vec<N>> = vec![Vec::new()];
    for node in nodes {
        match node {
            N::Break => lines.push(Vec::new()),
            other => lines.last_mut().unwrap().push(other),
        }
    }
    let is_small = |line: &[N]| matches!(line.first(), Some(N::Text(t)) if SUBTEXT.is_match(t));

    let mut runs: Vec<(bool, Vec<N>)> = Vec::new();
    if !lines.iter().any(|l| is_small(l)) {
        runs.push((false, join_lines(lines)));
    } else {
        for mut line in lines {
            let small = is_small(&line);
            if small && let Some(N::Text(first)) = line.first_mut() {
                *first = SUBTEXT.replace(first, "").into_owned();
            }
            match runs.last_mut() {
                Some((kind, nodes)) if *kind == small => {
                    nodes.push(N::Break);
                    nodes.extend(line);
                }
                _ => runs.push((small, line)),
            }
        }
    }

    for (small, nodes) in runs {
        let content = finish(run_text_plugins(nodes, true));
        let dir = inline_direction(&content);
        out.push(if small {
            Block::Subtext { dir, content }
        } else {
            Block::Paragraph { dir, content }
        });
    }
}

fn join_lines(lines: Vec<Vec<N>>) -> Vec<N> {
    let mut out = Vec::new();
    for (i, line) in lines.into_iter().enumerate() {
        if i > 0 {
            out.push(N::Break);
        }
        out.extend(line);
    }
    out
}

/// The mark of a small line
static SUBTEXT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^-#[^\S\r\n]+").unwrap());

/// mdast phrasing content to plugin nodes, with remark-breaks and
/// `remarkUnderline` applied.
fn inlines(nodes: &[Node], cx: &Cx) -> Vec<N> {
    let mut out = Vec::new();
    for node in nodes {
        inline(node, cx, &mut out);
    }
    out
}

fn inline(node: &Node, cx: &Cx, out: &mut Vec<N>) {
    match node {
        Node::Text(t) => {
            for piece in crate::autolink::autolink_literals(&t.value) {
                match piece {
                    crate::autolink::Piece::Text(text) => push_text_with_breaks(&text, out),
                    crate::autolink::Piece::Link { url, text } => out.push(N::Link {
                        url,
                        title: None,
                        children: vec![N::Text(text)],
                    }),
                }
            }
        }
        Node::Html(h) => out.push(N::Html(h.value.clone())),
        Node::Break(_) => out.push(N::Break),
        Node::InlineCode(c) => out.push(N::Leaf(Inline::Code(c.value.clone()))),
        Node::InlineMath(m) => out.push(N::Leaf(Inline::Math(m.value.clone()))),
        Node::Strong(s) => {
            // `__text__` is underlined: a strong made with underscores
            let underline = s
                .position
                .as_ref()
                .is_some_and(|p| cx.source.as_bytes().get(p.start.offset) == Some(&b'_'));
            out.push(N::Strong {
                children: inlines(&s.children, cx),
                underline,
            });
        }
        Node::Emphasis(e) => out.push(N::Emphasis(inlines(&e.children, cx))),
        Node::Delete(d) => out.push(N::Delete(inlines(&d.children, cx))),
        Node::Link(l) => {
            // markdown-rs reads `mailto:a@b.c` and `xmpp:a@b.c` as one literal
            // autolink; remark's version only links the address after it
            let start = l.position.as_ref().map_or(0, |p| p.start.offset);
            let written = cx.source.get(start..).unwrap_or("");
            if let Some(address) = l
                .url
                .strip_prefix("mailto:")
                .or_else(|| l.url.strip_prefix("xmpp:"))
                && let protocol = &l.url[..l.url.len() - address.len()]
                && written
                    .get(..protocol.len())
                    .is_some_and(|w| w.eq_ignore_ascii_case(protocol))
            {
                out.push(N::Text(protocol.to_string()));
                // the address is an e-mail link in remark (xmpp included)
                out.push(N::Link {
                    url: format!("mailto:{address}"),
                    title: None,
                    children: vec![N::Text(address.to_string())],
                });
                return;
            }
            out.push(N::Link {
                url: l.url.clone(),
                title: l.title.clone(),
                children: unlink(inlines(&l.children, cx)),
            })
        }
        Node::LinkReference(r) => {
            let children = unlink(inlines(&r.children, cx));
            match cx.definitions.get(&r.identifier) {
                Some((url, title)) => out.push(N::Link {
                    url: url.clone(),
                    title: title.clone(),
                    children,
                }),
                None => out.extend(children),
            }
        }
        Node::FootnoteReference(f) => {
            out.push(N::Text(format!(
                "[^{}]",
                f.label.as_deref().unwrap_or(&f.identifier)
            )));
        }
        // images are not drawn in messages (`img: Null`)
        Node::Image(_) | Node::ImageReference(_) => {}
        _ => {
            if let Some(children) = node.children() {
                out.extend(inlines(children, cx));
            }
        }
    }
}

/// No link inside a link: markdown-rs finds GFM autolink literals in link
/// text (`[https://a.com](https://b.com)`), remark does not.
fn unlink(nodes: Vec<N>) -> Vec<N> {
    let mut out = Vec::with_capacity(nodes.len());
    for node in nodes {
        match node {
            N::Link { children, .. } => out.extend(unlink(children)),
            N::Strong {
                children,
                underline,
            } => out.push(N::Strong {
                children: unlink(children),
                underline,
            }),
            N::Emphasis(c) => out.push(N::Emphasis(unlink(c))),
            N::Delete(c) => out.push(N::Delete(unlink(c))),
            other => out.push(other),
        }
    }
    out
}

/// remark-breaks: `\r\n`, `\n` and `\r` in text are breaks.
fn push_text_with_breaks(text: &str, out: &mut Vec<N>) {
    let mut part = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' || c == '\n' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            if !part.is_empty() {
                out.push(N::Text(std::mem::take(&mut part)));
            }
            out.push(N::Break);
        } else {
            part.push(c);
        }
    }
    if !part.is_empty() {
        out.push(N::Text(part));
    }
}

// --- the text plugins ------------------------------------------------------

/// A person, a role, `@everyone`, and `@here` / `@online`
static RE_MENTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"<@[ABCDEFGHJKMNPQRSTVWXYZ0-9]{26}>|@everyone|@online|@here|<%[ABCDEFGHJKMNPQRSTVWXYZ0-9]{26}>")
        .unwrap()
});

/// `<t:SECONDS>` or `<t:SECONDS:LETTER>`
static RE_TIMESTAMP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<t:([0-9]+)(?::([A-Za-z0-9_]))?>").unwrap());

/// `</name:id>`, `</name sub:id>` or `</name group sub:id>`
pub(crate) static RE_COMMAND_MENTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"</([\p{Ll}\p{Lo}\p{N}_-]{1,32}(?: [\p{Ll}\p{Lo}\p{N}_-]{1,32}){0,2}):([0-9A-HJKMNP-TV-Z]{26})>")
        .unwrap()
});

/// `<#ULID>`
static RE_CHANNEL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<#([ABCDEFGHJKMNPQRSTVWXYZ0-9]{26})>").unwrap());

/// The largest moment a JavaScript date can hold, in seconds
const MAX_SECONDS: i64 = 8_640_000_000_000_000 / 1000;

/// Seconds from a message, or `None` when they are not a real moment
/// (`timestampSeconds`).
pub fn timestamp_seconds(text: &str) -> Option<i64> {
    if text.is_empty() || text.len() > 16 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let seconds: i64 = text.parse().ok()?;
    // (below JavaScript's largest safe integer too)
    (seconds <= MAX_SECONDS).then_some(seconds)
}

/// What a matched mention token stands for (`mentionTarget`).
fn mention_target(token: &str) -> Inline {
    match token {
        "@everyone" => Inline::EveryoneMention,
        "@online" | "@here" => Inline::HereMention,
        _ if token.starts_with("<@") => Inline::UserMention(token[2..token.len() - 1].to_string()),
        _ => Inline::RoleMention(token[2..token.len() - 1].to_string()),
    }
}

/// Split every text node (anywhere but raw HTML) with `split`, which gives
/// the pieces of one text or `None` when nothing matched.
fn split_texts(nodes: Vec<N>, split: &dyn Fn(&str) -> Option<Vec<N>>) -> Vec<N> {
    let mut out = Vec::with_capacity(nodes.len());
    for node in nodes {
        match node {
            N::Text(text) => match split(&text) {
                Some(parts) => out.extend(parts),
                None => out.push(N::Text(text)),
            },
            N::Strong {
                children,
                underline,
            } => out.push(N::Strong {
                children: split_texts(children, split),
                underline,
            }),
            N::Emphasis(c) => out.push(N::Emphasis(split_texts(c, split))),
            N::Delete(c) => out.push(N::Delete(split_texts(c, split))),
            N::Spoiler(c) => out.push(N::Spoiler(split_texts(c, split))),
            N::Link {
                url,
                title,
                children,
            } => out.push(N::Link {
                url,
                title,
                children: split_texts(children, split),
            }),
            other => out.push(other),
        }
    }
    out
}

/// Pieces of a text around the matches of a pattern; `make` turns a match
/// into its node(s).
fn split_regex(text: &str, re: &Regex, make: impl Fn(&regex::Captures) -> N) -> Option<Vec<N>> {
    let mut parts = Vec::new();
    let mut at = 0;
    for caps in re.captures_iter(text) {
        let whole = caps.get(0).unwrap();
        if whole.start() > at {
            parts.push(N::Text(text[at..whole.start()].to_string()));
        }
        parts.push(make(&caps));
        at = whole.end();
    }
    if parts.is_empty() {
        return None;
    }
    if at < text.len() {
        parts.push(N::Text(text[at..].to_string()));
    }
    Some(parts)
}

fn run_text_plugins(nodes: Vec<N>, in_paragraph: bool) -> Vec<N> {
    let nodes = split_texts(nodes, &|t| {
        split_regex(t, &RE_MENTION, |c| N::Leaf(mention_target(&c[0])))
    });
    let nodes = split_texts(nodes, &|t| {
        split_regex(t, &RE_TIMESTAMP, |c| match timestamp_seconds(&c[1]) {
            Some(unix) => N::Leaf(Inline::Timestamp {
                unix,
                style: TimestampStyle::from_letter(c.get(2).map(|m| m.as_str())),
            }),
            // a number that is no real moment stays as the text written
            None => N::Text(c[0].to_string()),
        })
    });
    let nodes = split_texts(nodes, &|t| {
        split_regex(t, &RE_COMMAND_MENTION, |c| {
            N::Leaf(Inline::CommandMention {
                name: c[1].to_string(),
                id: c[2].to_string(),
            })
        })
    });
    let nodes = split_texts(nodes, &|t| {
        split_regex(t, &RE_CHANNEL, |c| {
            N::Leaf(Inline::ChannelMention(c[1].to_string()))
        })
    });
    let nodes = split_texts(nodes, &split_unicode_emoji);
    let nodes = split_texts(nodes, &|t| {
        split_regex(t, &RE_CUSTOM_EMOJI, |c| {
            N::Leaf(Inline::CustomEmoji(c[1].to_string()))
        })
    });
    let nodes = if in_paragraph { spoilers(nodes) } else { nodes };
    linkify(nodes)
}

fn split_unicode_emoji(text: &str) -> Option<Vec<N>> {
    let found = find_emoji(text);
    if found.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    let mut at = 0;
    for (start, end) in found {
        if start > at {
            parts.push(N::Text(text[at..start].to_string()));
        }
        parts.push(N::Leaf(Inline::Emoji(clean_emoji(&text[start..end]))));
        at = end;
    }
    if at < text.len() {
        parts.push(N::Text(text[at..].to_string()));
    }
    Some(parts)
}

/// `||spoilers||` among the direct children of a paragraph, also across
/// formatting (`||a **b** c||`). A `||` without its pair stays as text.
fn spoilers(nodes: Vec<N>) -> Vec<N> {
    enum Piece {
        Node(N),
        Mark,
    }
    let mut pieces = Vec::new();
    let mut marks = 0usize;
    for node in nodes {
        match node {
            N::Text(text) if text.contains("||") => {
                for (i, part) in text.split("||").enumerate() {
                    if i > 0 {
                        pieces.push(Piece::Mark);
                        marks += 1;
                    }
                    if !part.is_empty() {
                        pieces.push(Piece::Node(N::Text(part.to_string())));
                    }
                }
            }
            other => pieces.push(Piece::Node(other)),
        }
    }
    if marks < 2 {
        return pieces
            .into_iter()
            .map(|p| match p {
                Piece::Node(n) => n,
                Piece::Mark => N::Text("||".into()),
            })
            .collect();
    }

    let paired = marks - marks % 2;
    let mut out = Vec::new();
    let mut open: Option<Vec<N>> = None;
    let mut seen = 0;
    for piece in pieces {
        match piece {
            Piece::Mark if seen < paired => {
                seen += 1;
                match open.take() {
                    Some(inside) => out.push(N::Spoiler(inside)),
                    None => open = Some(Vec::new()),
                }
            }
            Piece::Mark => out.push(N::Text("||".into())),
            Piece::Node(n) => match open.as_mut() {
                Some(inside) => inside.push(n),
                None => out.push(n),
            },
        }
    }
    out
}

/// Addresses in plain text become links (linkify-it without fuzzy links):
/// `http`, `https`, `ftp` addresses and e-mail addresses. Text already in a
/// link is left alone.
fn linkify(nodes: Vec<N>) -> Vec<N> {
    use linkify::{LinkFinder, LinkKind};

    let mut out = Vec::with_capacity(nodes.len());
    for node in nodes {
        match node {
            N::Text(text) => {
                let mut finder = LinkFinder::new();
                finder.url_must_have_scheme(true);
                let mut at = 0;
                for link in finder.links(&text) {
                    let url = match link.kind() {
                        LinkKind::Email => format!("mailto:{}", link.as_str()),
                        LinkKind::Url => {
                            let lower = link.as_str().to_ascii_lowercase();
                            if !["http://", "https://", "ftp://"]
                                .iter()
                                .any(|s| lower.starts_with(s))
                            {
                                continue;
                            }
                            link.as_str().to_string()
                        }
                        _ => continue,
                    };
                    if link.start() > at {
                        out.push(N::Text(text[at..link.start()].to_string()));
                    }
                    out.push(N::Link {
                        url,
                        title: None,
                        children: vec![N::Text(link.as_str().to_string())],
                    });
                    at = link.end();
                }
                if at < text.len() {
                    out.push(N::Text(text[at..].to_string()));
                }
            }
            N::Strong {
                children,
                underline,
            } => out.push(N::Strong {
                children: linkify(children),
                underline,
            }),
            N::Emphasis(c) => out.push(N::Emphasis(linkify(c))),
            N::Delete(c) => out.push(N::Delete(linkify(c))),
            N::Spoiler(c) => out.push(N::Spoiler(linkify(c))),
            other => out.push(other),
        }
    }
    out
}

// --- the last step ------------------------------------------------------------

/// Plugin nodes to the render tree: HTML as text, unsafe links as their
/// text, adjacent text joined, and an empty-line placeholder as a break.
fn finish(nodes: Vec<N>) -> Vec<Inline> {
    let mut out: Vec<Inline> = Vec::with_capacity(nodes.len());
    for node in nodes {
        finish_into(node, &mut out);
    }
    if let [Inline::Text(text)] = out.as_slice()
        && text.len() == ZWSP.len_utf8()
        && text.starts_with(ZWSP)
    {
        return vec![Inline::LineBreak];
    }
    out
}

fn push_text(out: &mut Vec<Inline>, text: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(Inline::Text(last)) = out.last_mut() {
        last.push_str(text);
    } else {
        out.push(Inline::Text(text.to_string()));
    }
}

fn finish_into(node: N, out: &mut Vec<Inline>) {
    match node {
        N::Text(text) => push_text(out, &text),
        N::Html(html) => push_text(out, &html.replace("\r\n", " ").replace(['\n', '\r'], " ")),
        N::Break => out.push(Inline::LineBreak),
        N::Strong {
            children,
            underline: true,
        } => out.push(Inline::Underline(finish(children))),
        N::Strong {
            children,
            underline: false,
        } => out.push(Inline::Strong(finish(children))),
        N::Emphasis(c) => out.push(Inline::Emphasis(finish(c))),
        N::Delete(c) => out.push(Inline::Strike(finish(c))),
        N::Spoiler(c) => out.push(Inline::Spoiler(finish(c))),
        N::Link {
            url,
            title,
            children,
        } => {
            if is_allowed_link(&url) {
                out.push(Inline::Link {
                    url,
                    title,
                    children: finish(children),
                });
            } else {
                // only the text, as a span
                for child in finish(children) {
                    match child {
                        Inline::Text(t) => push_text(out, &t),
                        other => out.push(other),
                    }
                }
            }
        }
        N::Leaf(inline) => out.push(inline),
    }
}
