//! A small, strict reader for gettext `.po` catalogues.
//!
//! It understands what Lingui and Weblate write, plus the rest of the format
//! a hand-edited file may contain:
//!
//! - `msgctxt`, `msgid`, `msgid_plural`, `msgstr` and `msgstr[n]`,
//! - strings split over several quoted lines,
//! - C escapes (`\n`, `\t`, `\"`, `\\`, `\r`, `\a`, `\b`, `\f`, `\v`, `\?`,
//!   `\'`, octal `\NNN` and hex `\xHH`),
//! - flags (`#, fuzzy, c-format`) and extracted comments (`#. ...`),
//! - obsolete entries (`#~ ...`), which are dropped,
//! - previous-msgid comments (`#| ...`) and references (`#: ...`), which are
//!   ignored.
//!
//! This file is also compiled into `build.rs` (through `#[path]`), so it uses
//! nothing but `std`.

use std::fmt;

/// One live (non-obsolete) entry of a catalogue
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PoEntry {
    /// `msgctxt`, the disambiguating context, if any
    pub msgctxt: Option<String>,
    /// `msgid`: for Lingui the source text, or the explicit id
    pub msgid: String,
    /// `msgid_plural` (gettext-style plurals; Lingui never writes them)
    pub msgid_plural: Option<String>,
    /// `msgstr` (index 0) or `msgstr[0..n]` for gettext-style plurals
    pub msgstr: Vec<String>,
    /// Flags from `#,` lines, such as `fuzzy`
    pub flags: Vec<String>,
    /// Extracted comments from `#.` lines, such as `js-lingui-explicit-id`
    pub comments: Vec<String>,
}

impl PoEntry {
    /// Whether the translator marked this entry as needing review
    pub fn is_fuzzy(&self) -> bool {
        self.flags.iter().any(|f| f == "fuzzy")
    }

    /// Whether Lingui keyed this entry by an explicit id instead of its text
    pub fn is_explicit_id(&self) -> bool {
        self.comments.iter().any(|c| c == "js-lingui-explicit-id")
    }

    /// Whether this is the header entry (`msgid ""`)
    pub fn is_header(&self) -> bool {
        self.msgid.is_empty() && self.msgctxt.is_none()
    }

    /// The singular translation, `None` when it is missing or empty
    pub fn translation(&self) -> Option<&str> {
        self.msgstr
            .first()
            .map(String::as_str)
            .filter(|s| !s.is_empty())
    }
}

/// A syntax error, with its 1-based line number
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for PoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for PoError {}

/// Which string the following continuation lines extend
#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    None,
    Ctxt,
    Id,
    IdPlural,
    Str(usize),
}

#[derive(Default)]
struct Builder {
    entry: PoEntry,
    has_id: bool,
    has_str: bool,
    obsolete: bool,
    /// Anything at all was seen for this entry (comments included)
    started: bool,
}

impl Builder {
    fn finish(&mut self, out: &mut Vec<PoEntry>, line: usize) -> Result<(), PoError> {
        let b = std::mem::take(self);
        if !b.started || b.obsolete {
            return Ok(());
        }
        if !b.has_id {
            // comments without an entry (e.g. at the end of the file)
            if b.entry.msgctxt.is_some() || b.has_str {
                return Err(err(line, "entry without msgid"));
            }
            return Ok(());
        }
        if !b.has_str {
            return Err(err(line, "entry without msgstr"));
        }
        out.push(b.entry);
        Ok(())
    }
}

fn err(line: usize, message: impl Into<String>) -> PoError {
    PoError {
        line,
        message: message.into(),
    }
}

