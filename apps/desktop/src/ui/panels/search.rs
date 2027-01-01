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

use chrono::{Datelike, Local, NaiveDate};
use gpui::{
    AnyElement, App, AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Task, WeakEntity, Window, deferred, div,
    prelude::FluentBuilder, px,
};
use gpui_component::{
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
use crate::ui::{arg, colors};

// ------------------------------------------------------------------ syntax

pub const SEARCH_KEYS: [&str; 8] = [
    "from", "mentions", "has", "before", "after", "during", "in", "pinned",
];
pub const HAS_VALUES: [&str; 6] = ["link", "file", "image", "video", "embed", "sound"];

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

// (lane core) The syntax itself is the shared port in
// `zrzur_logic::text::search_syntax`; these keep the panel's own types.
use zrzur_logic::text::search_syntax as syn;

fn reason_of(r: syn::SearchProblemReason) -> Reason {
    use syn::SearchProblemReason as S;
    match r {
        S::UnknownUser => Reason::UnknownUser,
        S::UnknownChannel => Reason::UnknownChannel,
        S::BadDate => Reason::BadDate,
        S::BadHas => Reason::BadHas,
        S::BadPinned => Reason::BadPinned,
        S::OneOnly => Reason::OneOnly,
        S::TooMany => Reason::TooMany,
        S::NoServer => Reason::NoServer,
    }
}

/// Words plus `key:value` filters (`parseSearch`).
pub fn parse(input: &str) -> Parsed {
    let p = syn::parse_search(input);
    Parsed {
        words: p.words,
        tokens: p
            .tokens
            .into_iter()
            .map(|t| Token {
                key: t.key.as_str(),
                value: t.value,
                start: t.start,
                end: t.end,
            })
            .collect(),
    }
}

/// A day typed in `before:` / `after:` / `during:` (Arabic-Indic digits too).
pub fn parse_day(value: &str) -> Option<NaiveDate> {
    syn::parse_day(value)
}

struct Shared<'a>(&'a dyn Resolver);

impl syn::SearchResolver for Shared<'_> {
    fn user(&self, name: &str) -> Option<String> {
        self.0.user(name)
    }
    fn channel(&self, name: &str) -> Option<String> {
        self.0.channel(name)
    }
    fn in_server(&self) -> bool {
        self.0.in_server()
    }
}

/// The API parameters for parsed input, with what could not be read
/// (`toSearchRequest`; days are local days).
pub fn to_request(parsed: &Parsed, resolver: &dyn Resolver) -> Request {
    let p = syn::ParsedSearch {
        words: parsed.words.clone(),
        tokens: parsed
            .tokens
            .iter()
            .filter_map(|t| {
                Some(syn::SearchToken {
                    key: syn::SearchKey::parse(t.key)?,
                    value: t.value.clone(),
                    start: t.start,
                    end: t.end,
                })
            })
            .collect(),
    };
    let r = syn::to_search_request(&p, &Shared(resolver), &Local);
    let params = match serde_json::to_value(&r.params) {
        Ok(Value::Object(m)) => m,
        _ => Map::new(),
    };
    Request {
        params,
        server_wide: r.server_wide,
        problems: r
            .problems
            .into_iter()
            .map(|p| Problem {
                key: p.key.as_str(),
                value: p.value,
                reason: reason_of(p.reason),
            })
            .collect(),
        empty: r.empty,
        truncated: r.truncated,
    }
}

/// The filter (or word) under the caret: its key, what is typed after it,
/// and its byte range (`tokenAt`).
pub fn token_at(input: &str, caret: usize) -> (Option<&'static str>, String, usize, usize) {
    let t = syn::token_at_caret(input, caret);
    (t.key.map(syn::SearchKey::as_str), t.partial, t.start, t.end)
}

/// Puts `text` in place of `start..end`; the new text and caret.
pub fn replace_token(input: &str, start: usize, end: usize, text: &str) -> (String, usize) {
    syn::replace_token(input, start, end, text)
}

/// A value as the input needs it: quoted when it has a space.
pub fn quote_value(value: &str) -> String {
    syn::quote_value(value)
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
                        crate::ui::kit::hrow()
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
                        .child(crate::ui::dir_text::says(t(
                            "Only the first 64 characters are searched.",
                        ))),
                );
            }
            if self.looking_up {
                body = body.child(
                    crate::ui::kit::hrow()
                        .justify_center()
                        .py(px(8.))
                        .child(Spinner::new()),
                );
            }
            if request.as_ref().is_some_and(|r| r.empty) && problems.is_empty() {
                body = body.child(search_help(in_server));
            }
        }

        if self.ready() {
            match &self.load {
                Load::Idle => {}
                Load::Loading => {
                    body = body.child(
                        crate::ui::kit::hrow()
                            .justify_center()
                            .py(px(16.))
                            .child(Spinner::new()),
                    )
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
                                .font_family(crate::ui::reading::code_font())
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
        // (lane buttons) SearchField `transition: width 160ms ease, border-color
        // 160ms ease, box-shadow 220ms ease`
        let grow_w = crate::ui::kit::search_grow::width("search-field-w", wide, window, cx);
        let grow_t = crate::ui::kit::search_grow::progress("search-field-t", wide, window, cx);
        let grow_shadow: Vec<gpui::BoxShadow> = crate::ui::frame::tok::current()
            .field_focus_shadow()
            .into_iter()
            .map(|mut s| {
                s.color = s.color.opacity(s.color.a * grow_t);
                s
            })
            .collect();
        let field = crate::ui::kit::hrow()
            .id("search-field")
            .group("search-field")
            .h(px(32.))
            .flex_1()
            .min_w_0()
            .shadow(grow_shadow)
            .when(!super::rtl(), |d| d.ml(px(4.)).pl(px(12.)).pr(px(4.)))
            // Arabic: magnifier at the start (right), as the web's mirrored field
            .when(super::rtl(), |d| d.mr(px(4.)).pr(px(12.)).pl(px(4.)))
            .gap(px(8.))
            .items_center()
            .rounded(px(10.))
            .border_1()
            .border_color(crate::ui::kit::presence::lerp_color(
                crate::ui::chat::tokens::dock_border(),
                z::accent(),
                grow_t,
            ))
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
                            crate::ui::kit::tooltip::tooltip(t("Clear search").into_owned())(
                                window, cx,
                            )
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
                        .occlude()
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
                                        .child(crate::ui::dir_text::auto_line(s.label)),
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
            // `List`: z-index 100 in a portal, over the header and its pills
            .with_priority(100)
        });
        // (header) the width lives on the holder, which gives way in a
        // narrow header (the field over the panel, the channel name gone)
        crate::ui::kit::hrow()
            .relative()
            .flex_shrink_1()
            .min_w(px(140.))
            .w(px(grow_w + 4.))
            .child(field)
            .children(popup)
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
