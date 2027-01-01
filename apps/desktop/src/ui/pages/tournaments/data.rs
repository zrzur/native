//! (lane pages) Tournament data and rules, ported from
//! `tournaments/tournamentApi.ts`, `tournamentRules.ts`, `standings.ts`,
//! `bracketLayout.ts` and `live.ts`. The API's JSON is kept as
//! [`serde_json::Value`]; these helpers read it the way the web's types do.

use std::collections::{HashMap, HashSet};

use gpui::{Context, Entity};
use serde_json::{Value, json};
pub use zrzur_core::routes_core::{TournamentCall, TournamentRef};

use crate::state::AppState;

// ------------------------------------------------------------------ reading

pub fn s<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

pub fn n(v: &Value, key: &str) -> i64 {
    v.get(key).and_then(Value::as_i64).unwrap_or(0)
}

pub fn b(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(false)
}

pub fn id(v: &Value) -> &str {
    s(v, "_id").unwrap_or_default()
}

pub fn list<'a>(v: &'a Value, key: &str) -> Vec<&'a Value> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default()
}

pub fn strs(v: &Value, key: &str) -> Vec<String> {
    list(v, key)
        .into_iter()
        .filter_map(|x| x.as_str().map(str::to_owned))
        .collect()
}

/// `stampMs`: ISO 8601 or milliseconds; `None` when there is none.
pub fn stamp_ms(v: Option<&Value>) -> Option<i64> {
    match v? {
        Value::Number(x) => x.as_i64().or_else(|| x.as_f64().map(|f| f as i64)),
        Value::String(t) => chrono::DateTime::parse_from_rfc3339(t)
            .ok()
            .map(|d| d.timestamp_millis()),
        _ => None,
    }
}

