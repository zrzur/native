//! Source clean-up before parsing: a port of `sanitise.ts`.
//!
//! The rules are kept as they are on the web, regular expressions included,
//! so a message reads the same in every client. JavaScript's multi-line `^`
//! and `$` are matched with Rust's `(?mR)` (lines end at `\n` or `\r`).

use std::sync::LazyLock;

use regex::{Captures, Regex};

/// Zero-width space: the placeholder that keeps empty lines and stops some
/// Markdown rules.
pub const ZWSP: char = '\u{200B}';

/// Excessive recursion of quotes and lists
static RE_RECURSIVE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?mR)(^(?:[>*+-][^\S\r\n]*){4})(?:[>][^\S\r\n]*|[*+-]+\s)+(.*$)").unwrap()
});

/// Multi-line quotes
static RE_BLOCKQUOTE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?mR)^(?:[^\S\r\n]*>[^\n]+\n?)+").unwrap());

/// A line starting with an HTML tag
static RE_HTML_TAGS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?mR)^(?:</?[a-zA-Z0-9]+>)(?:.*$)").unwrap());

/// Empty (or whitespace-only) lines
static RE_EMPTY_LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?mR)^\s*?$").unwrap());

/// A line starting with a plus
static RE_PLUS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?mR)^\s*\+(?:$|[^+])").unwrap());

/// A link right before the end of a spoiler (only the first one, as on the web)
static RE_SPOILER_URL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(https?://[A-Za-z0-9_.~!*'();:@&=+$,/?#\[%-]+)\|\|").unwrap());

/// Fenced code blocks, which the line rules leave alone
static RE_FENCE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?mR)^[^\S\r\n]*```(?s:.)*?(?:^[^\S\r\n]*```[^\n]*$|\z)").unwrap()
});

/// `>>> ` quotes the line it starts on and every line after it
static RE_QUOTE_REST: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?mR)^[^\S\r\n]*>>>[^\S\r\n]+").unwrap());

/// Split into text outside code (even indexes) and fenced code (odd), like
/// `content.split(RE_FENCE)` with its capture group.
fn split_fences(content: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut at = 0;
    for found in RE_FENCE.find_iter(content) {
        parts.push(&content[at..found.start()]);
        parts.push(found.as_str());
        at = found.end();
    }
    parts.push(&content[at..]);
    parts
}

/// `>>> text`: everything from there to the end of the message is quoted, as
/// in Discord. Code blocks after it are quoted with the rest; a `>>>` inside
/// a code block is only text.
fn quote_rest(content: &str) -> String {
    let parts = split_fences(content);
    for i in (0..parts.len()).step_by(2) {
        let Some(found) = RE_QUOTE_REST.find(parts[i]) else {
            continue;
        };
        let mut quoted = parts[i][found.end()..].to_string();
        for part in &parts[i + 1..] {
            quoted.push_str(part);
        }
        let lines: Vec<String> = quoted.split('\n').map(|line| format!("> {line}")).collect();
        let mut out: String = parts[..i].concat();
        out.push_str(&parts[i][..found.start()]);
        out.push_str(&lines.join("\n"));
        return out;
    }
    content.to_string()
}

/// Run a rule on the text outside fenced code blocks only
fn outside_code(content: &str, rule: impl Fn(&str) -> String) -> String {
    split_fences(content)
        .into_iter()
        .enumerate()
        .map(|(i, part)| {
            if i % 2 == 1 {
                part.to_string()
            } else {
                rule(part)
            }
        })
        .collect()
}

/// `(?<=```[\s\S]*)\n​\n(?=[\s\S]*```)`: the empty-line placeholder
/// between a code fence before it and one after it is taken out again.
fn codeblock_empty_line_fix(text: &str) -> String {
    const PLACEHOLDER: &str = "\n\u{200B}\n";
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    let mut search = 0;
    while let Some(found) = text[search..].find(PLACEHOLDER) {
        let start = search + found;
        let end = start + PLACEHOLDER.len();
        if text[..start].contains("```") && text[end..].contains("```") {
            out.push_str(&text[at..start]);
            at = end;
            search = end;
        } else {
            // the next match may start inside this one (at its `\n`)
            search = start + 1;
        }
    }
    out.push_str(&text[at..]);
    out
}

/// Clean Markdown source before parsing (`sanitise` in the web client).
pub fn sanitise(content: &str) -> String {
    let text = quote_rest(content);
    // strip excessive quote or list nesting
    let text = RE_RECURSIVE.replace_all(&text, |c: &Captures| format!("{}{}", &c[1], &c[2]));
    // a line starting with an HTML tag gets a zero-width space first
    let text = RE_HTML_TAGS.replace_all(&text, "\u{200B}$0");

    // a line starting with a plus is not a list (not in code, where
    // `+ line` is a diff)
    let text = outside_code(&text, |part| {
        RE_PLUS.replace_all(part, "\u{200B}$0").into_owned()
    });
    // empty lines become a placeholder, as remark drops them
    let text = RE_EMPTY_LINE.replace_all(&text, "\n\u{200B}\n");
    // …but not inside code blocks
    let text = codeblock_empty_line_fix(&text);
    // an empty line after quotes
    let text = RE_BLOCKQUOTE.replace_all(&text, "$0\n");
    // a link at the end of a spoiler keeps the spoiler's end
    RE_SPOILER_URL.replace(&text, "$1 ||").into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fences_split_like_the_web() {
        assert_eq!(
            split_fences("a\n```\nb\n```\nc"),
            vec!["a\n", "```\nb\n```", "\nc"]
        );
        // an unclosed fence runs to the end
        assert_eq!(split_fences("a\n```\nb"), vec!["a\n", "```\nb", ""]);
    }

    #[test]
    fn empty_lines_become_placeholders() {
        assert_eq!(sanitise("a\n\nb"), "a\n\n\u{200B}\n\nb");
        assert_eq!(sanitise(""), "\n\u{200B}\n");
    }

    #[test]
    fn code_keeps_its_empty_lines() {
        // the placeholder is put in and taken out again
        assert_eq!(sanitise("```\na\n\nb\n```"), "```\na\n\nb\n```");
    }

    #[test]
    fn plus_lines_are_not_lists() {
        assert_eq!(sanitise("+ a"), "\u{200B}+ a");
        assert_eq!(sanitise("```diff\n+ a\n```"), "```diff\n+ a\n```");
    }

    #[test]
    fn deep_nesting_is_cut() {
        assert_eq!(sanitise("> > > > > > deep"), "> > > > deep\n");
    }

    #[test]
    fn spoiler_link_end() {
        assert_eq!(sanitise("||https://a.com||"), "||https://a.com ||");
    }
}
