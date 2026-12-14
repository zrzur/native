//! ICU MessageFormat, parsed and formatted the way Lingui 6 does it.
//!
//! The parser follows `@messageformat/parser` 5 in its default (non-strict)
//! mode, which `@lingui/message-utils` uses to compile catalogues; the
//! formatter follows `interpolate` in `@lingui/core`. Where they differ from
//! the ICU specification, Lingui wins, because the point is that a string
//! renders the same in the web app and here:
//!
//! - `''` is an apostrophe; `'{'`, `'}'`, `'#'` (and longer runs starting
//!   with one of those) are quoted text; any other `'` is literal.
//! - A plural case key is `=N` or one of `zero one two few many other`;
//!   anything else makes the whole message invalid, and an invalid message
//!   is shown as it is written.
//! - `=N` beats the CLDR category; `offset:N` is subtracted before the
//!   category is chosen and before `#` is printed.
//! - `#` prints the number with the language's grouping and digits
//!   (`Intl.NumberFormat`); a `#` in a `select` nested inside a plural
//!   stays a literal `#`.
//! - A plain `{name}` prints the value as is (numbers unformatted, like
//!   JavaScript's `String(n)`); a missing value prints nothing.
//! - `{n, number}` formats with the language's grouping; other functions
//!   (`date`, `time`, ...) print the raw value.

use std::borrow::Cow;
use std::fmt;

/// A value for a placeholder, plural or select
#[derive(Debug, Clone, PartialEq)]
pub enum Arg<'a> {
    /// Text, for `{name}` and `select`
    Str(Cow<'a, str>),
    /// A whole number
    Int(i64),
    /// A number with a fraction
    Float(f64),
}

impl Arg<'_> {
    /// The text JavaScript would produce with `String(value)`
    fn js_string(&self) -> Cow<'_, str> {
        match self {
            Arg::Str(s) => Cow::Borrowed(s.as_ref()),
            Arg::Int(n) => Cow::Owned(n.to_string()),
            Arg::Float(f) => Cow::Owned(js_float_string(*f)),
        }
    }

    /// The value as a number, the way JavaScript coerces it (`NaN` if not)
    pub(crate) fn number(&self) -> Num {
        match self {
            Arg::Int(n) => Num::Int(*n),
            Arg::Float(f) => Num::Float(*f),
            Arg::Str(s) => {
                let t = s.trim();
                if t.is_empty() {
                    Num::Int(0)
                } else if let Ok(n) = t.parse::<i64>() {
                    Num::Int(n)
                } else {
                    Num::Float(t.parse::<f64>().unwrap_or(f64::NAN))
                }
            }
        }
    }
}

impl fmt::Display for Arg<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.js_string())
    }
}

macro_rules! arg_from_int {
    ($($t:ty),*) => {$(
        impl From<$t> for Arg<'_> {
            fn from(v: $t) -> Self {
                Arg::Int(v as i64)
            }
        }
    )*};
}
arg_from_int!(i8, i16, i32, i64, u8, u16, u32, isize);

impl From<u64> for Arg<'_> {
    fn from(v: u64) -> Self {
        i64::try_from(v).map_or(Arg::Float(v as f64), Arg::Int)
    }
}

impl From<usize> for Arg<'_> {
    fn from(v: usize) -> Self {
        i64::try_from(v).map_or(Arg::Float(v as f64), Arg::Int)
    }
}

impl From<f32> for Arg<'_> {
    fn from(v: f32) -> Self {
        Arg::Float(f64::from(v))
    }
}

impl From<f64> for Arg<'_> {
    fn from(v: f64) -> Self {
        Arg::Float(v)
    }
}

impl<'a> From<&'a str> for Arg<'a> {
    fn from(v: &'a str) -> Self {
        Arg::Str(Cow::Borrowed(v))
    }
}

impl<'a> From<&'a String> for Arg<'a> {
    fn from(v: &'a String) -> Self {
        Arg::Str(Cow::Borrowed(v.as_str()))
    }
}

impl From<String> for Arg<'_> {
    fn from(v: String) -> Self {
        Arg::Str(Cow::Owned(v))
    }
}

impl<'a> From<Cow<'a, str>> for Arg<'a> {
    fn from(v: Cow<'a, str>) -> Self {
        Arg::Str(v)
    }
}

/// A number as JavaScript sees it
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Num {
    Int(i64),
    Float(f64),
}

