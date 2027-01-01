//! (lane pages) Server events, ported from `src/interface/events`:
//!
//! | web                                   | here                               |
//! |---------------------------------------|------------------------------------|
//! | `EventsPage.tsx` `EventsPage`, `Events`, `EventsOff`, `NothingFound`, `AllServersLink` | [`EventsPage`] |
//! | `MyEventsPage.tsx`                    | [`MyEventsPage`]                   |
//! | `EventCard.tsx` `EventCard`, `EventHero`, `EventGroup`, `EventPlace`, `EventCountLine`, `OwnAnswerMark`, `JoinButton` | [`event_card`], [`event_hero`], [`place_line`], [`count_line`], [`own_answer_mark`], [`join_button`] |
//! | `EventDetail.tsx` (main column, seats) | [`EventsPage::render_detail`]     |
//! | `EventAnswer.tsx` `EventAnswer`, `seatState`, `SeatBar` | [`EventsPage::render_answer`], [`seat_state`], [`seat_bar`] |
//! | `eventFormat.ts`, `dateMark.ts`, `Ticket.tsx` `Stamp` | [`event_day`], [`event_times`], [`event_when`], [`date_mark`], [`stamp`] |
//!
//! Data comes from the same routes as the web's `ServerEventCollection`:
//! `GET /servers/:id/events[?drafts=true | ?from&to]`, `GET /servers/:id/events/:id`,
//! `GET /users/@me/events`, `PUT|DELETE …/rsvp`, `POST …/start|end|cancel|publish|copy`,
//! `DELETE …/:id[?series=true]`.

use crate::ui::side::Side as _;
use std::collections::HashMap;

use chrono::{DateTime, Local, Utc};
use gpui::{
    AnyElement, App, AppContext, ClipboardItem, Context, Entity, FontWeight, Hsla,
    InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, WeakEntity, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, v_flex};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_core::permissions::{Permission as ChannelPermission, has, server_permissions};
use zrzur_core::routes_core::EventAction;
use zrzur_i18n::{t, t_ctx};

use super::super::home_kit::{self as kit, Art, hrow, tok};
use super::super::settings::parts::{self, Row, Variant, row, section, untitled};
use super::relative;
use crate::state::{AppState, Route};

// ------------------------------------------------------------------ data

/// Your own answer to an event (`ServerEventRsvp`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rsvp {
    pub answer: String,
    pub waiting: bool,
    pub position: Option<u64>,
    /// no notices of this event (`PUT …/notices`)
    pub muted: bool,
}

fn rsvp_of(v: &Value) -> Option<Rsvp> {
    let answer = v.get("answer")?.as_str()?.to_owned();
    Some(Rsvp {
        answer,
        waiting: v.get("waiting").and_then(Value::as_bool).unwrap_or(false),
        position: v.get("position").and_then(Value::as_u64),
        muted: v.get("muted").and_then(Value::as_bool).unwrap_or(false),
    })
}

/// What the app knows about events (the SDK's `serverEvents` store):
/// the events, your answers, and whether you may run each one.
#[derive(Default)]
pub struct EventStore {
    events: HashMap<String, Value>,
    answers: HashMap<String, Rsvp>,
    organiser: HashMap<String, bool>,
    loaded: HashMap<String, bool>,
}

impl EventStore {
    pub fn get(&self, id: &str) -> Option<&Value> {
        self.events.get(id)
    }

    /// Whether you run this event (`isOrganiser`), when the server said.
    pub fn is_organiser(&self, id: &str) -> Option<bool> {
        self.organiser.get(id).copied()
    }

    pub fn answer_of(&self, id: &str) -> Option<&Rsvp> {
        self.answers.get(id)
    }

    /// Your answer to one event, before the server has said it (or taken back).
    pub(crate) fn set_answer(&mut self, id: &str, answer: Option<Rsvp>) {
        match answer {
            Some(a) => self.answers.insert(id.to_owned(), a),
            None => self.answers.remove(id),
        };
    }

    pub(crate) fn put(
        &mut self,
        event: Value,
        rsvp: Option<Option<Rsvp>>,
        organiser: Option<bool>,
    ) {
        let Some(id) = js(&event, "_id").map(str::to_owned) else {
            return;
        };
        if let Some(r) = rsvp {
            match r {
                Some(r) => {
                    self.answers.insert(id.clone(), r);
                }
                None => {
                    self.answers.remove(&id);
                }
            }
        }
        if let Some(o) = organiser {
            self.organiser.insert(id.clone(), o);
        }
        self.events.insert(id, event);
    }

    /// A `ServerEventResponse` (`{ event, interested, rsvp, organiser }`).
    pub(crate) fn put_response(&mut self, v: &Value) {
        if let Some(event) = v.get("event") {
            let rsvp = v.get("rsvp").and_then(rsvp_of);
            let organiser = v.get("organiser").and_then(Value::as_bool);
            self.put(event.clone(), Some(rsvp), organiser);
        }
    }

    pub(crate) fn own_answer(list: &Value, id: &str) -> Option<Rsvp> {
        list.get("answers")?
            .as_array()?
            .iter()
            .find(|a| js(a, "event") == Some(id))
            .and_then(rsvp_of)
    }

    /// `fetchForServer`: replaces the server's upcoming (and drafts).
    pub(crate) fn apply_server_list(&mut self, server: &str, list: &Value, drafts: bool) {
        let ids: Vec<String> = self
            .events
            .iter()
            .filter(|(_, e)| {
                js(e, "server") == Some(server)
                    && (is_upcoming(e) || (drafts && status(e) == "Draft"))
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            self.events.remove(&id);
        }
        for event in list
            .get("events")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let id = js(event, "_id").unwrap_or_default().to_owned();
            // the waiting-list position a fetch told stays while the answer is the same
            let listed = Self::own_answer(list, &id);
            let known = self.answers.get(&id).cloned();
            let merged = match (listed, known) {
                (Some(mut l), Some(k)) if l.answer == k.answer && l.waiting == k.waiting => {
                    l.position = k.position;
                    Some(l)
                }
                (l, _) => l,
            };
            self.put(event.clone(), Some(merged), None);
        }
        self.loaded.insert(server.to_owned(), true);
    }

    /// `fetchRange` / `fetchMine`: kept like the others.
    pub(crate) fn apply_range(&mut self, list: &Value) -> Vec<String> {
        let mut ids = vec![];
        for event in list
            .get("events")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let id = js(event, "_id").unwrap_or_default().to_owned();
            let rsvp = Self::own_answer(list, &id);
            self.put(event.clone(), Some(rsvp), None);
            ids.push(id);
        }
        ids
    }

    pub fn for_server(&self, server: &str) -> Vec<Value> {
        let mut list: Vec<Value> = self
            .events
            .values()
            .filter(|e| js(e, "server") == Some(server) && is_upcoming(e))
            .cloned()
            .collect();
        list.sort_by_key(starts_ms);
        list
    }

    pub fn drafts_for_server(&self, server: &str) -> Vec<Value> {
        let mut list: Vec<Value> = self
            .events
            .values()
            .filter(|e| js(e, "server") == Some(server) && status(e) == "Draft")
            .cloned()
            .collect();
        list.sort_by_key(starts_ms);
        list
    }
}

pub fn js<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

pub(crate) fn status(v: &Value) -> &str {
    js(v, "status").unwrap_or("Scheduled")
}

pub(crate) fn is_upcoming(v: &Value) -> bool {
    matches!(status(v), "Scheduled" | "Active")
}

pub(crate) fn parse_ms(s: Option<&str>) -> Option<i64> {
    DateTime::parse_from_rfc3339(s?)
        .ok()
        .map(|d| d.timestamp_millis())
}

pub(crate) fn starts_ms(v: &Value) -> i64 {
    parse_ms(js(v, "starts_at")).unwrap_or(0)
}

pub(crate) fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

pub(crate) fn local(ms: i64) -> DateTime<Local> {
    DateTime::from_timestamp_millis(ms)
        .unwrap_or_default()
        .with_timezone(&Local)
}

fn chrono_locale() -> chrono::Locale {
    use chrono::Locale as C;
    match zrzur_i18n::locale().code() {
        "ar" => C::ar_SA,
        "de" => C::de_DE,
        "fr" => C::fr_FR,
        "es" => C::es_ES,
        "ru" => C::ru_RU,
        "zh-Hans" => C::zh_CN,
        _ => C::en_GB,
    }
}

pub(crate) fn fmt(ms: i64, pattern: &str) -> String {
    let pattern = crate::ui::time::intl_pattern(pattern);
    crate::ui::dir_text::line(crate::ui::time::intl_tidy(
        local(ms)
            .format_localized(&pattern, chrono_locale())
            .to_string()
            .trim()
            .to_owned(),
    ))
    .to_string()
}

/// `eventDay`: "20" and "Nov".
pub fn event_day(v: &Value) -> (String, String) {
    let ms = starts_ms(v);
    (
        fmt(ms, "%-d"),
        fmt(ms, "%b").trim_end_matches('.').to_owned(),
    )
}

/// `eventTimes`: "21:00–23:30" (the start alone without an end); the
/// locale's clock is 24 hours in all seven languages.
pub fn event_times(v: &Value) -> String {
    let start = starts_ms(v);
    match parse_ms(js(v, "ends_at")) {
        Some(end) if end > start => format!("{}–{}", fmt(start, "%H:%M"), fmt(end, "%H:%M")),
        _ => fmt(start, "%H:%M"),
    }
}

