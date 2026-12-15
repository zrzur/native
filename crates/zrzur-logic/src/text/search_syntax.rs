//! Port of `src/interface/channels/text/searchSyntax.ts`: message search
//! syntax, plain words plus `key:value` filters, the same English keywords
//! in every language (the chips show localised labels).
//!
//! ```text
//! from:alice  mentions:bob  has:image  before:2026-11-09  after:…
//! during:…  in:general  pinned:true
//! ```
//!
//! Values with spaces go in quotes: `in:"off topic"`. Dates are days in the
//! user's own time zone (YYYY-MM-DD, Arabic-Indic digits too) or message ids.
//! The request goes to `POST /channels/{id}/search` (or the server's search
//! when [`SearchRequest::server_wide`]).
//!
//! Positions (`start`, `end`, the caret) are byte offsets into the input
//! (the web counts UTF-16 units; the native text field counts bytes).

use chrono::{NaiveDate, TimeZone};
use serde::{Deserialize, Serialize};

use crate::common::js::{
    collapse_spaces, is_js_space, is_ulid, iso_string, js_trim, js_trim_end, local_midnight,
};

/// `SearchKey`
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchKey {
    From,
    Mentions,
    Has,
    Before,
    After,
    During,
    In,
    Pinned,
}

/// `SEARCH_KEYS`, in the web's order
pub const SEARCH_KEYS: [SearchKey; 8] = [
    SearchKey::From,
    SearchKey::Mentions,
    SearchKey::Has,
    SearchKey::Before,
    SearchKey::After,
    SearchKey::During,
    SearchKey::In,
    SearchKey::Pinned,
];

impl SearchKey {
    /// The keyword as typed
    pub fn as_str(self) -> &'static str {
        match self {
            Self::From => "from",
            Self::Mentions => "mentions",
            Self::Has => "has",
            Self::Before => "before",
            Self::After => "after",
            Self::During => "during",
            Self::In => "in",
            Self::Pinned => "pinned",
        }
    }

    /// `isKey` (on a lower-cased keyword)
    pub fn parse(key: &str) -> Option<Self> {
        SEARCH_KEYS.into_iter().find(|k| k.as_str() == key)
    }
}

/// `HasValue`
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HasValue {
    Link,
    File,
    Image,
    Video,
    Embed,
    Sound,
}

/// `HAS_VALUES`
pub const HAS_VALUES: [HasValue; 6] = [
    HasValue::Link,
    HasValue::File,
    HasValue::Image,
    HasValue::Video,
    HasValue::Embed,
    HasValue::Sound,
];

impl HasValue {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Link => "link",
            Self::File => "file",
            Self::Image => "image",
            Self::Video => "video",
            Self::Embed => "embed",
            Self::Sound => "sound",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        HAS_VALUES.into_iter().find(|v| v.as_str() == value)
    }
}

/// `SearchToken`: one filter, `start..end` its place in the input (bytes)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchToken {
    pub key: SearchKey,
    pub value: String,
    pub start: usize,
    pub end: usize,
}

/// `ParsedSearch`
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedSearch {
    /// The words, filters taken out
    pub words: String,
    pub tokens: Vec<SearchToken>,
}

/// `SearchResolver`: finds people and channels by the name typed
pub trait SearchResolver {
    /// User id for a name or username, case-insensitive
    fn user(&self, name: &str) -> Option<String>;
    /// Channel id for a name, case-insensitive
    fn channel(&self, name: &str) -> Option<String>;
    /// False in a conversation: `in:` needs a server
    fn in_server(&self) -> bool {
        true
    }
}

/// `SearchProblemReason`
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SearchProblemReason {
    UnknownUser,
    UnknownChannel,
    BadDate,
    BadHas,
    BadPinned,
    OneOnly,
    TooMany,
    NoServer,
}

/// `SearchProblem`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchProblem {
    pub key: SearchKey,
    pub value: String,
    pub reason: SearchProblemReason,
}

