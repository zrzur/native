//! Message search, ported from the web client:
//!
//! - `text/searchSyntax.ts`: words plus `key:value` filters ([`parse`],
//!   [`to_request`], [`token_at`], [`replace_token`], [`quote_value`])
//! - `text/searchChoices.ts`: where to search and the order ([`choices`])
//! - `text/searchLabels.ts`: the words for filters, hints and problems
//! - `text/TextSearchSidebar.tsx`: the results panel, also the pinned
//!   messages list ([`SearchResults`])
//! - `text/SearchBox.tsx`: the search field with suggestions for the filter
//!   under the caret ([`SearchBox`]); `SearchFiltersSheet.tsx` is the
//!   phones' sheet, its desktop half is this field's suggestion list

use std::collections::HashSet;

use chrono::{Datelike, Local, NaiveDate, TimeZone, Utc};
use gpui::{
    AnyElement, App, AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Task, WeakEntity, Window, deferred, div,
    prelude::FluentBuilder, px,
};
use gpui_component::{
    h_flex,
    input::{Input, InputEvent, InputState},
    spinner::Spinner,
    v_flex,
};
use serde_json::{Map, Value, json};
use zrzur_core::models as v0;
use zrzur_core::permissions::{Permission, can};
use zrzur_i18n::{t, t_ctx};

use super::{Docs, Failure, call, icon, row, start_text, z};
use crate::state::AppState;
use crate::ui::{arg, colors, tf};

// ------------------------------------------------------------------ syntax

pub const SEARCH_KEYS: [&str; 8] = [
    "from", "mentions", "has", "before", "after", "during", "in", "pinned",
];
pub const HAS_VALUES: [&str; 6] = ["link", "file", "image", "video", "embed", "sound"];

/// What the server takes (DataMessageSearch limits)
pub const MAX_QUERY: usize = 64;
pub const MAX_AUTHORS: usize = 10;
pub const MAX_CHANNELS: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub key: &'static str,
    pub value: String,
    /// Byte offsets of the filter in the input
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    /// The words, filters taken out
    pub words: String,
    pub tokens: Vec<Token>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    UnknownUser,
    UnknownChannel,
    BadDate,
    BadHas,
    BadPinned,
    OneOnly,
    TooMany,
    NoServer,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub key: &'static str,
    pub value: String,
    pub reason: Reason,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    /// `DataMessageSearch` without `include_users`, `sort` and `limit`
    pub params: Map<String, Value>,
    /// `in:` was used: search the server, not this channel
    pub server_wide: bool,
    pub problems: Vec<Problem>,
    /// Nothing to search for yet
    pub empty: bool,
    /// The words were longer than the server searches
    pub truncated: bool,
}

/// Finds people and channels by the name typed.
pub trait Resolver {
    fn user(&self, name: &str) -> Option<String>;
    fn channel(&self, name: &str) -> Option<String>;
    /// False in a conversation: `in:` needs a server
    fn in_server(&self) -> bool;
}

fn key_of(word: &str) -> Option<&'static str> {
    let lower = word.to_ascii_lowercase();
    SEARCH_KEYS.iter().copied().find(|k| *k == lower)
}

fn is_ulid(value: &str) -> bool {
    value.len() == 26
        && value.chars().all(|c| {
            let c = c.to_ascii_uppercase();
            c.is_ascii_digit() || (c.is_ascii_uppercase() && !matches!(c, 'I' | 'L' | 'O' | 'U'))
        })
}

/// Whether `\s+[A-Za-z]+:` starts at byte `i`.
fn filter_ahead(s: &str, i: usize) -> bool {
    let rest = &s[i..];
    let trimmed = rest.trim_start();
    if trimmed.len() == rest.len() {
        return false;
    }
    let letters = trimmed
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .count();
    letters > 0 && trimmed[letters..].starts_with(':')
}

/// The value after `key:` at byte `i`, as the web's TOKEN expression reads
/// it: `"quoted"`, a quote left open (it ends before the next filter), or
/// one word; `@` and `#` may come before the quote. Returns its end.
fn value_end(s: &str, i: usize) -> usize {
    let bytes = s.as_bytes();
    let mut q = i;
    if q < bytes.len() && (bytes[q] == b'@' || bytes[q] == b'#') {
        q += 1;
    }
    if q < bytes.len() && bytes[q] == b'"' {
        // closed quote
        if let Some(close) = s[q + 1..].find('"') {
            return q + 1 + close + 1;
        }
        // open quote: up to a quote or the next filter
        let mut j = q + 1;
        while j < s.len() {
            if filter_ahead(s, j) {
                break;
            }
            let c = s[j..].chars().next().unwrap();
            if c == '"' {
                break;
            }
            j += c.len_utf8();
        }
        return j;
    }
    let mut j = i;
    while j < s.len() {
        let c = s[j..].chars().next().unwrap();
        if c.is_whitespace() {
            break;
        }
        j += c.len_utf8();
    }
    j
}

fn unquote(value: &str) -> String {
    let mut v = value.to_owned();
    let sign = v.starts_with('@') || v.starts_with('#');
    let at = if sign { 1 } else { 0 };
    if v[at..].starts_with('"') {
        v.remove(at);
    }
    if v.ends_with('"') {
        v.pop();
    }
    v.trim_end().to_owned()
}

fn drop_prefix(value: String, sign: &str) -> String {
    if !sign.is_empty() && value.starts_with(sign) {
        value[sign.len()..].to_owned()
    } else {
        value
    }
}

/// Split the input into words and filters.
pub fn parse(input: &str) -> Parsed {
    let mut tokens = vec![];
    let mut words = String::new();
    let mut last = 0;
    let mut pos = 0;
    while pos < input.len() {
        // `(^|\s)` then `[A-Za-z]+:`
        let starts: Vec<usize> = {
            let mut v = vec![];
            if pos == 0 {
                v.push(0);
            }
            let c = input[pos..].chars().next().unwrap();
            if c.is_whitespace() {
                v.push(pos + c.len_utf8());
            }
            v
        };
        let mut matched = None;
        for start in starts {
            let letters = input[start..]
                .chars()
                .take_while(|c| c.is_ascii_alphabetic())
                .count();
            if letters == 0 || !input[start + letters..].starts_with(':') {
                continue;
            }
            let end = value_end(input, start + letters + 1);
            matched = Some((start, letters, end));
            break;
        }
        match matched {
            Some((start, letters, end)) => {
                if let Some(key) = key_of(&input[start..start + letters]) {
                    words.push_str(&input[last..start]);
                    words.push(' ');
                    last = end;
                    let sign = match key {
                        "from" | "mentions" => "@",
                        "in" => "#",
                        _ => "",
                    };
                    tokens.push(Token {
                        key,
                        value: drop_prefix(unquote(&input[start + letters + 1..end]), sign),
                        start,
                        end,
                    });
                }
                pos = end.max(pos + 1);
                // keep on a char boundary
                while pos < input.len() && !input.is_char_boundary(pos) {
                    pos += 1;
                }
            }
            None => pos += input[pos..].chars().next().unwrap().len_utf8(),
        }
    }
    words.push_str(&input[last.min(input.len())..]);
    Parsed {
        words: words.split_whitespace().collect::<Vec<_>>().join(" "),
        tokens,
    }
}