/// `eventWhen`: "Tue, 1 Dec, 18:00 – 20:00" (same day keeps the day once).
pub fn event_when(v: &Value) -> String {
    let start = starts_ms(v);
    let day = "%a, %-d %b, %H:%M";
    match parse_ms(js(v, "ends_at")) {
        Some(end) if local(end).date_naive() == local(start).date_naive() => {
            format!("{} – {}", fmt(start, day), fmt(end, "%H:%M"))
        }
        Some(end) => format!("{} – {}", fmt(start, day), fmt(end, day)),
        None => fmt(start, day),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    Live,
    Soon,
    Later,
    Over,
}

/// `eventPhase` (soon = within 60 minutes).
pub(crate) fn event_phase(v: &Value, now: i64) -> Phase {
    match status(v) {
        "Active" => Phase::Live,
        "Scheduled" => {
            if (starts_ms(v) - now) as f64 / 60_000. <= 60. {
                Phase::Soon
            } else {
                Phase::Later
            }
        }
        _ => Phase::Over,
    }
}

/// `seatState`
pub struct Seats {
    pub capacity: Option<u64>,
    pub going: u64,
    pub waiting: u64,
    pub left: Option<u64>,
    pub full: bool,
    pub share: f32,
}

pub fn seat_state(v: &Value) -> Seats {
    let capacity = v.get("capacity").and_then(Value::as_u64);
    let counts = v.get("counts");
    let count = |k: &str| {
        counts
            .and_then(|c| c.get(k))
            .and_then(Value::as_u64)
            .unwrap_or(0)
    };
    let going = count("going");
    let waiting = count("waiting");
    Seats {
        capacity,
        going,
        waiting,
        left: capacity.map(|c| c.saturating_sub(going)),
        full: capacity.is_some_and(|c| going >= c),
        share: match capacity {
            None | Some(0) => 0.,
            Some(c) => (going as f32 / c as f32).min(1.),
        },
    }
}

pub(crate) fn place_type(v: &Value) -> &str {
    v.get("place")
        .and_then(|p| js(p, "type"))
        .unwrap_or("External")
}

pub(crate) fn place_channel(v: &Value) -> Option<&str> {
    match place_type(v) {
        "Voice" | "Text" => v.get("place").and_then(|p| js(p, "channel")),
        _ => None,
    }
}

/// `serverEventLink`: an external place that is a web address.
pub(crate) fn place_link(v: &Value) -> Option<String> {
    let loc = v.get("place").and_then(|p| js(p, "location"))?.trim();
    (place_type(v) == "External" && (loc.starts_with("https://") || loc.starts_with("http://")))
        .then(|| loc.to_owned())
}

/// Development builds: `events-force` treats the node as having events
/// (the local stack has them off), to look at the pages.
pub static FORCE_ENABLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `eventsEnabled`: the node has events.
pub fn events_enabled(s: &AppState) -> bool {
    (cfg!(debug_assertions) && FORCE_ENABLED.load(std::sync::atomic::Ordering::Relaxed))
        || s.config
            .as_ref()
            .and_then(|c| c.features.get("server_events"))
            .and_then(Value::as_bool)
            == Some(true)
}

/// `serverEventsOn`: the node has them and the server turned them on.
pub fn server_events_on(s: &AppState, server: &str) -> bool {
    // `events-force` (debug builds) also opens a server that has them off
    let forced = cfg!(debug_assertions) && FORCE_ENABLED.load(std::sync::atomic::Ordering::Relaxed);
    events_enabled(s)
        && (forced
            || s.store
                .servers
                .get(server)
                .is_some_and(|sv| sv.events_enabled))
}

pub(crate) fn can_manage_events(s: &AppState, server: &str) -> bool {
    has(
        server_permissions(&s.store, server),
        ChannelPermission::ManageEvents,
    )
}

pub(crate) fn can_manage_server(s: &AppState, server: &str) -> bool {
    has(
        server_permissions(&s.store, server),
        ChannelPermission::ManageServer,
    )
}

pub(crate) fn open_event(
    state: &Entity<AppState>,
    server: &str,
    event: Option<&str>,
    cx: &mut App,
) {
    let route = Route::ServerEvents {
        server: server.to_owned(),
        event: event.map(str::to_owned),
    };
    state.update(cx, |s, cx| s.navigate(route, cx));
}

// ------------------------------------------------------------- the parts

/// `DateMark`: 40 wide, at least 40 high, radius 10, `--z-bg-input`;
/// the day 16/18/700, the month 11/14 secondary; quiet when not upcoming.
pub fn date_mark(day: String, month: String, quiet: bool) -> impl IntoElement {
    v_flex()
        .flex_none()
        .w(px(40.))
        .min_h(px(40.))
        .items_center()
        .justify_center()
        .rounded(px(crate::ui::kit::shape::field()))
        .bg(tok::bg_input())
        .child(
            div()
                .text_size(px(16.))
                .line_height(px(18.))
                .font_weight(FontWeight::BOLD)
                .text_color(if quiet {
                    tok::fg_muted()
                } else {
                    tok::fg_primary()
                })
                .child(day),
        )
        .child(
            div()
                .text_size(px(11.))
                .line_height(px(14.))
                .text_color(tok::fg_secondary())
                .child(month),
        )
}

/// `Stamp` (`Ticket.tsx`): 28 high, padding 0 12, radius 6, a 2px frame in
/// the text colour, 13/20/650. (The web tilts it by 4°; GPUI cannot.)
pub fn stamp(label: impl Into<SharedString>, color: Hsla, icon: Option<L>) -> impl IntoElement {
    hrow()
        .flex_none()
        .min_h(px(28.))
        .px(px(12.))
        .gap(px(6.))
        .items_center()
        .rounded(px(6.))
        .border_2()
        .border_color(color)
        .text_size(px(13.))
        .line_height(px(20.))
        .font_weight(FontWeight(650.))
        .whitespace_nowrap()
        .text_color(color)
        .when_some(icon, |d, i| {
            d.child(Icon::new(i).size(px(16.)).text_color(color))
        })
        .child(label.into())
}

/// `OwnAnswerMark`
pub fn own_answer_mark(v: &Value, mine: Option<&Rsvp>) -> Option<AnyElement> {
    let mine = mine?;
    let limited = v.get("capacity").and_then(Value::as_u64).is_some();
    Some(match mine.answer.as_str() {
        "Going" if mine.waiting => {
            let label = match mine.position {
                Some(n) => crate::ui::tf("Number {0} in line", &[n.into()]),
                None => t("On the waiting list").into_owned(),
            };
            stamp(label, tok::warning(), None).into_any_element()
        }
        "Going" => {
            let (icon, label) = if limited {
                (L::Ticket, t("You have a seat"))
            } else {
                (L::Hand, t("You are going"))
            };
            stamp(label.into_owned(), tok::success(), Some(icon)).into_any_element()
        }
        "Maybe" => stamp(
            t_ctx("event answer", "Maybe").into_owned(),
            tok::fg_secondary(),
            None,
        )
        .into_any_element(),
        "NotGoing" => stamp(
            t_ctx("event answer", "Can't go").into_owned(),
            tok::fg_secondary(),
            None,
        )
        .into_any_element(),
        _ => return None,
    })
}

/// `EventCountLine`
pub fn count_line(v: &Value) -> String {
    let seats = seat_state(v);
    let maybe = v
        .get("counts")
        .and_then(|c| c.get("maybe"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let tf = crate::ui::tf;
    match seats.capacity {
        Some(_) if seats.full => tf(
            "{0, plural, =0 {Full} one {Full · # waiting} other {Full · # waiting}}",
            &[seats.waiting.into()],
        ),
        Some(c) => tf("{0} of {1} seats", &[seats.going.into(), c.into()]),
        None if seats.going + maybe == 0 => t("Nobody answered yet").into_owned(),
        None if maybe == 0 => tf(
            "{0, plural, one {# going} other {# going}}",
            &[seats.going.into()],
        ),
        None => tf("{0} going · {1} maybe", &[seats.going.into(), maybe.into()]),
    }
}

/// `EventPlace`: the place's icon (16) and its name.
pub fn place_line(s: &AppState, v: &Value) -> impl IntoElement {
    let (icon, name) = match place_type(v) {
        "Voice" => {
            let name = place_channel(v)
                .map(|c| crate::ui::chat::channel_name(s, c))
                .filter(|n| !n.is_empty());
            (
                L::Volume2,
                name.unwrap_or_else(|| t("A voice channel").into_owned()),
            )
        }
        "Text" => {
            let name = place_channel(v)
                .map(|c| crate::ui::chat::channel_name(s, c))
                .filter(|n| !n.is_empty());
            (
                L::Hash,
                name.unwrap_or_else(|| t("A text channel").into_owned()),
            )
        }
        _ => (
            if place_link(v).is_some() {
                L::Link
            } else {
                L::Globe
            },
            v.get("place")
                .and_then(|p| js(p, "location"))
                .unwrap_or_default()
                .to_owned(),
        ),
    };
    meta_item(
        Icon::new(icon)
            .size(px(16.))
            .text_color(tok::fg_muted())
            .into_any_element(),
        name,
    )
}

/// `MetaItem`: icon and words, gap 4.
pub(crate) fn meta_item(icon: AnyElement, text: impl Into<SharedString>) -> gpui::Div {
    hrow()
        .min_w_0()
        .gap(px(4.))
        .items_center()
        .child(icon)
        .child(div().min_w_0().child(text.into()))
}

/// `Meta`: wrapping line, column gap 12, row gap 2.
pub(crate) fn meta() -> gpui::Div {
    hrow()
        .flex_wrap()
        .items_center()
        .gap_x(px(12.))
        .gap_y(px(2.))
}

/// `JoinButton`: join the voice channel, open the text channel. An
/// outside link is not offered here yet (it needs the link warning).
pub fn join_button(state: &Entity<AppState>, v: &Value, cx: &App) -> Option<AnyElement> {
    let p = crate::ui::colors(cx);
    // an outside place with a link: Join opens it after the link warning
    if place_channel(v).is_none() {
        let url = place_link(v)?;
        return Some(
            parts::icon_button(
                &p,
                SharedString::from(format!("event-join-{}", js(v, "_id").unwrap_or_default())),
                L::SquareArrowOutUpRight,
                t_ctx("scheduled events", "Join").into_owned(),
                Variant::Filled,
            )
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                crate::ui::interactions::open_link(&url, window, cx);
            })
            .into_any_element(),
        );
    }
    let channel = place_channel(v)?.to_owned();
    let s = state.read(cx);
    if !s.store.channels.contains_key(&channel) {
        return None;
    }
    let server = js(v, "server").unwrap_or_default().to_owned();
    let voice = place_type(v) == "Voice";
    let (icon, label) = if voice {
        (L::Volume2, t_ctx("scheduled events", "Join"))
    } else {
        (L::Hash, t_ctx("scheduled events", "Open"))
    };
    let st = state.clone();
    Some(
        parts::icon_button(
            &p,
            SharedString::from(format!("event-join-{}", js(v, "_id").unwrap_or_default())),
            icon,
            label.into_owned(),
            Variant::Filled,
        )
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            if voice && crate::voice::current_channel(cx).as_deref() != Some(channel.as_str()) {
                crate::voice::join(&st, &channel, cx);
            }
            let route = Route::Channel {
                server: server.clone(),
                channel: channel.clone(),
            };
            st.update(cx, |s, cx| s.navigate(route, cx));
        })
        .into_any_element(),
    )
}

/// `EventCard`: the day, then title, when and where, how many come, and
/// your answer (or "Answer") at the end.
pub fn event_card(
    state: &Entity<AppState>,
    store: &EventStore,
    v: &Value,
    now: i64,
    show_server: bool,
    cx: &App,
) -> Row {
    let p = crate::ui::colors(cx);
    let s = state.read(cx);
    let id = js(v, "_id").unwrap_or_default().to_owned();
    let server = js(v, "server").unwrap_or_default().to_owned();
    let upcoming = is_upcoming(v);
    let mine = store.answer_of(&id);
    let (day, month) = event_day(v);

    let state_word: Option<AnyElement> = match status(v) {
        "Draft" => Some(t_ctx("scheduled events", "Draft").into_owned()),
        "Cancelled" => Some(t_ctx("scheduled events", "Cancelled").into_owned()),
        "Completed" => Some(t("Over").into_owned()),
        _ => None,
    }
    .map(|w| {
        div()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(tok::fg_secondary())
            .child(w)
            .into_any_element()
    })
    .or_else(|| {
        (event_phase(v, now) == Phase::Soon).then(|| {
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::warning())
                .child(relative::starts_in(starts_ms(v), now))
                .into_any_element()
        })
    });
    let full = seat_state(v).full;
    let visibility = js(v, "visibility").unwrap_or("Place");
    let description = meta()
        .children(state_word)
        .child(div().min_w_0().child(event_times(v)))
        .child(place_line(s, v))
        .when(show_server, |d| {
            let name = s
                .store
                .servers
                .get(&server)
                .map(|sv| sv.name.clone())
                .unwrap_or_default();
            d.child(meta_item(
                kit::icon("users-three", 16., tok::fg_muted()).into_any_element(),
                name,
            ))
        })
        .when(visibility != "Place", |d| {
            let words = if visibility == "Invited" {
                t("Invited only")
            } else {
                t("Some roles")
            };
            d.child(meta_item(
                Icon::new(L::Lock)
                    .size(px(16.))
                    .text_color(tok::fg_muted())
                    .into_any_element(),
                words.into_owned(),
            ))
        })
        .child(
            div()
                .text_color(if full {
                    tok::warning()
                } else {
                    tok::fg_muted()
                })
                .child(count_line(v)),
        );

    let secondary: AnyElement = if mine.is_some() || !upcoming {
        own_answer_mark(v, mine).unwrap_or_else(|| div().into_any_element())
    } else {
        let st = state.clone();
        let (sv, ev) = (server.clone(), id.clone());
        parts::button(
            &p,
            SharedString::from(format!("event-answer-open-{id}")),
            t_ctx("event answer", "Answer").into_owned(),
            Variant::Tonal,
        )
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            open_event(&st, &sv, Some(&ev), cx)
        })
        .into_any_element()
    };
    let st = state.clone();
    let title = js(v, "title").unwrap_or_default().to_owned();
    row(SharedString::from(format!("event-card-{id}")), title)
        .icon_el(date_mark(day, month, !upcoming))
        .description_el(description)
        .secondary(secondary)
        .on_click(move |_, cx| open_event(&st, &server, Some(&id), cx))
}