/// `SearchParams`: `DataMessageSearch` without `include_users`, `sort`, `limit`
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub authors: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mentions: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub has: Option<Vec<HasValue>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channels: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after_date: Option<String>,
}

impl SearchParams {
    /// `Object.keys(params).length === 0`
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// `SearchRequest`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchRequest {
    pub params: SearchParams,
    /// `in:` was used: search the server, not this channel
    pub server_wide: bool,
    pub problems: Vec<SearchProblem>,
    /// Nothing to search for yet
    pub empty: bool,
    /// The words were longer than the server searches
    pub truncated: bool,
}

/// What the server takes (`DataMessageSearch` limits)
pub const MAX_QUERY: usize = 64;
pub const MAX_AUTHORS: usize = 10;
pub const MAX_CHANNELS: usize = 50;

fn char_at(input: &str, i: usize) -> Option<char> {
    input.get(i..).and_then(|s| s.chars().next())
}

/// `\s+[A-Za-z]+:` at `i` (the lookahead that ends an open quote)
fn filter_follows(input: &str, i: usize) -> bool {
    let rest = &input[i..];
    let after_space = rest.trim_start_matches(is_js_space);
    if after_space.len() == rest.len() {
        return false;
    }
    let letters = after_space
        .bytes()
        .take_while(u8::is_ascii_alphabetic)
        .count();
    letters > 0 && after_space.as_bytes().get(letters) == Some(&b':')
}

/// The value alternatives of `TOKEN` from `v`: `[@#]?"[^"]*"`, then
/// `[@#]?"(?:(?!\s+[A-Za-z]+:)[^"])*` (a quote left open ends before the
/// next filter), then `[^\s]*`. The end of the value.
fn value_end(input: &str, v: usize) -> usize {
    let bytes = input.as_bytes();
    let sign = usize::from(matches!(bytes.get(v), Some(b'@' | b'#')));
    let q = v + sign;
    if bytes.get(q) == Some(&b'"') {
        if let Some(close) = input[q + 1..].find('"') {
            return q + 1 + close + 1;
        }
        let mut p = q + 1;
        while let Some(c) = char_at(input, p) {
            if c == '"' || filter_follows(input, p) {
                break;
            }
            p += c.len_utf8();
        }
        return p;
    }
    let mut p = v;
    while let Some(c) = char_at(input, p) {
        if is_js_space(c) {
            break;
        }
        p += c.len_utf8();
    }
    p
}

/// `[A-Za-z]+:` at `k`, then the value: (key end, value start, match end)
fn key_value_at(input: &str, k: usize) -> Option<(usize, usize, usize)> {
    let letters = input[k..]
        .bytes()
        .take_while(u8::is_ascii_alphabetic)
        .count();
    if letters == 0 || input.as_bytes().get(k + letters) != Some(&b':') {
        return None;
    }
    let v = k + letters + 1;
    Some((k + letters, v, value_end(input, v)))
}

/// One `TOKEN` match starting at `i`: (key start, key end, value start, end)
fn token_at(input: &str, i: usize) -> Option<(usize, usize, usize, usize)> {
    if i == 0 {
        if let Some((ke, v, end)) = key_value_at(input, 0) {
            return Some((0, ke, v, end));
        }
    }
    let c = char_at(input, i)?;
    if !is_js_space(c) {
        return None;
    }
    let k = i + c.len_utf8();
    key_value_at(input, k).map(|(ke, v, end)| (k, ke, v, end))
}

/// `unquote`
fn unquote(value: &str) -> String {
    let mut out = value.to_string();
    let sign = usize::from(out.starts_with(['@', '#']));
    if out[sign..].starts_with('"') {
        out.remove(sign);
    }
    if out.ends_with('"') {
        out.pop();
    }
    js_trim_end(&out).to_string()
}

/// `dropPrefix`: `@name` and `#room` are typed with their sign; the value has none
fn drop_prefix(value: String, sign: &str) -> String {
    match value.strip_prefix(sign) {
        Some(rest) if !sign.is_empty() => rest.to_string(),
        _ => value,
    }
}

