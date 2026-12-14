//! The second half of GFM autolink literals: remark-gfm finds `www.`,
//! `http(s)://` and e-mail addresses in text once more after parsing
//! (`transformGfmAutolinkLiterals` in mdast-util-gfm-autolink-literal 2.0.1),
//! for addresses the tokenizer cannot see (after `$`, `|`, `\`…).

use std::sync::LazyLock;

use regex::Regex;

pub(crate) enum Piece {
    Text(String),
    Link { url: String, text: String },
}

/// `(https?:\/\/|www(?=\.))([-.\w]+)([^ \t\r\n]*)`, case-insensitive (the
/// lookahead is checked by hand)
static URL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(https?://|www)([-.A-Za-z0-9_]+)([^ \t\r\n]*)").unwrap());

/// `([-.\w+]+)@([-\w]+(?:\.[-\w]+)+)` at one place (the lookbehind is
/// checked by hand)
static EMAIL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([-.A-Za-z0-9_+]+)@([-A-Za-z0-9_]+(?:\.[-A-Za-z0-9_]+)+)").unwrap()
});

/// `\p{P}|\p{S}`
static PUNCTUATION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\p{P}\p{S}]$").unwrap());

/// JavaScript's `\s` on one UTF-16 unit.
fn is_js_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{FEFF}'
}

/// The character before a match is one an address may follow (`previous`).
/// JavaScript looks at one UTF-16 unit: half of an emoji is neither.
fn previous_ok(text: &str, index: usize, email: bool) -> bool {
    let Some(c) = text[..index].chars().next_back() else {
        return true;
    };
    if (c as u32) > 0xFFFF {
        return false;
    }
    (is_js_space(c) || PUNCTUATION.is_match(c.encode_utf8(&mut [0; 4]))) && !(email && c == '/')
}

fn is_correct_domain(domain: &str) -> bool {
    let parts: Vec<&str> = domain.split('.').collect();
    if parts.len() < 2 {
        return false;
    }
    let bad = |part: &str| {
        !part.is_empty() && (part.contains('_') || !part.bytes().any(|b| b.is_ascii_alphanumeric()))
    };
    !(bad(parts[parts.len() - 1]) || bad(parts[parts.len() - 2]))
}

/// An address and the punctuation after it that is not part of it.
fn split_url(url: &str) -> (String, String) {
    let trail_start = url
        .char_indices()
        .rev()
        .take_while(|(_, c)| {
            matches!(
                c,
                '!' | '"' | '&' | '\'' | ')' | ',' | '.' | ':' | ';' | '<' | '>' | '?' | ']' | '}'
            )
        })
        .last()
        .map(|(i, _)| i);
    let Some(start) = trail_start else {
        return (url.to_string(), String::new());
    };
    let mut kept = url[..start].to_string();
    let mut trail = url[start..].to_string();
    let opening = kept.matches('(').count();
    let mut closing = kept.matches(')').count();
    while let Some(at) = trail.find(')') {
        if opening <= closing {
            break;
        }
        kept.push_str(&trail[..=at]);
        trail = trail[at + 1..].to_string();
        closing += 1;
    }
    (kept, trail)
}

fn find_urls(text: &str, out: &mut Vec<Piece>) {
    let mut start = 0;
    let mut search = 0;
    while let Some(caps) = URL.captures_at(text, search) {
        let whole = caps.get(0).unwrap();
        let index = whole.start();
        let mut protocol = caps[1].to_string();
        let mut domain = caps[2].to_string();
        let path = &caps[3];
        let mut prefix = "";
        let mut found = None;
        let lookahead_ok = !protocol.eq_ignore_ascii_case("www") || domain.starts_with('.');
        if lookahead_ok && previous_ok(text, index, false) {
            if protocol.eq_ignore_ascii_case("www") {
                domain = format!("{protocol}{domain}");
                protocol.clear();
                prefix = "http://";
            }
            if is_correct_domain(&domain) {
                let (url, trail) = split_url(&format!("{domain}{path}"));
                if !url.is_empty() {
                    found = Some((
                        Piece::Link {
                            url: format!("{prefix}{protocol}{url}"),
                            text: format!("{protocol}{url}"),
                        },
                        trail,
                    ));
                }
            }
        }
        match found {
            Some((link, trail)) => {
                if start != index {
                    out.push(Piece::Text(text[start..index].to_string()));
                }
                out.push(link);
                if !trail.is_empty() {
                    out.push(Piece::Text(trail));
                }
                start = whole.end();
                search = whole.end();
            }
            // as if there was no match: look again one character on
            None => search = index + text[index..].chars().next().map_or(1, char::len_utf8),
        }
        if search > text.len() {
            break;
        }
    }
    if start < text.len() {
        out.push(Piece::Text(text[start..].to_string()));
    }
}

fn find_emails(text: &str, out: &mut Vec<Piece>) {
    let mut start = 0;
    let mut at = 0;
    while at < text.len() {
        let here = &text[at..];
        let step = here.chars().next().map_or(1, char::len_utf8);
        // `(?<=^|\s|\p{P}|\p{S})`, on whole code points
        let lookbehind = text[..at]
            .chars()
            .next_back()
            .is_none_or(|c| is_js_space(c) || PUNCTUATION.is_match(c.encode_utf8(&mut [0; 4])));
        if lookbehind && let Some(caps) = EMAIL.captures(here) {
            let label = &caps[2];
            let ends_badly = label.ends_with(|c: char| c == '-' || c == '_' || c.is_ascii_digit());
            if previous_ok(text, at, true) && !ends_badly {
                if start != at {
                    out.push(Piece::Text(text[start..at].to_string()));
                }
                let address = caps[0].to_string();
                out.push(Piece::Link {
                    url: format!("mailto:{address}"),
                    text: address,
                });
                at += caps[0].len();
                start = at;
                continue;
            }
        }
        at += step;
    }
    if start < text.len() {
        out.push(Piece::Text(text[start..].to_string()));
    }
}

/// Text split into plain text and literal autolinks.
pub(crate) fn autolink_literals(text: &str) -> Vec<Piece> {
    let mut urls = Vec::new();
    find_urls(text, &mut urls);
    let mut out = Vec::new();
    for piece in urls {
        match piece {
            Piece::Text(t) => find_emails(&t, &mut out),
            link => out.push(link),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(text: &str) -> Vec<String> {
        autolink_literals(text)
            .into_iter()
            .map(|p| match p {
                Piece::Text(t) => t,
                Piece::Link { url, text } => format!("[{text}]({url})"),
            })
            .collect()
    }

    #[test]
    fn finds_addresses_after_punctuation() {
        assert_eq!(show("$$www.a.com"), ["$$", "[www.a.com](http://www.a.com)"]);
        assert_eq!(
            show("see https://a.com/x)."),
            ["see ", "[https://a.com/x](https://a.com/x)", ")."]
        );
        assert_eq!(
            show("(https://a.com/(b))"),
            ["(", "[https://a.com/(b)](https://a.com/(b))", ")"]
        );
        assert_eq!(show("wwwx.com"), ["wwwx.com"]);
        assert_eq!(show("a.b@c.de"), ["[a.b@c.de](mailto:a.b@c.de)"]);
        assert_eq!(show("/a@b.cd"), ["/a@b.cd"]);
        assert_eq!(show("a@b.c1"), ["a@b.c1"]);
    }
}