/// `EventHero`: the event that is happening now, with the way in.
pub fn event_hero(state: &Entity<AppState>, v: &Value, now: i64, cx: &App) -> Row {
    let s = state.read(cx);
    let id = js(v, "_id").unwrap_or_default().to_owned();
    let server = js(v, "server").unwrap_or_default().to_owned();
    let started = parse_ms(js(v, "started_at")).unwrap_or_else(|| starts_ms(v));
    let live_dot = div()
        .w(px(40.))
        .flex()
        .items_center()
        .justify_center()
        .child(div().size(px(10.)).rounded_full().bg(tok::success()));
    let description = meta()
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::success())
                .child(crate::ui::dir_text::says_line(crate::ui::tf(
                    "Started {0}",
                    &[crate::ui::arg(relative::starts_in(started, now))],
                ))),
        )
        .child(place_line(s, v))
        .child(div().text_color(tok::fg_muted()).child(count_line(v)));
    let st = state.clone();
    let mut r = row(
        SharedString::from(format!("event-hero-{id}")),
        js(v, "title").unwrap_or_default().to_owned(),
    )
    .icon_el(live_dot)
    .description_el(description)
    .on_click(move |_, cx| open_event(&st, &server, Some(&id), cx));
    if let Some(join) = join_button(state, v, cx) {
        r = r.secondary(join);
    }
    r
}

/// `SeatBar`: 6 high, round, the share filled (success, warning when full).
pub fn seat_bar(v: &Value) -> Option<AnyElement> {
    let seats = seat_state(v);
    seats.capacity?;
    let fill = if seats.full {
        tok::warning()
    } else {
        tok::success()
    };
    Some(
        div()
            .from_start()
            .w_full()
            .h(px(6.))
            .rounded_full()
            .bg(tok::bg_input())
            .overflow_hidden()
            .child(
                div()
                    .h_full()
                    .w(gpui::relative(seats.share))
                    .rounded_full()
                    .bg(fill),
            )
            .into_any_element(),
    )
}

// --------------------------------------------------------- server events

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Upcoming,
    Mine,
    Calendar,
    Past,
    Drafts,
}

enum Load<T> {
    Idle,
    Loading,
    Done(T),
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Confirm {
    Cancel,
    Series,
    Delete,
    DeleteSeries,
}

/// `EventsPage` (`/server/:server/events/:event?`).
pub struct EventsPage {
    state: Entity<AppState>,
    store: Entity<EventStore>,
    /// the server (and drafts flag) the list was asked for
    asked: Option<(String, bool)>,
    list: Load<()>,
    tab: Tab,
    past: Load<Vec<Value>>,
    focus: Option<String>,
    focused: Load<String>,
    sending: Option<String>,
    busy: bool,
    error: Option<String>,
    confirm: Option<Confirm>,
    copied: bool,
    deleted_note: Option<String>,
    calendar: Entity<super::calendar::EventCalendar>,
    find: Find,
    people: Option<Entity<super::event_side::EventPeople>>,
    share_panel: Option<Entity<super::event_side::EventShare>>,
    focus_handle: gpui::FocusHandle,
}

/// `PlaceFilter`
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Any,
    Voice,
    Text,
    External,
}

/// `EventFind`: the search and the place filter behind one button.
pub struct Find {
    pub open: bool,
    pub input: Entity<gpui_component::input::InputState>,
    pub place: Place,
}

impl Find {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let input = cx.new(|cx| {
            gpui_component::input::InputState::new(window, cx)
                .placeholder(t("Search events").into_owned())
        });
        Self {
            open: false,
            input,
            place: Place::Any,
        }
    }

    pub fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    /// `finding`
    pub fn active(&self, cx: &App) -> bool {
        !self.text(cx).trim().is_empty() || self.place != Place::Any
    }

    /// `eventMatches` as a closure.
    pub fn matcher(&self, cx: &App) -> std::rc::Rc<dyn Fn(&Value) -> bool> {
        let words: Vec<String> = self
            .text(cx)
            .to_lowercase()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let place = self.place;
        std::rc::Rc::new(move |v: &Value| event_matches(v, &words, place))
    }
}

/// `eventMatches`: the place, then every word in the title or description.
pub fn event_matches(v: &Value, words: &[String], place: Place) -> bool {
    let want = match place {
        Place::Any => None,
        Place::Voice => Some("Voice"),
        Place::Text => Some("Text"),
        Place::External => Some("External"),
    };
    if let Some(w) = want
        && place_type(v) != w
    {
        return false;
    }
    if words.is_empty() {
        return true;
    }
    let text = format!(
        "{} {}",
        js(v, "title").unwrap_or_default(),
        js(v, "description").unwrap_or_default()
    )
    .to_lowercase();
    words.iter().all(|w| text.contains(w))
}

/// `EventFind` button and its panel. `on_change` runs after a change.
pub fn find_button<V: 'static>(
    find: &Find,
    id: &'static str,
    this: WeakEntity<V>,
    get: fn(&mut V) -> &mut Find,
    cx: &App,
) -> AnyElement {
    let active = find.active(cx);
    let open = find.open;
    let t1 = this.clone();
    let button = div()
        .id(id)
        .relative()
        .flex_none()
        .size(px(32.))
        .rounded(px(8.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|d| d.bg(tok::nav_hover()))
        .on_click(move |_, window, cx| {
            let _ = t1.update(cx, |v, cx| {
                let f = get(v);
                f.open = !f.open;
                if f.open {
                    f.input.update(cx, |s, cx| s.focus(window, cx));
                }
                cx.notify();
            });
        })
        .child(kit::icon("magnifying-glass", 18., tok::fg_secondary()))
        // the "filter set" dot on the end side
        .when(active, |d| {
            let dot = div()
                .absolute()
                .top(px(5.))
                .size(px(7.))
                .rounded_full()
                .bg(tok::accent());
            d.child(if crate::ui::is_rtl() {
                dot.left(px(5.))
            } else {
                dot.right(px(5.))
            })
        });
    let panel = open.then(|| {
        let mut places = v_flex().gap(px(2.));
        for (place, label, icon) in [
            (Place::Any, t_ctx("event places", "All"), "squares-four"),
            (Place::Voice, t_ctx("event places", "Voice"), "speaker-high"),
            (Place::Text, t_ctx("event places", "Text"), "hash"),
            (Place::External, t_ctx("event places", "Elsewhere"), "globe"),
        ] {
            let selected = find.place == place;
            let this = this.clone();
            places = places.child(
                hrow()
                    .id(SharedString::from(format!("events-place-{label}")))
                    .h(px(36.))
                    .px(px(8.))
                    .gap(px(10.))
                    .items_center()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .text_size(px(14.))
                    .text_color(tok::fg_primary())
                    .when(selected, |d| d.bg(tok::nav_selected()))
                    .hover(|d| d.bg(tok::nav_hover()))
                    .on_click(move |_, _, cx| {
                        let _ = this.update(cx, |v, cx| {
                            get(v).place = place;
                            cx.notify();
                        });
                    })
                    .child(kit::icon(icon, 18., tok::fg_secondary()))
                    .child(div().flex_1().child(label.into_owned()))
                    .when(selected, |d| {
                        d.child(kit::icon("check", 16., tok::fg_primary()))
                    }),
            );
        }
        let t2 = this.clone();
        gpui::deferred(
            // `bottom-end`: under the 32 px button, end edges lined up
            gpui::anchored()
                .position_mode(gpui::AnchoredPositionMode::Local)
                .position(gpui::point(
                    px(if crate::ui::is_rtl() { 0. } else { 32. }),
                    px(32. + 5.),
                ))
                .anchor(if crate::ui::is_rtl() {
                    gpui::Anchor::TopLeft
                } else {
                    gpui::Anchor::TopRight
                })
                .snap_to_window_with_margin(px(8.))
                .child(
                    v_flex()
                        .id("events-filter")
                        .w(px(280.))
                        .p(px(6.))
                        .gap(px(4.))
                        .rounded(px(crate::ui::kit::shape::menu()))
                        .bg(tok::bg_raised())
                        .border_1()
                        .border_color(tok::popover_border())
                        .shadow(kit::popover_lift())
                        .occlude()
                        .on_mouse_down_out(move |_, _, cx| {
                            let _ = t2.update(cx, |v, cx| {
                                get(v).open = false;
                                cx.notify();
                            });
                        })
                        .child(
                            kit::search_box("events-search").child(
                                div().flex_1().child(
                                    gpui_component::input::Input::new(&find.input)
                                        .appearance(false)
                                        .cleanable(true),
                                ),
                            ),
                        )
                        .child(div().h(px(1.)).mx(px(4.)).bg(tok::border_subtle()))
                        .child(
                            div()
                                .px(px(8.))
                                .pt(px(4.))
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tok::fg_muted())
                                .child(t_ctx("scheduled events", "Where").into_owned()),
                        )
                        .child(places),
                ),
        )
        .with_priority(1)
    });
    div()
        .relative()
        .flex_none()
        .child(button)
        .children(panel)
        .into_any_element()
}

/// `NothingFound`
pub fn nothing_found() -> AnyElement {
    super::note(t("No event matches. Try other words or another place.").into_owned())
        .into_any_element()
}