impl Num {
    fn minus(self, offset: i64) -> Num {
        match self {
            Num::Int(n) => n
                .checked_sub(offset)
                .map_or(Num::Float(n as f64 - offset as f64), Num::Int),
            Num::Float(f) => Num::Float(f - offset as f64),
        }
    }

    /// `rules[value]` in Lingui: an `=N` case matches the exact value
    fn equals_key(self, key: u64) -> bool {
        match self {
            Num::Int(n) => u64::try_from(n).is_ok_and(|n| n == key),
            Num::Float(f) => f.fract() == 0.0 && f >= 0.0 && f == key as f64,
        }
    }
}

/// `String(number)` for the values a UI passes (not exponent forms)
fn js_float_string(f: f64) -> String {
    if f.is_nan() {
        "NaN".into()
    } else if f.is_infinite() {
        if f > 0.0 { "Infinity" } else { "-Infinity" }.into()
    } else if f == 0.0 {
        "0".into()
    } else {
        // Rust prints the shortest round-trip form, like JavaScript
        format!("{f}")
    }
}

/// What a message needs from its language
pub(crate) trait Formats {
    /// `Intl.NumberFormat(locale).format(n)`
    fn number(&self, n: Num) -> String;
    /// `Intl.PluralRules(locale, { type }).select(n)`
    fn category(&self, n: Num, ordinal: bool) -> &'static str;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Plural,
    SelectOrdinal,
    Select,
}

#[derive(Debug, Clone, PartialEq)]
enum Node {
    Text(String),
    Arg(String),
    Octothorpe,
    Function {
        arg: String,
        key: String,
    },
    Select {
        arg: String,
        kind: Kind,
        offset: i64,
        cases: Vec<(String, Vec<Node>)>,
    },
}

/// A parsed message
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Message {
    nodes: Vec<Node>,
}

#[derive(Debug)]
struct ParseError;

type PResult<T> = Result<T, ParseError>;

/// `\p{Pattern_White_Space}`
fn is_pattern_ws(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n'
            | '\u{b}'
            | '\u{c}'
            | '\r'
            | ' '
            | '\u{85}'
            | '\u{200e}'
            | '\u{200f}'
            | '\u{2028}'
            | '\u{2029}'
    )
}

/// `\p{Pattern_Syntax}`
fn is_pattern_syntax(c: char) -> bool {
    matches!(c,
        '!'..='/' | ':'..='@' | '['..='^' | '`' | '{'..='~'
        | '\u{a1}'..='\u{a7}' | '\u{a9}' | '\u{ab}' | '\u{ac}' | '\u{ae}' | '\u{b0}' | '\u{b1}'
        | '\u{b6}' | '\u{bb}' | '\u{bf}' | '\u{d7}' | '\u{f7}'
        | '\u{2010}'..='\u{2027}' | '\u{2030}'..='\u{203e}' | '\u{2041}'..='\u{2053}'
        | '\u{2055}'..='\u{205e}' | '\u{2190}'..='\u{245f}' | '\u{2500}'..='\u{2775}'
        | '\u{2794}'..='\u{2bff}' | '\u{2e00}'..='\u{2e7f}' | '\u{3001}'..='\u{3003}'
        | '\u{3008}'..='\u{3020}' | '\u{3030}' | '\u{fd3e}' | '\u{fd3f}' | '\u{fe45}' | '\u{fe46}')
}

/// A character allowed in an argument name or case key
fn is_ident(c: char) -> bool {
    !is_pattern_ws(c) && !is_pattern_syntax(c)
}

struct Parser<'s> {
    src: &'s str,
    pos: usize,
}