pub fn at(v: &Value, key: &str) -> Option<i64> {
    stamp_ms(v.get(key))
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// `listOf` of a server answer: bare or inside an object.
pub fn list_of(answer: &Value, key: &str) -> Vec<Value> {
    if let Some(a) = answer.as_array() {
        return a.clone();
    }
    answer
        .get(key)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// `TournamentView` (`viewOf`): the tournament plus what the viewer may do.
#[derive(Clone, Default)]
pub struct View {
    pub tournament: Value,
    pub registered: Option<i64>,
    pub waitlisted: Option<i64>,
    pub entry: Option<Value>,
    pub organiser: Option<bool>,
    pub referee: Option<bool>,
}

pub fn view_of(answer: Value) -> View {
    if let Some(t) = answer.get("tournament").filter(|t| t.is_object()) {
        let mut tournament = t.clone();
        if let Some(r) = answer.get("registered").and_then(Value::as_i64) {
            tournament["participant_count"] = json!(r);
        }
        return View {
            tournament,
            registered: answer.get("registered").and_then(Value::as_i64),
            waitlisted: answer.get("waitlisted").and_then(Value::as_i64),
            entry: answer.get("entry").filter(|e| e.is_object()).cloned(),
            organiser: answer.get("organiser").and_then(Value::as_bool),
            referee: answer.get("referee").and_then(Value::as_bool),
        };
    }
    View {
        tournament: answer,
        ..View::default()
    }
}

/// `discoverItemOf`
pub fn discover_item_of(item: &Value) -> Value {
    if let Some(t) = item.get("tournament").filter(|t| t.is_object()) {
        let mut t = t.clone();
        for k in ["server_name", "server_icon"] {
            if let Some(v) = item.get(k) {
                t[k] = v.clone();
            }
        }
        t["featured"] = json!(b(item, "featured"));
        if let Some(p) = item.get("in_play").and_then(Value::as_bool) {
            t["in_play"] = json!(p);
        }
        if let Some(r) = item.get("registered") {
            t["participant_count"] = r.clone();
        }
        return t;
    }
    item.clone()
}

// ------------------------------------------------------------------ errors

/// A failed call: its text, and the server's error type and body for
/// `TournamentsDisabled` and `LevelRequired`.
#[derive(Clone, Debug)]
pub struct Fail {
    pub text: String,
    pub kind: Option<String>,
    pub level: Option<i64>,
    pub reason: Option<String>,
}

impl Fail {
    fn of(e: &zrzur_core::ApiError) -> Self {
        let body = match e {
            zrzur_core::ApiError::Server { error, .. } => serde_json::to_value(error).ok(),
            _ => None,
        };
        let get = |k: &str| {
            body.as_ref()
                .and_then(|b| b.get(k).or_else(|| b.get("type").and_then(|t| t.get(k))))
        };
        let kind = e.kind();
        let sget = |k: &str| get(k).and_then(Value::as_str);
        let text = kind
            .as_deref()
            .and_then(|k| {
                tournament_error(
                    k,
                    sget("reason"),
                    sget("field"),
                    get("level").and_then(Value::as_i64),
                    get("max").and_then(Value::as_i64),
                    get("instance").and_then(Value::as_bool) == Some(true),
                )
            })
            .unwrap_or_else(|| crate::ui::modals::error_message(e));
        Fail {
            text,
            kind: e.kind(),
            level: get("level").and_then(Value::as_i64),
            reason: get("reason").and_then(Value::as_str).map(str::to_owned),
        }
    }

    pub fn disabled(&self) -> bool {
        self.kind.as_deref() == Some("TournamentsDisabled")
    }

    /// `levelRequired`
    pub fn level_required(&self) -> Option<i64> {
        (self.kind.as_deref() == Some("LevelRequired")).then(|| self.level.unwrap_or(TOP_LEVEL))
    }
}

pub const TOP_LEVEL: i64 = 3;

/// (lane tourney) `TranslatedError` for the errors of server levels and
/// tournaments (components/i18n/errors.tsx, "not in the SDK's error list yet").
fn tournament_error(
    kind: &str,
    reason: Option<&str>,
    field: Option<&str>,
    level: Option<i64>,
    max: Option<i64>,
    instance: bool,
) -> Option<String> {
    use zrzur_i18n::{t, t_args};
    let s = |k: &str| t(k).into_owned();
    Some(match kind {
        "LevelRequired" => t_args(
            "This needs a server at level {level}. Supercharge the server with Wings to unlock it.",
            &[("level", level.unwrap_or(TOP_LEVEL).into())],
        ),
        "CommentaryRoomFull" if instance => {
            s("Zrzur's live rooms are full right now. Try again later.")
        }
        "CommentaryRoomFull" => s("The commentary room is full. Try again in a moment."),
        "TournamentsDisabled" => s("Tournaments are turned off in this server."),
        "TooManyTournaments" => match max {
            Some(m) if m > 0 => t_args(
                "This server already has {0, plural, one {# tournament} other {# tournaments}} that are not over. Finish or cancel one first.",
                &[("0", m.into())],
            ),
            _ => s(
                "This server has as many tournaments as it can run at once. Finish or cancel one first.",
            ),
        },
        "TournamentIneligible" => s(match reason {
            Some("members_only") => "Only members of this server can take part.",
            Some("account_age") => "Your account is too new to take part in this tournament.",
            Some("bot") => "Bots can't take part in tournaments.",
            Some("closed") => "Registration is closed.",
            _ => "You can't take part in this tournament.",
        }),
        "TournamentConflict" => s(match reason {
            Some("already_registered") => "You're already in this tournament.",
            Some("not_registered") => "You're not in this tournament.",
            Some("team_full") => "The team is full.",
            Some("team_incomplete") => "The team doesn't have all its players yet.",
            Some("not_invited") => "This invitation is no longer open.",
            Some("not_enough_participants") => "There aren't enough participants to start.",
            Some("matches_open") => "Some matches are not decided yet.",
            Some("not_captain") => "Only the team's captain can do this.",
            Some("not_your_turn") => "It's the other side's turn in the veto.",
            Some("veto_over") => "The veto is already over.",
            Some("no_veto") => "This tournament has no map veto.",
            Some("busy") => "Someone else changed this tournament just now. Try again.",
            Some("match_in_play") => "Swap players between matches, not while one is being played.",
            Some("no_room") => {
                "The commentary room isn't there any more, so the broadcast can't be reopened."
            }
            Some("commentary_off") => "The commentary room is turned off for this tournament.",
            Some("daily_limit") => {
                "The broadcast time for today is used up; it opens again tomorrow. Level 3 has no limit."
            }
            Some("instance_busy") => "Zrzur is busy right now. Try again later.",
            Some("decided") => "This match already has a result.",
            Some("already_voted") => "You already voted. A vote can't be changed.",
            Some("has_entries") => "The team size can't change once people have registered.",
            Some("captain") => "The captain can't leave the team. Withdraw the entry instead.",
            Some("no_checkin") => "This tournament has no check-in.",
            Some("full") => "The waitlist is full.",
            Some("own_match") => {
                "You play in this match, so another referee or organiser has to decide it."
            }
            Some("too_many_invites") => {
                "The team has as many open invitations as it can have. Withdraw one first."
            }
            _ => "This can't be done at this stage of the tournament.",
        }),
        "TournamentInvalid" => s(
            match (field.unwrap_or_default(), reason.unwrap_or_default()) {
                ("accept_rules", "required") => "Accept the rules to register.",
                ("answers", "required") => "Answer the required questions to register.",
                ("answers", "too_long") => "An answer can be 100 characters at most.",
                ("at", "past") => "Pick a time that hasn't passed yet.",
                ("at", "out_of_round") => "Pick a time inside this round's days.",
                ("user", "yourself") => "You can't vote for yourself.",
                ("user" | "out", "not_a_player") => "They didn't play in this tournament.",
                ("user", "not_a_member") => "They're not a member of this server.",
                ("in", "not_a_substitute") => "They're not one of the team's substitutes.",
                ("map", "unknown") => "That map is already gone from the veto.",
                ("starts_at", "out_of_range") => {
                    "Pick a start time that hasn't passed and isn't too far ahead."
                }
                ("registration_closes_at", "order") => {
                    "Registration has to close after it opens and before the start."
                }
                ("team_name", "empty") => "Give the team a name.",
                ("url", "not_https") => "Use a link that starts with https://.",
                ("commentators", "out_of_range") => "Choose one or two commentators.",
                ("commentators", "too_many") => "This server's level allows fewer commentators.",
                ("commentators", "not_a_member") => {
                    "Commentators have to be members of this server."
                }
                ("max_participants", "channel_budget") => {
                    "The match rooms for this many places wouldn't fit in the server's channel limit. Choose fewer places or turn the match rooms off."
                }
                ("winner", "not_a_side") => "The winner has to be one of the two sides.",
                ("score", "score") => "The winner needs the higher score, within the series.",
                ("reason", "empty") => "Write a reason.",
                _ => "Something you entered isn't valid. Check it and try again.",
            },
        ),
        _ => return None,
    })
}

// --------------------------------------------------------------------- api

/// A tournament of `server` for [`TournamentCall`].
pub fn tref(server: &str, t: &str) -> TournamentRef {
    TournamentRef::new(server, t)
}

/// One call to the API, answered on the view.
pub fn call<V: 'static>(
    state: &Entity<AppState>,
    cx: &mut Context<V>,
    call: TournamentCall,
    done: impl FnOnce(&mut V, Result<Value, Fail>, &mut Context<V>) + 'static,
) {
    fetch(
        state,
        cx,
        move |api| async move { api.tournament(&call).await },
        done,
    )
}

/// Another API call of the tournament pages (perks, a server, a user),
/// answered on the view like [`call`].
pub fn fetch<V: 'static, Fut>(
    state: &Entity<AppState>,
    cx: &mut Context<V>,
    ask: impl FnOnce(zrzur_core::Api) -> Fut,
    done: impl FnOnce(&mut V, Result<Value, Fail>, &mut Context<V>) + 'static,
) where
    Fut: std::future::Future<Output = zrzur_core::api::Result<Value>> + Send + 'static,
{
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let fut = ask(api);
    cx.spawn(
        async move |this: gpui::WeakEntity<V>, cx: &mut gpui::AsyncApp| {
            let result = match crate::runtime::run(fut).await {
                Ok(Ok(v)) => Ok(v),
                Ok(Err(e)) => Err(Fail::of(&e)),
                Err(e) => Err(Fail {
                    text: e.to_string(),
                    kind: None,
                    level: None,
                    reason: None,
                }),
            };
            let _ = this.update(cx, |view, cx| done(view, result, cx));
        },
    )
    .detach();
}