impl EventsPage {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = shared_store(cx);
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        let calendar = cx.new(|cx| {
            super::calendar::EventCalendar::new(
                state.clone(),
                super::calendar::Source::Server(String::new()),
                cx,
            )
        });
        let find = Find::new(window, cx);
        cx.subscribe(
            &find.input,
            |_, _, _: &gpui_component::input::InputEvent, cx| cx.notify(),
        )
        .detach();
        // "starts in 5 minutes" stays right while the page is open
        cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(30))
                        .await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            },
        )
        .detach();
        Self {
            state,
            store,
            asked: None,
            list: Load::Idle,
            tab: Tab::Upcoming,
            past: Load::Idle,
            focus: None,
            focused: Load::Idle,
            sending: None,
            busy: false,
            error: None,
            confirm: None,
            copied: false,
            deleted_note: None,
            calendar,
            find,
            people: None,
            share_panel: None,
            focus_handle: cx.focus_handle(),
        }
    }

    /// The panels of the event on screen, made once per event.
    fn side_panels(&mut self, server: &str, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self
            .people
            .as_ref()
            .is_some_and(|p| p.read(cx).is_for(server, id))
        {
            let (st, sv, ev) = (self.state.clone(), server.to_owned(), id.to_owned());
            self.people =
                Some(cx.new(|cx| super::event_side::EventPeople::new(st, sv, ev, window, cx)));
        }
        if !self
            .share_panel
            .as_ref()
            .is_some_and(|p| p.read(cx).is_for(server, id))
        {
            let (st, sv, ev) = (self.state.clone(), server.to_owned(), id.to_owned());
            self.share_panel =
                Some(cx.new(|cx| super::event_side::EventShare::new(st, sv, ev, window, cx)));
        }
    }

    /// `onKey`: N plans a new event from the list; on an event's page G, M
    /// and X answer Going, Maybe and Can't go. Plain keys only.
    fn on_key(&mut self, ev: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = &ev.keystroke.modifiers;
        if m.control || m.alt || m.shift || m.platform || m.function || ev.is_held {
            return;
        }
        // a letter typed in a field is a letter: only the page itself takes them
        if !self.focus_handle.is_focused(window) {
            return;
        }
        let Route::ServerEvents { server, event } =
            crate::ui::tabs::route_for(cx.entity_id(), self.state.read(cx))
        else {
            return;
        };
        match (ev.keystroke.key.as_str(), event) {
            ("n", None) if can_manage_events(self.state.read(cx), &server) => {
                crate::ui::modals::events::open_server_event_editor(
                    window,
                    cx,
                    &self.state,
                    &server,
                    None,
                );
            }
            (key @ ("g" | "m" | "x"), Some(id)) => {
                let Some(v) = self.store.read(cx).get(&id).cloned() else {
                    return;
                };
                if !is_upcoming(&v) {
                    return;
                }
                let answer = match key {
                    "g" => "Going",
                    "m" => "Maybe",
                    _ => "NotGoing",
                };
                self.answer(&server, &id, answer, cx);
            }
            _ => {}
        }
    }

    pub fn set_tab_name(&mut self, name: &str, cx: &mut Context<Self>) {
        self.tab = match name {
            "mine" => Tab::Mine,
            "calendar" => Tab::Calendar,
            "past" => Tab::Past,
            "drafts" => Tab::Drafts,
            _ => Tab::Upcoming,
        };
        cx.notify();
    }

    /// Loads the list when the server changes, and the focused event.
    fn ensure(&mut self, server: &str, focus: Option<String>, cx: &mut Context<Self>) {
        let drafts = can_manage_events(self.state.read(cx), server);
        let key = (server.to_owned(), drafts);
        if self.asked.as_ref() != Some(&key) {
            // another server: back to Upcoming (the first one keeps a tab
            // chosen before the page was drawn)
            if self.asked.as_ref().is_some_and(|a| a.0 != key.0) {
                self.tab = Tab::Upcoming;
                self.past = Load::Idle;
            }
            self.asked = Some(key);
            self.load_list(cx);
        }
        if self.focus != focus {
            self.focus = focus.clone();
            self.confirm = None;
            self.error = None;
            self.copied = false;
            self.focused = Load::Idle;
            if let Some(id) = focus {
                self.load_one(server.to_owned(), id, cx);
            }
        }
        if self.tab == Tab::Past && matches!(self.past, Load::Idle) {
            self.load_past(server.to_owned(), cx);
        }
    }

    fn load_list(&mut self, cx: &mut Context<Self>) {
        let Some((server, drafts)) = self.asked.clone() else {
            return;
        };
        self.list = Load::Loading;
        let sv = server.clone();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.server_events(&sv, drafts).await },
            move |this: &mut Self, r, cx| {
                match r {
                    Ok(list) => {
                        this.store.update(cx, |s, cx| {
                            s.apply_server_list(&server, &list, drafts);
                            cx.notify();
                        });
                        this.list = Load::Done(());
                    }
                    Err(e) => this.list = Load::Failed(e),
                }
                cx.notify();
            },
        );
    }

    fn load_past(&mut self, server: String, cx: &mut Context<Self>) {
        self.past = Load::Loading;
        let to = Utc::now();
        let from = to - chrono::Duration::days(92);
        let (from, to) = (
            from.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            to.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        );
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.server_events_between(&server, &from, &to).await },
            move |this: &mut Self, r, cx| {
                this.past = match r {
                    Ok(list) => {
                        this.store.update(cx, |s, _| {
                            s.apply_range(&list);
                        });
                        let mut events: Vec<Value> = list
                            .get("events")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                            .filter(|e| matches!(status(e), "Completed" | "Cancelled"))
                            .cloned()
                            .collect();
                        events.sort_by_key(|e| std::cmp::Reverse(starts_ms(e)));
                        Load::Done(events)
                    }
                    Err(e) => Load::Failed(e),
                };
                cx.notify();
            },
        );
    }

    fn load_one(&mut self, server: String, id: String, cx: &mut Context<Self>) {
        self.focused = Load::Loading;
        let (sv, ev) = (server.clone(), id.clone());
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.server_event(&sv, &ev).await },
            move |this: &mut Self, r, cx| {
                match r {
                    Ok(v) => {
                        this.store.update(cx, |s, cx| {
                            s.put_response(&v);
                            cx.notify();
                        });
                        this.focused = Load::Done(id);
                    }
                    Err(e) => this.focused = Load::Failed(e),
                }
                cx.notify();
            },
        );
    }

    /// An organiser or answer action on the open event; the answer (an
    /// event, or `{ event, rsvp, … }`) goes into the store.
    fn act(
        &mut self,
        server: &str,
        event: &str,
        action: EventAction,
        then: Option<AfterAct>,
        cx: &mut Context<Self>,
    ) {
        let (server, event) = (server.to_owned(), event.to_owned());
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.event_action(&server, &event, &action).await },
            move |this: &mut Self, r, cx| {
                this.busy = false;
                this.sending = None;
                match r {
                    Ok(v) => {
                        this.store.update(cx, |s, cx| {
                            if v.get("event").is_some() {
                                s.put_response(&v);
                            } else if v.get("_id").is_some() {
                                s.put(v.clone(), None, None);
                            }
                            cx.notify();
                        });
                        if let Some(then) = then {
                            then(this, &v, cx);
                        }
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// (lane features, debug builds) the same as pressing an answer button
    pub fn dev_answer(&mut self, server: &str, event: &str, answer: &str, cx: &mut Context<Self>) {
        let next = match answer {
            "Going" => "Going",
            "Maybe" => "Maybe",
            "NotGoing" => "NotGoing",
            _ => return,
        };
        self.answer(server, event, next, cx);
    }

    fn answer(&mut self, server: &str, event: &str, next: &'static str, cx: &mut Context<Self>) {
        if self.sending.is_some() {
            return;
        }
        let mine = self
            .store
            .read(cx)
            .answer_of(event)
            .map(|r| r.answer.clone());
        self.sending = Some(next.to_owned());
        let (server, event) = (server.to_owned(), event.to_owned());
        let (sv, ev) = (server.clone(), event.clone());
        if mine.as_deref() == Some(next) {
            // pressing your answer again takes it back
            let after: AfterAct = Box::new(move |this: &mut Self, _, cx| {
                this.store.update(cx, |s, _| {
                    s.answers.remove(&event);
                });
                this.load_one(server, event, cx);
            });
            self.act(&sv, &ev, EventAction::Unanswer, Some(after), cx);
        } else {
            self.act(&sv, &ev, EventAction::Answer(next.to_owned()), None, cx);
        }
    }

    /// `share`: an organiser shares the short link (made the first time);
    /// anyone else the event's address in the app.
    fn share(&mut self, server: &str, event: &str, cx: &mut Context<Self>) {
        let Some(v) = self.store.read(cx).get(event).cloned() else {
            return;
        };
        let organiser = self
            .store
            .read(cx)
            .is_organiser(event)
            .unwrap_or_else(|| can_manage_events(self.state.read(cx), server));
        if v.get("link").is_none_or(Value::is_null) && organiser && status(&v) != "Draft" {
            let then: AfterAct = Box::new(|this, _, cx| this.copy_link(cx));
            self.act(
                server,
                event,
                EventAction::SetLink(json!({})),
                Some(then),
                cx,
            );
            return;
        }
        self.focus_copy(event, cx);
    }

    fn copy_link(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.focus.clone() {
            self.focus_copy(&id, cx);
        }
    }

    fn focus_copy(&mut self, event: &str, cx: &mut Context<Self>) {
        let Some(v) = self.store.read(cx).get(event).cloned() else {
            return;
        };
        let url = super::event_side::link_of_event(self.state.read(cx), &v);
        cx.write_to_clipboard(ClipboardItem::new_string(url));
        self.copied = true;
        cx.notify();
        cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(2))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.copied = false;
                    cx.notify();
                });
            },
        )
        .detach();
    }

    fn render_list(&mut self, server: &str, now: i64, cx: &mut Context<Self>) -> AnyElement {
        let st = self.state.clone();
        let found = self.find.matcher(cx);
        let finding = self.find.active(cx);
        let store = self.store.read(cx);
        let s = st.read(cx);
        let manage = can_manage_events(s, server);
        let events = store.for_server(server);
        let live_all = events.iter().any(|e| status(e) == "Active");
        let live: Vec<&Value> = events
            .iter()
            .filter(|e| status(e) == "Active" && found(e))
            .collect();
        let mine: Vec<&Value> = events
            .iter()
            .filter(|e| {
                store
                    .answer_of(js(e, "_id").unwrap_or_default())
                    .is_some_and(|a| a.answer != "NotGoing")
            })
            .collect();
        let shown: Vec<&Value> = match self.tab {
            Tab::Mine => mine,
            _ => events.iter().filter(|e| status(e) == "Scheduled").collect(),
        }
        .into_iter()
        .filter(|e| found(e))
        .collect();
        let p = crate::ui::colors(cx);

        match (&self.list, self.tab) {
            (Load::Failed(e), _) => {
                let this = cx.entity().downgrade();
                return super::problem_box()
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .child(t("The events could not be loaded.").into_owned()),
                    )
                    .child(div().child(e.clone()))
                    .child(
                        parts::button(
                            &p,
                            "events-retry",
                            t("Try again").into_owned(),
                            Variant::Tonal,
                        )
                        .on_click(move |_, _, cx| {
                            let _ = this.update(cx, |v, cx| v.load_list(cx));
                        }),
                    )
                    .into_any_element();
            }
            (Load::Loading | Load::Idle, _)
                if !store.loaded.get(server).copied().unwrap_or(false) =>
            {
                return super::skeletons();
            }
            _ => {}
        }

        let mut col = v_flex().w_full().flex_grow(1.).gap(px(24.));
        if let Some(note) = &self.deleted_note {
            col = col.child(super::note(note.clone()));
        }
        match self.tab {
            Tab::Past => {
                let body = match &self.past {
                    Load::Idle | Load::Loading => super::skeletons(),
                    Load::Failed(e) => super::problem_box()
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .child(t("The events could not be loaded.").into_owned()),
                        )
                        .child(div().child(e.clone()))
                        .into_any_element(),
                    Load::Done(list) if list.iter().any(|e| found(e)) => {
                        let rows: Vec<Row> = list
                            .iter()
                            .filter(|e| found(e))
                            .map(|e| {
                                let cur = store.get(js(e, "_id").unwrap_or_default()).unwrap_or(e);
                                event_card(&st, store, cur, now, false, cx)
                            })
                            .collect();
                        untitled().rows(rows).render(&p)
                    }
                    Load::Done(list) if !list.is_empty() => nothing_found(),
                    Load::Done(_) => kit::centered(kit::empty_state(
                        Art::Communities,
                        t("Nothing in the last three months").into_owned(),
                        Some(
                            t("Events that are over or were called off show up here.").into_owned(),
                        ),
                        None,
                    ))
                    .into_any_element(),
                };
                col = col.child(body);
            }
            Tab::Drafts => {
                let drafts = store.drafts_for_server(server);
                if drafts.is_empty() {
                    col = col.child(kit::centered(kit::empty_state(
                        Art::Communities,
                        t("No drafts").into_owned(),
                        Some(t("Save an event as a draft to finish it later. Only organisers see drafts.").into_owned()),
                        None,
                    )));
                } else {
                    let rows: Vec<Row> = drafts
                        .iter()
                        .map(|e| event_card(&st, store, e, now, false, cx))
                        .collect();
                    col = col.child(untitled().rows(rows).render(&p));
                }
            }
            Tab::Calendar => {}
            Tab::Upcoming | Tab::Mine => {
                if self.tab == Tab::Upcoming && !live.is_empty() {
                    let rows: Vec<Row> = live.iter().map(|e| event_hero(&st, e, now, cx)).collect();
                    col = col.child(
                        section(t("Happening now").into_owned())
                            .rows(rows)
                            .render(&p),
                    );
                }
                let all_servers = |p: &crate::theme::Palette| {
                    let st = st.clone();
                    parts::button(
                        p,
                        "events-all-servers",
                        t("In all my servers").into_owned(),
                        Variant::Text,
                    )
                    .on_click(move |_, _, cx| {
                        st.update(cx, |s, cx| s.navigate(Route::MyEvents, cx))
                    })
                };
                if !shown.is_empty() {
                    let title = if self.tab == Tab::Mine {
                        t("My events")
                    } else {
                        t("Upcoming")
                    };
                    let rows: Vec<Row> = shown
                        .iter()
                        .map(|e| event_card(&st, store, e, now, false, cx))
                        .collect();
                    let mut sec = section(title.into_owned()).rows(rows);
                    if self.tab == Tab::Mine {
                        sec = sec.aside(all_servers(&p));
                    }
                    col = col.child(sec.render(&p));
                } else if finding {
                    if self.tab == Tab::Mine || live.is_empty() {
                        col = col.child(nothing_found());
                    }
                } else if self.tab == Tab::Mine {
                    col = col.child(kit::centered(kit::empty_state(
                        Art::Communities,
                        t("You have not answered any event here").into_owned(),
                        Some(t("Events you answer Going or Maybe to are kept here.").into_owned()),
                        Some(all_servers(&p).into_any_element()),
                    )));
                } else if !live_all {
                    let description = if manage {
                        t(
                            "Plan a game night, a tournament or a meetup. Members answer once and keep their place.",
                        )
                    } else {
                        t("When the organisers plan something, it shows up here.")
                    };
                    let action = manage.then(|| {
                        let st = st.clone();
                        let sv = server.to_owned();
                        parts::button(
                            &p,
                            "events-new",
                            t("New event").into_owned(),
                            Variant::Filled,
                        )
                        .on_click(move |_, window, cx| {
                            crate::ui::modals::events::open_server_event_editor(
                                window, cx, &st, &sv, None,
                            );
                        })
                        .into_any_element()
                    });
                    col = col.child(kit::centered(kit::empty_state(
                        Art::Communities,
                        t("No events planned yet").into_owned(),
                        Some(description.into_owned()),
                        action,
                    )));
                }
            }
        }
        col.into_any_element()
    }

    fn render_answer(&mut self, server: &str, v: &Value, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let id = js(v, "_id").unwrap_or_default().to_owned();
        let mine = self.store.read(cx).answer_of(&id).cloned();
        let seats = seat_state(v);
        let seated = mine
            .as_ref()
            .is_some_and(|m| m.answer == "Going" && !m.waiting);
        let waiting = mine
            .as_ref()
            .is_some_and(|m| m.answer == "Going" && m.waiting);
        let no_seat = seats.full && !seated;
        let can_wait = v.get("waitlist").and_then(Value::as_bool) != Some(false);
        let question = if waiting {
            match mine.as_ref().and_then(|m| m.position) {
                Some(n) => crate::ui::tf("You are number {0} on the waiting list", &[n.into()]),
                None => t("You are on the waiting list").into_owned(),
            }
        } else if no_seat {
            t("All seats are taken").into_owned()
        } else {
            t("Will you come?").into_owned()
        };
        let this = cx.entity().downgrade();
        let choice = |key: &'static str, label: String, icon: Option<L>, disabled: bool| {
            let chosen = mine.as_ref().is_some_and(|m| m.answer == key);
            let this = this.clone();
            let (sv, ev) = (server.to_owned(), id.clone());
            let b = match icon {
                Some(i) => parts::icon_button(
                    &p,
                    SharedString::from(format!("event-answer-{key}")),
                    i,
                    label,
                    if chosen {
                        Variant::Filled
                    } else {
                        Variant::Tonal
                    },
                ),
                None => parts::button(
                    &p,
                    SharedString::from(format!("event-answer-{key}")),
                    label,
                    if chosen {
                        Variant::Filled
                    } else {
                        Variant::Tonal
                    },
                ),
            };
            b.flex_1()
                .min_w_0()
                .when(disabled, |d| d.opacity(0.5))
                .when(!disabled, |d| {
                    d.on_click(move |_, _, cx| {
                        let _ = this.update(cx, |v, cx| v.answer(&sv, &ev, key, cx));
                    })
                })
        };
        let going_label = if waiting {
            t("On the waiting list").into_owned()
        } else if no_seat && can_wait {
            t("Join the waiting list").into_owned()
        } else {
            t_ctx("event answer", "Going").into_owned()
        };
        let line: Option<(String, Hsla)> = if seated && seats.capacity.is_some() {
            Some((
                t("You have a seat. Change your answer any time.").into_owned(),
                tok::success(),
            ))
        } else if waiting {
            Some((
                t("The seat becomes yours by itself when one is free.").into_owned(),
                tok::warning(),
            ))
        } else if no_seat && can_wait {
            Some((
                crate::ui::tf(
                    "{0, plural, =0 {Nobody is waiting yet. Seats go to whoever came first.} one {# person is waiting before you. Seats go to whoever came first.} other {# people are waiting before you. Seats go to whoever came first.}}",
                    &[seats.waiting.into()],
                ),
                tok::fg_secondary(),
            ))
        } else if no_seat {
            Some((
                t("This event has no waiting list.").into_owned(),
                tok::fg_secondary(),
            ))
        } else if let (Some(c), None) = (seats.capacity, &mine) {
            Some((
                crate::ui::tf(
                    "{0} of {1} seats are free.",
                    &[seats.left.unwrap_or(0).into(), c.into()],
                ),
                tok::fg_secondary(),
            ))
        } else if mine.is_some() {
            Some((
                t("Change your answer any time.").into_owned(),
                tok::fg_secondary(),
            ))
        } else {
            None
        };
        v_flex()
            .w_full()
            .gap(px(12.))
            .child(
                kit::start(div())
                    .text_size(px(15.))
                    .line_height(px(24.))
                    .font_weight(FontWeight(650.))
                    .text_color(tok::header_primary())
                    .child(question),
            )
            .child(
                hrow()
                    .w_full()
                    .gap(px(8.))
                    .child(choice(
                        "Going",
                        going_label,
                        seated.then_some(L::Ticket),
                        no_seat && !waiting && !can_wait,
                    ))
                    .child(choice(
                        "Maybe",
                        t_ctx("event answer", "Maybe").into_owned(),
                        None,
                        false,
                    ))
                    .child(choice(
                        "NotGoing",
                        t_ctx("event answer", "Can't go").into_owned(),
                        None,
                        false,
                    )),
            )
            .when_some(line, |d, (text, color)| {
                d.child(
                    kit::start(div())
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .text_color(color)
                        .child(text),
                )
            })
            .into_any_element()
    }

    fn render_detail(
        &mut self,
        server: &str,
        v: &Value,
        now: i64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = crate::ui::colors(cx);
        let st = self.state.clone();
        let id = js(v, "_id").unwrap_or_default().to_owned();
        let phase = event_phase(v, now);
        let upcoming = is_upcoming(v);
        let draft = status(v) == "Draft";
        let repeating = v.get("repeat").is_some_and(|r| !r.is_null());
        let organiser = self
            .store
            .read(cx)
            .organiser
            .get(&id)
            .copied()
            .unwrap_or(false)
            || can_manage_events(st.read(cx), server);
        let this = cx.entity().downgrade();

        // the top: state, the title, and the way in while it runs
        let state_word = if phase == Phase::Live {
            Some(t("Happening now"))
        } else if draft {
            Some(t("Draft: only organisers see it"))
        } else if status(v) == "Cancelled" {
            Some(t_ctx("scheduled events", "Cancelled"))
        } else if !upcoming {
            Some(t("This event is over"))
        } else {
            None
        };
        let heading = v_flex()
            .items_on_start()
            .gap(px(8.))
            .when_some(state_word, |d, w| {
                d.child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if phase == Phase::Live {
                            tok::success()
                        } else {
                            tok::fg_secondary()
                        })
                        .child(w.into_owned()),
                )
            })
            .child(
                kit::auto_dir(js(v, "title").unwrap_or_default())
                    .text_size(px(22.))
                    .line_height(px(32.))
                    .font_weight(FontWeight::BOLD)
                    // auto_dir already holds the title: a second child drew it twice
                    .text_color(tok::header_primary()),
            )
            .when(phase == Phase::Live, |d| {
                d.children(join_button(&st, v, cx))
            });

        // When and where
        let s = st.read(cx);
        let when_title = if phase == Phase::Live {
            let started = parse_ms(js(v, "started_at")).unwrap_or_else(|| starts_ms(v));
            crate::ui::tf(
                "Started {0}",
                &[crate::ui::arg(relative::starts_in(started, now))],
            )
        } else {
            event_when(v)
        };
        let place_kind = match place_type(v) {
            "Voice" => t("Voice channel"),
            "Text" => t("Text channel"),
            _ => t("Outside the server"),
        };
        let place_name = match place_channel(v) {
            Some(c) => {
                let n = crate::ui::chat::channel_name(s, c);
                if !n.is_empty() {
                    n
                } else if place_type(v) == "Text" {
                    t("A text channel").into_owned()
                } else {
                    t("A voice channel").into_owned()
                }
            }
            None => v
                .get("place")
                .and_then(|p| js(p, "location"))
                .unwrap_or_default()
                .to_owned(),
        };
        let place_icon = match place_type(v) {
            "Voice" => L::Volume2,
            "Text" => L::Hash,
            _ if place_link(v).is_some() => L::Link,
            _ => L::Globe,
        };
        let mut when_rows = vec![
            row("event-when", when_title).icon(L::Calendar),
            row("event-where", place_name)
                .icon(place_icon)
                .description(place_kind.into_owned()),
        ];
        if let Some(rep) = js(v, "repeat") {
            let words = match rep {
                "Daily" => t("Every day"),
                "Weekly" => t("Every week"),
                "EveryTwoWeeks" => t("Every 2 weeks"),
                _ => t("Every month"),
            };
            when_rows.push(row("event-repeat", words.into_owned()).icon(L::RefreshCw));
        }
        let vis = js(v, "visibility").unwrap_or("Place");
        when_rows.push(
            row(
                "event-visibility",
                match vis {
                    "Invited" => t("Only the invited people see it"),
                    "Roles" => t("Only some roles see it"),
                    _ => t("Everyone who sees its place sees it"),
                }
                .into_owned(),
            )
            .icon(if vis == "Place" { L::Eye } else { L::Lock }),
        );
        let mut organisers: Vec<String> =
            std::iter::once(js(v, "creator").unwrap_or_default().to_owned())
                .chain(
                    v.get("co_organisers")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(|x| x.as_str().map(str::to_owned)),
                )
                .filter(|u| s.store.users.contains_key(u))
                .map(|u| crate::ui::people::name_in(&s.store, &u, Some(server)))
                .collect();
        organisers.dedup();
        if !organisers.is_empty() {
            when_rows.push(
                row("event-organisers", organisers.join(", "))
                    .icon(L::Users)
                    .description(t("Organisers").into_owned()),
            );
        }
        let mut main = v_flex().flex_1().min_w_0().gap(px(24.)).child(
            section(t("When and where").into_owned())
                .rows(when_rows)
                .render(&p),
        );

        if let Some(desc) = js(v, "description").filter(|d| !d.trim().is_empty()) {
            let doc = zrzur_markdown::parse(desc);
            let ctx = crate::ui::markdown::Ctx {
                store: &s.store,
                server: Some(server),
                p: &p,
                key: &id,
            };
            let body = div()
                .p(px(16.))
                .text_size(px(14.))
                .line_height(px(22.))
                .child(crate::ui::markdown::render(&ctx, &doc));
            main = main.child(
                section(t("About this event").into_owned())
                    .child(body)
                    .render(&p),
            );
        }
        if upcoming {
            let answer = self.render_answer(server, v, cx);
            main = main.child(
                section(t("Your answer").into_owned())
                    .child(div().p(px(16.)).child(answer))
                    .render(&p),
            );
        }
        if !draft {
            let this2 = this.clone();
            let (sv, ev) = (server.to_owned(), id.clone());
            let copy = row(
                "event-share",
                if self.copied {
                    t("Link copied")
                } else {
                    t("Copy link")
                }
                .into_owned(),
            )
            .icon(L::Share2)
            .on_click(move |_, cx| {
                let _ = this2.update(cx, |v, cx| v.share(&sv, &ev, cx));
            });
            let mut you = vec![copy];
            if upcoming {
                let (st2, v2) = (st.clone(), v.clone());
                you.push(
                    row("event-ics", t("Add to my calendar").into_owned())
                        .icon(L::Calendar)
                        .description(t("Saves a file your calendar app opens.").into_owned())
                        .on_click(move |_, cx| {
                            let s = st2.read(cx);
                            let place = place_words(s, &v2);
                            let url = super::event_side::link_of_event(s, &v2);
                            super::event_side::save_ics(&v2, place, url, cx);
                        }),
                );
            }
            let mine = self.store.read(cx).answer_of(&id).cloned();
            if upcoming && mine.as_ref().is_some_and(|m| m.answer != "NotGoing") {
                let muted = mine.as_ref().is_some_and(|m| m.muted);
                let this3 = this.clone();
                let (sv, ev) = (server.to_owned(), id.clone());
                you.push(
                    row("event-mute", t("Reminders for this event").into_owned())
                        .icon(if muted { L::BellOff } else { L::Bell })
                        .description(t("The organisers choose when they come.").into_owned())
                        .control(parts::toggle(
                            &p,
                            "event-mute-toggle",
                            !muted,
                            move |on, _, cx| {
                                let _ = this3.update(cx, |v, cx| {
                                    v.act(&sv, &ev, EventAction::Notices { muted: !on }, None, cx)
                                });
                            },
                        )),
                );
            }
            main = main.child(section(t("For you").into_owned()).rows(you).render(&p));
        }
        if organiser {
            let mut tools: Vec<Row> = vec![];
            let action = |row_id: &'static str,
                          icon: L,
                          title: String,
                          desc: Option<String>,
                          todo: EventAction| {
                let this = this.clone();
                let (sv, ev) = (server.to_owned(), id.clone());
                let mut r = row(row_id, title).icon(icon).on_click(move |_, cx| {
                    let todo = todo.clone();
                    let _ = this.update(cx, |v, cx| v.act(&sv, &ev, todo, None, cx));
                });
                if let Some(d) = desc {
                    r = r.description(d);
                }
                r
            };
            if draft {
                tools.push(action(
                    "event-publish",
                    L::Send,
                    t_ctx("scheduled events", "Publish").into_owned(),
                    Some(t("Members who may see it get it in their list.").into_owned()),
                    EventAction::Publish,
                ));
            }
            if upcoming || draft {
                let (st2, sv, v2) = (st.clone(), server.to_owned(), v.clone());
                tools.push(
                    row("event-edit", t_ctx("scheduled events", "Edit").into_owned())
                        .icon(L::Pencil)
                        .description(t("Title, time, place, seats and who sees it.").into_owned())
                        .on_click(move |window, cx| {
                            crate::ui::modals::events::open_server_event_editor(
                                window,
                                cx,
                                &st2,
                                &sv,
                                Some(v2.clone()),
                            );
                        }),
                );
            }
            if status(v) == "Scheduled" {
                tools.push(action(
                    "event-start",
                    L::Play,
                    t("Start now").into_owned(),
                    Some(t("Starts it before its time; people are told.").into_owned()),
                    EventAction::Start,
                ));
            }
            if status(v) == "Active" {
                tools.push(action(
                    "event-end",
                    L::Square,
                    t_ctx("scheduled events", "End now").into_owned(),
                    None,
                    EventAction::End,
                ));
            }
            {
                let this = this.clone();
                let (sv, ev) = (server.to_owned(), id.clone());
                let st2 = st.clone();
                tools.push(
                    row("event-copy", t("Copy as a draft").into_owned())
                        .icon(L::Copy)
                        .description(
                            t("A new draft with the same details, to change.").into_owned(),
                        )
                        .on_click(move |_, cx| {
                            let sv2 = sv.clone();
                            let st2 = st2.clone();
                            let after: AfterAct = Box::new(move |_, v, cx| {
                                if let Some(new) = js(v, "_id") {
                                    open_event(&st2, &sv2, Some(new), cx);
                                }
                            });
                            let _ = this.update(cx, |v, cx| {
                                v.act(&sv, &ev, EventAction::Copy, Some(after), cx)
                            });
                        }),
                );
            }
            main = main.child(
                section(t("Organiser tools").into_owned())
                    .rows(tools)
                    .render(&p),
            );

            // Cancel or delete
            let pick = |c: Confirm| {
                let this = this.clone();
                move |_: &mut Window, cx: &mut App| {
                    let _ = this.update(cx, |v, cx| {
                        v.confirm = Some(c);
                        cx.notify();
                    });
                }
            };
            let mut danger: Vec<Row> = vec![];
            if upcoming {
                danger.push(
                    row(
                        "event-cancel",
                        if repeating {
                            t("Cancel this time")
                        } else {
                            t("Cancel event")
                        }
                        .into_owned(),
                    )
                    .icon(L::Ban)
                    .description(
                        if repeating {
                            t("The next one stays scheduled.")
                        } else {
                            t("It stays in the list, marked as cancelled.")
                        }
                        .into_owned(),
                    )
                    .on_click(pick(Confirm::Cancel)),
                );
                if repeating {
                    danger.push(
                        row(
                            "event-cancel-series",
                            t("Cancel the whole series").into_owned(),
                        )
                        .icon(L::RefreshCw)
                        .on_click(pick(Confirm::Series)),
                    );
                }
            }
            danger.push(
                row(
                    "event-delete",
                    if repeating && upcoming {
                        t("Delete this time")
                    } else {
                        t_ctx("scheduled events", "Delete")
                    }
                    .into_owned(),
                )
                .icon(L::Trash)
                .danger(true)
                .description(t("Gone for good, with its answers.").into_owned())
                .on_click(pick(Confirm::Delete)),
            );
            if repeating && upcoming {
                danger.push(
                    row(
                        "event-delete-series",
                        t("Delete the whole series").into_owned(),
                    )
                    .icon(L::Trash)
                    .danger(true)
                    .on_click(pick(Confirm::DeleteSeries)),
                );
            }
            let mut sec = section(t("Cancel or delete").into_owned()).rows(danger);
            if let Some(c) = self.confirm {
                sec = sec.child(self.render_confirm(c, server, &id, repeating, upcoming, cx));
            }
            main = main.child(sec.render(&p));
        }
        if organiser
            && (upcoming || draft)
            && let Some(share) = self.share_panel.clone()
        {
            main = main.child(share);
        }
        if let Some(e) = &self.error {
            main = main.child(
                div()
                    .p(px(12.))
                    .rounded(px(crate::ui::kit::shape::card()))
                    .bg(tok::box_bg())
                    .border_1()
                    .border_color(tok::card_border())
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .child(e.clone()),
            );
        }

        // the side: seats
        let seats = seat_state(v);
        let people = self.people.clone();
        let seats_panel = seats.capacity.map(|cap| {
            let big = hrow()
                .items_end()
                .gap(px(4.))
                .child(div().text_size(px(22.)).line_height(px(32.)).font_weight(FontWeight::BOLD).text_color(tok::header_primary()).child(seats.going.to_string()))
                .child(
                    div()
                        .text_size(px(14.))
                        .line_height(px(28.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(tok::fg_secondary())
                        .child(crate::ui::dir_text::says_line(crate::ui::tf("of {0}", &[cap.into()]))),
                );
            let note = if v.get("over_capacity").and_then(Value::as_bool) == Some(true) {
                t("Over its limit: an organiser seated more people than there are seats.").into_owned()
            } else if seats.full {
                crate::ui::tf("{0, plural, =0 {Full} one {Full · # on the waiting list} other {Full · # on the waiting list}}", &[seats.waiting.into()])
            } else {
                crate::ui::tf("{0, plural, one {# seat left} other {# seats left}}", &[seats.left.unwrap_or(0).into()])
            };
            section(t_ctx("scheduled events", "Seats").into_owned())
                .child(v_flex().p(px(16.)).gap(px(8.)).child(big).children(seat_bar(v)).child(super::note(note)))
                .render(&p)
        });
        let side = Some(
            v_flex()
                .w(px(320.))
                .flex_none()
                .gap(px(24.))
                .children(seats_panel)
                .children(people),
        );
        // `EventCover`: only when the organiser chose one
        let cover = v.get("cover").is_some_and(|c| !c.is_null()).then(|| {
            div()
                .w_full()
                .h(px(240.))
                .rounded(px(16.))
                .overflow_hidden()
                .child(super::event_side::event_cover(st.read(cx), v, 16.))
        });

        v_flex()
            .w_full()
            .gap(px(24.))
            .children(cover)
            .child(heading)
            .child(
                hrow()
                    .w_full()
                    .items_start()
                    .gap(px(24.))
                    .child(main)
                    .children(side),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_confirm(
        &self,
        c: Confirm,
        server: &str,
        id: &str,
        repeating: bool,
        upcoming: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = crate::ui::colors(cx);
        let this = cx.entity().downgrade();
        let question = match c {
            Confirm::Cancel if repeating => {
                t("Cancel this time only? The next one stays scheduled.")
            }
            Confirm::Cancel => t("Cancel this event? The people who answered see that it is off."),
            Confirm::Series => t(
                "Cancel this one and every one after it? Nothing more of this series is scheduled.",
            ),
            Confirm::DeleteSeries => t(
                "Delete this one and every one after it for good? Nothing more of this series is scheduled.",
            ),
            Confirm::Delete if repeating && upcoming => {
                t("Delete this time and its answers for good? The next one stays scheduled.")
            }
            Confirm::Delete => t("Delete this event and its answers for good?"),
        };
        let label = match c {
            Confirm::Delete if repeating && upcoming => t("Delete this time"),
            Confirm::Delete => t_ctx("scheduled events", "Delete"),
            Confirm::Series => t("Cancel the whole series"),
            Confirm::Cancel if repeating => t("Cancel this time"),
            Confirm::Cancel => t("Cancel event"),
            Confirm::DeleteSeries => t("Delete the whole series"),
        };
        let (sv, ev) = (server.to_owned(), id.to_owned());
        let this2 = this.clone();
        let go = parts::button(&p, "event-confirm", label.into_owned(), Variant::Danger).on_click(
            move |_, _, cx| {
                let (sv, ev) = (sv.clone(), ev.clone());
                let _ = this.update(cx, |v, cx| {
                    v.confirm = None;
                    match c {
                        Confirm::Cancel => {
                            v.act(&sv, &ev, EventAction::Cancel { series: false }, None, cx)
                        }
                        Confirm::Series => {
                            v.act(&sv, &ev, EventAction::Cancel { series: true }, None, cx)
                        }
                        Confirm::Delete | Confirm::DeleteSeries => {
                            let series = c == Confirm::DeleteSeries;
                            let (sv2, ev2) = (sv.clone(), ev.clone());
                            let after: AfterAct = Box::new(move |this: &mut Self, _, cx| {
                                this.store.update(cx, |s, cx| {
                                    s.events.remove(&ev2);
                                    cx.notify();
                                });
                                this.on_deleted(&sv2, &ev2, series, cx);
                            });
                            v.act(&sv, &ev, EventAction::Delete { series }, Some(after), cx);
                        }
                    }
                });
            },
        );
        let keep = parts::button(
            &p,
            "event-keep",
            t_ctx("scheduled events", "Keep it").into_owned(),
            Variant::Tonal,
        )
        .on_click(move |_, _, cx| {
            let _ = this2.update(cx, |v, cx| {
                v.confirm = None;
                cx.notify();
            });
        });
        v_flex()
            .p(px(16.))
            .gap(px(8.))
            .child(
                div()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .child(question.into_owned()),
            )
            .child(hrow().flex_wrap().gap(px(8.)).child(go).child(keep))
            .into_any_element()
    }

    /// After "Delete this time" the next occurrence takes the card's place:
    /// a short line says what happened, for a few seconds.
    fn on_deleted(&mut self, server: &str, id: &str, series: bool, cx: &mut Context<Self>) {
        open_event(&self.state, server, None, cx);
        if series {
            self.deleted_note = None;
            return;
        }
        let following = self
            .store
            .read(cx)
            .for_server(server)
            .into_iter()
            .find(|e| js(e, "previous") == Some(id));
        self.deleted_note = Some(match following {
            Some(next) => zrzur_i18n::t_args(
                "Deleted. The next one is on {date}.",
                &[("date", crate::ui::arg(event_when(&next)))],
            ),
            None => t("Deleted.").into_owned(),
        });
        self.load_list(cx);
        cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(6))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.deleted_note = None;
                    cx.notify();
                });
            },
        )
        .detach();
    }
}