/// `٠-٩` and `۰-۹` as `0-9`.
fn ascii_digits(value: &str) -> String {
    value
        .chars()
        .map(|c| match c {
            '\u{0660}'..='\u{0669}' => char::from(b'0' + (c as u32 - 0x0660) as u8),
            '\u{06F0}'..='\u{06F9}' => char::from(b'0' + (c as u32 - 0x06F0) as u8),
            c => c,
        })
        .collect()
}

/// A `YYYY-MM-DD` day (`-`, `/` or `.` between), or nothing.
pub fn parse_day(value: &str) -> Option<NaiveDate> {
    let v = ascii_digits(value.trim());
    let parts: Vec<&str> = v.split(['-', '/', '.']).collect();
    if parts.len() != 3
        || parts[0].len() != 4
        || parts[1].is_empty()
        || parts[1].len() > 2
        || parts[2].is_empty()
        || parts[2].len() > 2
    {
        return None;
    }
    if !parts.iter().all(|p| p.chars().all(|c| c.is_ascii_digit())) {
        return None;
    }
    NaiveDate::from_ymd_opt(
        parts[0].parse().ok()?,
        parts[1].parse().ok()?,
        parts[2].parse().ok()?,
    )
}

/// Local midnight of a day as `Date.toISOString()` writes it.
fn iso_midnight(day: NaiveDate) -> String {
    let local = Local
        .from_local_datetime(&day.and_hms_opt(0, 0, 0).unwrap())
        .earliest()
        .unwrap_or_else(|| Local::now());
    local
        .with_timezone(&Utc)
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

fn earlier(a: Option<&Value>, b: String) -> String {
    match a.and_then(|v| v.as_str()) {
        Some(a) if a < b.as_str() => a.to_owned(),
        _ => b,
    }
}

fn later(a: Option<&Value>, b: String) -> String {
    match a.and_then(|v| v.as_str()) {
        Some(a) if a > b.as_str() => a.to_owned(),
        _ => b,
    }
}

/// Turn parsed input into API parameters, with what could not be read.
pub fn to_request(parsed: &Parsed, resolver: &dyn Resolver) -> Request {
    let mut params = Map::new();
    let mut problems: Vec<Problem> = vec![];
    let mut authors: Vec<String> = vec![];
    let mut channels: Vec<String> = vec![];
    let mut has: Vec<&'static str> = vec![];
    let mut server_wide = false;
    let user = |name: &str| {
        if is_ulid(name) {
            Some(name.to_uppercase())
        } else {
            resolver.user(name)
        }
    };

    for token in &parsed.tokens {
        let mut problem = |reason: Reason| {
            problems.push(Problem {
                key: token.key,
                value: token.value.clone(),
                reason,
            })
        };
        let value = token.value.trim();
        if token.key == "in" {
            if !resolver.in_server() {
                // one plain problem, not "no channel called …" as well
                let seen = problems.iter().any(|p| p.reason == Reason::NoServer);
                if !seen {
                    problems.push(Problem {
                        key: token.key,
                        value: token.value.clone(),
                        reason: Reason::NoServer,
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
            "from" => match user(value) {
                None => problem(Reason::UnknownUser),
                Some(id) if authors.contains(&id) => {}
                Some(_) if authors.len() >= MAX_AUTHORS => problem(Reason::TooMany),
                Some(id) => authors.push(id),
            },
            "mentions" => match user(value) {
                None => problem(Reason::UnknownUser),
                Some(id) => match params.get("mentions").and_then(|v| v.as_str()) {
                    Some(m) if m != id => problem(Reason::OneOnly),
                    _ => {
                        params.insert("mentions".into(), json!(id));
                    }
                },
            },
            "has" => {
                let kind = value.to_lowercase();
                match HAS_VALUES.iter().find(|h| **h == kind) {
                    None => problem(Reason::BadHas),
                    Some(h) if !has.contains(h) => has.push(h),
                    Some(_) => {}
                }
            }
            "in" => {
                let id = if is_ulid(value) {
                    Some(value.to_uppercase())
                } else {
                    resolver.channel(value)
                };
                match id {
                    None => problem(Reason::UnknownChannel),
                    Some(id) if channels.contains(&id) => {}
                    Some(_) if channels.len() >= MAX_CHANNELS => problem(Reason::TooMany),
                    Some(id) => channels.push(id),
                }
            }
            "pinned" => {
                let v = value.to_lowercase();
                let yes = ["true", "yes", "1"].contains(&v.as_str());
                let no = ["false", "no", "0"].contains(&v.as_str());
                if yes || no {
                    params.insert("pinned".into(), json!(yes));
                } else {
                    problem(Reason::BadPinned);
                }
            }
            "before" | "after" | "during" => {
                if is_ulid(value) && token.key != "during" {
                    let id = value.to_uppercase();
                    if token.key == "before" {
                        let v = earlier(params.get("before"), id);
                        params.insert("before".into(), json!(v));
                    } else {
                        let v = later(params.get("after"), id);
                        params.insert("after".into(), json!(v));
                    }
                    continue;
                }
                let Some(day) = parse_day(value) else {
                    problem(Reason::BadDate);
                    continue;
                };
                let start = iso_midnight(day);
                let end = iso_midnight(day.succ_opt().unwrap_or(day));
                if token.key != "after" {
                    let v = earlier(
                        params.get("before_date"),
                        if token.key == "before" {
                            start.clone()
                        } else {
                            end.clone()
                        },
                    );
                    params.insert("before_date".into(), json!(v));
                }
                if token.key != "before" {
                    let v = later(
                        params.get("after_date"),
                        if token.key == "after" { end } else { start },
                    );
                    params.insert("after_date".into(), json!(v));
                }
            }
            _ => {}
        }
    }

    // by characters, so an emoji is never cut in half
    let characters: Vec<char> = parsed.words.chars().collect();
    if !characters.is_empty() {
        params.insert(
            "query".into(),
            json!(characters.iter().take(MAX_QUERY).collect::<String>()),
        );
    }
    if !authors.is_empty() {
        params.insert("authors".into(), json!(authors));
    }
    if !has.is_empty() {
        params.insert("has".into(), json!(has));
    }
    if !channels.is_empty() {
        params.insert("channels".into(), json!(channels));
    }
    let empty = params.is_empty();
    Request {
        params,
        server_wide,
        problems,
        empty,
        truncated: characters.len() > MAX_QUERY,
    }
}

/// The word under the caret: a keyword and what is typed after it, or a
/// bare word (byte offsets).
pub fn token_at(input: &str, caret: usize) -> (Option<&'static str>, String, usize, usize) {
    let caret = caret.min(input.len());
    let before = &input[..caret];
    let quoted = before.matches('"').count() % 2 == 1;
    let mut start = if quoted {
        before.rfind('"').unwrap_or(caret)
    } else {
        caret
    };
    while start > 0 {
        let prev = input[..start].chars().next_back().unwrap();
        if prev.is_whitespace() {
            break;
        }
        start -= prev.len_utf8();
    }
    let mut end = caret;
    while end < input.len() {
        let c = input[end..].chars().next().unwrap();
        if c.is_whitespace() {
            break;
        }
        end += c.len_utf8();
    }
    let word = &input[start..caret];
    if let Some(colon) = word.find(':')
        && colon > 0
        && let Some(key) = key_of(&word[..colon])
    {
        return (Some(key), unquote(&word[colon + 1..]), start, end);
    }
    (None, word.to_owned(), start, end)
}

/// Put `text` in place of `input[start..end]` and a space after it; the
/// new text and caret.
pub fn replace_token(input: &str, start: usize, end: usize, text: &str) -> (String, usize) {
    let head = format!("{}{}", &input[..start], text);
    let tail = input[end..].trim_start();
    // a keyword waits for its value: no space after "from:"
    let spacer = if text.ends_with(':') { "" } else { " " };
    let caret = head.len() + spacer.len();
    (format!("{head}{spacer}{tail}"), caret)
}

/// A value as the input needs it: quoted when it has a space.
pub fn quote_value(value: &str) -> String {
    if value.chars().any(char::is_whitespace) {
        format!("\"{}\"", value.replace('"', ""))
    } else {
        value.to_owned()
    }
}

/// The query without the filter `key:value` (searchChoices.ts).
pub fn remove_filter(query: &str, key: &str, value: &str) -> String {
    let mut out = query.to_owned();
    for token in parse(query).tokens.iter().rev() {
        if token.key == key && token.value.to_lowercase() == value.to_lowercase() {
            out.replace_range(token.start..token.end, "");
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ----------------------------------------------------------------- choices

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Channel,
    Server,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Relevance,
    Latest,
    Oldest,
}

impl Sort {
    fn api(self) -> &'static str {
        match self {
            Sort::Relevance => "Relevance",
            Sort::Latest => "Latest",
            Sort::Oldest => "Oldest",
        }
    }
}

/// Where a search looks and the order of results, shared by every search
/// (searchChoices.ts keeps them as module signals).
#[derive(Clone, Copy)]
pub struct Choices {
    pub scope: Scope,
    pub sort: Sort,
}
impl gpui::Global for Choices {}

pub fn choices(cx: &App) -> Choices {
    cx.try_global::<Choices>().copied().unwrap_or(Choices {
        scope: Scope::Channel,
        sort: Sort::Latest,
    })
}

fn set_choices(c: Choices, cx: &mut App) {
    cx.set_global(c);
}

// ------------------------------------------------------------------ labels

/// The localised name of a filter key (`searchLabels.ts` `key`).
pub fn key_label(key: &str) -> String {
    let word = match key {
        "from" => "From",
        "mentions" => "Mentions",
        "has" => "Has",
        "before" => "Before",
        "after" => "After",
        "during" => "On day",
        "in" => "In",
        _ => "Pinned",
    };
    t_ctx("search filter", word).into_owned()
}

/// The hint of a filter key (`searchLabels.ts` `hint`).
pub fn hint(key: &str) -> String {
    t(match key {
        "from" => "Messages from a member",
        "mentions" => "Messages that mention a member",
        "has" => "Messages with a link, file, image, video, embed or sound",
        "before" => "Messages before a day",
        "after" => "Messages after a day",
        "during" => "Messages on a day",
        "in" => "Messages in a channel, across the server",
        _ => "Only pinned messages",
    })
    .into_owned()
}

/// The localised word of a `has:` value.
pub fn has_label(value: &str) -> String {
    let word = match value {
        "link" => "Link",
        "file" => "File",
        "image" => "Image",
        "video" => "Video",
        "embed" => "Embed",
        _ => "Sound",
    };
    t_ctx("search filter", word).into_owned()
}

/// What went wrong with one filter, in words.
pub fn problem_text(p: &Problem) -> String {
    // isolated, so a Latin value keeps its quotes and full stop on the right side in Arabic
    let value = format!("\u{2068}{}\u{2069}", p.value);
    let named = |key: &str| zrzur_i18n::t_args(key, &[("value", arg(value.clone()))]);
    match p.reason {
        Reason::UnknownUser => named("No member called \"{value}\"."),
        Reason::UnknownChannel => named("No channel called \"{value}\"."),
        Reason::BadDate => named("\"{value}\" is not a day. Write it like 2026-11-09."),
        Reason::BadHas => t("has: takes link, file, image, video, embed or sound.").into_owned(),
        Reason::BadPinned => t("pinned: takes true or false.").into_owned(),
        Reason::OneOnly => named("Only one mentions: filter is used, so \"{value}\" was left out."),
        Reason::TooMany if p.key == "in" => {
            named("Up to 50 in: filters are used, so \"{value}\" was left out.")
        }
        Reason::TooMany => named("Up to 10 from: filters are used, so \"{value}\" was left out."),
        Reason::NoServer => t("in: works in servers only.").into_owned(),
    }
}

// ---------------------------------------------------- people and channels

/// One person of this conversation or server.
#[derive(Clone, Debug)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub username: Option<String>,
}

fn server_of(s: &AppState, channel: &str) -> Option<String> {
    match s.store.channels.get(channel) {
        Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
        _ => None,
    }
}

/// People of this conversation or server (`searchPeople`).
pub fn search_people(s: &AppState, channel: &str) -> Vec<Person> {
    if let Some(server) = server_of(s, channel) {
        return s
            .store
            .members
            .iter()
            .filter(|((sv, _), _)| *sv == server)
            .map(|((_, user), m)| {
                let u = s.store.users.get(user);
                Person {
                    id: user.clone(),
                    name: m
                        .nickname
                        .clone()
                        .or_else(|| u.and_then(|u| u.display_name.clone()))
                        .or_else(|| u.map(|u| u.username.clone()))
                        .unwrap_or_default(),
                    username: u.map(|u| u.username.clone()),
                }
            })
            .collect();
    }
    let recipients = match s.store.channels.get(channel) {
        Some(v0::Channel::DirectMessage { recipients, .. })
        | Some(v0::Channel::Group { recipients, .. }) => recipients.clone(),
        _ => vec![],
    };
    recipients
        .into_iter()
        .map(|id| {
            let u = s.store.users.get(&id);
            Person {
                name: u
                    .map(|u| u.display_name.clone().unwrap_or_else(|| u.username.clone()))
                    .unwrap_or_default(),
                username: u.map(|u| u.username.clone()),
                id,
            }
        })
        .collect()
}

/// Text channels of the server that can hold messages (`searchChannels`).
pub fn search_channels(s: &AppState, channel: &str) -> Vec<(String, String)> {
    let Some(server) = server_of(s, channel) else {
        return vec![];
    };
    let Some(srv) = s.store.servers.get(&server) else {
        return vec![];
    };
    srv.channels
        .iter()
        .filter_map(|id| match s.store.channels.get(id) {
            Some(v0::Channel::TextChannel {
                name, voice: None, ..
            }) if can(&s.store, id, Permission::ViewChannel) => Some((id.clone(), name.clone())),
            _ => None,
        })
        .collect()
}

struct StoreResolver {
    people: Vec<Person>,
    channels: Vec<(String, String)>,
    in_server: bool,
}

impl Resolver for StoreResolver {
    fn user(&self, name: &str) -> Option<String> {
        let wanted = name.to_lowercase();
        self.people
            .iter()
            .find(|p| {
                p.username
                    .as_ref()
                    .is_some_and(|u| u.to_lowercase() == wanted)
            })
            .or_else(|| self.people.iter().find(|p| p.name.to_lowercase() == wanted))
            .map(|p| p.id.clone())
    }
    fn channel(&self, name: &str) -> Option<String> {
        let wanted = name.to_lowercase();
        self.channels
            .iter()
            .find(|(_, n)| n.to_lowercase() == wanted)
            .map(|(id, _)| id.clone())
    }
    fn in_server(&self) -> bool {
        self.in_server
    }
}

// ---------------------------------------------------------------- results

/// What the panel lists: the pinned messages, or a typed search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Query {
    Pins,
    Text(String),
}

enum Load {
    Idle,
    Loading,
    Done(Vec<v0::Message>),
    Failed(Failure),
}

/// `TextSearchSidebar.tsx`: words and filters typed in the search box, in
/// this channel or the whole server, results grouped by channel; also the
/// pinned messages (`query.pinned`).
pub struct SearchResults {
    state: Entity<AppState>,
    channel: String,
    query: Query,
    parsed: Parsed,
    request: Option<Request>,
    /// Names asked from the server (`queryMembersExperimental`)
    looking_up: bool,
    asked: HashSet<String>,
    load: Load,
    /// What the shown results were asked with
    key: Option<String>,
    docs: Docs,
    _task: Option<Task<()>>,
    _subs: Vec<Subscription>,
}

impl SearchResults {
    pub fn new(
        state: Entity<AppState>,
        channel: String,
        query: Query,
        cx: &mut Context<Self>,
    ) -> Self {
        let subs = vec![cx.observe(&state, |this: &mut Self, _, cx| {
            // members arrive: names may resolve now
            if matches!(this.query, Query::Text(_)) {
                this.refresh(cx);
            }
            cx.notify();
        })];
        let mut this = Self {
            state,
            channel,
            query,
            parsed: Parsed::default(),
            request: None,
            looking_up: false,
            asked: HashSet::new(),
            load: Load::Idle,
            key: None,
            docs: Docs::default(),
            _task: None,
            _subs: subs,
        };
        this.refresh(cx);
        this
    }

    pub fn channel(&self) -> &str {
        &self.channel
    }

    pub fn is_pins(&self) -> bool {
        self.query == Query::Pins
    }

    pub fn set_query(&mut self, query: Query, cx: &mut Context<Self>) {
        if self.query != query {
            self.query = query;
            self.refresh(cx);
            cx.notify();
        }
    }

    fn in_server(&self, cx: &App) -> bool {
        server_of(self.state.read(cx), &self.channel).is_some()
    }

    fn effective_scope(&self, cx: &App) -> Scope {
        let wide = self.request.as_ref().is_some_and(|r| r.server_wide);
        if self.in_server(cx) && (wide || choices(cx).scope == Scope::Server) {
            Scope::Server
        } else {
            Scope::Channel
        }
    }

    fn ready(&self) -> bool {
        match &self.query {
            Query::Pins => true,
            Query::Text(_) => {
                self.request
                    .as_ref()
                    .is_some_and(|r| !r.empty && r.problems.is_empty())
                    && !self.looking_up
            }
        }
    }

    /// Re-reads the query and asks the server when what to ask changed.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if let Query::Text(q) = &self.query {
            let parsed = parse(q);
            let s = self.state.read(cx);
            let resolver = StoreResolver {
                people: search_people(s, &self.channel),
                channels: search_channels(s, &self.channel),
                in_server: server_of(s, &self.channel).is_some(),
            };
            let request = to_request(&parsed, &resolver);
            self.parsed = parsed;
            // names this device has not loaded yet: ask the server before
            // saying there is nobody of that name
            let unknown: Vec<String> = request
                .problems
                .iter()
                .filter(|p| p.reason == Reason::UnknownUser && !self.asked.contains(&p.value))
                .map(|p| p.value.clone())
                .collect();
            self.request = Some(request);
            if !unknown.is_empty()
                && let Some(server) = server_of(self.state.read(cx), &self.channel)
            {
                self.lookup(server, unknown, cx);
            }
        }
        if !self.ready() {
            self.key = None;
            self.load = Load::Idle;
            return;
        }
        let scope = self.effective_scope(cx);
        let sort = choices(cx).sort;
        let body = match &self.query {
            Query::Pins => json!({ "pinned": true, "sort": "Latest", "include_users": true }),
            Query::Text(_) => {
                let mut params = self
                    .request
                    .as_ref()
                    .map(|r| r.params.clone())
                    .unwrap_or_default();
                params.insert("sort".into(), json!(sort.api()));
                params.insert("include_users".into(), json!(true));
                Value::Object(params)
            }
        };
        let target = match scope {
            Scope::Server => {
                let server = server_of(self.state.read(cx), &self.channel).unwrap_or_default();
                zrzur_core::routes_core::SearchIn::Server(server)
            }
            Scope::Channel => zrzur_core::routes_core::SearchIn::Channel(self.channel.clone()),
        };
        let key = format!("{}|{body}", target.path());
        if self.key.as_deref() == Some(key.as_str()) {
            return;
        }
        self.key = Some(key);
        let Some(api) = super::api(&self.state, cx) else {
            return;
        };
        self.load = Load::Loading;
        let st = self.state.clone();
        self._task = Some(cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                let result = call(async move { api.search_in(&target, &body).await }).await;
                let _ = this.update(cx, |this, cx| {
                    match result {
                        Ok(answer) => {
                            let (messages, users, members) = split_answer(answer);
                            super::absorb(&st, users, members, cx);
                            this.load = Load::Done(messages);
                        }
                        Err(e) => this.load = Load::Failed(e),
                    }
                    cx.notify();
                });
            },
        ));
        cx.notify();
    }

    fn lookup(&mut self, server: String, names: Vec<String>, cx: &mut Context<Self>) {
        let Some(api) = super::api(&self.state, cx) else {
            return;
        };
        for n in &names {
            self.asked.insert(n.clone());
        }
        self.looking_up = true;
        let st = self.state.clone();
        cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                for name in names {
                    let api = api.clone();
                    let server = server.clone();
                    if let Ok(found) =
                        call(async move { api.query_members(&server, &name).await }).await
                    {
                        let _ = cx.update(|cx| super::absorb(&st, found.users, found.members, cx));
                    }
                }
                let _ = this.update(cx, |this, cx| {
                    this.looking_up = false;
                    this.refresh(cx);
                    cx.notify();
                });
            },
        )
        .detach();
    }

    /// A chip's words: the localised key and a readable value.
    fn chip(token: &Token) -> String {
        let shown = match token.key {
            "has" => has_label(&token.value.to_lowercase()),
            "pinned" => if ["true", "yes", "1"].contains(&token.value.to_lowercase().as_str()) {
                t("Yes")
            } else {
                t("No")
            }
            .into_owned(),
            "in" => format!("#{}", token.value),
            _ => token.value.clone(),
        };
        format!("{}: {}", key_label(token.key), shown)
    }
}