impl<'s> Parser<'s> {
    fn rest(&self) -> &'s str {
        &self.src[self.pos..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    /// Skips JavaScript `\s*`, returning the new position
    fn skip_ws_from(&self, at: usize) -> usize {
        let rest = &self.src[at..];
        at + (rest.len() - rest.trim_start().len())
    }

    /// Reads an identifier at `at`, returning it and the end position
    fn ident_at(&self, at: usize) -> Option<(&'s str, usize)> {
        let rest = &self.src[at..];
        let len = rest
            .char_indices()
            .find(|&(_, c)| !is_ident(c))
            .map_or(rest.len(), |(i, _)| i);
        (len > 0).then(|| (&rest[..len], at + len))
    }

    /// Reads ASCII digits at `at`
    fn digits_at(&self, at: usize) -> Option<(&'s str, usize)> {
        let rest = &self.src[at..];
        let len = rest.bytes().take_while(u8::is_ascii_digit).count();
        (len > 0).then(|| (&rest[..len], at + len))
    }

    fn parse_body(&mut self, in_plural: bool, at_root: bool) -> PResult<Vec<Node>> {
        let mut nodes: Vec<Node> = Vec::new();
        let push_text = |nodes: &mut Vec<Node>, text: &str| {
            if let Some(Node::Text(prev)) = nodes.last_mut() {
                prev.push_str(text);
            } else {
                nodes.push(Node::Text(text.to_string()));
            }
        };

        while let Some(c) = self.peek() {
            let rest = self.rest();
            match c {
                '\'' if rest.starts_with("''") => {
                    push_text(&mut nodes, "'");
                    self.pos += 2;
                    continue;
                }
                '\'' => {
                    if let Some((value, raw_len)) = quoted(rest) {
                        if !in_plural && value.starts_with('#') {
                            if value.contains('{') {
                                return Err(ParseError);
                            }
                            push_text(&mut nodes, &rest[..raw_len]);
                        } else {
                            push_text(&mut nodes, &value);
                        }
                        self.pos += raw_len;
                        continue;
                    }
                }
                '{' => {
                    let at = self.skip_ws_from(self.pos + 1);
                    if let Some((name, end)) = self.ident_at(at) {
                        self.pos = self.skip_ws_from(end);
                        let node = self.parse_arg(name.to_string(), in_plural)?;
                        nodes.push(node);
                        continue;
                    }
                }
                '#' => {
                    if in_plural {
                        nodes.push(Node::Octothorpe);
                    } else {
                        push_text(&mut nodes, "#");
                    }
                    self.pos += 1;
                    continue;
                }
                '}' => {
                    self.pos += 1;
                    if at_root {
                        push_text(&mut nodes, "}");
                        continue;
                    }
                    return Ok(nodes);
                }
                _ => {}
            }
            // content: any one character, then up to the next special one
            let first = c.len_utf8();
            let len = first
                + rest[first..]
                    .find(['{', '}', '#', '\''])
                    .unwrap_or(rest.len() - first);
            push_text(&mut nodes, &rest[..len]);
            self.pos += len;
        }
        if at_root { Ok(nodes) } else { Err(ParseError) }
    }

    /// After `{name` and its trailing spaces
    fn parse_arg(&mut self, arg: String, in_plural: bool) -> PResult<Node> {
        match self.peek() {
            Some('}') => {
                self.pos += 1;
                Ok(Node::Arg(arg))
            }
            Some(',') => {
                let at = self.skip_ws_from(self.pos + 1);
                let (word, end) = self.ident_at(at).ok_or(ParseError)?;
                let after = self.skip_ws_from(end);
                let has_comma = self.src[after..].starts_with(',');
                let kind = match word {
                    "plural" => Some(Kind::Plural),
                    "select" => Some(Kind::Select),
                    "selectordinal" => Some(Kind::SelectOrdinal),
                    _ => None,
                };
                if let (Some(kind), true) = (kind, has_comma) {
                    self.pos = self.skip_ws_from(after + 1);
                    return self.parse_select(arg, kind, in_plural);
                }
                let lower = word.to_ascii_lowercase();
                if matches!(lower.as_str(), "plural" | "select" | "selectordinal") {
                    return Err(ParseError);
                }
                let key = word.to_string();
                if has_comma {
                    // `{n, number, style}`: Lingui keeps the style; we only
                    // need to skip it
                    self.pos = after + 1;
                    self.parse_body(in_plural, false)?;
                } else {
                    self.pos = after;
                    if self.peek() != Some('}') {
                        return Err(ParseError);
                    }
                    self.pos += 1;
                }
                Ok(Node::Function { arg, key })
            }
            _ => Err(ParseError),
        }
    }

    /// After `{name, plural,` and its trailing spaces
    fn parse_select(&mut self, arg: String, kind: Kind, in_plural: bool) -> PResult<Node> {
        let in_plural = in_plural || kind != Kind::Select;
        let mut offset = 0i64;
        let mut cases: Vec<(String, Vec<Node>)> = Vec::new();
        loop {
            let at = self.skip_ws_from(self.pos);
            // offset:N
            if self.src[at..].starts_with("offset") {
                let colon = self.skip_ws_from(at + "offset".len());
                if self.src[colon..].starts_with(':') {
                    let d = self.skip_ws_from(colon + 1);
                    if let Some((digits, end)) = self.digits_at(d) {
                        if kind == Kind::Select || !cases.is_empty() {
                            return Err(ParseError);
                        }
                        offset = digits.parse().map_err(|_| ParseError)?;
                        self.pos = self.skip_ws_from(end);
                        continue;
                    }
                }
            }
            // a case: `=N {` or `key {`
            let key = if self.src[at..].starts_with('=') {
                self.digits_at(at + 1)
                    .map(|(d, end)| (format!("={d}"), end))
            } else {
                self.ident_at(at).map(|(k, end)| (k.to_string(), end))
            };
            if let Some((key, end)) = key {
                let brace = self.skip_ws_from(end);
                if self.src[brace..].starts_with('{') {
                    if key.starts_with('=') {
                        if kind == Kind::Select {
                            return Err(ParseError);
                        }
                    } else if kind != Kind::Select
                        && !matches!(
                            key.as_str(),
                            "zero" | "one" | "two" | "few" | "many" | "other"
                        )
                    {
                        return Err(ParseError);
                    }
                    self.pos = brace + 1;
                    let body = self.parse_body(in_plural, false)?;
                    cases.push((key, body));
                    continue;
                }
            }
            if self.src[at..].starts_with('}') {
                self.pos = at + 1;
                return Ok(Node::Select {
                    arg,
                    kind,
                    offset,
                    cases,
                });
            }
            return Err(ParseError);
        }
    }
}

/// `'[{}#](?:[^']|'')*'(?!')` at the start of `rest`: the unquoted value
/// and the length of the whole lexeme
fn quoted(rest: &str) -> Option<(String, usize)> {
    let mut chars = rest.char_indices().skip(1);
    let (_, first) = chars.next()?;
    if !matches!(first, '{' | '}' | '#') {
        return None;
    }
    let mut value = String::from(first);
    let bytes = rest.as_bytes();
    let mut i = 1 + first.len_utf8();
    while i < rest.len() {
        if bytes[i] == b'\'' {
            if bytes.get(i + 1) == Some(&b'\'') {
                value.push('\'');
                i += 2;
                continue;
            }
            return Some((value, i + 1));
        }
        let c = rest[i..].chars().next()?;
        value.push(c);
        i += c.len_utf8();
    }
    None
}

impl Message {
    /// Parses a message; `None` when Lingui would reject it too
    pub(crate) fn parse(src: &str) -> Option<Message> {
        let mut parser = Parser { src, pos: 0 };
        parser
            .parse_body(false, true)
            .ok()
            .map(|nodes| Message { nodes })
    }