type AfterAct = Box<dyn FnOnce(&mut EventsPage, &Value, &mut Context<EventsPage>) + 'static>;

impl Render for EventsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Route::ServerEvents { server, event } =
            crate::ui::tabs::route_for(cx.entity_id(), self.state.read(cx))
        else {
            return div().into_any_element();
        };
        let p = crate::ui::colors(cx);
        let s = self.state.read(cx);
        let events_word = t_ctx("scheduled events", "Events").into_owned();

        // a node without events: back to the server (or Home)
        if !events_enabled(s) || !s.store.servers.contains_key(&server) {
            let st = self.state.clone();
            let known = s.store.servers.contains_key(&server);
            cx.defer(move |cx| {
                let route = if known {
                    Route::Server(server)
                } else {
                    Route::Home
                };
                st.update(cx, |s, cx| {
                    if matches!(s.route, Route::ServerEvents { .. }) {
                        s.navigate(route, cx)
                    }
                });
            });
            return div().into_any_element();
        }

        // `EventsOff`: events are off in this server
        if !server_events_on(s, &server) {
            let manage = can_manage_server(s, &server);
            let st = self.state.clone();
            let sv = server.clone();
            return super::page()
                .child(kit::page_header("calendar").child(super::title("calendar", events_word)))
                .child(super::body(
                    "events-off",
                    // the same quiet page as a server's Tournaments when they are off
                    kit::centered(kit::empty_state(
                        Art::Communities,
                        t("Events are off in this server.").into_owned(),
                        None,
                        manage.then(|| {
                            parts::button(
                                &p,
                                "events-off-settings",
                                t("Server settings").into_owned(),
                                Variant::Tonal,
                            )
                            .on_click(move |_, _, cx| {
                                let target = crate::state::SettingsTarget::Server {
                                    server: sv.clone(),
                                    page: "events".into(),
                                };
                                st.update(cx, |s, cx| s.open_settings(target, cx));
                            })
                            .into_any_element()
                        }),
                    )),
                ))
                .into_any_element();
        }

        self.ensure(&server, event.clone(), cx);
        let now = now_ms();
        let st = self.state.clone();
        let manage = can_manage_events(st.read(cx), &server);

        let header = match &event {
            Some(_) => {
                let (st, sv) = (st.clone(), server.clone());
                kit::page_header("calendar").child(
                    hrow()
                        .id("events-back")
                        .flex_none()
                        .gap(px(6.))
                        .items_center()
                        .cursor_pointer()
                        .text_size(px(15.))
                        .text_color(tok::fg_secondary())
                        .hover(|d| d.text_color(tok::fg_primary()))
                        .on_click(move |_, _, cx| open_event(&st, &sv, None, cx))
                        .child(kit::icon(
                            if crate::ui::is_rtl() {
                                "caret-right"
                            } else {
                                "caret-left"
                            },
                            16.,
                            tok::fg_secondary(),
                        ))
                        .child(events_word),
                )
            }
            None => {
                let this = cx.entity().downgrade();
                let mut tabs = super::list_tabs();
                let mut tab_list = vec![
                    (Tab::Upcoming, "events-tab-upcoming", t("Upcoming")),
                    (Tab::Mine, "events-tab-mine", t("My events")),
                    (
                        Tab::Calendar,
                        "events-tab-calendar",
                        t_ctx("scheduled events", "Calendar"),
                    ),
                    (Tab::Past, "events-tab-past", t("Past")),
                ];
                if manage {
                    tab_list.push((Tab::Drafts, "events-tab-drafts", t("Drafts")));
                }
                for (tab, id, label) in tab_list {
                    let this = this.clone();
                    tabs = tabs.child(
                        super::list_tab(id, label.into_owned(), self.tab == tab).on_click(
                            move |_, _, cx| {
                                let _ = this.update(cx, |v, cx| {
                                    v.tab = tab;
                                    cx.notify();
                                });
                            },
                        ),
                    );
                }
                let new_button = manage.then(|| {
                    let st = st.clone();
                    let sv = server.clone();
                    parts::icon_button(
                        &p,
                        "events-new",
                        L::Plus,
                        t("New event").into_owned(),
                        Variant::Filled,
                    )
                    .on_click(move |_, window, cx| {
                        crate::ui::modals::events::open_server_event_editor(
                            window, cx, &st, &sv, None,
                        );
                    })
                });
                let find = (self.tab != Tab::Drafts).then(|| {
                    find_button(
                        &self.find,
                        "events-find",
                        this.clone(),
                        |v: &mut Self| &mut v.find,
                        cx,
                    )
                });
                let after = find
                    .map(|b| b.into_any_element())
                    .into_iter()
                    .chain(new_button.map(|b| b.into_any_element()))
                    .collect();
                super::head_with_tabs(
                    kit::page_header("calendar").child(super::title("calendar", events_word)),
                    tabs,
                    after,
                )
            }
        };

        let content = match &event {
            Some(id) => {
                let found = self.store.read(cx).get(id).cloned();
                match (found, &self.focused) {
                    (Some(v), _) => {
                        self.side_panels(&server, id, window, cx);
                        self.render_detail(&server, &v, now, cx)
                    }
                    (None, Load::Failed(e)) => super::problem_box()
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .child(crate::ui::dir_text::says(t("This event is not there any more, or you can't see where it takes place."))),
                        )
                        .child(div().child(e.clone()))
                        .into_any_element(),
                    (None, Load::Done(_)) => super::problem_box()
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .child(crate::ui::dir_text::says(t("This event is not there any more, or you can't see where it takes place."))),
                        )
                        .into_any_element(),
                    _ => super::skeleton().into_any_element(),
                }
            }
            None if self.tab == Tab::Calendar => {
                let matcher = self.find.matcher(cx);
                let search = self.find.text(cx);
                self.calendar.update(cx, |c, cx| {
                    c.set_source(super::calendar::Source::Server(server.clone()), cx);
                    c.filter = Some(matcher);
                    c.search = search;
                });
                self.calendar.clone().into_any_element()
            }
            None => self.render_list(&server, now, cx),
        };

        if window.focused(cx).is_none() {
            self.focus_handle.focus(window, cx);
        }
        super::page()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key))
            .child(header)
            .child(super::body("events-body", content))
            .into_any_element()
    }
}