/// `parseSearch`: split the input into words and filters
pub fn parse_search(input: &str) -> ParsedSearch {
    let mut tokens = Vec::new();
    let mut words = String::new();
    let mut last = 0;
    let mut i = 0;
    while i <= input.len() {
        let Some((start, key_end, v, end)) = token_at(input, i) else {
            match char_at(input, i) {
                Some(c) => i += c.len_utf8(),
                None => break,
            }
            continue;
        };
        i = end;
        let Some(key) = SearchKey::parse(&input[start..key_end].to_ascii_lowercase()) else {
            continue;
        };
        words.push_str(&input[last..start]);
        words.push(' ');
        last = end;
        let sign = match key {
            SearchKey::From | SearchKey::Mentions => "@",
            SearchKey::In => "#",
            _ => "",
        };
        tokens.push(SearchToken {
            key,
            value: drop_prefix(unquote(&input[v..end]), sign),
            start,
            end,
        });
    }
    words.push_str(&input[last..]);
    ParsedSearch {
        words: collapse_spaces(&words),
        tokens,
    }
}

/// `asciiDigits`: ٠-٩ and ۰-۹ as 0-9
fn ascii_digits(value: &str) -> String {
    value
        .chars()
        .map(|c| match c as u32 {
            0x0660..=0x0669 => char::from_digit(c as u32 - 0x0660, 10).unwrap_or(c),
            0x06F0..=0x06F9 => char::from_digit(c as u32 - 0x06F0, 10).unwrap_or(c),
            _ => c,
        })
        .collect()
}

/// `parseDay`: a YYYY-MM-DD day (`-`, `/` or `.`), or `None`; a day that
/// rolls over (2026-13-40) is refused. The web's `Date` is local midnight
/// of this day: see [`local_midnight`].
pub fn parse_day(value: &str) -> Option<NaiveDate> {
    let text = ascii_digits(js_trim(value));
    let parts: Vec<&str> = text.split(['-', '/', '.']).collect();
    let [y, m, d] = parts.as_slice() else {
        return None;
    };
    let digits = |s: &str, min: usize, max: usize| {
        (min..=max).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
    };
    if !digits(y, 4, 4) || !digits(m, 1, 2) || !digits(d, 1, 2) {
        return None;
    }
    // the separators must be single characters between the parts: the
    // split above already guarantees exactly two
    let year: i32 = y.parse().ok()?;
    // `new Date(99, …)` is 1999: years below 100 never read back
    if year < 100 {
        return None;
    }
    NaiveDate::from_ymd_opt(year, m.parse().ok()?, d.parse().ok()?)
}

fn earlier(a: Option<String>, b: String) -> String {
    match a {
        Some(a) if !a.is_empty() && a < b => a,
        _ => b,
    }
}

fn later(a: Option<String>, b: String) -> String {
    match a {
        Some(a) if !a.is_empty() && a > b => a,
        _ => b,
    }
}