/// Several GETs at once (`Promise.all`), answered together.
pub fn get_all<V: 'static>(
    state: &Entity<AppState>,
    cx: &mut Context<V>,
    calls: Vec<TournamentCall>,
    done: impl FnOnce(&mut V, Vec<Result<Value, Fail>>, &mut Context<V>) + 'static,
) {
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    cx.spawn(
        async move |this: gpui::WeakEntity<V>, cx: &mut gpui::AsyncApp| {
            let mut out = vec![];
            for call in calls {
                let api = api.clone();
                let fut = async move { api.tournament(&call).await };
                out.push(match crate::runtime::run(fut).await {
                    Ok(Ok(v)) => Ok(v),
                    Ok(Err(e)) => Err(Fail::of(&e)),
                    Err(e) => Err(Fail {
                        text: e.to_string(),
                        kind: None,
                        level: None,
                        reason: None,
                    }),
                });
            }
            let _ = this.update(cx, |view, cx| done(view, out, cx));
        },
    )
    .detach();
}

/// `allPages`: a paged list read to its end (at most 40 pages).
pub fn all_pages<V: 'static>(
    state: &Entity<AppState>,
    cx: &mut Context<V>,
    page_call: impl Fn(Option<&str>) -> TournamentCall + Send + 'static,
    key: &'static str,
    size: usize,
    done: impl FnOnce(&mut V, Result<Vec<Value>, Fail>, &mut Context<V>) + 'static,
) {
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    cx.spawn(
        async move |this: gpui::WeakEntity<V>, cx: &mut gpui::AsyncApp| {
            let mut out: Vec<Value> = vec![];
            let mut seen = HashSet::new();
            let mut cursor: Option<String> = None;
            let mut failed = None;
            for _ in 0..40 {
                let api = api.clone();
                let c = page_call(cursor.as_deref());
                let page = match crate::runtime::run(async move { api.tournament(&c).await }).await
                {
                    Ok(Ok(v)) => list_of(&v, key),
                    Ok(Err(e)) => {
                        failed = Some(Fail::of(&e));
                        break;
                    }
                    Err(e) => {
                        failed = Some(Fail {
                            text: e.to_string(),
                            kind: None,
                            level: None,
                            reason: None,
                        });
                        break;
                    }
                };
                let count = page.len();
                cursor = page.last().map(|v| id(v).to_owned());
                for item in page {
                    if seen.insert(id(&item).to_owned()) {
                        out.push(item);
                    }
                }
                if count < size || count == 0 {
                    break;
                }
            }
            let result = match failed {
                Some(f) if out.is_empty() => Err(f),
                _ => Ok(out),
            };
            let _ = this.update(cx, |view, cx| done(view, result, cx));
        },
    )
    .detach();
}

pub const TOURNAMENT_PAGE: usize = 50;
pub const PARTICIPANT_PAGE: usize = 100;
pub const LOG_PAGE: usize = 100;

pub const OPEN_STATUSES: [&str; 4] = ["Draft", "Registration", "CheckIn", "Running"];
const SHOWN_STATUSES: [&str; 6] = [
    "Registered",
    "CheckedIn",
    "Waitlisted",
    "Eliminated",
    "Disqualified",
    "Withdrawn",
];

/// The participant lists `allParticipants` asks for: one for referees, else
/// one per status shown.
pub fn participant_statuses(referee: bool) -> Vec<Option<&'static str>> {
    if referee {
        vec![None]
    } else {
        SHOWN_STATUSES.iter().map(|s| Some(*s)).collect()
    }
}

// ------------------------------------------------------------------- rules

/// `ListKind`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ListKind {
    Upcoming,
    Live,
    Finished,
}

pub fn list_kind(status: &str) -> ListKind {
    match status {
        "Running" => ListKind::Live,
        "Finished" | "Cancelled" => ListKind::Finished,
        _ => ListKind::Upcoming,
    }
}