/// `{messages, users, members}` or a bare list of messages.
fn split_answer(answer: Value) -> (Vec<v0::Message>, Vec<v0::User>, Vec<v0::Member>) {
    match answer {
        Value::Array(list) => (
            list.into_iter()
                .filter_map(|m| serde_json::from_value(m).ok())
                .collect(),
            vec![],
            vec![],
        ),
        Value::Object(mut o) => {
            let list = |v: Option<Value>| -> Vec<Value> {
                match v {
                    Some(Value::Array(a)) => a,
                    _ => vec![],
                }
            };
            let messages = list(o.remove("messages"))
                .into_iter()
                .filter_map(|m| serde_json::from_value(m).ok())
                .collect();
            let users = list(o.remove("users"))
                .into_iter()
                .filter_map(|m| serde_json::from_value(m).ok())
                .collect();
            let members = list(o.remove("members"))
                .into_iter()
                .filter_map(|m| serde_json::from_value(m).ok())
                .collect();
            (messages, users, members)
        }
        _ => (vec![], vec![], vec![]),
    }
}

/// `Empty` of TextSearchSidebar: icon over words, 40 px above and below.
fn empty(glyph: &'static str, lines: Vec<AnyElement>) -> gpui::Div {
    v_flex()
        .items_center()
        .gap(px(8.))
        .py(px(40.))
        .px(px(16.))
        .text_size(px(14.))
        .text_color(z::fg_muted())
        .child(icon(glyph, 22., z::fg_secondary()))
        .children(lines)
}