/// `toSearchRequest`: turn parsed input into API parameters, with what
/// could not be read. `tz` is the user's local zone (days are local days).
pub fn to_search_request<Tz: TimeZone>(
    parsed: &ParsedSearch,
    resolver: &dyn SearchResolver,
    tz: &Tz,
) -> SearchRequest {
    let mut params = SearchParams::default();
    let mut problems: Vec<SearchProblem> = Vec::new();
    let mut authors: Vec<String> = Vec::new();
    let mut channels: Vec<String> = Vec::new();
    let mut has: Vec<HasValue> = Vec::new();
    let mut server_wide = false;

    let user = |name: &str| {
        if is_ulid(name, true) {
            Some(name.to_uppercase())
        } else {
            resolver.user(name)
        }
    };

    for token in &parsed.tokens {
        let mut problem = |reason| {
            problems.push(SearchProblem {
                key: token.key,
                value: token.value.clone(),
                reason,
            })
        };
        let value = js_trim(&token.value);
        if token.key == SearchKey::In {
            if !resolver.in_server() {
                // one plain problem, not "no channel called …" as well
                drop(problem);
                if !problems
                    .iter()
                    .any(|p| p.reason == SearchProblemReason::NoServer)
                {
                    problems.push(SearchProblem {
                        key: token.key,
                        value: token.value.clone(),
                        reason: SearchProblemReason::NoServer,
                    });
                }
                continue;
            }
            server_wide = true;
        }
        if value.is_empty() {
            continue;
        }

        match token.key {
            SearchKey::From => match user(value) {
                None => problem(SearchProblemReason::UnknownUser),
                Some(id) if authors.contains(&id) => {}
                Some(_) if authors.len() >= MAX_AUTHORS => problem(SearchProblemReason::TooMany),
                Some(id) => authors.push(id),
            },
            SearchKey::Mentions => match user(value) {
                None => problem(SearchProblemReason::UnknownUser),
                Some(id)
                    if params
                        .mentions
                        .as_ref()
                        .is_some_and(|m| !m.is_empty() && *m != id) =>
                {
                    problem(SearchProblemReason::OneOnly)
                }
                Some(id) => params.mentions = Some(id),
            },
            SearchKey::Has => match HasValue::parse(&value.to_lowercase()) {
                None => problem(SearchProblemReason::BadHas),
                Some(kind) => {
                    if !has.contains(&kind) {
                        has.push(kind)
                    }
                }
            },
            SearchKey::In => {
                let id = if is_ulid(value, true) {
                    Some(value.to_uppercase())
                } else {
                    resolver.channel(value)
                };
                match id {
                    None => problem(SearchProblemReason::UnknownChannel),
                    Some(id) if channels.contains(&id) => {}
                    Some(_) if channels.len() >= MAX_CHANNELS => {
                        problem(SearchProblemReason::TooMany)
                    }
                    Some(id) => channels.push(id),
                }
            }
            SearchKey::Pinned => {
                let lower = value.to_lowercase();
                let yes = ["true", "yes", "1"].contains(&lower.as_str());
                let no = ["false", "no", "0"].contains(&lower.as_str());
                if yes || no {
                    params.pinned = Some(yes);
                } else {
                    problem(SearchProblemReason::BadPinned);
                }
            }
            SearchKey::Before | SearchKey::After | SearchKey::During => {
                if is_ulid(value, true) && token.key != SearchKey::During {
                    let id = value.to_uppercase();
                    if token.key == SearchKey::Before {
                        params.before = Some(earlier(params.before.take(), id));
                    } else {
                        params.after = Some(later(params.after.take(), id));
                    }
                    continue;
                }
                let Some(day) = parse_day(value) else {
                    problem(SearchProblemReason::BadDate);
                    continue;
                };
                let start = iso_string(local_midnight(tz, day));
                let end = iso_string(
                    day.succ_opt()
                        .map(|next| local_midnight(tz, next))
                        .unwrap_or_default(),
                );
                if token.key != SearchKey::After {
                    let bound = if token.key == SearchKey::Before {
                        start.clone()
                    } else {
                        end.clone()
                    };
                    params.before_date = Some(earlier(params.before_date.take(), bound));
                }
                if token.key != SearchKey::Before {
                    let bound = if token.key == SearchKey::After {
                        end
                    } else {
                        start
                    };
                    params.after_date = Some(later(params.after_date.take(), bound));
                }
            }
        }
    }

    // by code points, so an emoji is never cut in half
    let characters = parsed.words.chars().count();
    if characters > 0 {
        params.query = Some(parsed.words.chars().take(MAX_QUERY).collect());
    }
    if !authors.is_empty() {
        params.authors = Some(authors);
    }
    if !has.is_empty() {
        params.has = Some(has);
    }
    if !channels.is_empty() {
        params.channels = Some(channels);
    }

    let empty = params.is_empty();
    SearchRequest {
        params,
        server_wide,
        problems,
        empty,
        truncated: characters > MAX_QUERY,
    }
}

/// The result of [`token_at_caret`]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenAt {
    pub key: Option<SearchKey>,
    pub partial: String,
    pub start: usize,
    pub end: usize,
}