// ------------------------------------------------------------ my events

#[derive(Clone, Copy, PartialEq, Eq)]
enum Which {
    Mine,
    All,
    Calendar,
}

/// `MyEventsPage` (`/events`): your events in every server at once.
pub struct MyEventsPage {
    state: Entity<AppState>,
    store: Entity<EventStore>,
    which: Which,
    loaded: Load<Vec<String>>,
    calendar: Entity<super::calendar::EventCalendar>,
    find: Find,
}

impl MyEventsPage {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = shared_store(cx);
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        let calendar = cx.new(|cx| {
            super::calendar::EventCalendar::new(state.clone(), super::calendar::Source::Mine, cx)
        });
        let find = Find::new(window, cx);
        cx.subscribe(
            &find.input,
            |_, _, _: &gpui_component::input::InputEvent, cx| cx.notify(),
        )
        .detach();
        Self {
            state,
            store,
            which: Which::Mine,
            loaded: Load::Idle,
            calendar,
            find,
        }
    }

    pub fn set_tab_name(&mut self, name: &str, cx: &mut Context<Self>) {
        self.which = match name {
            "all" => Which::All,
            "calendar" => Which::Calendar,
            _ => Which::Mine,
        };
        cx.notify();
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.loaded = Load::Loading;
        // what is coming up soon, and everything you answered however far
        // ahead; the server reads at most 366 days at once
        let from = Utc::now() - chrono::Duration::days(31);
        let to = from + chrono::Duration::days(366);
        let iso = |d: DateTime<Utc>| d.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let (from, to) = (iso(from), iso(to));
        kit::load(
            &self.state,
            cx,
            move |api| async move {
                let coming = api.my_upcoming_events(200).await?;
                let answered = api.home_my_events(&from, &to, 200).await?;
                Ok((coming, answered))
            },
            |this: &mut Self, r, cx| {
                this.loaded = match r {
                    Ok((a, b)) => {
                        let ids = this.store.update(cx, |s, cx| {
                            let mut ids = s.apply_range(&a);
                            ids.extend(s.apply_range(&b));
                            cx.notify();
                            ids
                        });
                        Load::Done(ids)
                    }
                    Err(e) => Load::Failed(e),
                };
                cx.notify();
            },
        );
    }
}