impl Render for SearchResults {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let pins = self.is_pins();
        let in_server = self.in_server(cx);
        let scope = self.effective_scope(cx);
        let sort = choices(cx).sort;
        let weak = cx.weak_entity();
        let mut body = v_flex().gap(px(8.)).pb(px(12.));

        if !pins {
            // where to search
            if in_server {
                let w = weak.clone();
                body = body.child(row().py(px(4.)).px(px(12.)).child(super::segmented(
                    "search-scope",
                    &scope,
                    vec![
                        (Scope::Channel, t("This channel").into_owned()),
                        (Scope::Server, t("Whole server").into_owned()),
                    ],
                    move |v, _, cx| {
                        let mut c = choices(cx);
                        c.scope = v;
                        set_choices(c, cx);
                        w.update(cx, |this, cx| this.refresh(cx)).ok();
                    },
                )));
            }
            let chips: Vec<String> = self
                .parsed
                .tokens
                .iter()
                .filter(|t| !t.value.is_empty())
                .map(Self::chip)
                .collect();
            if !chips.is_empty() {
                body = body.child(row().flex_wrap().gap(px(8.)).px(px(12.)).children(
                    chips.into_iter().map(|c| {
                        h_flex()
                            .min_h(px(24.))
                            .px(px(12.))
                            .py(px(4.))
                            .rounded_full()
                            .border_1()
                            .border_color(z::border_soft())
                            .bg(z::bg_raised())
                            .text_color(z::fg_primary())
                            .text_size(px(12.))
                            .child(c)
                    }),
                ));
            }
            // the order (the pins list sends its own)
            let w = weak.clone();
            body = body.child(row().py(px(4.)).px(px(12.)).child(super::segmented(
                "search-sort",
                &sort,
                vec![
                    (Sort::Relevance, t("Relevance").into_owned()),
                    (Sort::Latest, t("Latest").into_owned()),
                    (Sort::Oldest, t("Oldest").into_owned()),
                ],
                move |v, _, cx| {
                    let mut c = choices(cx);
                    c.sort = v;
                    set_choices(c, cx);
                    w.update(cx, |this, cx| this.refresh(cx)).ok();
                },
            )));

            let request = self.request.clone();
            let problems: Vec<Problem> = request
                .as_ref()
                .map(|r| {
                    r.problems
                        .iter()
                        .filter(|p| !(p.reason == Reason::UnknownUser && self.looking_up))
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            if !problems.is_empty() {
                body = body.child(empty(
                    "warning-circle",
                    problems
                        .iter()
                        .map(|p| {
                            div()
                                .text_center()
                                .child(problem_text(p))
                                .into_any_element()
                        })
                        .collect(),
                ));
            }
            if request.as_ref().is_some_and(|r| r.truncated) {
                body = body.child(
                    div()
                        .px(px(12.))
                        .text_size(px(12.))
                        .text_center()
                        .text_color(z::fg_muted())
                        .child(crate::ui::dir_text::says(t("Only the first 64 characters are searched."))),
                );
            }
            if self.looking_up {
                body = body.child(h_flex().justify_center().py(px(8.)).child(Spinner::new()));
            }
            if request.as_ref().is_some_and(|r| r.empty) && problems.is_empty() {
                body = body.child(search_help(in_server));
            }
        }

        if self.ready() {
            match &self.load {
                Load::Idle => {}
                Load::Loading => {
                    body = body.child(h_flex().justify_center().py(px(16.)).child(Spinner::new()))
                }
                Load::Failed(e) => {
                    let limited = e.status == Some(429);
                    let words = if limited {
                        t("Too many searches. Wait a moment, then try again.")
                    } else {
                        t("Search isn't available right now. Try again soon.")
                    };
                    body = body.child(empty(
                        "warning-circle",
                        vec![
                            div()
                                .text_center()
                                .child(words.into_owned())
                                .into_any_element(),
                        ],
                    ));
                }
                Load::Done(list) if list.is_empty() => {
                    body = body.child(if pins {
                        empty(
                            "push-pin",
                            vec![
                                div()
                                    .text_center()
                                    .child(
                                        t("No pinned messages in this channel yet.").into_owned(),
                                    )
                                    .into_any_element(),
                            ],
                        )
                    } else {
                        let words = if scope == Scope::Server {
                            t("No messages in this server match your search.")
                        } else {
                            t("No messages in this channel match your search.")
                        };
                        empty(
                            "magnifying-glass",
                            vec![
                                div()
                                    .text_center()
                                    .child(words.into_owned())
                                    .into_any_element(),
                            ],
                        )
                    });
                }
                Load::Done(list) => {
                    // in channel groups, first seen first
                    let mut groups: Vec<(String, Vec<v0::Message>)> = vec![];
                    for m in list {
                        match groups.iter_mut().find(|(c, _)| *c == m.channel) {
                            Some((_, ms)) => ms.push(m.clone()),
                            None => groups.push((m.channel.clone(), vec![m.clone()])),
                        }
                    }
                    for (channel, messages) in groups {
                        let mut section = v_flex();
                        if scope == Scope::Server && !pins {
                            let name = match self.state.read(cx).store.channels.get(&channel) {
                                Some(v0::Channel::TextChannel { name, .. }) => name.clone(),
                                _ => t("Unknown channel").into_owned(),
                            };
                            section = section.child(
                                row()
                                    .items_center()
                                    .gap(px(4.))
                                    .px(px(12.))
                                    .pt(px(8.))
                                    .pb(px(4.))
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(z::fg_secondary())
                                    .child(icon("hash", 14., z::fg_secondary()))
                                    .child(name),
                            );
                        }
                        for m in &messages {
                            section = section.child(super::message_link(
                                &self.state,
                                m,
                                &mut self.docs,
                                &p,
                                cx,
                            ));
                        }
                        body = body.child(section);
                    }
                }
            }
        }
        body
    }
}

/// Before anything is typed: the line of help and the filters
/// (`Empty data-search-help` with `Help`).
fn search_help(in_server: bool) -> gpui::Div {
    let line = t("Type words to search, or a filter like from:, has: or before:.").into_owned();
    let mut items = vec![
        ("from:name", hint("from")),
        ("has:image", hint("has")),
        ("during:2026-11-09", hint("during")),
    ];
    if in_server {
        items.push(("in:general", hint("in")));
    }
    v_flex()
        .items_center()
        .gap(px(8.))
        .py(px(40.))
        .px(px(16.))
        .text_size(px(14.))
        .text_color(z::fg_muted())
        .child(icon("magnifying-glass", 22., z::fg_secondary()))
        .child(div().text_center().child(line))
        .child(
            v_flex()
                .w_full()
                .gap(px(8.))
                .mt(px(8.))
                .text_size(px(13.))
                .children(items.into_iter().map(|(code, words)| {
                    v_flex()
                        .gap(px(2.))
                        .when(super::rtl(), |d| d.items_end())
                        .when(!super::rtl(), |d| d.items_start())
                        .child(
                            div()
                                .px(px(8.))
                                .py(px(4.))
                                .rounded(px(4.))
                                .bg(z::bg_raised())
                                .text_color(z::fg_primary())
                                .font_family(crate::theme::MONO_FONT)
                                .child(code),
                        )
                        .child(start_text(div()).child(words))
                })),
        )
}

// -------------------------------------------------------------- the field

/// One suggestion of the search field.
#[derive(Clone, Debug)]
struct Suggestion {
    /// What replaces the word under the caret
    insert: String,
    label: String,
    detail: Option<String>,
    /// The person's avatar (from:, mentions:)
    avatar: Option<Option<String>>,
}

/// What the search field asks of the view it sits in.
#[derive(Clone, Debug)]
pub enum SearchBoxEvent {
    /// Enter with text: show the results
    Commit(String),
    /// Enter on an empty field, or the clear button
    Clear,
}

/// `SearchBox.tsx`: the rounded field (magnifier inside, 200 px wide, 300
/// px while in use) with suggestions for the filter under the caret.
/// Searches on Enter (`SearchBoxEvent`). Put it in the header with
/// `.child(search_box.clone())`.
pub struct SearchBox {
    state: Entity<AppState>,
    channel: String,
    input: Entity<InputState>,
    open: bool,
    active: Option<usize>,
    focused: bool,
    _subs: Vec<Subscription>,
    _lookup: Option<Task<()>>,
}

impl EventEmitter<SearchBoxEvent> for SearchBox {}

impl Focusable for SearchBox {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

impl SearchBox {
    pub fn new(
        state: Entity<AppState>,
        channel: String,
        value: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("Search").into_owned())
                .default_value(value)
        });
        let subs = vec![cx.subscribe_in(
            &input,
            window,
            |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => {
                    this.active = None;
                    this.open = true;
                    this.ask_members(cx);
                    cx.notify();
                }
                InputEvent::Focus => {
                    this.focused = true;
                    this.open = true;
                    cx.notify();
                }
                InputEvent::Blur => {
                    this.focused = false;
                    this.open = false;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.on_enter(window, cx),
            },
        )];
        Self {
            state,
            channel,
            input,
            open: false,
            active: None,
            focused: false,
            _subs: subs,
            _lookup: None,
        }
    }

    /// The channel changed: the field follows it.
    pub fn set_channel(&mut self, channel: String) {
        self.channel = channel;
    }

    /// The text of the field (Ctrl+F focuses it with `focus`).
    pub fn value(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |i, cx| i.focus(window, cx));
    }

    fn caret(&self, cx: &App) -> usize {
        self.input.read(cx).cursor()
    }

    /// Members this device has not loaded: ask the server for the name
    /// typed after from: / mentions: (a short pause first).
    fn ask_members(&mut self, cx: &mut Context<Self>) {
        let text = self.value(cx);
        let (key, partial, _, _) = token_at(&text, self.caret(cx));
        let Some(server) = server_of(self.state.read(cx), &self.channel) else {
            return;
        };
        if !matches!(key, Some("from") | Some("mentions")) {
            return;
        }
        let name = partial.trim().to_owned();
        if name.chars().count() < 2 {
            return;
        }
        let Some(api) = super::api(&self.state, cx) else {
            return;
        };
        let st = self.state.clone();
        self._lookup = Some(cx.spawn(async move |_, cx: &mut gpui::AsyncApp| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(300))
                .await;
            if let Ok(found) = call(async move { api.query_members(&server, &name).await }).await {
                let _ = cx.update(|cx| super::absorb(&st, found.users, found.members, cx));
            }
        }));
    }

    fn suggestions(&self, cx: &App) -> Vec<Suggestion> {
        let text = self.value(cx);
        let (key, partial, _, _) = token_at(&text, self.caret(cx));
        let partial = partial.to_lowercase();
        let s = self.state.read(cx);
        let in_server = server_of(s, &self.channel).is_some();
        let starts = |text: &str| text.to_lowercase().starts_with(&partial);
        match key {
            None => SEARCH_KEYS
                .iter()
                .filter(|k| (**k != "in" || in_server) && k.starts_with(&partial))
                .map(|k| Suggestion {
                    insert: format!("{k}:"),
                    label: format!("{k}:"),
                    detail: Some(hint(k)),
                    avatar: None,
                })
                .collect(),
            Some(k @ ("from" | "mentions")) => search_people(s, &self.channel)
                .into_iter()
                .filter(|p| {
                    partial.is_empty()
                        || starts(&p.name)
                        || p.username.as_deref().is_some_and(starts)
                })
                .take(8)
                .map(|p| Suggestion {
                    insert: format!(
                        "{k}:{}",
                        quote_value(p.username.as_deref().unwrap_or(&p.name))
                    ),
                    detail: p.username.as_ref().map(|u| format!("@{u}")),
                    avatar: Some(crate::ui::avatar::user_avatar(
                        s,
                        &p.id,
                        server_of(s, &self.channel).as_deref(),
                    )),
                    label: p.name,
                })
                .collect(),
            Some("in") => search_channels(s, &self.channel)
                .into_iter()
                .filter(|(_, n)| partial.is_empty() || starts(n))
                .take(8)
                .map(|(_, n)| Suggestion {
                    insert: format!("in:{}", quote_value(&n)),
                    label: format!("#{n}"),
                    detail: None,
                    avatar: None,
                })
                .collect(),
            Some("has") => HAS_VALUES
                .iter()
                .filter(|v| v.starts_with(&partial))
                .map(|v| Suggestion {
                    insert: format!("has:{v}"),
                    label: has_label(v),
                    detail: Some(format!("has:{v}")),
                    avatar: None,
                })
                .collect(),
            Some("pinned") => vec![
                Suggestion {
                    insert: "pinned:true".into(),
                    label: t("Yes").into_owned(),
                    detail: Some("pinned:true".into()),
                    avatar: None,
                },
                Suggestion {
                    insert: "pinned:false".into(),
                    label: t("No").into_owned(),
                    detail: Some("pinned:false".into()),
                    avatar: None,
                },
            ],
            Some(k) => {
                let today = Local::now().date_naive();
                let yesterday = today.pred_opt().unwrap_or(today);
                let day = |d: NaiveDate| format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day());
                vec![
                    Suggestion {
                        insert: format!("{k}:{}", day(today)),
                        label: t("Today").into_owned(),
                        detail: Some(day(today)),
                        avatar: None,
                    },
                    Suggestion {
                        insert: format!("{k}:{}", day(yesterday)),
                        label: t("Yesterday").into_owned(),
                        detail: Some(day(yesterday)),
                        avatar: None,
                    },
                ]
            }
        }
    }

    fn show_list(&self, cx: &App) -> bool {
        self.open && self.focused && !self.suggestions(cx).is_empty()
    }

    fn choose(&mut self, s: Suggestion, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.value(cx);
        let (_, _, start, end) = token_at(&text, self.caret(cx));
        let (next, caret) = replace_token(&text, start, end, &s.insert);
        self.input.update(cx, |i, cx| {
            i.set_value(next, window, cx);
            i.set_selected_range(caret..caret, cx);
        });
        self.active = None;
        // a finished value closes the list until the next keystroke
        if !s.insert.trim_end().ends_with(':') {
            self.open = false;
        }
        cx.notify();
    }

    fn on_enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.show_list(cx)
            && let Some(i) = self.active
            && let Some(s) = self.suggestions(cx).get(i).cloned()
        {
            self.choose(s, window, cx);
            return;
        }
        self.open = false;
        let value = self.value(cx).trim().to_owned();
        if value.is_empty() {
            cx.emit(SearchBoxEvent::Clear);
            super::close(cx);
        } else {
            cx.emit(SearchBoxEvent::Commit(value.clone()));
            let st = self.state.clone();
            let ch = self.channel.clone();
            super::open_search(&st, &ch, value, window, cx);
        }
        cx.notify();
    }

    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.show_list(cx) {
            return;
        }
        let n = self.suggestions(cx).len();
        match ev.keystroke.key.as_str() {
            "down" => {
                self.active = Some(self.active.map_or(0, |a| (a + 1) % n));
                cx.stop_propagation();
            }
            "up" => {
                self.active = Some(self.active.map_or(n - 1, |a| (a + n - 1) % n));
                cx.stop_propagation();
            }
            "tab" if self.active.is_some() => {
                if let Some(s) = self
                    .active
                    .and_then(|i| self.suggestions(cx).get(i).cloned())
                {
                    self.choose(s, window, cx);
                }
                cx.stop_propagation();
            }
            "escape" => {
                self.open = false;
                cx.stop_propagation();
            }
            _ => {}
        }
        cx.notify();
    }
}

