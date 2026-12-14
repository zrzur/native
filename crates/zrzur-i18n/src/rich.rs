//! Lingui `<Trans>` messages: numbered tags around (or instead of) text.
//!
//! In the web app, `<Trans>Read the <a href=…>rules</a> first</Trans>` is
//! extracted as `Read the <0>rules</0> first`, and `<Trans>{a} added
//! <Avatar/></Trans>` as `{a} added <0/>`. Formatting a message leaves these
//! tags in place; [`parse_rich`] then splits the result so the UI can put its
//! own element (link, bold text, avatar) at each numbered position, the way
//! `formatElements` in `@lingui/react` does.

/// A piece of a rich message
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RichNode {
    /// Plain text
    Text(String),
    /// `<N>children</N>` or `<N/>` (then without children)
    Element {
        /// The tag number: the index of the component in the web source
        index: usize,
        children: Vec<RichNode>,
        /// Written as `<N/>`
        self_closing: bool,
    },
}

/// Splits a formatted message into text and numbered elements.
///
/// Unmatched or malformed tags stay as text.
pub fn parse_rich(text: &str) -> Vec<RichNode> {
    let mut out = Vec::new();
    parse_into(text, &mut out);
    out
}

/// `<digits>` or `<digits/>` at the start of `s`: (index, self-closing, len)
fn open_tag(s: &str) -> Option<(usize, bool, usize)> {
    let rest = s.strip_prefix('<')?;
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let index = rest[..digits].parse().ok()?;
    let after = &rest[digits..];
    if after.starts_with("/>") {
        Some((index, true, 1 + digits + 2))
    } else if after.starts_with('>') {
        Some((index, false, 1 + digits + 1))
    } else {
        None
    }
}

/// Byte range of the `</N>` closing `<N>`, counting nested `<N>` of the same N
fn find_close(s: &str, index: usize) -> Option<(usize, usize)> {
    let close = format!("</{index}>");
    let mut depth = 0usize;
    let mut i = 0;
    while let Some(at) = s[i..].find('<') {
        let pos = i + at;
        let tail = &s[pos..];
        if tail.starts_with(&close) {
            if depth == 0 {
                return Some((pos, pos + close.len()));
            }
            depth -= 1;
            i = pos + close.len();
        } else if let Some((n, self_closing, len)) = open_tag(tail) {
            if n == index && !self_closing {
                depth += 1;
            }
            i = pos + len;
        } else {
            i = pos + 1;
        }
    }
    None
}

fn push_text(out: &mut Vec<RichNode>, text: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(RichNode::Text(prev)) = out.last_mut() {
        prev.push_str(text);
    } else {
        out.push(RichNode::Text(text.to_string()));
    }
}

fn parse_into(mut s: &str, out: &mut Vec<RichNode>) {
    while let Some(at) = s.find('<') {
        push_text(out, &s[..at]);
        let tail = &s[at..];
        match open_tag(tail) {
            Some((index, true, len)) => {
                out.push(RichNode::Element {
                    index,
                    children: Vec::new(),
                    self_closing: true,
                });
                s = &tail[len..];
            }
            Some((index, false, len)) => match find_close(&tail[len..], index) {
                Some((start, end)) => {
                    let mut children = Vec::new();
                    parse_into(&tail[len..len + start], &mut children);
                    out.push(RichNode::Element {
                        index,
                        children,
                        self_closing: false,
                    });
                    s = &tail[len + end..];
                }
                None => {
                    push_text(out, &tail[..len]);
                    s = &tail[len..];
                }
            },
            None => {
                push_text(out, "<");
                s = &tail[1..];
            }
        }
    }
    push_text(out, s);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> RichNode {
        RichNode::Text(s.into())
    }

    #[test]
    fn tags() {
        assert_eq!(
            parse_rich("Read the <0>rules</0> first"),
            vec![
                text("Read the "),
                RichNode::Element {
                    index: 0,
                    children: vec![text("rules")],
                    self_closing: false
                },
                text(" first"),
            ]
        );
        assert_eq!(
            parse_rich("<0/> added <1>the <2>bot</2></1>"),
            vec![
                RichNode::Element {
                    index: 0,
                    children: vec![],
                    self_closing: true
                },
                text(" added "),
                RichNode::Element {
                    index: 1,
                    children: vec![
                        text("the "),
                        RichNode::Element {
                            index: 2,
                            children: vec![text("bot")],
                            self_closing: false
                        }
                    ],
                    self_closing: false
                },
            ]
        );
        assert_eq!(parse_rich("a < b <0>c"), vec![text("a < b <0>c")]);
    }
}