impl Render for MyEventsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if matches!(self.loaded, Load::Idle) && events_enabled(self.state.read(cx)) {
            self.load(cx);
        }
        let p = crate::ui::colors(cx);
        let now = now_ms();
        let st = self.state.clone();
        let this = cx.entity().downgrade();
        let mut tabs = super::list_tabs();
        for (which, id, label) in [
            (Which::Mine, "my-events-tab-mine", t("I'm taking part")),
            (Which::All, "my-events-tab-all", t("Everything coming up")),
            (
                Which::Calendar,
                "my-events-tab-calendar",
                t_ctx("scheduled events", "Calendar"),
            ),
        ] {
            let this = this.clone();
            tabs = tabs.child(
                super::list_tab(id, label.into_owned(), self.which == which).on_click(
                    move |_, _, cx| {
                        let _ = this.update(cx, |v, cx| {
                            v.which = which;
                            cx.notify();
                        });
                    },
                ),
            );
        }
        let header = super::head_with_tabs(
            kit::page_header("calendar")
                .child(super::title("calendar", t("My events").into_owned())),
            tabs,
            vec![
                find_button(
                    &self.find,
                    "my-events-find",
                    this.clone(),
                    |v: &mut Self| &mut v.find,
                    cx,
                )
                .into_any_element(),
            ],
        );

        if self.which == Which::Calendar {
            let matcher = self.find.matcher(cx);
            let search = self.find.text(cx);
            self.calendar.update(cx, |c, _| {
                c.filter = Some(matcher);
                c.search = search;
            });
            return super::page()
                .child(header)
                .child(super::body("my-events-body", self.calendar.clone()));
        }
        let found = self.find.matcher(cx);
        let finding = self.find.active(cx);
        let store = self.store.read(cx);
        let s = st.read(cx);
        let content: AnyElement = match &self.loaded {
            Load::Failed(e) => {
                let this = this.clone();
                super::problem_box()
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .child(t("The events could not be loaded.").into_owned()),
                    )
                    .child(div().child(e.clone()))
                    .child(
                        parts::button(
                            &p,
                            "my-events-retry",
                            t("Try again").into_owned(),
                            Variant::Tonal,
                        )
                        .on_click(move |_, _, cx| {
                            let _ = this.update(cx, |v, cx| v.load(cx));
                        }),
                    )
                    .into_any_element()
            }
            Load::Idle | Load::Loading => super::skeletons(),
            Load::Done(ids) => {
                // the loaded ones and the upcoming ones known without asking
                let mut seen = std::collections::HashSet::new();
                let known: Vec<String> = s
                    .store
                    .servers
                    .keys()
                    .flat_map(|sv| store.for_server(sv))
                    .filter_map(|e| js(&e, "_id").map(str::to_owned))
                    .collect();
                let mut events: Vec<Value> = ids
                    .iter()
                    .chain(known.iter())
                    .filter(|id| seen.insert((*id).clone()))
                    .filter_map(|id| store.get(id).cloned())
                    .filter(|e| {
                        is_upcoming(e)
                            && js(e, "server").is_some_and(|sv| s.store.servers.contains_key(sv))
                    })
                    .collect();
                events.sort_by_key(starts_ms);
                let taking_part = |e: &Value| {
                    store
                        .answer_of(js(e, "_id").unwrap_or_default())
                        .is_some_and(|a| a.answer != "NotGoing")
                };
                let shown: Vec<&Value> = events
                    .iter()
                    .filter(|e| (self.which == Which::All || taking_part(e)) && found(e))
                    .collect();
                if !shown.is_empty() {
                    let rows: Vec<Row> = shown
                        .iter()
                        .map(|e| event_card(&st, store, e, now, true, cx))
                        .collect();
                    untitled().rows(rows).render(&p)
                } else if finding {
                    nothing_found()
                } else if self.which == Which::Mine {
                    let action = (!events.is_empty()).then(|| {
                        let this = this.clone();
                        parts::button(
                            &p,
                            "my-events-see-all",
                            t("See everything coming up").into_owned(),
                            Variant::Tonal,
                        )
                        .on_click(move |_, _, cx| {
                            let _ = this.update(cx, |v, cx| {
                                v.which = Which::All;
                                cx.notify();
                            });
                        })
                        .into_any_element()
                    });
                    kit::centered(kit::empty_state(
                        Art::Communities,
                        t("You are not taking part in any event yet").into_owned(),
                        Some(t("Answer Going or Maybe to an event in any of your servers and it is kept here.").into_owned()),
                        action,
                    ))
                    .into_any_element()
                } else {
                    kit::centered(kit::empty_state(
                        Art::Communities,
                        t("Nothing is planned in your servers").into_owned(),
                        Some(t("Events of the next 90 days in servers that use events show up here.").into_owned()),
                        None,
                    ))
                    .into_any_element()
                }
            }
        };
        super::page()
            .child(header)
            .child(super::body("my-events-body", content))
    }
}