impl Render for SearchBox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_text = !self.value(cx).is_empty();
        let wide = self.focused || has_text;
        let list = if self.show_list(cx) {
            self.suggestions(cx)
        } else {
            vec![]
        };
        let p = colors(cx);
        let weak = cx.weak_entity();
        let st = self.state.clone();
        let field = h_flex()
            .id("search-field")
            .group("search-field")
            .h(px(32.))
            .w(px(if wide { 300. } else { 200. }))
            .when(!super::rtl(), |d| d.ml(px(4.)).pl(px(12.)).pr(px(4.)))
            // Arabic: magnifier at the start (right), as the web's mirrored field
            .when(super::rtl(), |d| d.mr(px(4.)).pr(px(12.)).pl(px(4.)).flex_row_reverse())
            .gap(px(8.))
            .items_center()
            .rounded(px(10.))
            .border_1()
            .border_color(if wide {
                z::accent()
            } else {
                crate::ui::chat::tokens::dock_border()
            })
            .bg(crate::ui::chat::tokens::sheen(
                crate::ui::chat::tokens::dock_bg(),
            ))
            .when(!wide, |d| {
                d.hover(|s| s.border_color(z::rgba(240, 241, 248, 0.18)))
            })
            .cursor_text()
            .capture_key_down(cx.listener(Self::on_key))
            .child(icon(
                "magnifying-glass",
                16.,
                if wide {
                    crate::ui::chat::tokens::icon_active()
                } else {
                    z::fg_muted()
                },
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(13.))
                    .child(Input::new(&self.input).appearance(false)),
            )
            .when(has_text, |d| {
                let w = weak.clone();
                d.child(
                    div()
                        .id("search-clear")
                        .size(px(24.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|s| s.bg(z::bg_raised()))
                        .tooltip(|window, cx| {
                            crate::ui::kit::tooltip::tooltip(t("Clear search").into_owned())(window, cx)
                        })
                        .on_click(move |_, window, cx| {
                            w.update(cx, |this, cx| {
                                this.input.update(cx, |i, cx| i.set_value("", window, cx));
                                cx.emit(SearchBoxEvent::Clear);
                                cx.notify();
                            })
                            .ok();
                            super::close(cx);
                        })
                        .child(icon("x", 14., z::fg_muted())),
                )
            });
        let _ = st;
        let popup = (!list.is_empty()).then(|| {
            let active = self.active;
            deferred(
                div().absolute().top(px(36.)).left_0().child(
                    v_flex()
                        .id("search-suggestions")
                        .w(px(300.))
                        .max_h(px(420.))
                        .overflow_y_scroll()
                        .p(px(4.))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(z::popover_border())
                        .bg(z::popover_bg())
                        .shadow_lg()
                        .children(list.into_iter().enumerate().map(|(i, s)| {
                            let w = weak.clone();
                            let chosen = s.clone();
                            row()
                                .id(SharedString::from(format!("search-option-{i}")))
                                .min_h(px(36.))
                                .px(px(12.))
                                .py(px(4.))
                                .gap(px(8.))
                                .items_center()
                                .rounded(px(8.))
                                .text_size(px(13.))
                                .text_color(z::fg_primary())
                                .cursor_pointer()
                                .when(active == Some(i), |d| d.bg(z::float_hover()))
                                .on_mouse_move({
                                    let w = w.clone();
                                    move |_, _, cx| {
                                        w.update(cx, |this, cx| {
                                            if this.active != Some(i) {
                                                this.active = Some(i);
                                                cx.notify();
                                            }
                                        })
                                        .ok();
                                    }
                                })
                                .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                                    window.prevent_default();
                                    let s = chosen.clone();
                                    w.update(cx, |this, cx| this.choose(s, window, cx)).ok();
                                })
                                .when_some(s.avatar.clone(), |d, a| {
                                    d.child(crate::ui::avatar::avatar(a, 24., &p, None))
                                })
                                .child(
                                    div()
                                        .flex_none()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(s.label),
                                )
                                .when_some(s.detail, |d, detail| {
                                    d.child(
                                        div()
                                            .min_w_0()
                                            .line_height(px(18.))
                                            .text_color(z::fg_muted())
                                            .child(detail),
                                    )
                                })
                        })),
                ),
            )
            .with_priority(1)
        });
        div().relative().child(field).children(popup)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct R;
    impl Resolver for R {
        fn user(&self, name: &str) -> Option<String> {
            (name.eq_ignore_ascii_case("alice")).then(|| "01ALICE0000000000000000000".into())
        }
        fn channel(&self, name: &str) -> Option<String> {
            (name == "general").then(|| "C1".into())
        }
        fn in_server(&self) -> bool {
            true
        }
    }

    #[test]
    fn words_and_filters() {
        let p = parse("hello from:@alice has:image world");
        assert_eq!(p.words, "hello world");
        assert_eq!(p.tokens.len(), 2);
        assert_eq!(p.tokens[0].key, "from");
        assert_eq!(p.tokens[0].value, "alice");
        let p = parse("in:\"off topic\" x");
        assert_eq!(p.tokens[0].value, "off topic");
        assert_eq!(p.words, "x");
        let p = parse("in:\"off topic from:bob");
        assert_eq!(p.tokens[0].value, "off topic");
        assert_eq!(p.tokens[1].key, "from");
    }

    #[test]
    fn request_params() {
        let r = to_request(&parse("from:alice has:image in:general pinned:yes"), &R);
        assert!(r.problems.is_empty());
        assert!(r.server_wide);
        assert_eq!(r.params["authors"], json!(["01ALICE0000000000000000000"]));
        assert_eq!(r.params["pinned"], json!(true));
        let r = to_request(&parse("from:bob before:2026-13-40"), &R);
        assert_eq!(r.problems.len(), 2);
        assert!(r.empty);
    }

    #[test]
    fn caret_token() {
        let (k, partial, s, e) = token_at("hi from:al", 10);
        assert_eq!(k, Some("from"));
        assert_eq!(partial, "al");
        assert_eq!((s, e), (3, 10));
        let (text, caret) = replace_token("hi from:al", 3, 10, "from:alice");
        assert_eq!(text, "hi from:alice ");
        assert_eq!(caret, 14);
        assert_eq!(remove_filter("a from:x b", "from", "x"), "a b");
    }
}