    pub(crate) fn format(&self, args: &[(&str, Arg<'_>)], formats: &dyn Formats) -> String {
        let mut out = String::new();
        write_nodes(&mut out, &self.nodes, args, formats, None);
        out
    }
}

fn find<'v, 'a>(args: &'v [(&str, Arg<'a>)], name: &str) -> Option<&'v Arg<'a>> {
    args.iter().find(|(n, _)| *n == name).map(|(_, v)| v)
}

/// `plural_value`: the number `#` prints, inside a plural case body only
fn write_nodes(
    out: &mut String,
    nodes: &[Node],
    args: &[(&str, Arg<'_>)],
    formats: &dyn Formats,
    plural_value: Option<Num>,
) {
    for node in nodes {
        match node {
            Node::Text(t) => out.push_str(t),
            Node::Arg(name) => {
                if let Some(v) = find(args, name) {
                    out.push_str(&v.js_string());
                }
            }
            Node::Octothorpe => match plural_value {
                Some(n) => out.push_str(&formats.number(n)),
                None => out.push('#'),
            },
            Node::Function { arg, key } => {
                let Some(v) = find(args, arg) else { continue };
                if key == "number" {
                    out.push_str(&formats.number(v.number()));
                } else {
                    out.push_str(&v.js_string());
                }
            }
            Node::Select {
                arg,
                kind,
                offset,
                cases,
            } => {
                let value = find(args, arg);
                let case = |key: &str| cases.iter().find(|(k, _)| k == key).map(|(_, b)| b);
                match kind {
                    Kind::Select => {
                        let key = value.map_or(Cow::Borrowed("undefined"), Arg::js_string);
                        // a select case key is never `=N`, so this is exact
                        if let Some(body) = case(&key).or_else(|| case("other")) {
                            write_nodes(out, body, args, formats, None);
                        }
                    }
                    Kind::Plural | Kind::SelectOrdinal => {
                        let n = value.map_or(Num::Float(f64::NAN), Arg::number);
                        let exact = cases.iter().find(|(k, _)| {
                            k.strip_prefix('=')
                                .and_then(|d| d.parse::<u64>().ok())
                                .is_some_and(|d| n.equals_key(d))
                        });
                        let shifted = n.minus(*offset);
                        let body = exact.map(|(_, b)| b).or_else(|| {
                            let category = formats.category(shifted, *kind == Kind::SelectOrdinal);
                            case(category).or_else(|| case("other"))
                        });
                        if let Some(body) = body {
                            write_nodes(out, body, args, formats, Some(shifted));
                        }
                    }
                }
            }
        }
    }
}

/// Whether Lingui would accept `message` (an invalid one is shown as written)
pub fn is_valid(message: &str) -> bool {
    Message::parse(message).is_some()
}

/// The argument names a message reads (nested ones included), `None` if
/// the message is invalid
pub fn argument_names(message: &str) -> Option<std::collections::BTreeSet<String>> {
    fn walk(nodes: &[Node], out: &mut std::collections::BTreeSet<String>) {
        for node in nodes {
            match node {
                Node::Text(_) | Node::Octothorpe => {}
                Node::Arg(name) | Node::Function { arg: name, .. } => {
                    out.insert(name.clone());
                }
                Node::Select { arg, cases, .. } => {
                    out.insert(arg.clone());
                    for (_, body) in cases {
                        walk(body, out);
                    }
                }
            }
        }
    }
    let parsed = Message::parse(message)?;
    let mut out = std::collections::BTreeSet::new();
    walk(&parsed.nodes, &mut out);
    Some(out)
}

/// Whether formatting can change the text at all (cheap pre-check)
pub(crate) fn needs_formatting(message: &str) -> bool {
    message.contains(['{', '}', '\'', '\\'])
}

/// Lingui decodes `\uXXXX` and `\xHH` left in a formatted message
pub(crate) fn decode_escapes(text: String) -> String {
    if !text.contains("\\u") && !text.contains("\\x") {
        return text;
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let decoded = match tail.as_bytes().get(1) {
            Some(b'u') => hex_char(tail.get(2..6)).map(|c| (c, 6)),
            Some(b'x') => hex_char(tail.get(2..4)).map(|c| (c, 4)),
            _ => None,
        };
        match decoded {
            Some((c, len)) => {
                out.push(c);
                rest = &tail[len..];
            }
            None => {
                out.push('\\');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn hex_char(digits: Option<&str>) -> Option<char> {
    let digits = digits?;
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    // JavaScript's String.fromCharCode: a lone surrogate cannot be a Rust
    // char, so it becomes U+FFFD
    let code = u32::from_str_radix(digits, 16).ok()?;
    Some(char::from_u32(code).unwrap_or('\u{fffd}'))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// English-like rules without CLDR, to test the formatter alone
    struct Plain;

    impl Formats for Plain {
        fn number(&self, n: Num) -> String {
            match n {
                Num::Int(i) => i.to_string(),
                Num::Float(f) => js_float_string(f),
            }
        }
        fn category(&self, n: Num, ordinal: bool) -> &'static str {
            let one = matches!(n, Num::Int(1));
            match (ordinal, one) {
                (false, true) => "one",
                _ => "other",
            }
        }
    }

    fn fmt(src: &str, args: &[(&str, Arg<'_>)]) -> String {
        match Message::parse(src) {
            Some(m) => m.format(args, &Plain),
            None => src.to_string(),
        }
    }

    #[test]
    fn placeholders() {
        assert_eq!(fmt("Hi {name}!", &[("name", "Sam".into())]), "Hi Sam!");
        assert_eq!(fmt("{ name }", &[("name", "x".into())]), "x");
        assert_eq!(
            fmt("{0} and {1}", &[("0", 1.into()), ("1", 2.5.into())]),
            "1 and 2.5"
        );
        assert_eq!(fmt("Hi {name}!", &[]), "Hi !");
        assert_eq!(fmt("{n}", &[("n", 1234567.into())]), "1234567");
    }

    #[test]
    fn apostrophes() {
        assert_eq!(fmt("l'utilisateur", &[]), "l'utilisateur");
        assert_eq!(fmt("it''s", &[]), "it's");
        assert_eq!(
            fmt("'{name}' is {name}", &[("name", "x".into())]),
            "{name} is x"
        );
        assert_eq!(fmt("a '}' b", &[]), "a } b");
        assert_eq!(fmt("'{a''b}'", &[]), "{a'b}");
        // `'#'` outside a plural keeps its quotes, as in messageformat
        assert_eq!(fmt("'#' x", &[]), "'#' x");
        assert_eq!(
            fmt("{n, plural, other {'#' is #}}", &[("n", 3.into())]),
            "# is 3"
        );
        // unterminated quote: the apostrophe is literal
        assert_eq!(fmt("'{x", &[("x", "v".into())]), "'{x");
    }

    #[test]
    fn stray_braces_and_hash() {
        assert_eq!(fmt("a } b", &[]), "a } b");
        assert_eq!(fmt("{ } x", &[]), "{ } x");
        assert_eq!(fmt("# 1", &[]), "# 1");
        assert_eq!(fmt("{-} x", &[]), "{-} x");
    }

    #[test]
    fn invalid_messages_stay_literal() {
        assert_eq!(fmt("{unclosed", &[]), "{unclosed");
        assert_eq!(
            fmt("{n, plural, single {x} other {y}}", &[("n", 1.into())]),
            "{n, plural, single {x} other {y}}"
        );
        assert_eq!(
            fmt("{n, select, =1 {x} other {y}}", &[]),
            "{n, select, =1 {x} other {y}}"
        );
        assert_eq!(fmt("{n, plural, one {x}", &[]), "{n, plural, one {x}");
    }

    #[test]
    fn plural_exact_offset_and_hash() {
        let m = "{count, plural, =0 {none} one {# item} other {# items}}";
        assert_eq!(fmt(m, &[("count", 0.into())]), "none");
        assert_eq!(fmt(m, &[("count", 1.into())]), "1 item");
        assert_eq!(fmt(m, &[("count", 5.into())]), "5 items");
        assert_eq!(fmt(m, &[("count", "5".into())]), "5 items");
        assert_eq!(fmt(m, &[("count", 0.0.into())]), "none");
        let o = "{n, plural, offset:1 =0 {nobody} =1 {you} one {you and # other} other {you and # others}}";
        assert_eq!(fmt(o, &[("n", 0.into())]), "nobody");
        assert_eq!(fmt(o, &[("n", 1.into())]), "you");
        assert_eq!(fmt(o, &[("n", 2.into())]), "you and 1 other");
        assert_eq!(fmt(o, &[("n", 4.into())]), "you and 3 others");
        // missing value: category `other`, `#` prints NaN, as in Lingui
        assert_eq!(fmt(m, &[]), "NaN items");
    }

    #[test]
    fn select_and_nesting() {
        let m = "{gender, select, female {{n, plural, one {She has one} other {She has #}}} male {He} other {They #}}";
        assert_eq!(
            fmt(m, &[("gender", "female".into()), ("n", 1.into())]),
            "She has one"
        );
        assert_eq!(
            fmt(m, &[("gender", "female".into()), ("n", 7.into())]),
            "She has 7"
        );
        assert_eq!(fmt(m, &[("gender", "male".into())]), "He");
        // `#` outside any plural is literal
        assert_eq!(fmt(m, &[("gender", "x".into())]), "They #");
        // `#` in a select inside a plural stays literal (Lingui)
        let n = "{n, plural, other {{k, select, a {# a} other {#}}}}";
        assert_eq!(fmt(n, &[("n", 2.into()), ("k", "a".into())]), "# a");
        // select without a match and without other prints nothing
        assert_eq!(fmt("[{k, select, a {A}}]", &[("k", "b".into())]), "[]");
        // whitespace and newlines between cases
        let w = "{n, plural,\n  one {one}\n  other {many}\n}";
        assert_eq!(fmt(w, &[("n", 1.into())]), "one");
    }

    #[test]
    fn functions() {
        assert_eq!(fmt("{n, number}", &[("n", 12.into())]), "12");
        assert_eq!(fmt("{n, number, percent}", &[("n", 12.into())]), "12");
        assert_eq!(
            fmt("{d, date}", &[("d", "2026-12-14".into())]),
            "2026-12-14"
        );
        assert_eq!(fmt("{n, plural}", &[]), "{n, plural}");
    }

    #[test]
    fn selectordinal() {
        let m = "{n, selectordinal, one {#st} other {#th}}";
        assert_eq!(fmt(m, &[("n", 4.into())]), "4th");
    }

    #[test]
    fn escapes() {
        assert_eq!(decode_escapes("a\\u00e9b\\x41\\q".into()), "aébA\\q");
    }

    #[test]
    fn js_numbers() {
        assert_eq!(Arg::from(1.0).to_string(), "1");
        assert_eq!(Arg::from(0.1 + 0.2).to_string(), "0.30000000000000004");
        assert_eq!(Arg::from(-0.0).to_string(), "0");
    }
}