// ------------------------------------------------------------ the store

struct SharedStore(Entity<EventStore>);
impl gpui::Global for SharedStore {}

/// The one event store of the window (the SDK keeps one per client).
pub fn shared_store(cx: &mut App) -> Entity<EventStore> {
    if let Some(s) = cx.try_global::<SharedStore>() {
        return s.0.clone();
    }
    let e = cx.new(|_| EventStore::default());
    cx.set_global(SharedStore(e.clone()));
    e
}

// ------------------------------------------------------- the Events row

struct Asking(std::collections::HashSet<String>);
impl gpui::Global for Asking {}

/// `EventsLink`'s loading: the server's list, once per server (the web
/// loads it when the row shows; a failed load tries again later).
pub fn prefetch(state: &Entity<AppState>, server: &str, cx: &mut App) {
    if !server_events_on(state.read(cx), server) {
        return;
    }
    let store = shared_store(cx);
    if store.read(cx).loaded.get(server).copied().unwrap_or(false) {
        return;
    }
    if !cx.has_global::<Asking>() {
        cx.set_global(Asking(Default::default()));
    }
    if !cx.global_mut::<Asking>().0.insert(server.to_owned()) {
        return;
    }
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let server = server.to_owned();
    let sv = server.clone();
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let result = crate::runtime::run(async move { api.server_events(&sv, false).await }).await;
        let _ = cx.update(|cx| {
            if let Ok(Ok(list)) = result {
                store.update(cx, |s, cx| {
                    s.apply_server_list(&server, &list, false);
                    cx.notify();
                });
            }
            cx.global_mut::<Asking>().0.remove(&server);
        });
    })
    .detach();
}

/// `EventsLink`: the "Events" row at the top of a server's channel list,
/// with the number of events coming up, and the "Happening now" banner
/// under it while one runs; only in a server whose managers turned events
/// on. (Call [`prefetch`] for the list; the pages do it for the server on
/// screen.)
pub fn events_link(state: &Entity<AppState>, server: &str, cx: &App) -> Option<AnyElement> {
    let s = state.read(cx);
    if !server_events_on(s, server) {
        return None;
    }
    let store = cx.try_global::<SharedStore>().map(|g| g.0.read(cx));
    let events = store.map(|st| st.for_server(server)).unwrap_or_default();
    let count = events.len();
    let live = events.iter().find(|e| status(e) == "Active").cloned();
    let current = matches!(&crate::ui::sidebar::list_route(s), Route::ServerEvents { server: sv, .. } if sv == server);
    let (st, sv) = (state.clone(), server.to_owned());
    // a press opens the events page, as Tournaments does (Maher 2026-12-22)
    let row = crate::ui::sidebar::top_row(
        SharedString::from(format!("events-link-{server}")),
        kit::icon(
            "calendar",
            20.,
            if current {
                tok::fg_primary()
            } else {
                tok::fg_secondary()
            },
        ),
        t_ctx("scheduled events", "Events").into_owned(),
        current,
    )
    .on_click(move |_, _, cx| open_event(&st, &sv, None, cx))
    .when(count > 0, |d| {
        d.child(
            div()
                .min_w(px(20.))
                .h(px(20.))
                .px(px(8.))
                .rounded(px(999.))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .bg(tok::bg_input())
                .text_color(tok::fg_primary())
                .child(count.to_string()),
        )
    });
    let banner = live.map(|event| {
        let id = js(&event, "_id").unwrap_or_default().to_owned();
        let place = place_channel(&event)
            .map(|c| crate::ui::chat::channel_name(s, c))
            .filter(|n| !n.is_empty());
        let (st, sv) = (state.clone(), server.to_owned());
        hrow()
            .items_center()
            .gap(px(12.))
            .mx(px(8.))
            .mt(px(4.))
            .mb(px(8.))
            .p(px(12.))
            .rounded(px(crate::ui::kit::shape::card()))
            .border_1()
            .border_color(tok::card_border())
            .bg(tok::box_bg())
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.))
                    .child(
                        div()
                            .id(SharedString::from(format!("event-banner-{id}")))
                            .max_w_full()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .cursor_pointer()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tok::fg_primary())
                            .on_click(move |_, _, cx| open_event(&st, &sv, Some(&id), cx))
                            .child(js(&event, "title").unwrap_or_default().to_owned()),
                    )
                    .child(
                        hrow()
                            .items_center()
                            .gap(px(6.))
                            .min_w_0()
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(tok::fg_secondary())
                            .whitespace_nowrap()
                            .child(
                                div()
                                    .flex_none()
                                    .size(px(8.))
                                    .rounded_full()
                                    .bg(tok::success()),
                            )
                            .child(t("Happening now").into_owned())
                            .when_some(place, |d, name| {
                                d.child("·")
                                    .child(div().overflow_hidden().text_ellipsis().child(name))
                            }),
                    ),
            )
            .children(join_button(state, &event, cx))
    });
    Some(
        v_flex()
            .w_full()
            .child(row)
            .children(banner)
            .into_any_element(),
    )
}

/// `placeName`: the channel's name, or the place written down.
pub fn place_words(s: &AppState, v: &Value) -> Option<String> {
    if let Some(ch) = place_channel(v) {
        let name = Some(crate::ui::chat::channel_name(s, ch)).filter(|n| !n.is_empty());
        return Some(name.unwrap_or_else(|| {
            if place_type(v) == "Text" {
                t("A text channel")
            } else {
                t("A voice channel")
            }
            .into_owned()
        }));
    }
    v.get("place")
        .and_then(|p| js(p, "location"))
        .map(str::to_owned)
}
