//! (lane pagesx) `tournaments/CommentaryRoom.tsx` `CommentaryStrip`: the
//! strip over a tournament's commentary room. How long it has been on air,
//! on a free server the time left today, a calm notice ten minutes before
//! the limit closes it (or when the server says so with
//! `TournamentCommentaryClosing`), and once closed why, with a reopen
//! button for organisers, referees and the commentators. Any other voice
//! room shows nothing. Times come from the server only (`commentaryTime.ts`).

use crate::ui::side::Side as _;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FontWeight, IntoElement, ParentElement,
    Render, StatefulInteractiveElement, Styled, WeakEntity, Window, div, prelude::FluentBuilder,
    px,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_core::types::EventV1;
use zrzur_i18n::t;

use super::tournaments::{data, parts};
use crate::state::AppState;
use crate::ui::home_kit::{hrow, tok};
use crate::ui::menus::icons::icon;
use crate::ui::settings::parts::{self as sp, Variant};
use crate::ui::{arg, tf};

/// `CLOSING_NOTICE_MS`
const CLOSING_NOTICE_MS: i64 = 10 * 60 * 1000;

/// What the gateway said, read by the strips on their next tick:
/// a tournament's new copy, or the announced close (ms) of its room.
#[derive(Default)]
struct Heard {
    tournaments: HashMap<String, Value>,
    closing: HashMap<String, i64>,
}
static HEARD: Mutex<Option<Heard>> = Mutex::new(None);

/// From the gateway (called beside the other gateway hooks).
/// (lane pagesx) The last match changes the gateway sent, numbered, for the
/// open tournament pages (`Detail::apply_news`, once a second).
static MATCH_NEWS: Mutex<(u64, Vec<(u64, Value)>)> = Mutex::new((0, Vec::new()));

/// The match changes after `seen`, and the number to remember.
pub fn match_news_since(seen: u64) -> (u64, Vec<Value>) {
    let guard = MATCH_NEWS.lock().unwrap();
    (
        guard.0,
        guard
            .1
            .iter()
            .filter(|(n, _)| *n > seen)
            .map(|(_, v)| v.clone())
            .collect(),
    )
}