fn prev_char(input: &str, i: usize) -> Option<char> {
    input[..i].chars().next_back()
}

/// `tokenAt`: the word under the caret (a byte offset): a keyword and what
/// is typed after it, or a bare word
pub fn token_at_caret(input: &str, caret: usize) -> TokenAt {
    let mut caret = caret.min(input.len());
    while !input.is_char_boundary(caret) {
        caret -= 1;
    }
    let before = &input[..caret];
    // inside quotes a space belongs to the value
    let quoted = before.matches('"').count() % 2 == 1;
    let mut start = if quoted {
        before.rfind('"').unwrap_or(caret)
    } else {
        caret
    };
    while let Some(c) = prev_char(input, start).filter(|c| !is_js_space(*c)) {
        start -= c.len_utf8();
    }
    let mut end = caret;
    while let Some(c) = char_at(input, end).filter(|c| !is_js_space(*c)) {
        end += c.len_utf8();
    }

    let word = &input[start..caret];
    if let Some(colon) = word.find(':').filter(|c| *c > 0) {
        if let Some(key) = SearchKey::parse(&word[..colon].to_lowercase()) {
            return TokenAt {
                key: Some(key),
                partial: unquote(&word[colon + 1..]),
                start,
                end,
            };
        }
    }
    TokenAt {
        key: None,
        partial: word.to_string(),
        start,
        end,
    }
}

/// `replaceToken`: `text` in place of `input[start..end]` and a space after
/// it (none after a bare keyword such as `from:`); the new text and caret
pub fn replace_token(input: &str, start: usize, end: usize, text: &str) -> (String, usize) {
    let head = format!("{}{text}", &input[..start]);
    let tail = input[end..].trim_start_matches(is_js_space);
    let spacer = if text.ends_with(':') { "" } else { " " };
    let caret = head.len() + spacer.len();
    (format!("{head}{spacer}{tail}"), caret)
}