pub fn status(t: &Value) -> &str {
    s(t, "status").unwrap_or("Draft")
}

/// `checkInWindow`
pub fn check_in_window(t: &Value) -> Option<(i64, i64)> {
    let minutes = n(t, "checkin_minutes");
    if minutes == 0 {
        return None;
    }
    let closes = at(t, "starts_at")?;
    Some((closes - minutes * 60_000, closes))
}

/// `registrationOpen`
pub fn registration_open(t: &Value, now: i64) -> bool {
    if !matches!(status(t), "Registration" | "CheckIn") {
        return false;
    }
    at(t, "registration_closes_at").is_none_or(|c| now < c)
}

const ACTIVE: [&str; 6] = [
    "Pending",
    "Registered",
    "Waitlisted",
    "CheckedIn",
    "Eliminated",
    "Disqualified",
];

/// `entryOf`
pub fn entry_of<'a>(participants: &'a [Value], me: Option<&str>) -> Option<&'a Value> {
    let me = me?;
    participants.iter().find(|p| {
        ACTIVE.contains(&s(p, "status").unwrap_or_default())
            && (s(p, "captain") == Some(me) || strs(p, "members").iter().any(|m| m == me))
    })
}

/// `ownEntry`
pub fn own_entry(
    participants: &[Value],
    view_entry: Option<&Value>,
    me: Option<&str>,
) -> Option<Value> {
    entry_of(participants, me).cloned().or_else(|| {
        let me = me?;
        view_entry
            .filter(|e| strs(e, "members").iter().any(|m| m == me))
            .cloned()
    })
}

/// `withInvitingTeam`
pub fn with_inviting_team(
    participants: &[Value],
    view_entry: Option<&Value>,
    me: Option<&str>,
) -> Vec<Value> {
    let mut out = participants.to_vec();
    if let (Some(me), Some(e)) = (me, view_entry) {
        let invited = strs(e, "invited").iter().any(|x| x == me)
            || strs(e, "invited_substitutes").iter().any(|x| x == me);
        if !strs(e, "members").iter().any(|x| x == me)
            && invited
            && !participants.iter().any(|p| id(p) == id(e))
        {
            out.push(e.clone());
        }
    }
    out
}

/// `substituteFor`
pub fn substitute_for<'a>(participants: &'a [Value], me: Option<&str>) -> Option<&'a Value> {
    let me = me?;
    participants.iter().find(|p| {
        strs(p, "substitutes").iter().any(|x| x == me)
            && !strs(p, "members").iter().any(|x| x == me)
    })
}

/// `invitesFor`
pub fn invites_for<'a>(participants: &'a [Value], me: Option<&str>) -> Vec<&'a Value> {
    let Some(me) = me else { return vec![] };
    participants
        .iter()
        .filter(|p| {
            ACTIVE.contains(&s(p, "status").unwrap_or_default())
                && strs(p, "invited").iter().any(|x| x == me)
                && !strs(p, "members").iter().any(|x| x == me)
        })
        .collect()
}

/// `substituteInvitesFor`
pub fn substitute_invites_for<'a>(participants: &'a [Value], me: Option<&str>) -> Vec<&'a Value> {
    let Some(me) = me else { return vec![] };
    participants
        .iter()
        .filter(|p| {
            ACTIVE.contains(&s(p, "status").unwrap_or_default())
                && strs(p, "invited_substitutes").iter().any(|x| x == me)
                && !strs(p, "members").iter().any(|x| x == me)
        })
        .collect()
}

/// `waitlistPosition`
pub fn waitlist_position(participants: &[Value], entry: Option<&Value>) -> Option<usize> {
    let entry = entry.filter(|e| s(e, "status") == Some("Waitlisted"))?;
    let mut queue: Vec<&Value> = participants
        .iter()
        .filter(|p| s(p, "status") == Some("Waitlisted"))
        .collect();
    queue.sort_by(|a, b| {
        at(a, "waitlist_at")
            .unwrap_or(0)
            .cmp(&at(b, "waitlist_at").unwrap_or(0))
            .then_with(|| id(a).cmp(id(b)))
    });
    queue.iter().position(|p| id(p) == id(entry)).map(|i| i + 1)
}

/// `placesTaken`
pub fn places_taken(participants: &[Value]) -> i64 {
    participants
        .iter()
        .filter(|p| {
            matches!(
                s(p, "status"),
                Some("Pending" | "Registered" | "CheckedIn" | "Eliminated")
            )
        })
        .count() as i64
}

/// `awaitingApproval`
pub fn awaiting_approval(t: &Value, participants: &[Value]) -> Vec<Value> {
    let required = t
        .get("eligibility")
        .is_some_and(|e| b(e, "approval_required"));
    if !required {
        return vec![];
    }
    participants
        .iter()
        .filter(|p| s(p, "status") == Some("Pending") && !b(p, "approved"))
        .cloned()
        .collect()
}

/// `hasFinal`
pub fn has_final(format: &str) -> bool {
    format != "RoundRobin"
}

/// `countdown`: days, hours, minutes, seconds.
pub fn countdown(ms: i64) -> (i64, i64, i64, i64) {
    let left = (ms / 1000).max(0);
    (
        left / 86_400,
        (left % 86_400) / 3600,
        (left % 3600) / 60,
        left % 60,
    )
}