/// (lane tourney) Entry and tournament changes from the gateway, numbered
/// like [`MATCH_NEWS`]: `("participant" | "tournament", tournament id, value)`.
static LIVE_NEWS: Mutex<(u64, Vec<(u64, &'static str, String, Value)>)> =
    Mutex::new((0, Vec::new()));

/// The entry and tournament changes after `seen`, and the number to remember.
pub fn live_news_since(seen: u64) -> (u64, Vec<(&'static str, String, Value)>) {
    let guard = LIVE_NEWS.lock().unwrap();
    (
        guard.0,
        guard
            .1
            .iter()
            .filter(|(n, ..)| *n > seen)
            .map(|(_, k, t, v)| (*k, t.clone(), v.clone()))
            .collect(),
    )
}

pub fn on_gateway(event: &EventV1) {
    let live = match event {
        EventV1::TournamentParticipantUpdate { participant, .. } => {
            serde_json::to_value(participant).ok().and_then(|v| {
                v.get("tournament")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .map(|t| ("participant", t, v))
            })
        }
        EventV1::TournamentUpdate(t) => serde_json::to_value(t)
            .ok()
            .map(|v| ("tournament", t.id.clone(), v)),
        _ => None,
    };
    if let Some((kind, t, v)) = live {
        let mut guard = LIVE_NEWS.lock().unwrap();
        guard.0 += 1;
        let n = guard.0;
        guard.1.push((n, kind, t, v));
        if guard.1.len() > 128 {
            guard.1.remove(0);
        }
    }
    if let EventV1::TournamentMatchUpdate { r#match, .. } = event
        && let Ok(v) = serde_json::to_value(r#match)
    {
        let mut guard = MATCH_NEWS.lock().unwrap();
        guard.0 += 1;
        let n = guard.0;
        guard.1.push((n, v));
        if guard.1.len() > 64 {
            guard.1.remove(0);
        }
    }
    // Discover's tournament list loads again on any tournament news
    if matches!(
        event,
        EventV1::TournamentUpdate(_)
            | EventV1::TournamentDelete { .. }
            | EventV1::TournamentMatchUpdate { .. }
    ) {
        crate::ui::discover_tournaments::CHANGED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    // the sidebar's LIVE badge (server_rows.rs) asks again
    match event {
        EventV1::TournamentUpdate(t) => super::server_rows::live_changed(&t.server),
        EventV1::TournamentMatchUpdate { server, .. }
        | EventV1::TournamentDelete { server, .. } => super::server_rows::live_changed(server),
        _ => {}
    }
    let mut guard = HEARD.lock().unwrap();
    let heard = guard.get_or_insert_with(Heard::default);
    match event {
        EventV1::TournamentCommentaryClosing { id, closes_at, .. } => {
            let ms = serde_json::to_value(closes_at)
                .ok()
                .and_then(|v| {
                    v.as_str()
                        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                })
                .map(|d| d.timestamp_millis())
                .unwrap_or_else(|| data::now_ms() + CLOSING_NOTICE_MS);
            heard.closing.insert(id.clone(), ms);
        }
        EventV1::TournamentUpdate(t) => {
            if let Ok(v) = serde_json::to_value(t) {
                heard.tournaments.insert(data::id(&v).to_owned(), v);
            }
        }
        _ => {}
    }
}

/// `commentaryChannel`: the commentary voice room, while it exists.
fn commentary_channel(t: &Value) -> Option<&str> {
    data::s(t, "commentary_channel")
        .or_else(|| t.get("commentary").and_then(|c| data::s(c, "channel")))
}

/// `clockOf`
fn clock_of(ms: i64) -> String {
    let total = (ms / 1000).max(0);
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// `minutesLeft`
fn minutes_left(ms: i64) -> i64 {
    ((ms as f64 / 60_000.).round() as i64).max(1)
}

/// `onAirOf`
struct OnAir {
    since: Option<i64>,
    left: Option<i64>,
    closing: bool,
    ended: bool,
    limited: bool,
}

fn on_air_of(t: &Value, now: i64, announced: Option<i64>) -> OnAir {
    let c = t.get("commentary").cloned().unwrap_or(Value::Null);
    let ended = c.get("closed_at").is_some_and(|v| !v.is_null());
    let since = data::at(&c, "on_air_since");
    let raw_closes = data::at(&c, "closes_at");
    let closes = announced.or(raw_closes);
    let left = closes.map(|c| (c - now).max(0));
    OnAir {
        since,
        left,
        closing: !ended && (announced.is_some() || left.is_some_and(|l| l <= CLOSING_NOTICE_MS)),
        ended,
        limited: raw_closes.is_some() || announced.is_some(),
    }
}

/// `closedReason`
fn closed_reason(limited: bool, refusal: Option<&str>, recorded: Option<&str>) -> &'static str {
    match (refusal, recorded) {
        (Some("instance_busy"), _) => "instance_busy",
        (Some("daily_limit"), _) => "daily_limit",
        (_, Some("DailyLimit")) => "daily_limit",
        (_, Some("InstanceBusy")) => "instance_busy",
        (_, Some("Organiser")) => "organiser",
        (_, Some("TournamentOver")) => "tournament_over",
        _ if limited => "daily_limit",
        _ => "instance_busy",
    }
}

pub struct CommentaryStrip {
    state: Entity<AppState>,
    server: String,
    channel: String,
    tournament: Option<Value>,
    /// `organiser` / `referee` of the tournament's view
    view: Value,
    hours: i64,
    announced: Option<i64>,
    now: i64,
    pending: bool,
    error: Option<data::Fail>,
    refusal: Option<String>,
    /// whether the room was switched off at the last tick (`on(.., { defer })`)
    was_off: Option<bool>,
    /// last drawn: a strip neither on screen nor in your call lets itself go
    drawn: std::time::Instant,
}

struct Strips(HashMap<String, Entity<CommentaryStrip>>);
impl gpui::Global for Strips {}

/// The strip of a server voice room: nothing unless it is a running
/// tournament's commentary room. Kept while its room is on screen or you
/// are in its call (27.0.1: it was kept for every room ever opened, each with
/// a 1 s clock and a list request a minute).
pub fn strip(
    state: &Entity<AppState>,
    server: &str,
    channel: &str,
    cx: &mut App,
) -> Option<AnyElement> {
    // `tournamentsOn`
    let on = state
        .read(cx)
        .store
        .servers
        .get(server)
        .is_some_and(|s| s.tournaments.as_ref().is_some_and(|t| t.enabled));
    if !on {
        return None;
    }
    let found = cx
        .try_global::<Strips>()
        .and_then(|g| g.0.get(channel))
        .cloned();
    let view = match found {
        Some(v) => {
            v.update(cx, |v, _| v.drawn = std::time::Instant::now());
            v
        }
        None => {
            let (st, sv, ch) = (state.clone(), server.to_owned(), channel.to_owned());
            let v = cx.new(|cx| CommentaryStrip::new(st, sv, ch, cx));
            if !cx.has_global::<Strips>() {
                cx.set_global(Strips(HashMap::new()));
            }
            cx.global_mut::<Strips>()
                .0
                .insert(channel.to_owned(), v.clone());
            v
        }
    };
    Some(view.into_any_element())
}

impl CommentaryStrip {
    fn new(
        state: Entity<AppState>,
        server: String,
        channel: String,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            state,
            server,
            channel,
            tournament: None,
            view: Value::Null,
            hours: 0,
            announced: None,
            now: data::now_ms(),
            pending: false,
            error: None,
            refusal: None,
            was_off: None,
            drawn: std::time::Instant::now(),
        };
        this.find(cx);
        let server = this.server.clone();
        data::fetch(
            &this.state,
            cx,
            move |api| async move { api.server_perks::<Value>(&server).await },
            |this: &mut Self, r, cx| {
                if let Ok(v) = r {
                    this.hours = v
                        .get("tournament_commentary_hours")
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    cx.notify();
                }
            },
        );
        // the clock; the room looked up again now and then
        cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                let mut ticks = 0u32;
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    ticks += 1;
                    let alive = this.update(cx, |v, cx| {
                        // not drawn for a while and not your call: let go
                        if v.drawn.elapsed() > Duration::from_secs(10)
                            && crate::voice::current_channel(cx).as_deref()
                                != Some(v.channel.as_str())
                        {
                            let channel = v.channel.clone();
                            if let Some(g) = cx.try_global::<Strips>()
                                && g.0.contains_key(&channel)
                            {
                                cx.global_mut::<Strips>().0.remove(&channel);
                            }
                            return false;
                        }
                        v.now = data::now_ms();
                        v.hear();
                        v.leave_when_off(cx);
                        if ticks % 60 == 0 {
                            v.find(cx);
                        }
                        if v.tournament.is_some() {
                            cx.notify();
                        }
                        true
                    });
                    if !matches!(alive, Ok(true)) {
                        break;
                    }
                }
            },
        )
        .detach();
        this
    }

    /// CommentaryRoom.tsx: the organisers switched the commentary off (or
    /// moved it): its room goes away, so the call in it ends too instead of
    /// showing "connected" to a room that is gone.
    fn leave_when_off(&mut self, cx: &mut Context<Self>) {
        let off = self.tournament.as_ref().is_some_and(|t| {
            t.pointer("/commentary/enabled").and_then(Value::as_bool) == Some(false)
                || (t.get("commentary").is_some_and(|c| !c.is_null())
                    && commentary_channel(t) != Some(self.channel.as_str()))
        });
        let before = self.was_off.replace(off);
        if off
            && before == Some(false)
            && crate::voice::current_channel(cx).as_deref() == Some(self.channel.as_str())
        {
            cx.defer(crate::voice::leave);
        }
    }

    /// The gateway's news for this room's tournament.
    fn hear(&mut self) {
        let mut guard = HEARD.lock().unwrap();
        let Some(heard) = guard.as_mut() else { return };
        if let Some(cur) = &self.tournament {
            let id = data::id(cur).to_owned();
            if let Some(ms) = heard.closing.remove(&id) {
                self.announced = Some(ms);
            }
            if let Some(next) = heard.tournaments.remove(&id) {
                // a new session (reopened) or a close forgets the announced end
                let session = |t: &Value| {
                    (
                        t.pointer("/commentary/on_air_since").cloned(),
                        t.pointer("/commentary/closed_at").cloned(),
                    )
                };
                if session(cur) != session(&next) {
                    self.announced = None;
                }
                self.tournament = Some(next);
            }
        } else if let Some(id) = heard
            .tournaments
            .iter()
            .find(|(_, t)| {
                data::s(t, "server") == Some(self.server.as_str())
                    && commentary_channel(t) == Some(self.channel.as_str())
            })
            .map(|(id, _)| id.clone())
        {
            // a room made just now (the tournament started)
            self.tournament = heard.tournaments.remove(&id);
        }
    }

    /// `find`: the running tournament whose commentary room this is.
    fn find(&mut self, cx: &mut Context<Self>) {
        let call = data::TournamentCall::List {
            server: self.server.clone(),
            status: Some("Running".into()),
            before: None,
            limit: Some(50),
        };
        data::call(&self.state, cx, call, |this: &mut Self, r, cx| {
            let Ok(v) = r else { return };
            let found = data::list_of(&v, "tournaments").into_iter().find(|t| {
                t.pointer("/commentary/enabled").and_then(Value::as_bool) != Some(false)
                    && commentary_channel(t) == Some(this.channel.as_str())
            });
            match found {
                Some(t) => {
                    let call = data::TournamentCall::Get(data::tref(&this.server, data::id(&t)));
                    this.tournament = Some(t);
                    data::call(&this.state, cx, call, |this: &mut Self, r, cx| {
                        if let Ok(v) = r {
                            if let Some(t) = v.get("tournament").filter(|t| t.is_object()) {
                                this.tournament = Some(t.clone());
                            }
                            this.view = v;
                            cx.notify();
                        }
                    });
                }
                None => this.tournament = None,
            }
            cx.notify();
        });
    }

    /// `canReopen`
    fn allowed(&self, cx: &App) -> bool {
        let Some(t) = &self.tournament else {
            return false;
        };
        let Some(me) = self.state.read(cx).store.me.clone() else {
            return false;
        };
        data::b(&self.view, "organiser")
            || data::b(&self.view, "referee")
            || data::strs(t, "referees").contains(&me)
            || t.get("commentary")
                .is_some_and(|c| data::strs(c, "commentators").contains(&me))
    }

    fn reopen(&mut self, cx: &mut Context<Self>) {
        let Some(t) = &self.tournament else { return };
        if self.pending {
            return;
        }
        self.pending = true;
        self.error = None;
        let call = data::TournamentCall::OpenCommentary(data::tref(&self.server, data::id(t)));
        data::call(&self.state, cx, call, |this: &mut Self, r, cx| {
            this.pending = false;
            match r {
                Ok(v) => {
                    if v.get("_id").is_some() {
                        this.tournament = Some(v);
                    }
                    this.announced = None;
                }
                Err(e) => {
                    this.refusal = e.reason.clone();
                    this.error = Some(e);
                }
            }
            cx.notify();
        });
        cx.notify();
    }
}

impl Render for CommentaryStrip {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(tv) = self.tournament.clone() else {
            return div().into_any_element();
        };
        let air = on_air_of(&tv, self.now, self.announced);
        if air.since.is_none() && !air.ended {
            return div().into_any_element();
        }
        let p = crate::ui::colors(cx);
        let limited = self.hours > 0 || air.limited;
        let level_lock = || parts::level_lock(&self.state, Some(self.server.clone()), 3);
        // `Calm`: muted, no warning colour
        let calm = || {
            hrow()
                .items_center()
                .flex_wrap()
                .gap(px(6.))
                .text_size(px(12.))
                .text_color(tok::fg_muted())
        };
        let line = || {
            hrow()
                .items_center()
                .flex_wrap()
                .gap(px(8.))
                .font_weight(FontWeight::SEMIBOLD)
        };
        let limit_line = if self.hours > 0 {
            tf(
                "On free servers the commentary runs up to {0, plural, one {# hour} other {# hours}} a day; Level 3 has no limit.",
                &[self.hours.into()],
            )
        } else {
            t("Level 3 has no commentary time limit.").into_owned()
        };
        let mut col = v_flex()
            .items_on_start()
            .gap(px(6.))
            .mx(px(12.))
            .mb(px(8.))
            .py(px(8.))
            .px(px(12.))
            .rounded(px(crate::ui::kit::shape::card()))
            .border_1()
            .border_color(tok::card_border())
            .bg(tok::box_bg())
            .text_size(px(13.))
            .line_height(px(20.))
            .text_color(tok::fg_secondary());
        if !air.ended {
            let elapsed = air.since.map(|s| (self.now - s).max(0)).unwrap_or(0);
            let mut l = line()
                .child(div().size(px(8.)).rounded_full().bg(parts::live_red()))
                .child(icon("microphone", 16., tok::fg_secondary()))
                .child(crate::ui::home_kit::says(format!(
                    "{} \u{2066}{}\u{2069}",
                    t("On air"),
                    clock_of(elapsed)
                )));
            if limited && let Some(left) = air.left {
                let words = tf(
                    "<0>{0}</0> left today",
                    &[arg(format!("\u{2066}{}\u{2069}", clock_of(left)))],
                );
                l = l
                    .child("·")
                    .child(crate::ui::home_kit::says(crate::ui::modals::plain(&words)));
            }
            col = col.child(l);
            // `voiceOnly`: this listener gets the voice only
            let voice_only = crate::voice::get(cx).is_some_and(|v| {
                let v = v.read(cx);
                v.voice_only && v.channel.as_deref() == Some(self.channel.as_str())
            });
            if voice_only {
                col = col.child(calm().child(crate::ui::dir_text::says(t(
                    "Zrzur is showing the voice only right now: too many people are watching.",
                ))));
            }
            if air.closing {
                let mut c = calm().child(format!(
                    "{}{}",
                    tf(
                        "The commentary closes in {0, plural, one {# minute} other {# minutes}}.",
                        &[minutes_left(air.left.unwrap_or(0)).into()]
                    ),
                    if limited {
                        format!(" {limit_line}")
                    } else {
                        String::new()
                    }
                ));
                if limited {
                    c = c.child(level_lock());
                }
                col = col.child(c);
            }
        } else {
            let reason = closed_reason(
                limited,
                self.refusal.as_deref(),
                tv.pointer("/commentary/closed_reason")
                    .and_then(Value::as_str),
            );
            col = col.child(
                line()
                    .child(icon("microphone-slash", 16., tok::fg_secondary()))
                    .child(
                        div()
                            .text_color(tok::fg_primary())
                            .child(t("The commentary has closed").into_owned()),
                    ),
            );
            col = col.child(match reason {
                "daily_limit" => calm()
                    .child(crate::ui::dir_text::says(t("Today's commentary time is used up; it opens again tomorrow. Level 3 has no limit.")))
                    .child(level_lock()),
                "organiser" => calm().child(crate::ui::dir_text::says(t("The organisers turned the commentary off."))),
                "tournament_over" => calm().child(crate::ui::dir_text::says(t("The tournament has finished, so the commentary closed."))),
                _ => calm().child(crate::ui::dir_text::says(t("Zrzur is busy right now. Try again later."))),
            });
            if self.allowed(cx) && matches!(reason, "daily_limit" | "instance_busy") {
                let this = cx.entity().downgrade();
                col = col.child(
                    sp::button(
                        &p,
                        "commentary-reopen",
                        t("Reopen the commentary").into_owned(),
                        Variant::Tonal,
                    )
                    .when(self.pending, |d| d.opacity(0.5))
                    .on_click(move |_, _, cx| {
                        let _ = this.update(cx, |v, cx| v.reopen(cx));
                    }),
                );
            }
            if let Some(e) = &self.error {
                col = col.child(div().text_size(px(12.)).child(parts::error_line(
                    &self.state,
                    e,
                    Some(self.server.clone()),
                )));
            }
        }
        col.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clocks() {
        assert_eq!(clock_of(65_000), "1:05");
        assert_eq!(clock_of(3_725_000), "1:02:05");
        assert_eq!(minutes_left(10), 1);
        assert_eq!(closed_reason(true, None, None), "daily_limit");
        assert_eq!(closed_reason(false, None, Some("Organiser")), "organiser");
    }
}
