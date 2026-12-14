//! The render tree against the web client's own pipeline.
//!
//! `fixtures/web-reference.json` holds `[input, expected]` pairs printed by
//! the web client's remark pipeline and plugins (remark-parse, remark-breaks,
//! remark-gfm, remark-math, `sanitise`, `textMarks`, mentions, timestamps,
//! command mentions, channels, emoji, spoilers, linkify, and the anchor and
//! line-break rules of the HTML step), as S-expressions. This test prints
//! the Rust tree the same way.

use zrzur_markdown::{Align, Block, Inline, parse};

fn q(s: &str) -> String {
    serde_json::to_string(s).unwrap()
}

fn wrap(tag: &str, body: String) -> String {
    if body.is_empty() {
        format!("({tag})")
    } else {
        format!("({tag} {body})")
    }
}

fn inlines(content: &[Inline]) -> String {
    content.iter().map(inline).collect::<Vec<_>>().join(" ")
}

fn inline(node: &Inline) -> String {
    match node {
        Inline::Text(t) => q(t),
        Inline::Strong(c) => wrap("b", inlines(c)),
        Inline::Emphasis(c) => wrap("i", inlines(c)),
        Inline::Underline(c) => wrap("u", inlines(c)),
        Inline::Strike(c) => wrap("s", inlines(c)),
        Inline::Spoiler(c) => wrap("spoiler", inlines(c)),
        Inline::Code(c) => format!("(code {})", q(c)),
        Inline::Math(m) => format!("(mathi {})", q(m)),
        Inline::LineBreak => "(br)".into(),
        Inline::Link { url, children, .. } => wrap(&format!("a {}", q(url)), inlines(children)),
        Inline::UserMention(id) => format!("(@user {id})"),
        Inline::RoleMention(id) => format!("(@role {id})"),
        Inline::EveryoneMention => "(@everyone)".into(),
        Inline::HereMention => "(@here)".into(),
        Inline::ChannelMention(id) => format!("(#channel {id})"),
        Inline::CommandMention { name, id } => format!("(/cmd {} {id})", q(name)),
        Inline::Timestamp { unix, style } => format!("(t {unix} {})", style.letter()),
        Inline::Emoji(e) => format!("(emoji {})", q(e)),
        Inline::CustomEmoji(id) => format!("(:emoji {id})"),
    }
}

fn blocks(blocks: &[Block]) -> String {
    blocks.iter().map(block).collect::<Vec<_>>().join(" ")
}

fn block(node: &Block) -> String {
    match node {
        Block::Paragraph { content, .. } => wrap("p", inlines(content)),
        Block::Subtext { content, .. } => wrap("sub", inlines(content)),
        Block::Heading { level, content, .. } => wrap(&format!("h{level}"), inlines(content)),
        Block::Quote { blocks: inner, .. } => wrap("quote", blocks(inner)),
        Block::List {
            ordered,
            start,
            items,
            ..
        } => {
            let tag = if *ordered {
                format!("ol {}", start.unwrap_or(1))
            } else {
                "ul".into()
            };
            let items = items
                .iter()
                .map(|item| {
                    let tag = match item.checked {
                        Some(c) => format!("li {c}"),
                        None => "li".into(),
                    };
                    wrap(&tag, blocks(&item.blocks))
                })
                .collect::<Vec<_>>()
                .join(" ");
            wrap(&tag, items)
        }
        Block::CodeBlock { lang, text } => {
            format!("(pre {} {})", q(lang.as_deref().unwrap_or("")), q(text))
        }
        Block::MathBlock { tex } => format!("(math {})", q(tex)),
        Block::ThematicBreak => "(hr)".into(),
        Block::Table {
            header,
            rows,
            align,
            ..
        } => {
            let _: &[Align] = align;
            let mut out = vec![wrap(
                "tr",
                header
                    .iter()
                    .map(|c| wrap("th", inlines(&c.content)))
                    .collect::<Vec<_>>()
                    .join(" "),
            )];
            for row in rows {
                out.push(wrap(
                    "tr",
                    row.iter()
                        .map(|c| wrap("td", inlines(&c.content)))
                        .collect::<Vec<_>>()
                        .join(" "),
                ));
            }
            wrap("table", out.join(" "))
        }
    }
}

/// Where the web client has a bug this port does not copy: the input, and
/// what the Rust tree is instead.
const DEVIATIONS: &[(&str, &str)] = &[
    // an unpaired `||`: the web drops it and repeats text (" z  w z ");
    // here it stays as written
    ("x || y || z || w", r#"(p "x " (spoiler " y ") " z || w")"#),
    ("use a || b", r#"(p "use a || b")"#),
    // `\r\n`: JavaScript's `^`/`$` see an empty line between `\r` and `\n`
    // and cut the paragraph there; here `\r\n` is one line ending
    ("a\r\nb", r#"(p "a" (br) "b")"#),
];

#[test]
fn matches_the_web_pipeline() {
    // another reference file (a larger or random corpus) can be checked with
    // ZRZUR_MD_REFERENCE=path/to/file.json
    let json = match std::env::var("ZRZUR_MD_REFERENCE") {
        Ok(path) => std::fs::read_to_string(path).expect("reference file"),
        Err(_) => include_str!("fixtures/web-reference.json").to_string(),
    };
    let cases: Vec<(String, String)> = serde_json::from_str(&json).expect("fixture");
    let mut failed = Vec::new();
    for (input, expected) in &cases {
        let expected = DEVIATIONS
            .iter()
            .find(|(i, _)| i == input)
            .map_or(expected.as_str(), |(_, e)| e);
        let got = blocks(&parse(input).blocks);
        if got != expected {
            failed.push(format!(
                "input:    {input:?}\nexpected: {expected}\ngot:      {got}\n"
            ));
        }
    }
    assert!(
        failed.is_empty(),
        "{} of {} differ:\n\n{}",
        failed.len(),
        cases.len(),
        failed.join("\n")
    );
}