/// `clock`
pub fn clock(ms: i64) -> String {
    let (d, h, m, sec) = countdown(ms);
    if d > 0 {
        format!("{h:02}:{m:02}")
    } else {
        format!("{h:02}:{m:02}:{sec:02}")
    }
}

/// `canSetResult`: a played match can be changed while the matches it fed
/// are not played.
pub fn can_set_result(m: &Value, matches: &[Value]) -> bool {
    if s(m, "status") != Some("Done") {
        return true;
    }
    ["next_win", "next_lose"]
        .iter()
        .filter_map(|k| m.get(*k).and_then(|x| s(x, "match")))
        .all(|next| {
            matches
                .iter()
                .find(|x| id(x) == next)
                .is_none_or(|x| s(x, "status") != Some("Done"))
        })
}

/// `nextSteps`: the state changes an organiser may make now.
pub fn next_steps(t: &Value) -> Vec<&'static str> {
    match status(t) {
        "Draft" => vec!["open", "cancel"],
        "Registration" => {
            if n(t, "checkin_minutes") > 0 {
                vec!["checkin", "start", "cancel"]
            } else {
                vec!["start", "cancel"]
            }
        }
        "CheckIn" => vec!["start", "cancel"],
        // the server finishes it by itself with the last result
        "Running" => vec!["cancel"],
        _ => vec![],
    }
}

/// `MAX_SCORE` and `scoreProblem`'s bounds
pub const MAX_SCORE: i64 = 999;

// --------------------------------------------------------------- brackets

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Kind {
    Winners,
    Losers,
    GrandFinal,
    League,
    Group,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct Part {
    pub kind: Kind,
    pub index: i64,
}

fn kind_of(name: &str) -> Kind {
    match name {
        "Losers" => Kind::Losers,
        "GrandFinal" => Kind::GrandFinal,
        "League" => Kind::League,
        "Group" => Kind::Group,
        _ => Kind::Winners,
    }
}

/// `bracketOf`: every way a bracket may arrive in JSON.
pub fn bracket_of(raw: Option<&Value>) -> Part {
    let winners = Part {
        kind: Kind::Winners,
        index: 0,
    };
    match raw {
        Some(Value::String(t)) => {
            if let Some(rest) = t.strip_prefix("Group") {
                let digits = rest.trim_start_matches([' ', ':', '_', '-']);
                if let Ok(i) = digits.parse::<i64>() {
                    return Part {
                        kind: Kind::Group,
                        index: i,
                    };
                }
            }
            match t.as_str() {
                "Winners" | "Losers" | "GrandFinal" | "League" => Part {
                    kind: kind_of(t),
                    index: 0,
                },
                _ => winners,
            }
        }
        Some(Value::Object(o)) => {
            if let Some(inner) = o.get("Group") {
                let index = inner
                    .as_i64()
                    .or_else(|| inner.get("index").and_then(Value::as_i64))
                    .unwrap_or(0);
                return Part {
                    kind: Kind::Group,
                    index,
                };
            }
            if let Some(t) = o.get("type").and_then(Value::as_str) {
                let kind = if t == "Group" {
                    Kind::Group
                } else {
                    bracket_of(Some(&json!(t))).kind
                };
                return Part {
                    kind,
                    index: o.get("index").and_then(Value::as_i64).unwrap_or(0),
                };
            }
            winners
        }
        _ => winners,
    }
}

pub fn part_of(m: &Value) -> Part {
    bracket_of(m.get("bracket"))
}

fn part_order(k: Kind) -> i64 {
    match k {
        Kind::Group => 0,
        Kind::League => 1,
        Kind::Winners => 2,
        Kind::Losers => 3,
        Kind::GrandFinal => 4,
    }
}

pub struct Section {
    pub part: Part,
    pub rounds: Vec<Vec<Value>>,
}

/// `roundsOf`
pub fn rounds_of(matches: &[Value]) -> Vec<Vec<Value>> {
    let mut by: std::collections::BTreeMap<i64, Vec<Value>> = Default::default();
    for m in matches {
        by.entry(n(m, "round")).or_default().push(m.clone());
    }
    by.into_values()
        .map(|mut r| {
            r.sort_by_key(|m| n(m, "position"));
            r
        })
        .collect()
}

/// `sections`
pub fn sections(matches: &[Value]) -> Vec<Section> {
    let mut order: Vec<Part> = vec![];
    let mut by: HashMap<Part, Vec<Value>> = HashMap::new();
    for m in matches {
        let p = part_of(m);
        if !by.contains_key(&p) {
            order.push(p);
        }
        by.entry(p).or_default().push(m.clone());
    }
    let mut out: Vec<Section> = order
        .into_iter()
        .map(|p| Section {
            part: p,
            rounds: rounds_of(&by[&p]),
        })
        .collect();
    out.sort_by_key(|s| (part_order(s.part.kind), s.part.index));
    out
}

pub const CARD: f32 = 208.;
pub const CARD_H: f32 = 64.;
pub const GAP_X: f32 = 40.;
pub const GAP_Y: f32 = 16.;

pub struct Node {
    pub m: Value,
    pub column: usize,
    pub x: f32,
    pub y: f32,
}

pub struct Edge {
    pub from: String,
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

pub struct Tree {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub width: f32,
    pub height: f32,
}

/// `feeds`
fn feeds(rounds: &[Vec<Value>]) -> Vec<(String, String)> {
    let ids: HashSet<&str> = rounds.iter().flatten().map(id).collect();
    let mut out = vec![];
    for (c, column) in rounds.iter().enumerate() {
        let next = rounds.get(c + 1);
        for (i, m) in column.iter().enumerate() {
            let target = m.get("next_win").and_then(|x| s(x, "match"));
            if let Some(t) = target.filter(|t| ids.contains(t)) {
                out.push((id(m).to_owned(), t.to_owned()));
            } else if m.get("next_win").is_none_or(Value::is_null)
                && let Some(next) = next.filter(|nx| nx.len() * 2 == column.len())
            {
                out.push((id(m).to_owned(), id(&next[i / 2]).to_owned()));
            }
        }
    }
    out
}

/// `layoutTree`
pub fn layout_tree(rounds: &[Vec<Value>]) -> Tree {
    let into = feeds(rounds);
    let mut fed_by: HashMap<&str, Vec<&str>> = HashMap::new();
    for (from, to) in &into {
        fed_by.entry(to.as_str()).or_default().push(from.as_str());
    }
    let step = CARD_H + GAP_Y;
    let mut placed: HashMap<String, (usize, f32, f32)> = HashMap::new();
    let mut nodes = vec![];
    for (c, column) in rounds.iter().enumerate() {
        let x = c as f32 * (CARD + GAP_X);
        let mut floor = 0f32;
        for (i, m) in column.iter().enumerate() {
            let sources: Vec<f32> = fed_by
                .get(id(m))
                .map(|v| {
                    v.iter()
                        .filter_map(|f| placed.get(*f))
                        .filter(|(col, ..)| *col < c)
                        .map(|(_, _, y)| *y)
                        .collect()
                })
                .unwrap_or_default();
            let mut y = if !sources.is_empty() {
                sources.iter().sum::<f32>() / sources.len() as f32
            } else if c == 0 {
                i as f32 * step
            } else {
                floor.max(i as f32 * step)
            };
            y = y.max(floor);
            floor = y + step;
            placed.insert(id(m).to_owned(), (c, x, y));
            nodes.push(Node {
                m: m.clone(),
                column: c,
                x,
                y,
            });
        }
    }
    let mut edges = vec![];
    for (from, to) in &into {
        let (Some(a), Some(b)) = (placed.get(from), placed.get(to)) else {
            continue;
        };
        if b.0 <= a.0 {
            continue;
        }
        edges.push(Edge {
            from: from.clone(),
            x1: a.1 + CARD,
            y1: a.2 + CARD_H / 2.,
            x2: b.1,
            y2: b.2 + CARD_H / 2.,
        });
    }
    let columns = rounds.len() as f32;
    Tree {
        width: if columns > 0. {
            columns * CARD + (columns - 1.) * GAP_X
        } else {
            0.
        },
        height: nodes.iter().map(|nd| nd.y + CARD_H).fold(0., f32::max),
        nodes,
        edges,
    }
}

/// `sideOf`
pub fn side_of(m: &Value, participant: Option<&str>) -> Option<&'static str> {
    let p = participant?;
    if s(m, "a") == Some(p) {
        Some("a")
    } else if s(m, "b") == Some(p) {
        Some("b")
    } else {
        None
    }
}

/// `currentMatchOf`
pub fn current_match_of<'a>(matches: &'a [Value], participant: Option<&str>) -> Option<&'a Value> {
    participant?;
    let rank = |m: &Value| match s(m, "status") {
        Some("Disputed") => 0,
        Some("Running") => 1,
        Some("Ready") => 2,
        Some("Pending") => 3,
        Some("Done") => 4,
        _ => 5,
    };
    let mut theirs: Vec<&Value> = matches
        .iter()
        .filter(|m| side_of(m, participant).is_some() && s(m, "status") != Some("Done"))
        .collect();
    theirs.sort_by_key(|m| (rank(m), n(m, "round")));
    theirs.first().copied()
}