/// Parses a whole `.po` file into its live entries, header included
pub fn parse(source: &str) -> Result<Vec<PoEntry>, PoError> {
    let mut out = Vec::new();
    let mut cur = Builder::default();
    let mut field = Field::None;
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);

    for (index, raw) in source.lines().enumerate() {
        let line_no = index + 1;
        let line = raw.trim();

        if line.is_empty() {
            cur.finish(&mut out, line_no)?;
            field = Field::None;
            continue;
        }

        if let Some(rest) = line.strip_prefix('#') {
            if rest.starts_with('~') {
                // obsolete entry: drop everything that belongs to it
                cur.obsolete = true;
                cur.started = true;
                field = Field::None;
                continue;
            }
            // a comment after the strings starts the next entry
            if cur.has_id || cur.has_str {
                cur.finish(&mut out, line_no)?;
            }
            cur.started = true;
            field = Field::None;
            if let Some(flags) = rest.strip_prefix(',') {
                cur.entry.flags.extend(
                    flags
                        .split(',')
                        .map(str::trim)
                        .filter(|f| !f.is_empty())
                        .map(String::from),
                );
            } else if let Some(comment) = rest.strip_prefix('.') {
                cur.entry.comments.push(comment.trim().to_string());
            }
            // `#:` references, `#|` previous strings and `# ` translator
            // comments carry nothing the runtime needs
            continue;
        }

        if cur.obsolete {
            // a non-`#~` line inside an obsolete block: be lenient
            continue;
        }

        if line.starts_with('"') {
            let value = unquote(line, line_no)?;
            let target = match field {
                Field::None => return Err(err(line_no, "string without a keyword")),
                Field::Ctxt => cur.entry.msgctxt.get_or_insert_with(String::new),
                Field::Id => &mut cur.entry.msgid,
                Field::IdPlural => cur.entry.msgid_plural.get_or_insert_with(String::new),
                Field::Str(n) => &mut cur.entry.msgstr[n],
            };
            target.push_str(&value);
            continue;
        }

        let (keyword, rest) = match line.find(|c: char| c.is_whitespace()) {
            Some(at) => (&line[..at], line[at..].trim_start()),
            None => return Err(err(line_no, format!("unexpected line `{line}`"))),
        };
        let value = unquote(rest, line_no)?;

        match keyword {
            "msgctxt" => {
                if cur.has_id || cur.has_str {
                    cur.finish(&mut out, line_no)?;
                }
                if cur.entry.msgctxt.is_some() {
                    return Err(err(line_no, "duplicate msgctxt"));
                }
                cur.started = true;
                cur.entry.msgctxt = Some(value);
                field = Field::Ctxt;
            }
            "msgid" => {
                if cur.has_id || cur.has_str {
                    cur.finish(&mut out, line_no)?;
                }
                cur.started = true;
                cur.has_id = true;
                cur.entry.msgid = value;
                field = Field::Id;
            }
            "msgid_plural" => {
                if !cur.has_id || cur.has_str || cur.entry.msgid_plural.is_some() {
                    return Err(err(line_no, "misplaced msgid_plural"));
                }
                cur.entry.msgid_plural = Some(value);
                field = Field::IdPlural;
            }
            _ => {
                let index = if keyword == "msgstr" {
                    if cur.entry.msgid_plural.is_some() {
                        return Err(err(line_no, "plural entry needs msgstr[n]"));
                    }
                    0
                } else if let Some(n) = keyword
                    .strip_prefix("msgstr[")
                    .and_then(|s| s.strip_suffix(']'))
                {
                    if cur.entry.msgid_plural.is_none() {
                        return Err(err(line_no, "msgstr[n] without msgid_plural"));
                    }
                    n.parse::<usize>()
                        .map_err(|_| err(line_no, format!("bad plural index `{n}`")))?
                } else {
                    return Err(err(line_no, format!("unknown keyword `{keyword}`")));
                };
                if !cur.has_id {
                    return Err(err(line_no, "msgstr without msgid"));
                }
                if index != cur.entry.msgstr.len() {
                    return Err(err(line_no, "msgstr out of order or duplicated"));
                }
                cur.has_str = true;
                cur.entry.msgstr.push(value);
                field = Field::Str(index);
            }
        }
    }
    cur.finish(&mut out, source.lines().count() + 1)?;
    Ok(out)
}

/// Decodes one `"..."` literal (the whole rest of the line)
fn unquote(text: &str, line: usize) -> Result<String, PoError> {
    let inner = text
        .strip_prefix('"')
        .and_then(|t| t.strip_suffix('"'))
        .filter(|_| text.len() >= 2)
        .ok_or_else(|| err(line, format!("expected a quoted string, found `{text}`")))?;

    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                let e = chars
                    .next()
                    .ok_or_else(|| err(line, "dangling backslash"))?;
                match e {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'r' => out.push('\r'),
                    'a' => out.push('\u{7}'),
                    'b' => out.push('\u{8}'),
                    'f' => out.push('\u{c}'),
                    'v' => out.push('\u{b}'),
                    '"' | '\\' | '\'' | '?' => out.push(e),
                    '0'..='7' => {
                        let mut value = e.to_digit(8).unwrap_or(0);
                        for _ in 0..2 {
                            match chars.peek().and_then(|c| c.to_digit(8)) {
                                Some(d) => {
                                    value = value * 8 + d;
                                    chars.next();
                                }
                                None => break,
                            }
                        }
                        out.push(char::from_u32(value).ok_or_else(|| err(line, "bad octal"))?);
                    }
                    'x' => {
                        let mut value = 0u32;
                        let mut digits = 0;
                        while let Some(d) = chars.peek().and_then(|c| c.to_digit(16)) {
                            value = value.saturating_mul(16).saturating_add(d);
                            digits += 1;
                            chars.next();
                        }
                        if digits == 0 {
                            return Err(err(line, "\\x without hex digits"));
                        }
                        out.push(char::from_u32(value).ok_or_else(|| err(line, "bad \\x"))?);
                    }
                    other => return Err(err(line, format!("unknown escape `\\{other}`"))),
                }
            }
            '"' => return Err(err(line, "unescaped quote inside a string")),
            _ => out.push(c),
        }
    }
    Ok(out)
}