/// `quoteValue`: quoted when it has a space
pub fn quote_value(value: &str) -> String {
    if value.chars().any(is_js_space) {
        format!("\"{}\"", value.replace('"', ""))
    } else {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    const ALICE: &str = "01HAAAAAAAAAAAAAAAAAAAAAAA";
    const BOB: &str = "01HBBBBBBBBBBBBBBBBBBBBBBB";
    const GENERAL: &str = "01HCCCCCCCCCCCCCCCCCCCCCCC";
    const MSG: &str = "01HDDDDDDDDDDDDDDDDDDDDDDD";

    struct Resolver {
        in_server: bool,
    }

    impl SearchResolver for Resolver {
        fn user(&self, name: &str) -> Option<String> {
            match name.to_lowercase().as_str() {
                "alice" => Some(ALICE.into()),
                "bob" | "bob smith" => Some(BOB.into()),
                _ => None,
            }
        }
        fn channel(&self, name: &str) -> Option<String> {
            match name.to_lowercase().as_str() {
                "general" => Some(GENERAL.into()),
                "off topic" => Some(BOB.into()),
                _ => None,
            }
        }
        fn in_server(&self) -> bool {
            self.in_server
        }
    }

    fn zone() -> FixedOffset {
        FixedOffset::east_opt(3 * 3600).unwrap()
    }

    fn request(input: &str) -> SearchRequest {
        to_search_request(&parse_search(input), &Resolver { in_server: true }, &zone())
    }

    /// local midnight of a day, as the API's ISO string
    fn day(y: i32, m: u32, d: u32) -> String {
        iso_string(local_midnight(
            &zone(),
            NaiveDate::from_ymd_opt(y, m, d).unwrap(),
        ))
    }

    fn pairs(p: &ParsedSearch) -> Vec<(SearchKey, String)> {
        p.tokens.iter().map(|t| (t.key, t.value.clone())).collect()
    }

    #[test]
    fn words_and_keywords() {
        let parsed = parse_search("hello from:alice world has:image");
        assert_eq!(parsed.words, "hello world");
        assert_eq!(
            pairs(&parsed),
            [
                (SearchKey::From, "alice".into()),
                (SearchKey::Has, "image".into())
            ]
        );
    }

    #[test]
    fn quoted_and_any_case() {
        let parsed = parse_search("IN:\"off topic\" From:@Bob");
        assert_eq!(
            pairs(&parsed),
            [
                (SearchKey::In, "off topic".into()),
                (SearchKey::From, "Bob".into())
            ]
        );
        assert_eq!(parsed.words, "");
    }

    #[test]
    fn unknown_keywords_and_addresses_stay_words() {
        assert_eq!(
            parse_search("note:x https://zrzur.com").words,
            "note:x https://zrzur.com"
        );
    }

    #[test]
    fn next_to_arabic() {
        let parsed = parse_search("مرحبا from:alice");
        assert_eq!(parsed.words, "مرحبا");
        assert_eq!(parsed.tokens[0].value, "alice");
    }

    #[test]
    fn people_into_ids() {
        let r = request("from:alice from:bob mentions:alice");
        assert_eq!(
            r.params.authors,
            Some(vec![ALICE.to_string(), BOB.to_string()])
        );
        assert_eq!(r.params.mentions.as_deref(), Some(ALICE));
        assert!(r.problems.is_empty());
        assert_eq!(
            request(&format!("from:{BOB}")).params.authors,
            Some(vec![BOB.to_string()])
        );
    }

    #[test]
    fn unknown_name() {
        let r = request("from:nobody");
        assert_eq!(
            r.problems,
            [SearchProblem {
                key: SearchKey::From,
                value: "nobody".into(),
                reason: SearchProblemReason::UnknownUser
            }]
        );
        assert_eq!(r.params.authors, None);
    }

    #[test]
    fn has_values() {
        let r = request("has:image has:link has:cats");
        assert_eq!(r.params.has, Some(vec![HasValue::Image, HasValue::Link]));
        assert_eq!(r.problems[0].reason, SearchProblemReason::BadHas);
    }

    #[test]
    fn days_in_local_time() {
        assert_eq!(
            request("before:2026-11-09").params.before_date,
            Some(day(2026, 11, 9))
        );
        assert_eq!(
            request("after:2026-11-09").params.after_date,
            Some(day(2026, 11, 10))
        );
        let during = request("during:2026-11-09").params;
        assert_eq!(during.after_date, Some(day(2026, 11, 9)));
        assert_eq!(during.before_date, Some(day(2026, 11, 10)));
        assert_eq!(day(2026, 11, 9), "2026-11-08T21:00:00.000Z");
        assert_eq!(
            request("before:٢٠٢٦-١١-٠٩").params.before_date,
            Some(day(2026, 11, 9))
        );
    }

    #[test]
    fn message_id_bounds_and_bad_dates() {
        assert_eq!(
            request(&format!("before:{MSG}")).params.before.as_deref(),
            Some(MSG)
        );
        assert_eq!(
            request(&format!("after:{MSG}")).params.after.as_deref(),
            Some(MSG)
        );
        assert_eq!(
            request("before:soon").problems[0].reason,
            SearchProblemReason::BadDate
        );
        assert_eq!(
            request("during:2026-13-40").problems[0].reason,
            SearchProblemReason::BadDate
        );
        assert_eq!(parse_day("0099-01-01"), None);
        assert_eq!(parse_day("2026/2/3"), NaiveDate::from_ymd_opt(2026, 2, 3));
    }

    #[test]
    fn in_is_server_wide() {
        let r = request("in:general in:\"off topic\" hi");
        assert!(r.server_wide);
        assert_eq!(
            r.params.channels,
            Some(vec![GENERAL.to_string(), BOB.to_string()])
        );
        assert_eq!(r.params.query.as_deref(), Some("hi"));
        assert_eq!(
            request("in:#nowhere").problems[0].reason,
            SearchProblemReason::UnknownChannel
        );
    }

    #[test]
    fn pinned() {
        assert_eq!(request("pinned:true").params.pinned, Some(true));
        assert_eq!(request("pinned:no").params.pinned, Some(false));
        assert_eq!(
            request("pinned:maybe").problems[0].reason,
            SearchProblemReason::BadPinned
        );
    }

    #[test]
    fn empty() {
        assert!(request("   ").empty);
        assert!(request("from:").empty);
        assert!(!request("has:file").empty);
    }

    #[test]
    fn autocomplete() {
        assert_eq!(
            token_at_caret("hi from:al", 10),
            TokenAt {
                key: Some(SearchKey::From),
                partial: "al".into(),
                start: 3,
                end: 10
            }
        );
        let t = token_at_caret("hi fr", 5);
        assert_eq!((t.key, t.partial.as_str()), (None, "fr"));
        let t = token_at_caret("", 0);
        assert_eq!((t.key, t.partial.as_str()), (None, ""));
        assert_eq!(
            replace_token("hi from:al", 3, 10, "from:alice"),
            ("hi from:alice ".to_string(), 14)
        );
        assert_eq!(
            replace_token("hi fr", 3, 5, "from:"),
            ("hi from:".to_string(), 8)
        );
        // a quoted value with a space under the caret
        let t = token_at_caret("in:\"off to", 10);
        assert_eq!(
            (t.key, t.partial.as_str(), t.start),
            (Some(SearchKey::In), "off to", 0)
        );
        assert_eq!(quote_value("off topic"), "\"off topic\"");
        assert_eq!(quote_value("general"), "general");
    }

    #[test]
    fn review_fixes() {
        let parsed = parse_search("from:@\"John Doe\" in:#\"off topic\"");
        assert_eq!(
            pairs(&parsed),
            [
                (SearchKey::From, "John Doe".into()),
                (SearchKey::In, "off topic".into())
            ]
        );
        let parsed = parse_search("from:\"John Doe has:image");
        assert_eq!(
            pairs(&parsed),
            [
                (SearchKey::From, "John Doe".into()),
                (SearchKey::Has, "image".into())
            ]
        );

        let r = request("mentions:alice mentions:bob");
        assert_eq!(r.params.mentions.as_deref(), Some(ALICE));
        assert_eq!(
            r.problems,
            [SearchProblem {
                key: SearchKey::Mentions,
                value: "bob".into(),
                reason: SearchProblemReason::OneOnly
            }]
        );

        let ids: Vec<String> = (0..11).map(|i| format!("01H{i:0>23}")).collect();
        let r = request(
            &ids.iter()
                .map(|id| format!("from:{id}"))
                .collect::<Vec<_>>()
                .join(" "),
        );
        assert_eq!(r.params.authors.map(|a| a.len()), Some(10));
        assert_eq!(r.problems[0].reason, SearchProblemReason::TooMany);

        let r = request(&"😀".repeat(70));
        assert_eq!(
            r.params.query.as_deref().map(|q| q.chars().count()),
            Some(64)
        );
        assert_eq!(r.params.query, Some("😀".repeat(64)));
        assert!(r.truncated);
        assert!(!request("short").truncated);

        let r = to_search_request(
            &parse_search("in:general hi"),
            &Resolver { in_server: false },
            &zone(),
        );
        assert!(!r.server_wide);
        assert_eq!(
            r.problems,
            [SearchProblem {
                key: SearchKey::In,
                value: "general".into(),
                reason: SearchProblemReason::NoServer
            }]
        );
    }

    #[test]
    fn token_positions_cut_cleanly() {
        let input = "a from:x  b";
        let t = &parse_search(input).tokens[0];
        assert_eq!(&input[t.start..t.end], "from:x");
        let input = "مرحبا has:image";
        let t = &parse_search(input).tokens[0];
        assert_eq!(&input[t.start..t.end], "has:image");
    }

    #[test]
    fn params_as_json() {
        let r = request("hi has:image pinned:false");
        assert_eq!(
            serde_json::to_value(&r.params).unwrap(),
            serde_json::json!({ "query": "hi", "has": ["image"], "pinned": false })
        );
    }
}