/// `RoundName`
#[derive(Clone, Copy)]
pub enum RoundName {
    Final,
    Semi,
    Quarter,
    Round(i64),
}

/// `roundName`
pub fn round_name(column: usize, columns: usize) -> RoundName {
    match columns.saturating_sub(1).saturating_sub(column) {
        0 => RoundName::Final,
        1 => RoundName::Semi,
        2 => RoundName::Quarter,
        _ => RoundName::Round(column as i64 + 1),
    }
}

/// `Road`: the two halves of a single bracket, and its final.
pub struct Road {
    pub left: Vec<Vec<Value>>,
    pub right: Vec<Vec<Value>>,
    pub final_match: Value,
}

/// `roadOf`
pub fn road_of(matches: &[Value]) -> Option<Road> {
    let parts = sections(matches);
    if parts.iter().any(|p| p.part.kind == Kind::Losers) {
        return None;
    }
    let winners = parts.into_iter().find(|p| p.part.kind == Kind::Winners)?;
    let rounds = winners.rounds;
    if rounds.len() < 2 || rounds.last()?.len() != 1 {
        return None;
    }
    for i in 0..rounds.len() - 1 {
        let count = rounds[i].len();
        if count % 2 != 0 || count != rounds[i + 1].len() * 2 {
            return None;
        }
    }
    let before = &rounds[..rounds.len() - 1];
    Some(Road {
        left: before.iter().map(|r| r[..r.len() / 2].to_vec()).collect(),
        right: before.iter().map(|r| r[r.len() / 2..].to_vec()).collect(),
        final_match: rounds.last()?[0].clone(),
    })
}

// --------------------------------------------------------------- standings

#[derive(Clone, Debug)]
pub struct Row {
    pub participant: String,
    pub rank: usize,
    pub played: i64,
    pub won: i64,
    pub lost: i64,
    pub score_for: i64,
    pub score_against: i64,
    pub diff: i64,
    pub form: Vec<bool>,
}

/// `participantsOf`
pub fn participants_of(matches: &[Value]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for m in matches {
        for side in ["a", "b"] {
            if let Some(p) = s(m, side)
                && !out.iter().any(|x| x == p)
            {
                out.push(p.to_owned());
            }
        }
    }
    out
}

/// `standings`: wins, then score difference, then head to head, scored, name.
pub fn standings(matches: &[Value], names: impl Fn(&str) -> String) -> Vec<Row> {
    let mut rows: Vec<Row> = participants_of(matches)
        .into_iter()
        .map(|p| Row {
            participant: p,
            rank: 0,
            played: 0,
            won: 0,
            lost: 0,
            score_for: 0,
            score_against: 0,
            diff: 0,
            form: vec![],
        })
        .collect();
    let idx = |rows: &Vec<Row>, p: &str| rows.iter().position(|r| r.participant == p);
    let mut done: Vec<&Value> = matches
        .iter()
        .filter(|m| {
            s(m, "status") == Some("Done")
                && m.get("result").is_some_and(|r| r.is_object())
                && s(m, "a").is_some()
                && s(m, "b").is_some()
        })
        .collect();
    done.sort_by_key(|m| (n(m, "round"), n(m, "position")));
    for m in &done {
        let r = &m["result"];
        if s(r, "decided") == Some("Bye") {
            continue;
        }
        let (a, bb) = (s(m, "a").unwrap_or_default(), s(m, "b").unwrap_or_default());
        let (Some(ia), Some(ib)) = (idx(&rows, a), idx(&rows, bb)) else {
            continue;
        };
        let (sa, sb) = (n(r, "score_a"), n(r, "score_b"));
        let a_won = s(r, "winner") == Some(a);
        rows[ia].played += 1;
        rows[ib].played += 1;
        rows[ia].score_for += sa;
        rows[ia].score_against += sb;
        rows[ib].score_for += sb;
        rows[ib].score_against += sa;
        if a_won {
            rows[ia].won += 1;
            rows[ib].lost += 1;
        } else {
            rows[ib].won += 1;
            rows[ia].lost += 1;
        }
        rows[ia].form.push(a_won);
        rows[ib].form.push(!a_won);
    }
    for r in rows.iter_mut() {
        r.diff = r.score_for - r.score_against;
    }
    let head = |p: &str, group: &[String]| {
        done.iter()
            .filter(|m| {
                let r = &m["result"];
                let (a, bb) = (s(m, "a").unwrap_or_default(), s(m, "b").unwrap_or_default());
                s(r, "winner") == Some(p)
                    && (a == p || bb == p)
                    && group.iter().any(|g| g == if a == p { bb } else { a })
            })
            .count()
    };
    rows.sort_by(|x, y| y.won.cmp(&x.won).then(y.diff.cmp(&x.diff)));
    let mut ranked: Vec<Row> = vec![];
    let mut i = 0;
    while i < rows.len() {
        let mut j = i + 1;
        while j < rows.len() && rows[j].won == rows[i].won && rows[j].diff == rows[i].diff {
            j += 1;
        }
        let mut tied: Vec<Row> = rows[i..j].to_vec();
        let group: Vec<String> = tied.iter().map(|r| r.participant.clone()).collect();
        tied.sort_by(|x, y| {
            head(&y.participant, &group)
                .cmp(&head(&x.participant, &group))
                .then(y.score_for.cmp(&x.score_for))
                .then_with(|| names(&x.participant).cmp(&names(&y.participant)))
        });
        ranked.extend(tied);
        i = j;
    }
    for k in 0..ranked.len() {
        let level = k > 0 && {
            let (bf, r) = (&ranked[k - 1], &ranked[k]);
            bf.won == r.won
                && bf.diff == r.diff
                && bf.score_for == r.score_for
                && head(&bf.participant, std::slice::from_ref(&r.participant))
                    == head(&r.participant, std::slice::from_ref(&bf.participant))
        };
        ranked[k].rank = if level { ranked[k - 1].rank } else { k + 1 };
    }
    ranked
}

/// `signed`
pub fn signed(v: i64) -> String {
    match v.cmp(&0) {
        std::cmp::Ordering::Greater => format!("+{v}"),
        std::cmp::Ordering::Less => format!("\u{2212}{}", v.abs()),
        std::cmp::Ordering::Equal => "0".into(),
    }
}

/// `FinalRow` / `FinalTable`
pub struct FinalRow {
    pub participant: String,
    pub place: Option<usize>,
    pub won: Option<i64>,
    pub lost: Option<i64>,
}

pub struct FinalTable {
    pub group: Option<usize>,
    pub rows: Vec<FinalRow>,
}

/// `finalStandings`
pub fn final_standings(
    champion: Option<&str>,
    participants: &[Value],
    table: &[Value],
    names: impl Fn(&str) -> String,
) -> Vec<FinalTable> {
    let tables: Vec<(usize, &Vec<Value>)> = table
        .iter()
        .enumerate()
        .filter_map(|(i, r)| r.as_array().filter(|a| !a.is_empty()).map(|a| (i, a)))
        .collect();
    if !tables.is_empty() {
        let groups = table.len() > 1;
        return tables
            .into_iter()
            .map(|(i, rows)| FinalTable {
                group: groups.then_some(i),
                rows: rows
                    .iter()
                    .enumerate()
                    .map(|(place, r)| FinalRow {
                        participant: s(r, "participant").unwrap_or_default().to_owned(),
                        place: Some(place + 1),
                        won: Some(n(r, "wins")),
                        lost: Some(n(r, "losses")),
                    })
                    .collect(),
            })
            .collect();
    }
    let mut played: Vec<&Value> = participants
        .iter()
        .filter(|p| {
            Some(id(p)) != champion
                && !matches!(s(p, "status"), Some("Pending" | "Waitlisted" | "Withdrawn"))
        })
        .collect();
    played.sort_by(|a, bb| {
        (s(a, "status") == Some("Disqualified"))
            .cmp(&(s(bb, "status") == Some("Disqualified")))
            .then(
                a.get("seed")
                    .and_then(Value::as_i64)
                    .unwrap_or(i64::MAX)
                    .cmp(&bb.get("seed").and_then(Value::as_i64).unwrap_or(i64::MAX)),
            )
            .then_with(|| names(id(a)).cmp(&names(id(bb))))
    });
    let mut rows: Vec<FinalRow> = vec![];
    if let Some(c) = champion {
        rows.push(FinalRow {
            participant: c.to_owned(),
            place: Some(1),
            won: None,
            lost: None,
        });
    }
    rows.extend(played.into_iter().map(|p| FinalRow {
        participant: id(p).to_owned(),
        place: None,
        won: None,
        lost: None,
    }));
    if rows.is_empty() {
        vec![]
    } else {
        vec![FinalTable { group: None, rows }]
    }
}

/// A match given by a bye (`isBye` of the match list).
pub fn is_bye(m: &Value) -> bool {
    m.get("result").and_then(|r| s(r, "decided")) == Some("Bye")
        || (s(m, "status") == Some("Done") && !(s(m, "a").is_some() && s(m, "b").is_some()))
}

/// `upsert`
pub fn upsert(list: &mut Vec<Value>, item: Value) {
    match list.iter().position(|x| id(x) == id(&item)) {
        Some(i) => list[i] = item,
        None => list.push(item),
    }
}

/// (lane tourney) A match update into the list. Gateway events and some
/// answers leave `reports` out (only referees and organisers may read them):
/// the reports already known stay, so "Reported scores" does not vanish
/// after a report. The web replaces the match whole (web follow-up).
pub fn upsert_match(list: &mut Vec<Value>, mut item: Value) {
    let empty = |v: Option<&Value>| match v {
        None | Some(Value::Null) => true,
        Some(Value::Object(o)) => o.values().all(Value::is_null),
        _ => false,
    };
    if empty(item.get("reports"))
        && let Some(old) = list.iter().find(|x| id(x) == id(&item))
        && !empty(old.get("reports"))
        && let Some(o) = item.as_object_mut()
    {
        o.insert("reports".into(), old["reports"].clone());
    }
    upsert(list, item);
}

/// `gameName`
pub fn game_name(t: &Value) -> String {
    t.get("game_ref")
        .and_then(|g| s(g, "name"))
        .filter(|x| !x.is_empty())
        .or_else(|| t.get("game").and_then(|g| s(g, "name")))
        .unwrap_or_default()
        .to_owned()
}

/// `gameInitials`: two letters for a game without a picture.
pub fn game_initials(name: &str) -> String {
    let words: Vec<&str> = name
        .trim()
        .split(|c: char| c.is_whitespace() || "-_:\u{b7}.".contains(c))
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .collect();
    let letters: String = match words.as_slice() {
        [] => return "?".into(),
        [one] => one.chars().take(2).collect(),
        [a, b, ..] => a.chars().take(1).chain(b.chars().take(1)).collect(),
    };
    letters.to_uppercase()
}

/// `GAME_HUES` / `gameHue`: a curated hue from the name.
pub fn game_hue(name: &str) -> f32 {
    const HUES: [f32; 8] = [212., 262., 328., 12., 32., 148., 184., 236.];
    // FNV-1a over the lower-cased name
    let mut hash: u32 = 0x811c9dc5;
    for c in name.trim().to_lowercase().chars() {
        hash ^= c as u32;
        hash = hash.wrapping_mul(0x01000193);
    }
    HUES[(hash % 8) as usize]
}

/// `gamePictures`: the catalogue's pictures, then an uploaded icon.
pub fn game_pictures(state: &AppState, t: &Value, prefer_cover: bool) -> Vec<String> {
    let r = t.get("game_ref");
    // (privacy lane) catalogue pictures live on other sites: https only, and
    // only through the media proxy (`proxyFile`)
    let outside = |u: &str| {
        u.starts_with("https://")
            .then(|| crate::ui::avatar::proxy_file(state, u))
            .flatten()
    };
    let cover = r.and_then(|g| s(g, "cover")).and_then(outside);
    let icon = r.and_then(|g| s(g, "icon")).and_then(outside);
    let uploaded = t
        .get("game")
        .and_then(|g| g.get("icon"))
        .and_then(|f| crate::ui::home_kit::file_url_of(state, f, "icons"));
    let list = if prefer_cover {
        [cover, icon, uploaded]
    } else {
        [icon, cover, uploaded]
    };
    list.into_iter()
        .flatten()
        .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
        .collect()
}

/// Initials of a name, for an empty picture (`initialsOf`).
pub fn initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(2)
        .flat_map(char::to_uppercase)
        .collect()
}
