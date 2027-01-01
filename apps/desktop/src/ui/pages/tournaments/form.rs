//! (lane pages) `tournaments/TournamentForm.tsx` and `GamePicker.tsx`:
//! create or edit a tournament (`/server/:s/tournaments/new`,
//! `/server/:s/tournaments/:t/edit`). Every field of the contract, the
//! server's defaults (Server settings → Tournaments) and the limits of its
//! level; a problem shows under its field once the form was sent or the
//! field was left. The rules of the draft are `tournamentRules.ts`
//! (`defaultDraft`, `draftFrom`, `draftProblems`, `bodyOf`).
//!
//! Not like the web: the game picture is uploaded as chosen (no square
//! crop dialog in the native app yet).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Local, SecondsFormat, TimeZone, Timelike, Utc};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, Hsla, Image, ImageFormat,
    InteractiveElement, IntoElement, ObjectFit, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Subscription, WeakEntity, Window, div, img,
    px,
};
use gpui_component::input::{InputEvent, InputState, TextareaState};
use gpui_component::v_flex;
use serde_json::{Value, json};
use zrzur_core::models as v0;
use zrzur_i18n::{Arg, t, t_args, t_ctx};

use super::super::super::home_kit::{self as kit, hrow, tok};
use super::super::super::settings::parts::{self as sp, Variant};
use super::data::{self, Fail, TournamentCall as Tc};
use super::{labels, parts};
use crate::state::{AppState, Route};
use crate::ui::kit::select::{Select, SelectOption};
use crate::ui::modals::event_parts::{self, switch_box};
use crate::ui::modals::events::{DateFieldProps, DatePick, MemberPicker, date_time_card};
use crate::ui::modals::frame::{self, Action, ActionVariant, Frame};
use crate::ui::pages::perks;

// ------------------------------------------------------------- the rules

/// `FORMATS`
const FORMATS: [&str; 4] = [
    "SingleElimination",
    "DoubleElimination",
    "RoundRobin",
    "GroupsKnockout",
];
/// `BEST_OF`
const BEST_OF: [i64; 4] = [1, 3, 5, 7];
/// `STRUCTURAL`: what only changes before a tournament runs.
const STRUCTURAL: [&str; 12] = [
    "format",
    "team_size",
    "max_participants",
    "registration_opens_at",
    "registration_closes_at",
    "starts_at",
    "checkin_minutes",
    "best_of",
    "groups",
    "questions",
    "veto",
    "round_days",
];
const ROUND_DAY_CHOICES: [i64; 8] = [1, 2, 3, 4, 5, 7, 10, 14];
const VETO_BAN_CHOICES: [i64; 7] = [0, 1, 2, 3, 4, 5, 6];
const CHECKIN_CHOICES: [i64; 10] = [0, 5, 10, 15, 30, 45, 60, 90, 120, 180];
const NO_SHOW_CHOICES: [i64; 7] = [5, 10, 15, 20, 30, 45, 60];
/// `REGION_CHOICES`
const REGIONS: [&str; 8] = [
    "All",
    "Europe",
    "NorthAmerica",
    "SouthAmerica",
    "Mena",
    "Africa",
    "Asia",
    "Oceania",
];

/// `LIMITS`
mod limits {
    pub const NAME: usize = 64;
    pub const GAME: usize = 48;
    pub const RULES: usize = 4000;
    pub const PRIZE: usize = 200;
    pub const TEAM_SIZE: (i64, i64) = (1, 10);
    pub const MAX_PARTICIPANTS: (i64, i64) = (2, 1024);
    pub const CHECKIN: (i64, i64) = (5, 180);
    pub const GROUPS: (i64, i64) = (2, 32);
    pub const ADVANCE: (i64, i64) = (1, 4);
    pub const ACCOUNT_AGE: (i64, i64) = (0, 3650);
    pub const NO_SHOW: (i64, i64) = (5, 60);
    pub const COMMENTATORS: usize = 2;
    pub const QUESTIONS: usize = 5;
    pub const QUESTION_LABEL: usize = 48;
    pub const VETO_MAPS: (usize, usize) = (2, 15);
    pub const VETO_MAP: usize = 32;
    pub const VETO_BANS: (i64, i64) = (0, 6);
    pub const ROUND_DAYS: (i64, i64) = (1, 14);
}

fn within(v: i64, (min, max): (i64, i64)) -> bool {
    v >= min && v <= max
}

/// `hasFinal`
fn has_final(format: &str) -> bool {
    format != "RoundRobin"
}

/// `roundsScheduled`
fn rounds_scheduled(format: &str) -> bool {
    format == "RoundRobin" || format == "GroupsKnockout"
}

/// `mapsOf`: one per line (or with commas), without empty lines.
fn maps_of(text: &str) -> Vec<String> {
    text.split(['\n', ',', '،'])
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `newQuestionId`
fn new_question_id(taken: &[String]) -> String {
    let mut n = 1;
    while taken.iter().any(|t| *t == format!("q{n}")) {
        n += 1;
    }
    format!("q{n}")
}

fn local_of(ms: Option<i64>) -> DateTime<Local> {
    ms.and_then(|ms| Local.timestamp_millis_opt(ms).single())
        .unwrap_or_else(Local::now)
}

fn iso(d: DateTime<Local>) -> String {
    d.with_timezone(&Utc)
        .to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// `labels.problem`
fn problem_text(key: &str) -> String {
    t(match key {
        "name" => "Give the tournament a name.",
        "nameLong" => "The name can be 64 characters at most.",
        "game" => "Say which game is played.",
        "gameLong" => "The game's name can be 48 characters at most.",
        "teamSize" => "A team has 1 to 10 players.",
        "maxParticipants" => "Between 2 and 1024 places.",
        "closesBeforeOpens" => "Registration has to close after it opens.",
        "startsBeforeCloses" => "The tournament can't start before registration closes.",
        "checkin" => "Check-in is off, or 5 to 180 minutes.",
        "groups" => "2 to 32 groups.",
        "groupsTooMany" => "Every group needs at least two places.",
        "advance" => "1 to 4 go on from each group.",
        "rules" => "The rules can be 4000 characters at most.",
        "prize" => "The prize can be 200 characters at most.",
        "accountAge" => "0 to 3650 days.",
        "noShow" => "5 to 60 minutes.",
        "commentators" => "Name one or two commentators.",
        "questions" => "Up to 5 questions, each with a label of 48 characters at most.",
        "rulesAcceptance" => "Write the rules first: players can't accept empty rules.",
        "vetoMaps" => "2 to 15 maps, each named once, 32 characters at most.",
        "vetoBans" => {
            "Too many bans: after them every game of the longest series still needs a map."
        }
        _ => "A round lasts 1 to 14 days.",
    })
    .into_owned()
}

/// `rankGames`: the exact name first, then names that start with it, then
/// names with a word that does, then the rest, each in the catalogue's order.
fn rank_games(games: Vec<Value>, query: &str) -> Vec<Value> {
    let typed = query.trim().to_lowercase();
    if typed.is_empty() {
        return games;
    }
    let rank = |name: &str| {
        let folded = name.trim().to_lowercase();
        if folded == typed {
            0
        } else if folded.starts_with(&typed) {
            1
        } else if folded
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| w.starts_with(&typed))
        {
            2
        } else {
            3
        }
    };
    let mut ranked: Vec<(usize, usize, Value)> = games
        .into_iter()
        .enumerate()
        .map(|(i, g)| (rank(data::s(&g, "name").unwrap_or_default()), i, g))
        .collect();
    ranked.sort_by_key(|(r, i, _)| (*r, *i));
    ranked.into_iter().map(|(_, _, g)| g).collect()
}

// ------------------------------------------------------------- the form

struct Question {
    id: String,
    input: Entity<InputState>,
    required: bool,
}

/// The text fields, made once the draft is known (an edit loads first).
struct Inputs {
    name: Entity<InputState>,
    game: Entity<InputState>,
    prize: Entity<InputState>,
    rules: Entity<TextareaState>,
    maps: Entity<TextareaState>,
    team_size: Entity<InputState>,
    places: Entity<InputState>,
    groups: Entity<InputState>,
    advance: Entity<InputState>,
    age: Entity<InputState>,
}

/// The steps (Maher 2026-12-22: each fits its card, nothing is further down):
/// the game, the format, the players, the dates, the rules, what is optional,
/// and what happens in the server.
const LAST_STEP: usize = 6;

/// The step of what is optional: one [`Extra`] on screen at a time.
const EXTRA_STEP: usize = 5;

/// The parts of the optional step.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Extra {
    Questions,
    Veto,
    Commentary,
}

/// The step a field stands in, by the name of its problem.
fn step_of(problem: &str) -> usize {
    match problem {
        "format" | "groupCount" | "groupAdvance" | "roundDays" => 1,
        "teamSize" | "maxParticipants" | "minAccountAgeDays" => 2,
        "closesAt" | "startsAt" | "checkinMinutes" | "noShowMinutes" => 3,
        "rules" | "prize" | "rulesAcceptance" => 4,
        "questions" | "vetoMaps" | "vetoBans" | "commentators" => EXTRA_STEP,
        // name, game, picture
        _ => 0,
    }
}

/// The part of the optional step a problem stands in.
fn extra_of(problem: &str) -> Option<Extra> {
    match problem {
        "questions" => Some(Extra::Questions),
        "vetoMaps" | "vetoBans" => Some(Extra::Veto),
        "commentators" => Some(Extra::Commentary),
        _ => None,
    }
}

/// `part`, only while its step is on screen.
fn on_step(stack: gpui::Div, here: bool, part: impl IntoElement) -> gpui::Div {
    stack.when(here, |d| d.child(part))
}

/// The form on screen, or a new one left half filled in with Escape: it opens
/// again as it was. Cancel and saving let it go.
struct Kept {
    me: Option<String>,
    form: Entity<Form>,
}
impl gpui::Global for Kept {}

/// The form open last (development commands).
pub fn current(cx: &App) -> Option<Entity<Form>> {
    cx.try_global::<Kept>().map(|k| k.form.clone())
}

fn forget(cx: &mut App) {
    if cx.has_global::<Kept>() {
        cx.remove_global::<Kept>();
    }
}

/// Opens the card that makes a tournament in `server`, or changes `editing`
/// (Maher 2026-12-22: over the app, as every other thing people make).
pub fn open(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    server: &str,
    editing: Option<String>,
) {
    let me = state.read(cx).store.me.clone();
    let kept = cx
        .try_global::<Kept>()
        .filter(|k| k.me == me && editing.is_none())
        .map(|k| k.form.clone())
        .filter(|f| {
            let f = f.read(cx);
            f.server == server && f.editing.is_none()
        });
    let view = match kept {
        Some(f) => f,
        None => {
            let (state, server) = (state.clone(), server.to_owned());
            cx.new(|cx| Form::new(state, server, editing, cx))
        }
    };
    cx.set_global(Kept {
        me,
        form: view.clone(),
    });
    let handle = window.window_handle();
    view.update(cx, |f, _| f.window = Some(handle));
    let weak = view.downgrade();
    frame::open_dismissable(window, cx, frame::CARD, true, view.clone(), move |_, cx| {
        let edit = weak.update(cx, |f, _| {
            f.window = None;
            f.editing.is_some()
        });
        if edit.unwrap_or(true) {
            forget(cx);
        }
    });
    crate::ui::modals::dev_view(cx, &view, Form::dev);
}

pub struct Form {
    state: Entity<AppState>,
    /// the window its card is open in
    window: Option<gpui::AnyWindowHandle>,
    server: String,
    editing: Option<String>,
    /// the tournament as it is (an edit)
    original: Option<Value>,
    loading: bool,
    /// the server's tournament settings (`serverTournaments`)
    settings: Option<Value>,
    public_chosen: bool,

    // the draft, beside its text fields
    game_ref: Option<Value>,
    game_icon: Option<String>,
    icon_preview: Option<PathBuf>,
    format: String,
    team_size: i64,
    max_participants: i64,
    opens: DateTime<Local>,
    closes: DateTime<Local>,
    starts: DateTime<Local>,
    checkin: i64,
    best_of: i64,
    final_best_of: Option<i64>,
    group_count: i64,
    group_advance: i64,
    region: String,
    members_only: bool,
    min_age: i64,
    approval: bool,
    public: bool,
    announce: Option<String>,
    participant_role: Option<String>,
    champion_role: Option<String>,
    no_show: i64,
    commentary: bool,
    commentators: Vec<String>,
    questions: Vec<Question>,
    rules_acceptance: bool,
    veto: bool,
    veto_maps_start: String,
    veto_bans: i64,
    round_days: i64,
    repeat_weekly: bool,

    inputs: Option<Inputs>,
    picker: Option<Entity<MemberPicker>>,
    opens_pick: DatePick,
    closes_pick: DatePick,
    starts_pick: DatePick,

    tried: bool,
    /// the step on screen, and the furthest one reached
    step: usize,
    reached: usize,
    /// the part of the optional step on screen
    extra: Extra,
    left: HashSet<&'static str>,
    pending: bool,
    uploading: bool,
    error: Option<Fail>,

    // GamePicker
    results: Vec<Value>,
    open: bool,
    active: Option<usize>,
    searching: bool,
    asked: u64,
    /// a game chosen with Enter, picked at the next draw (it needs the window)
    pending_pick: Option<Value>,
    scroll: gpui::ScrollHandle,

    _subs: Vec<Subscription>,
}

impl Form {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        editing: Option<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        // `defaultDraft`: a week from now at 20:00, registration closing an
        // hour before, opening at the next quarter hour
        let now = Local::now();
        let starts = local_at(now + chrono::Duration::days(7), 20, 0);
        let closes = starts - chrono::Duration::hours(1);
        let quarter = (now.minute() as i64 + 14) / 15 * 15;
        let opens = local_at(now, now.hour(), 0) + chrono::Duration::minutes(quarter);
        let this = Self {
            window: None,
            state: state.clone(),
            server: server.clone(),
            editing: editing.clone(),
            original: None,
            loading: editing.is_some(),
            settings: None,
            public_chosen: false,
            game_ref: None,
            game_icon: None,
            icon_preview: None,
            format: "SingleElimination".into(),
            team_size: 1,
            max_participants: 16,
            opens,
            closes,
            starts,
            checkin: 30,
            best_of: 1,
            final_best_of: Some(3),
            group_count: 4,
            group_advance: 2,
            region: "All".into(),
            members_only: true,
            min_age: 0,
            approval: false,
            public: false,
            announce: None,
            participant_role: None,
            champion_role: None,
            no_show: 10,
            commentary: false,
            commentators: vec![],
            questions: vec![],
            rules_acceptance: false,
            veto: false,
            veto_maps_start: String::new(),
            veto_bans: 0,
            round_days: 0,
            repeat_weekly: false,
            inputs: None,
            picker: None,
            opens_pick: DatePick::new(Some(opens)),
            closes_pick: DatePick::new(Some(closes)),
            starts_pick: DatePick::new(Some(starts)),
            tried: false,
            step: 0,
            // a tournament that exists opens at any of its steps
            reached: if editing.is_some() { LAST_STEP } else { 0 },
            extra: Extra::Questions,
            left: HashSet::new(),
            pending: false,
            uploading: false,
            error: None,
            results: vec![],
            open: false,
            active: None,
            searching: false,
            asked: 0,
            pending_pick: None,
            scroll: gpui::ScrollHandle::new(),
            _subs: vec![],
        };
        // the server's defaults, and its perks
        perks::load_perks(&state, &server, false, cx);
        let sv = server.clone();
        data::fetch(
            &state,
            cx,
            move |api| async move { api.server_json(&sv).await },
            |this: &mut Self, r, cx| {
                if let Ok(v) = r {
                    let settings = v.get("tournaments").cloned().unwrap_or(Value::Null);
                    if this.editing.is_none() {
                        let get =
                            |k: &str| settings.get(k).and_then(Value::as_str).map(str::to_owned);
                        this.announce = this.announce.take().or_else(|| get("announce_channel"));
                        this.participant_role = this
                            .participant_role
                            .take()
                            .or_else(|| get("participant_role"));
                        this.champion_role =
                            this.champion_role.take().or_else(|| get("champion_role"));
                        // a new tournament follows "public by default" until the field is changed
                        if !this.public_chosen {
                            this.public =
                                settings.get("public_by_default").and_then(Value::as_bool)
                                    == Some(true);
                        }
                    }
                    this.settings = Some(settings);
                    cx.notify();
                }
            },
        );
        if let Some(id) = editing {
            data::call(
                &state,
                cx,
                Tc::Get(data::tref(&server, &id)),
                |this: &mut Self, r, cx| {
                    this.loading = false;
                    match r {
                        Ok(v) => this.fill(data::view_of(v).tournament),
                        Err(e) => this.error = Some(e),
                    }
                    cx.notify();
                },
            );
        }
        this
    }

    /// `draftFrom`: the form filled from the tournament.
    fn fill(&mut self, tv: Value) {
        let n = |k: &str| data::n(&tv, k);
        self.format = data::s(&tv, "format")
            .unwrap_or("SingleElimination")
            .to_owned();
        self.team_size = n("team_size");
        self.max_participants = n("max_participants");
        self.opens = local_of(data::at(&tv, "registration_opens_at"));
        self.closes = local_of(data::at(&tv, "registration_closes_at"));
        self.starts = local_of(data::at(&tv, "starts_at"));
        self.opens_pick = DatePick::new(Some(self.opens));
        self.closes_pick = DatePick::new(Some(self.closes));
        self.starts_pick = DatePick::new(Some(self.starts));
        self.checkin = n("checkin_minutes");
        let best = tv.get("best_of").cloned().unwrap_or(Value::Null);
        self.best_of = best.get("default").and_then(Value::as_i64).unwrap_or(1);
        self.final_best_of = best.get("final").and_then(Value::as_i64);
        let groups = tv.get("groups").cloned().unwrap_or(Value::Null);
        self.group_count = groups.get("count").and_then(Value::as_i64).unwrap_or(4);
        self.group_advance = groups.get("advance").and_then(Value::as_i64).unwrap_or(2);
        self.region = data::s(&tv, "region").unwrap_or("All").to_owned();
        let el = tv.get("eligibility").cloned().unwrap_or(Value::Null);
        self.members_only = el
            .get("members_only")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        self.min_age = el
            .get("min_account_age_days")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        self.approval = el
            .get("approval_required")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        self.public = data::b(&tv, "public");
        self.announce = data::s(&tv, "announce_channel").map(str::to_owned);
        self.participant_role = data::s(&tv, "participant_role").map(str::to_owned);
        self.champion_role = data::s(&tv, "champion_role").map(str::to_owned);
        self.no_show = n("no_show_minutes");
        let commentary = tv.get("commentary").cloned().unwrap_or(Value::Null);
        self.commentary = commentary.get("enabled").and_then(Value::as_bool) == Some(true);
        self.commentators = data::strs(&commentary, "commentators");
        self.rules_acceptance = data::b(&tv, "rules_acceptance");
        let veto = tv.get("veto").filter(|v| v.is_object()).cloned();
        self.veto = veto.is_some();
        self.veto_maps_start = veto
            .as_ref()
            .map(|v| data::strs(v, "maps").join("\n"))
            .unwrap_or_default();
        self.veto_bans = veto
            .as_ref()
            .and_then(|v| v.get("bans"))
            .and_then(Value::as_i64)
            .unwrap_or(0);
        self.round_days = n("round_days");
        self.repeat_weekly = data::b(&tv, "repeat_weekly");
        let game = tv.get("game").cloned().unwrap_or(Value::Null);
        self.game_icon = match game.get("icon") {
            Some(Value::String(s)) => Some(s.clone()),
            Some(v) => data::s(v, "_id").map(str::to_owned),
            None => None,
        };
        self.game_ref = tv.get("game_ref").filter(|g| g.is_object()).cloned();
        self.original = Some(tv);
    }

    /// `locked`: dates, size and format only change before it runs.
    fn locked(&self) -> bool {
        self.original
            .as_ref()
            .is_some_and(|o| !matches!(data::status(o), "Draft" | "Registration" | "CheckIn"))
    }

    /// The text fields, once the draft is known.
    fn ensure_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.inputs.is_some() || self.loading {
            return;
        }
        let o = self.original.clone().unwrap_or(Value::Null);
        let text = |v: &str| v.to_owned();
        let name = cx.new(|cx| {
            InputState::new(window, cx).default_value(text(data::s(&o, "name").unwrap_or_default()))
        });
        let game_name = o
            .get("game")
            .and_then(|g| data::s(g, "name"))
            .unwrap_or_default()
            .to_owned();
        let game = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("e.g. EA SPORTS FC, Valorant, Chess").into_owned())
                .default_value(game_name)
        });
        let prize = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("e.g. a champion role and a shout-out").into_owned())
                .default_value(text(data::s(&o, "prize").unwrap_or_default()))
        });
        let rules_text = data::s(&o, "rules").unwrap_or_default().to_owned();
        let rules = cx.new(|cx| {
            TextareaState::new(window, cx)
                .spell_checker(crate::ui::spellcheck::checker())
                .auto_grow(4, 14)
                .placeholder(
                    t("Settings, maps, how to report a score, what counts as a no-show…")
                        .into_owned(),
                )
                .default_value(rules_text)
        });
        let maps_text = self.veto_maps_start.clone();
        let maps = cx.new(|cx| {
            TextareaState::new(window, cx)
                .spell_checker(crate::ui::spellcheck::checker())
                .auto_grow(4, 15)
                .placeholder(t("e.g. Ascent, Bind, Haven… or characters").into_owned())
                .default_value(maps_text)
        });
        let number = |v: i64, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).default_value(v.to_string()))
        };
        let team_size = number(self.team_size, window, cx);
        let places = number(self.max_participants, window, cx);
        let groups = number(self.group_count, window, cx);
        let advance = number(self.group_advance, window, cx);
        let age = number(self.min_age, window, cx);

        let mut subs = vec![];
        let watch = |key: &'static str,
                     input: &Entity<InputState>,
                     window: &mut Window,
                     cx: &mut Context<Self>| {
            cx.subscribe_in(
                input,
                window,
                move |this: &mut Self, input, e: &InputEvent, _window, cx| match e {
                    InputEvent::Change => {
                        let value = input.read(cx).value().to_string();
                        let n = value.trim().parse::<i64>().unwrap_or(0);
                        match key {
                            "teamSize" => this.team_size = n,
                            "maxParticipants" => this.max_participants = n,
                            "groupCount" => this.group_count = n,
                            "groupAdvance" => this.group_advance = n,
                            "minAccountAgeDays" => this.min_age = n,
                            _ => {}
                        }
                        cx.notify();
                    }
                    InputEvent::Blur => {
                        this.left.insert(key);
                        cx.notify();
                    }
                    _ => {}
                },
            )
        };
        subs.push(watch("name", &name, window, cx));
        subs.push(watch("prize", &prize, window, cx));
        subs.push(watch("teamSize", &team_size, window, cx));
        subs.push(watch("maxParticipants", &places, window, cx));
        subs.push(watch("groupCount", &groups, window, cx));
        subs.push(watch("groupAdvance", &advance, window, cx));
        subs.push(watch("minAccountAgeDays", &age, window, cx));
        subs.push(cx.subscribe_in(
            &game,
            window,
            |this: &mut Self, input, e: &InputEvent, _window, cx| match e {
                InputEvent::Change => {
                    let value = input.read(cx).value().to_string();
                    this.typed(value, cx);
                }
                InputEvent::PressEnter { .. } => {
                    if let Some(game) = this.active.and_then(|i| this.results.get(i)).cloned() {
                        this.pending_pick = Some(game);
                    }
                    cx.notify();
                }
                InputEvent::Blur => {
                    this.left.insert("game");
                    this.open = false;
                    cx.notify();
                }
                _ => {}
            },
        ));
        subs.push(cx.observe(&rules, |_, _, cx| cx.notify()));
        subs.push(cx.observe(&maps, |_, _, cx| cx.notify()));

        // the questions
        if let Some(qs) = o.get("questions").and_then(Value::as_array) {
            for q in qs {
                let label = data::s(q, "label").unwrap_or_default().to_owned();
                let input = cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder(t("e.g. Your in-game name").into_owned())
                        .default_value(label)
                });
                subs.push(cx.observe(&input, |_, _, cx| cx.notify()));
                self.questions.push(Question {
                    id: data::s(q, "id").unwrap_or_default().to_owned(),
                    input,
                    required: q.get("required").and_then(Value::as_bool).unwrap_or(true),
                });
            }
        }
        self._subs = subs;
        self.inputs = Some(Inputs {
            name,
            game,
            prize,
            rules,
            maps,
            team_size,
            places,
            groups,
            advance,
            age,
        });
    }

    fn text(&self, of: fn(&Inputs) -> &Entity<InputState>, cx: &App) -> String {
        self.inputs
            .as_ref()
            .map(|i| of(i).read(cx).value().to_string())
            .unwrap_or_default()
    }

    fn rules(&self, cx: &App) -> String {
        self.inputs
            .as_ref()
            .map(|i| i.rules.read(cx).value().to_string())
            .unwrap_or_default()
    }

    fn maps(&self, cx: &App) -> Vec<String> {
        self.inputs
            .as_ref()
            .map(|i| maps_of(&i.maps.read(cx).value()))
            .unwrap_or_default()
    }

    // -------------------------------------------------------- problems

    /// `draftProblems` plus the limits of the server's level.
    fn problems(&self, cx: &mut App) -> HashMap<&'static str, String> {
        let mut out: HashMap<&'static str, &'static str> = HashMap::new();
        let name = self.text(|i| &i.name, cx);
        let game = self.text(|i| &i.game, cx);
        let rules = self.rules(cx);
        let prize = self.text(|i| &i.prize, cx);
        if name.trim().is_empty() {
            out.insert("name", "name");
        } else if name.trim().chars().count() > limits::NAME {
            out.insert("name", "nameLong");
        }
        if game.trim().is_empty() {
            out.insert("game", "game");
        } else if game.trim().chars().count() > limits::GAME {
            out.insert("game", "gameLong");
        }
        if !within(self.team_size, limits::TEAM_SIZE) {
            out.insert("teamSize", "teamSize");
        }
        if !within(self.max_participants, limits::MAX_PARTICIPANTS) {
            out.insert("maxParticipants", "maxParticipants");
        }
        if self.closes <= self.opens {
            out.insert("closesAt", "closesBeforeOpens");
        }
        if self.starts < self.closes {
            out.insert("startsAt", "startsBeforeCloses");
        }
        if self.checkin != 0 && !within(self.checkin, limits::CHECKIN) {
            out.insert("checkinMinutes", "checkin");
        }
        if self.format == "GroupsKnockout" {
            if !within(self.group_count, limits::GROUPS) {
                out.insert("groupCount", "groups");
            } else if self.group_count * 2 > self.max_participants {
                out.insert("groupCount", "groupsTooMany");
            }
            if !within(self.group_advance, limits::ADVANCE) {
                out.insert("groupAdvance", "advance");
            }
        }
        if rules.chars().count() > limits::RULES {
            out.insert("rules", "rules");
        }
        if prize.chars().count() > limits::PRIZE {
            out.insert("prize", "prize");
        }
        if !within(self.min_age, limits::ACCOUNT_AGE) {
            out.insert("minAccountAgeDays", "accountAge");
        }
        if !within(self.no_show, limits::NO_SHOW) {
            out.insert("noShowMinutes", "noShow");
        }
        let commentators = self.commentators(cx);
        if self.commentary && (commentators.is_empty() || commentators.len() > limits::COMMENTATORS)
        {
            out.insert("commentators", "commentators");
        }
        if self.questions.len() > limits::QUESTIONS
            || self.questions.iter().any(|q| {
                let l = q.input.read(cx).value().trim().chars().count();
                l == 0 || l > limits::QUESTION_LABEL
            })
        {
            out.insert("questions", "questions");
        }
        if self.rules_acceptance && rules.trim().is_empty() {
            out.insert("rulesAcceptance", "rulesAcceptance");
        }
        if self.veto {
            let maps = self.maps(cx);
            let unique: HashSet<String> = maps.iter().map(|m| m.to_lowercase()).collect();
            let longest = self.best_of.max(if has_final(&self.format) {
                self.final_best_of.unwrap_or(0)
            } else {
                0
            });
            if maps.len() < limits::VETO_MAPS.0
                || maps.len() > limits::VETO_MAPS.1
                || unique.len() != maps.len()
                || maps.iter().any(|m| m.chars().count() > limits::VETO_MAP)
            {
                out.insert("vetoMaps", "vetoMaps");
            } else if !within(self.veto_bans, limits::VETO_BANS)
                || (maps.len() as i64) < self.veto_bans + longest
            {
                out.insert("vetoBans", "vetoBans");
            }
        }
        if rounds_scheduled(&self.format)
            && self.round_days != 0
            && !within(self.round_days, limits::ROUND_DAYS)
        {
            out.insert("roundDays", "roundDays");
        }
        let mut out: HashMap<&'static str, String> =
            out.into_iter().map(|(k, v)| (k, problem_text(v))).collect();

        // the server's level
        let pk = perks::server_perks(&self.state, &self.server, cx);
        if let (None, (Some(max), _)) = (
            out.get("maxParticipants"),
            pk.limit_of("tournament_participants"),
        ) && self.max_participants as f64 > max
        {
            out.insert("maxParticipants", t_args("This server's level allows up to {maxPlaces, plural, one {# place} other {# places}}.", &[("maxPlaces", Arg::from(max as i64))]));
        }
        if let (None, (Some(max), _)) = (out.get("teamSize"), pk.limit_of("tournament_team_size"))
            && self.team_size as f64 > max
        {
            out.insert(
                "teamSize",
                t_args(
                    "This server's level allows teams of up to {maxTeam}.",
                    &[("maxTeam", Arg::from(max as i64))],
                ),
            );
        }
        if let (None, (Some(max), _)) = (
            out.get("commentators"),
            pk.limit_of("tournament_commentators"),
        ) && self.commentary
            && commentators.len() as f64 > max
        {
            out.insert(
                "commentators",
                t_args(
                    "Commentators at this server's level: up to {maxVoices}.",
                    &[("maxVoices", Arg::from(max as i64))],
                ),
            );
        }
        if !self.format_allowed(&self.format, &pk) {
            out.insert(
                "format",
                t("This format needs a server at level 3.").into_owned(),
            );
        }
        // (lane events, Maher 2026-12-15) a tournament needs its picture, like a
        // Discover listing: an uploaded one or the catalogue game's art
        if !self.has_picture() {
            out.insert("picture", t("Choose a game picture").into_owned());
        }
        out
    }

    /// (lane events) a picture of its own, or the catalogue game's art
    fn has_picture(&self) -> bool {
        self.game_icon.is_some()
            || self.icon_preview.is_some()
            || self.game_ref.as_ref().is_some_and(|g| {
                ["icon", "cover"]
                    .iter()
                    .any(|k| data::s(g, k).is_some_and(|u| !u.is_empty()))
            })
    }

    /// (lane events) a wide picture for the band: the catalogue game's cover
    fn has_banner(&self) -> bool {
        self.game_ref
            .as_ref()
            .is_some_and(|g| data::s(g, "cover").is_some_and(|u| !u.is_empty()))
    }

    fn commentators(&self, cx: &App) -> Vec<String> {
        match &self.picker {
            Some(p) => p.read(cx).value.clone(),
            None => self.commentators.clone(),
        }
    }

    /// `formatAllowed`: an edit keeps the format it has.
    fn format_allowed(&self, format: &str, pk: &perks::ServerPerks) -> bool {
        match pk.limits.get("tournament_formats") {
            Some(perks::Limit::Names(allowed)) => {
                allowed.iter().any(|a| a == format)
                    || self.original.as_ref().and_then(|o| data::s(o, "format")) == Some(format)
            }
            _ => true,
        }
    }

    fn shown(&self, problems: &HashMap<&'static str, String>, key: &'static str) -> Option<String> {
        (self.tried || self.left.contains(key))
            .then(|| problems.get(key).cloned())
            .flatten()
    }

    // -------------------------------------------------------- GamePicker

    /// `typed`: a name changed by hand is no longer the catalogue's game;
    /// two letters or more ask the catalogue after a pause.
    fn typed(&mut self, value: String, cx: &mut Context<Self>) {
        if self
            .game_ref
            .as_ref()
            .is_some_and(|g| data::s(g, "name") == Some(value.trim()))
        {
            return;
        }
        if self.game_ref.is_some() {
            self.game_ref = None;
        }
        self.asked += 1;
        let query = value.trim().to_owned();
        if query.chars().count() < 2 {
            self.results.clear();
            self.open = false;
            self.searching = false;
            cx.notify();
            return;
        }
        let mine = self.asked;
        cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                cx.background_executor()
                    .timer(Duration::from_millis(300))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if this.asked == mine {
                        this.look(query, mine, cx);
                    }
                });
            },
        )
        .detach();
        cx.notify();
    }

    fn look(&mut self, query: String, mine: u64, cx: &mut Context<Self>) {
        self.searching = true;
        data::call(
            &self.state,
            cx,
            Tc::Games {
                query: query.clone(),
                limit: 8,
            },
            move |this: &mut Self, r, cx| {
                if this.asked != mine {
                    return;
                }
                this.searching = false;
                match r {
                    Ok(v) => {
                        let found: Vec<Value> = data::list_of(&v, "games")
                            .into_iter()
                            .filter(|g| {
                                data::s(g, "id").is_some()
                                    && data::s(g, "name").is_some_and(|n| !n.is_empty())
                            })
                            .collect();
                        this.results = rank_games(found, &query);
                        this.active = None;
                        this.open = !this.results.is_empty();
                    }
                    // the catalogue is off or did not answer: the name alone is fine
                    Err(_) => {
                        this.results.clear();
                        this.open = false;
                    }
                }
                cx.notify();
            },
        );
    }

    fn pick(&mut self, game: Value, window: &mut Window, cx: &mut Context<Self>) {
        self.asked += 1;
        let name = data::s(&game, "name").unwrap_or_default().to_owned();
        self.game_ref = Some(game);
        self.open = false;
        self.results.clear();
        if let Some(i) = &self.inputs {
            i.game.update(cx, |s, cx| s.set_value(name, window, cx));
        }
        cx.notify();
    }

    // -------------------------------------------------------- the picture

    fn choose_picture(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                let Ok(Ok(Some(paths))) = rx.await else {
                    return;
                };
                let Some(path) = paths.into_iter().next() else {
                    return;
                };
                // `cropProcess({ ratio: 1, ratioLabel: Square, allowModeToggle: false })` (lane chatfx)
                let _ = cx.update(|cx| {
                    let Some(window) = cx.active_window() else {
                        return;
                    };
                    let _ = window.update(cx, |_, window, cx| {
                        let options = crate::ui::modals::crop::CropOptions::new(
                            1.,
                            zrzur_i18n::t("Square").into_owned(),
                        )
                        .fixed();
                        crate::ui::modals::crop::crop_then(
                            path,
                            options,
                            window,
                            cx,
                            move |path, _, cx| {
                                let _ = this.update(cx, |this, cx| this.upload(path, cx));
                            },
                        );
                    });
                });
            },
        )
        .detach();
    }

    fn upload(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let (api, base) = {
            let s = self.state.read(cx);
            (s.api.clone(), s.config.as_ref().and_then(|c| c.files_url()))
        };
        let (Some(api), Some(base)) = (api, base) else {
            return;
        };
        self.uploading = true;
        self.error = None;
        cx.notify();
        let file = path.clone();
        cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                let fut = async move {
                    let bytes = std::fs::read(&file)
                        .map_err(|e| zrzur_core::ApiError::Decode(e.to_string()))?;
                    let name = file
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "image.png".into());
                    api.upload(&base, "icons", &name, &bytes, mime_of(&name))
                        .await
                };
                let r = crate::runtime::run(fut).await;
                let _ = this.update(cx, |this, cx| {
                    this.uploading = false;
                    match r {
                        Ok(Ok(id)) => {
                            this.game_icon = Some(id);
                            this.icon_preview = Some(path);
                        }
                        Ok(Err(e)) => {
                            this.error = Some(Fail {
                                text: crate::ui::modals::error_message(&e),
                                kind: e.kind(),
                                level: None,
                                reason: None,
                            })
                        }
                        Err(e) => {
                            this.error = Some(Fail {
                                text: e.to_string(),
                                kind: None,
                                level: None,
                                reason: None,
                            })
                        }
                    }
                    cx.notify();
                });
            },
        )
        .detach();
    }

    // -------------------------------------------------------- saving

    /// `bodyOf`
    fn body(&self, cx: &App) -> Value {
        let mut b = json!({
            "name": self.text(|i| &i.name, cx).trim(),
            "game_name": self.text(|i| &i.game, cx).trim(),
            "format": self.format,
            "team_size": self.team_size,
            "max_participants": self.max_participants,
            "registration_opens_at": iso(self.opens),
            "registration_closes_at": iso(self.closes),
            "starts_at": iso(self.starts),
            "checkin_minutes": self.checkin,
            "best_of": { "default": self.best_of },
            "rules": self.rules(cx),
            "region": self.region,
            "eligibility": {
                "members_only": self.members_only,
                "min_account_age_days": self.min_age,
                "approval_required": self.approval,
            },
            "public": self.public,
            "no_show_minutes": self.no_show,
            "questions": self.questions.iter().map(|q| json!({
                "id": q.id,
                "label": q.input.read(cx).value().trim(),
                "required": q.required,
            })).collect::<Vec<_>>(),
            "rules_acceptance": self.rules_acceptance,
            "repeat_weekly": self.repeat_weekly,
        });
        if let Some(icon) = &self.game_icon {
            b["game_icon"] = json!(icon);
        }
        if let Some(g) = &self.game_ref {
            b["game_ref"] = json!({ "id": g.get("id"), "source": g.get("source") });
        }
        if let Some(f) = self.final_best_of.filter(|_| has_final(&self.format)) {
            b["best_of"]["final"] = json!(f);
        }
        if self.format == "GroupsKnockout" {
            b["groups"] = json!({ "count": self.group_count, "advance": self.group_advance });
        }
        let prize = self.text(|i| &i.prize, cx);
        if !prize.trim().is_empty() {
            b["prize"] = json!(prize.trim());
        }
        for (key, v) in [
            ("announce_channel", &self.announce),
            ("participant_role", &self.participant_role),
            ("champion_role", &self.champion_role),
        ] {
            if let Some(v) = v {
                b[key] = json!(v);
            }
        }
        // off: left out (the server refuses a room without commentators)
        if self.commentary {
            b["commentary"] = json!({ "enabled": true, "commentators": self.commentators(cx) });
        }
        if self.veto {
            b["veto"] = json!({ "maps": self.maps(cx), "bans": self.veto_bans });
        }
        if rounds_scheduled(&self.format) && self.round_days != 0 {
            b["round_days"] = json!(self.round_days);
        }
        b
    }

    fn go_step(&mut self, step: usize, cx: &mut Context<Self>) {
        self.step = step.min(LAST_STEP);
        self.reached = self.reached.max(self.step);
        self.tried = false;
        self.scroll.set_offset(gpui::point(px(0.), px(0.)));
        cx.notify();
    }

    /// In the optional step: the first part with something to fix, unless the
    /// one on screen has it.
    fn show_extra(&mut self, problems: &HashMap<&'static str, String>) {
        let wrong = |part: Extra| problems.keys().any(|k| extra_of(k) == Some(part));
        if self.step == EXTRA_STEP
            && !wrong(self.extra)
            && let Some(part) = [Extra::Questions, Extra::Veto, Extra::Commentary]
                .into_iter()
                .find(|e| wrong(*e))
        {
            self.extra = part;
        }
    }

    /// On to the next step, when nothing in this one needs a look.
    fn next_step(&mut self, cx: &mut Context<Self>) {
        let step = self.step;
        let problems = self.problems(cx);
        if problems.keys().any(|k| step_of(k) == step) {
            self.tried = true;
            self.show_extra(&problems);
            cx.notify();
        } else {
            self.go_step(step + 1, cx);
        }
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        self.tried = true;
        let problems = self.problems(cx);
        if !problems.is_empty() || self.pending {
            // the first step with something to fix opens
            if let Some(step) = problems.keys().map(|k| step_of(k)).min() {
                self.go_step(step, cx);
                self.tried = true;
                self.show_extra(&problems);
            }
            cx.notify();
            return;
        }
        self.pending = true;
        self.error = None;
        let body = self.body(cx);
        let server = self.server.clone();
        match self.original.clone() {
            Some(before) => {
                let has = |k: &str| before.get(k).is_some_and(|v| !v.is_null());
                let mut remove: Vec<&str> = vec![];
                if has("prize") && body.get("prize").is_none() {
                    remove.push("Prize");
                }
                let before_icon = match before.get("game").and_then(|g| g.get("icon")) {
                    Some(Value::String(s)) => Some(s.clone()),
                    Some(v) => data::s(v, "_id").map(str::to_owned),
                    None => None,
                };
                if before_icon.is_some() && body.get("game_icon").is_none() {
                    remove.push("GameIcon");
                }
                if has("game_ref") && body.get("game_ref").is_none() {
                    remove.push("GameRef");
                }
                if has("announce_channel") && body.get("announce_channel").is_none() {
                    remove.push("AnnounceChannel");
                }
                if has("participant_role") && body.get("participant_role").is_none() {
                    remove.push("ParticipantRole");
                }
                if has("champion_role") && body.get("champion_role").is_none() {
                    remove.push("ChampionRole");
                }
                if before
                    .get("commentary")
                    .and_then(|c| c.get("enabled"))
                    .and_then(Value::as_bool)
                    == Some(true)
                    && body.get("commentary").is_none()
                {
                    remove.push("Commentary");
                }
                let mut sent = body.clone();
                let obj = sent.as_object_mut().expect("body is an object");
                if self.locked() {
                    // under way: the structure stays
                    for key in STRUCTURAL {
                        obj.remove(key);
                    }
                } else {
                    if has("groups") && body.get("groups").is_none() {
                        remove.push("Groups");
                    }
                    if has("veto") && body.get("veto").is_none() {
                        remove.push("Veto");
                    }
                    if has("round_days") && body.get("round_days").is_none() {
                        remove.push("RoundDays");
                    }
                }
                // an icon already there, or the same catalogue game, is not sent again
                if obj.get("game_icon").and_then(Value::as_str).is_some()
                    && obj.get("game_icon").and_then(Value::as_str) == before_icon.as_deref()
                {
                    obj.remove("game_icon");
                }
                let before_ref = before.get("game_ref").and_then(|g| g.get("id")).cloned();
                if obj.get("game_ref").and_then(|g| g.get("id")).is_some()
                    && obj.get("game_ref").and_then(|g| g.get("id")).cloned() == before_ref
                {
                    obj.remove("game_ref");
                }
                if !remove.is_empty() {
                    obj.insert("remove".into(), json!(remove));
                }
                let id = data::id(&before).to_owned();
                data::call(
                    &self.state,
                    cx,
                    Tc::Edit(data::tref(&server, &id), sent),
                    move |this: &mut Self, r, cx| {
                        this.pending = false;
                        match r {
                            Ok(_) => this.go(Some(id), cx),
                            Err(e) => this.error = Some(e),
                        }
                        cx.notify();
                    },
                );
            }
            None => {
                let referees: Vec<String> = self
                    .settings
                    .as_ref()
                    .map(|s| data::strs(s, "referees"))
                    .unwrap_or_default();
                data::call(
                    &self.state,
                    cx,
                    Tc::Create {
                        server: server.clone(),
                        body,
                    },
                    move |this: &mut Self, r, cx| {
                        this.pending = false;
                        match r {
                            Ok(v) => {
                                let tv = data::view_of(v).tournament;
                                let saved =
                                    Some(data::id(&tv).to_owned()).filter(|s| !s.is_empty());
                                // the server's default referees, when it has any
                                if let Some(id) = &saved
                                    && !referees.is_empty()
                                {
                                    let call =
                                        Tc::Referees(data::tref(&this.server, id), json!(referees));
                                    data::call(&this.state, cx, call, |_: &mut Self, _, _| {});
                                }
                                this.go(saved, cx);
                            }
                            Err(e) => this.error = Some(e),
                        }
                        cx.notify();
                    },
                );
            }
        }
        cx.notify();
    }

    /// Saved: the card closes and the tournament opens. Never
    /// `/tournaments/undefined`: without an id the list opens.
    fn go(&mut self, saved: Option<String>, cx: &mut Context<Self>) {
        let window = self.window.take();
        let route = Route::ServerTournaments {
            server: self.server.clone(),
            path: saved.into_iter().collect(),
        };
        let st = self.state.clone();
        cx.defer(move |cx| {
            forget(cx);
            // closed with Escape meanwhile: whoever went on is not moved
            let Some(window) = window else { return };
            let _ = window.update(cx, |_, window, cx| frame::close(window, cx));
            st.update(cx, |s, cx| s.navigate(route, cx));
        });
    }

    /// `form-field` dev command: set a field by name.
    pub fn dev(&mut self, what: &str, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        match what {
            "submit" => self.submit(cx),
            // `step <1-7>`, `next`, `extra questions|veto|commentary`
            "step" => self.go_step(value.parse::<usize>().unwrap_or(1).saturating_sub(1), cx),
            // the last step is where it is made: that stays a press
            "next" => self.next_step(cx),
            "extra" => {
                self.extra = match value {
                    "veto" => Extra::Veto,
                    "commentary" => Extra::Commentary,
                    _ => Extra::Questions,
                }
            }
            // `scroll <px>`: look further down the form
            "scroll" => self
                .scroll
                .set_offset(gpui::point(px(0.), px(-value.parse::<f32>().unwrap_or(0.)))),
            "format" => self.format = value.to_owned(),
            "veto" => self.veto = value != "off",
            "commentary" => self.commentary = value != "off",
            // (lane pagesx) `public [off]`: shown on Discover
            "public" => self.public = value != "off",
            // (lane pagesx) `maps A, B, C` (the veto's maps), `round-days <n>`,
            // `commentators <user id …>`
            "maps" => {
                if let Some(i) = &self.inputs {
                    let text = value
                        .split(',')
                        .map(str::trim)
                        .collect::<Vec<_>>()
                        .join("\n");
                    i.maps.update(cx, |s, cx| s.set_value(text, window, cx));
                }
            }
            "round-days" => self.round_days = value.parse().unwrap_or(0),
            "commentators" => {
                self.commentators = value.split_whitespace().map(str::to_owned).collect();
                let ids = self.commentators.clone();
                if let Some(p) = &self.picker {
                    p.update(cx, |p, cx| {
                        p.value = ids;
                        cx.notify();
                    });
                }
            }
            "question" => self.add_question(window, cx),
            "name" => {
                if let Some(i) = &self.inputs {
                    i.name
                        .update(cx, |s, cx| s.set_value(value.to_owned(), window, cx));
                }
            }
            "game" => {
                if let Some(i) = &self.inputs {
                    i.game
                        .update(cx, |s, cx| s.set_value(value.to_owned(), window, cx));
                }
                self.typed(value.to_owned(), cx);
            }
            _ => {}
        }
        cx.notify();
    }

    fn add_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.questions.len() >= limits::QUESTIONS || self.locked() {
            return;
        }
        let taken: Vec<String> = self.questions.iter().map(|q| q.id.clone()).collect();
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t("e.g. Your in-game name").into_owned())
        });
        self._subs.push(cx.observe(&input, |_, _, cx| cx.notify()));
        self.questions.push(Question {
            id: new_question_id(&taken),
            input,
            required: true,
        });
    }
}

/// `that day at h:m`, here.
fn local_at(d: DateTime<Local>, h: u32, m: u32) -> DateTime<Local> {
    let naive = d.date_naive().and_hms_opt(h, m, 0).unwrap_or_default();
    Local.from_local_datetime(&naive).earliest().unwrap_or(d)
}

fn mime_of(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".gif") {
        "image/gif"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else {
        "image/jpeg"
    }
}

// --------------------------------------------------------------- parts

thread_local! {
    static GLYPHS: RefCell<HashMap<(&'static str, u32), Arc<Image>>> = RefCell::new(HashMap::new());
}

/// `FormatGlyph`: the bracket, the table or the groups, in `color`.
fn format_glyph(format: &'static str, color: Hsla) -> AnyElement {
    format_glyph_sized(format, color, 28.)
}

/// (lane events) `FormatGlyph` for any format name, `size` square (the hero's stats)
pub(super) fn format_glyph_el(format: &str, color: Hsla, size: f32) -> AnyElement {
    let f = FORMATS
        .iter()
        .find(|x| **x == format)
        .copied()
        .unwrap_or("SingleElimination");
    format_glyph_sized(f, color, size)
}

fn format_glyph_sized(format: &'static str, color: Hsla, size: f32) -> AnyElement {
    let rgb = color.to_rgb();
    let hex = ((rgb.r * 255.).round() as u32) << 16
        | ((rgb.g * 255.).round() as u32) << 8
        | (rgb.b * 255.).round() as u32;
    let image = GLYPHS.with(|cache| {
        cache
            .borrow_mut()
            .entry((format, hex))
            .or_insert_with(|| {
                let path = match format {
                    "DoubleElimination" => "M4 4h5v5H4M9 6.5h4M4 13h5v5H4M9 15.5h4M13 6.5v9M13 11h4M4 21.5h13M17 11v10.5M17 16h7",
                    "RoundRobin" => "M4 9h20M4 15h20M11 5v18",
                    "GroupsKnockout" => "M4 4.5h7v7H4zM4 16.5h7v7H4zM11 8h4M11 20h4M15 8v12M15 14h9",
                    _ => "M4 5h5v6H4M4 17h5v6H4M9 8h5M9 20h5M14 8v12M14 14h10",
                };
                let c = format!("#{hex:06x}");
                let mut svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="56" height="56" viewBox="0 0 28 28" fill="none">"#);
                if format == "RoundRobin" {
                    svg += &format!(r#"<rect x="4" y="5" width="20" height="18" rx="3.5" stroke="{c}" stroke-width="1.7"/>"#);
                }
                svg += &format!(r#"<path d="{path}" stroke="{c}" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/>"#);
                if format != "RoundRobin" {
                    let cy = if format == "DoubleElimination" { 16 } else { 14 };
                    svg += &format!(r#"<circle cx="24" cy="{cy}" r="2.2" fill="{c}"/>"#);
                }
                svg += "</svg>";
                Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()))
            })
            .clone()
    });
    img(image)
        .size(px(size))
        .object_fit(ObjectFit::Contain)
        .into_any_element()
}

/// `Field`: a name over a control, a hint and a problem under it. Two stand
/// side by side when both are narrow.
fn field(
    p: &crate::theme::Palette,
    label: String,
    control: impl IntoElement,
    hint: Option<String>,
    problem: Option<String>,
) -> gpui::Div {
    event_parts::labelled(p, label, false, control)
        .flex_1()
        .min_w(px(200.))
        .when_some(hint, |d, h| d.child(event_parts::hint(p, h)))
        .when_some(problem, |d, p| d.child(problem_line(p)))
}

fn problem_line(text: String) -> gpui::Div {
    kit::start(div())
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(tok::danger())
        .child(crate::ui::dir_text::says(text))
}

/// Fields side by side, on more lines when they need the width.
fn grid() -> gpui::Div {
    hrow().w_full().flex_wrap().items_start().gap(px(16.))
}

/// `NumberStepper`: −, the number (typed or stepped), +.
fn stepper(
    p: &crate::theme::Palette,
    id: &'static str,
    input: &Entity<InputState>,
    value: i64,
    (min, max): (i64, i64),
    disabled: bool,
    invalid: bool,
) -> AnyElement {
    let step = |delta: i64, sid: &'static str| {
        let input = input.clone();
        let next = (value + delta).clamp(min, max);
        let off = disabled || (delta < 0 && value <= min) || (delta > 0 && value >= max);
        div()
            .id(SharedString::from(format!("{id}-{sid}")))
            .flex_none()
            .size(px(36.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .text_size(px(18.))
            .text_color(tok::fg_secondary())
            .child(if delta < 0 { "\u{2212}" } else { "+" })
            .when(off, |d| d.opacity(0.4))
            .when(!off, |d| {
                d.cursor_pointer()
                    .hover(|d| d.bg(tok::nav_hover()).text_color(tok::fg_primary()))
                    .on_click(move |_, window, cx| {
                        input.update(cx, |s, cx| s.set_value(next.to_string(), window, cx));
                    })
            })
    };
    hrow()
        .h(px(44.))
        .px(px(4.))
        .gap(px(4.))
        .items_center()
        .rounded(px(crate::ui::kit::shape::field()))
        .bg(p.field)
        .border_1()
        .border_color(if invalid { p.error } else { sp::field_border() })
        .when(disabled, |d| d.opacity(0.5))
        .child(step(-1, "less"))
        .child(
            div()
                .flex_1()
                .min_w(px(48.))
                .text_center()
                .child(gpui_component::input::Input::new(input).appearance(false)),
        )
        .child(step(1, "more"))
        .into_any_element()
}

fn select(
    id: &'static str,
    value: String,
    options: Vec<(String, String)>,
    disabled: bool,
    this: WeakEntity<Form>,
    set: fn(&mut Form, &str),
) -> AnyElement {
    Select::new(
        id,
        Some(value),
        options
            .into_iter()
            .map(|(v, l)| SelectOption::new(v, l))
            .collect(),
    )
    .disabled(disabled)
    .on_change(move |v: SharedString, _, cx| {
        let _ = this.update(cx, |f, cx| {
            set(f, &v);
            cx.notify();
        });
    })
    .into_any_element()
}

fn textarea(
    id: &'static str,
    state: &Entity<TextareaState>,
    _p: &crate::theme::Palette,
    disabled: bool,
    invalid: bool,
    window: &Window,
    cx: &App,
) -> AnyElement {
    crate::ui::kit::text_field::textarea_field(
        id,
        state,
        crate::ui::kit::text_field::FieldLook::default()
            .invalid(invalid)
            .height(96.)
            .disabled(disabled),
        window,
        cx,
    )
    .into_any_element()
}

fn counter(len: usize, max: usize) -> AnyElement {
    div()
        .text_size(px(12.))
        .text_color(if len * 10 >= max * 9 {
            tok::warning()
        } else {
            tok::fg_muted()
        })
        .child(format!("{len}/{max}"))
        .into_any_element()
}

// ------------------------------------------------------------- render

impl Render for Form {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = crate::ui::colors(cx);
        let this = cx.entity().downgrade();
        let can = super::list::can_manage(self.state.read(cx), &self.server);
        let card = Frame::new("tournament-form")
            .creation()
            .track_scroll(&self.scroll);
        if !can || self.loading {
            let title = if self.editing.is_some() {
                t("Edit tournament")
            } else {
                t("New tournament")
            };
            return card
                .title(title.into_owned())
                .child(if can {
                    parts::note("…").into_any_element()
                } else {
                    parts::problem()
                        .child(crate::ui::dir_text::says(t("You need the Manage tournaments permission to create or edit tournaments.")))
                        .into_any_element()
                })
                .action(Action::cancel().variant(ActionVariant::Secondary).on_click(|window, cx| {
                    forget(cx);
                    frame::close(window, cx);
                }));
        }
        self.ensure_inputs(window, cx);
        let body = self.render_form(&p, this.clone(), window, cx);
        let step = self.step;
        let (title, line) = match step {
            0 => (
                t("What are you playing?"),
                t("Its name, its game and a picture."),
            ),
            1 => (
                t("How is it played?"),
                t("The format and how long each match is."),
            ),
            2 => (t("Who can take part?"), t("How many can join, and who.")),
            3 => (
                t("When is it?"),
                t("Registration, the start and the check-in."),
            ),
            4 => (t("What are the rules?"), t("The rules and the prize.")),
            EXTRA_STEP => (t("Anything else?"), t("All of this is optional.")),
            _ => (
                t("What happens in the server?"),
                t("Announcements, roles and Discover."),
            ),
        };
        let wrong = self.tried && self.problems(cx).keys().any(|k| step_of(k) == step);
        let w = this.clone();
        let mut card = card
            .title(title.into_owned())
            .description(line.into_owned())
            .steps(event_parts::steps_line(
                &p,
                vec![
                    t("The tournament").into_owned(),
                    t("Format").into_owned(),
                    t("Who can take part").into_owned(),
                    t("Dates").into_owned(),
                    t("Rules and prize").into_owned(),
                    t("Optional").into_owned(),
                    t("In this server").into_owned(),
                ],
                step,
                self.reached,
                move |to, _, cx| {
                    let _ = w.update(cx, |f, cx| f.go_step(to, cx));
                },
            ))
            .disabled(self.pending)
            .error(wrong.then(|| t("Some fields need a look before it can be saved.").into_owned()))
            .child(body);
        let on = |f: fn(&mut Self, &mut Context<Self>)| {
            let w = this.clone();
            move |_: &mut Window, cx: &mut App| {
                let _ = w.update(cx, f);
            }
        };
        if step > 0 {
            card = card.action(
                Action::new(t("Back").into_owned())
                    .variant(ActionVariant::Text)
                    .start()
                    .on_click(on(|f, cx| f.go_step(f.step.saturating_sub(1), cx))),
            );
        }
        card = card.action(Action::cancel().variant(ActionVariant::Secondary).on_click(
            |window, cx| {
                forget(cx);
                frame::close(window, cx);
            },
        ));
        card.action(if step < LAST_STEP {
            Action::new(t("Next").into_owned()).on_click(on(Self::next_step))
        } else {
            Action::new(
                if self.editing.is_some() {
                    t("Save changes")
                } else {
                    t("Create as draft")
                }
                .into_owned(),
            )
            .loading(self.pending)
            .disabled(self.uploading)
            .on_click(on(Self::submit))
        })
    }
}

impl Form {
    fn render_form(
        &mut self,
        p: &crate::theme::Palette,
        this: WeakEntity<Self>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // a picked game on Enter (the input's event comes outside a window turn)
        if let Some(game) = self.pending_pick.take() {
            self.pick(game, window, cx);
        }
        let pk = perks::server_perks(&self.state, &self.server, cx);
        // the commentators' picker, made when the room is turned on
        if self.commentary && self.picker.is_none() {
            let (max, _) = pk.limit_of("tournament_commentators");
            let max = max.map_or(limits::COMMENTATORS, |m| m as usize);
            let (st, sv, value) = (
                self.state.clone(),
                self.server.clone(),
                self.commentators.clone(),
            );
            let picker = cx.new(|cx| {
                MemberPicker::new(
                    window,
                    cx,
                    &st,
                    &sv,
                    t("Commentators").into_owned(),
                    value,
                    max,
                    vec![],
                )
                .card()
            });
            self._subs.push(cx.observe(&picker, |_, _, cx| cx.notify()));
            self.picker = Some(picker);
        }
        let problems = self.problems(cx);
        let locked = self.locked();
        let server = Some(self.server.clone());
        let Some(inputs) = self.inputs.as_ref() else {
            return div().into_any_element();
        };
        let rules_len = inputs.rules.read(cx).value().chars().count();
        let shown = |k: &'static str| self.shown(&problems, k);
        let lock =
            |state: &Entity<AppState>| parts::level_lock(state, server.clone(), data::TOP_LEVEL);
        let hint = |key: &str| {
            let (max, raised) = pk.limit_of(key);
            perks::limit_hint(&self.state, max, raised, server.clone(), None)
        };

        // ---- the tournament
        let game_shown = shown("game");
        let mut game_field = div().relative().w_full().child(
            crate::ui::modals::kit::field("field-game", &inputs.game)
                .label(t("Game").into_owned())
                .card()
                .counter(limits::GAME)
                .invalid(game_shown.is_some())
                .render(window, cx),
        );
        // the games found hang under the field, over what follows
        if self.open {
            let mut list = v_flex()
                .p(px(4.))
                .gap(px(2.))
                .rounded(px(14.))
                .border_1()
                .border_color(frame::border());
            for (i, game) in self.results.iter().enumerate() {
                let g = game.clone();
                let this = this.clone();
                let name = data::s(game, "name").unwrap_or_default().to_owned();
                let source = if data::s(game, "source") == Some("Steam") {
                    "Steam"
                } else {
                    "IGDB"
                };
                let tv = json!({ "game": { "name": name }, "game_ref": game });
                list = list.child(
                    hrow()
                        .id(SharedString::from(format!("game-result-{i}")))
                        .items_center()
                        .gap(px(10.))
                        .p(px(6.))
                        .rounded(px(8.))
                        .cursor_pointer()
                        .when(self.active == Some(i), |d| d.bg(tok::nav_hover()))
                        .hover(|d| d.bg(tok::nav_hover()))
                        .child(parts::game_art(self.state.read(cx), &tv, 32., 6.))
                        .child(
                            kit::start(div())
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(name),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(tok::fg_muted())
                                .child(source),
                        )
                        .on_click(move |_, window, cx| {
                            let g = g.clone();
                            let _ = this.update(cx, |f, cx| f.pick(g, window, cx));
                        }),
                );
            }
            // five of them in sight, the rest by the wheel
            let list = div()
                .id("game-results")
                .w_full()
                .max_h(px(5. * 46. + 8.))
                .overflow_y_scroll()
                .child(list);
            game_field = game_field.child(event_parts::hanging(28. + 48., list));
        }
        let mut game_col = v_flex().w_full().gap(px(8.)).child(game_field);
        if let Some(pr) = game_shown {
            game_col = game_col.child(problem_line(pr));
        }
        if let Some(game) = &self.game_ref {
            let name = data::s(game, "name").unwrap_or_default().to_owned();
            let tv = json!({ "game": { "name": name }, "game_ref": game });
            let this = this.clone();
            game_col = game_col.child(
                hrow()
                    .items_center()
                    .gap(px(12.))
                    .p(px(8.))
                    .rounded(px(12.))
                    .bg(tok::bg_input())
                    .child(parts::game_art(self.state.read(cx), &tv, 44., 8.))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(kit::auto_dir(&name).font_weight(FontWeight::SEMIBOLD))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(tok::fg_secondary())
                                    .child(crate::ui::dir_text::says(t(
                                        "From the game catalogue: its art shows on the tournament.",
                                    ))),
                            ),
                    )
                    .child(
                        div()
                            .id("game-unpick")
                            .p(px(6.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|d| d.bg(tok::nav_hover()))
                            .tooltip(crate::ui::kit::tooltip::tooltip(
                                t("Use the name only").into_owned(),
                            ))
                            .child(kit::icon("x", 16., tok::fg_secondary()))
                            .on_click(move |_, _, cx| {
                                let _ = this.update(cx, |f, cx| {
                                    f.game_ref = None;
                                    cx.notify();
                                });
                            }),
                    ),
            );
        }
        if self.searching && !self.open {
            game_col = game_col.child(
                div()
                    .text_size(px(12.))
                    .text_color(tok::fg_muted())
                    .child(t("Looking for the game…").into_owned()),
            );
        }
        // the picture tile, at the field's height
        let picture: AnyElement = {
            let tile = match &self.icon_preview {
                Some(path) => div()
                    .size(px(44.))
                    .rounded(px(8.))
                    .overflow_hidden()
                    .child(img(path.clone()).size_full().object_fit(ObjectFit::Cover))
                    .into_any_element(),
                None => {
                    let icon = self
                        .game_icon
                        .clone()
                        .filter(|_| self.icon_preview.is_none());
                    let name = self.text(|i| &i.game, cx);
                    let tv = json!({ "game": { "name": name, "icon": icon }, "game_ref": self.game_ref });
                    parts::game_art(self.state.read(cx), &tv, 44., 8.)
                }
            };
            let this_pick = this.clone();
            let this_clear = this.clone();
            let has = self.game_icon.is_some();
            hrow()
                .items_center()
                .gap(px(8.))
                .child(tile)
                .child(
                    sp::button(
                        p,
                        "game-picture-choose",
                        t("Choose a game picture").into_owned(),
                        Variant::Tonal,
                    )
                    .when(self.uploading, |d| d.opacity(0.5))
                    .on_click(move |_, _, cx| {
                        let _ = this_pick.update(cx, |f, cx| {
                            if !f.uploading {
                                f.choose_picture(cx)
                            }
                        });
                    }),
                )
                .when(has, |d| {
                    d.child(
                        div()
                            .id("game-picture-remove")
                            .p(px(6.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|d| d.bg(tok::nav_hover()))
                            .child(kit::icon("x", 16., tok::fg_secondary()))
                            .on_click(move |_, _, cx| {
                                let _ = this_clear.update(cx, |f, cx| {
                                    f.game_icon = None;
                                    f.icon_preview = None;
                                    cx.notify();
                                });
                            }),
                    )
                })
                .into_any_element()
        };
        let name_shown = shown("name");
        let step = self.step;
        let stack = v_flex().w_full().gap(px(16.));
        let mut stack = on_step(
            stack,
            step == 0,
            v_flex()
                .w_full()
                .gap(px(16.))
                .child(
                    v_flex()
                        .gap(px(6.))
                        .child(
                            crate::ui::modals::kit::field("field-name", &inputs.name)
                                .label(t("Name").into_owned())
                                .card()
                                .counter(limits::NAME)
                                .invalid(name_shown.is_some())
                                .render(window, cx),
                        )
                        .when_some(name_shown, |d, pr| d.child(problem_line(pr))),
                )
                .child(game_col)
                .child(field(
                    p,
                    t("Picture").into_owned(),
                    picture,
                    None,
                    shown("picture"),
                )),
        );

        // ---- the format
        let mut formats = vec![];
        for format in FORMATS {
            let allowed = self.format_allowed(format, &pk);
            let this = this.clone();
            let id = match format {
                "SingleElimination" => "format-single",
                "DoubleElimination" => "format-double",
                "RoundRobin" => "format-robin",
                _ => "format-groups",
            };
            formats.push(event_parts::tile(
                p,
                id,
                Some(format_glyph(format, p.fg_primary)),
                labels::format(format),
                self.format == format,
                !allowed || locked,
                (!allowed).then(|| lock(&self.state).into_any_element()),
                move |_, cx| {
                    let _ = this.update(cx, |f, cx| {
                        f.format = format.to_owned();
                        cx.notify();
                    });
                },
            ));
        }
        // what the chosen one means, once under them
        let describe = match self.format.as_str() {
            "SingleElimination" => t("Lose once and you are out. Top seeds meet late."),
            "DoubleElimination" => {
                t("Two losses to go out: winners' and losers' brackets, then a grand final.")
            }
            "RoundRobin" => t("Everyone plays everyone; the table decides."),
            _ => t("Groups play a league; the best of each go on to a knockout."),
        };
        let best_of: Vec<(String, String)> = BEST_OF
            .iter()
            .map(|n| {
                (
                    n.to_string(),
                    t_args("Best of {n}", &[("n", Arg::from(*n))]),
                )
            })
            .collect();
        let mut final_choices = vec![("0".to_owned(), t("Like the other matches").into_owned())];
        final_choices.extend(best_of.iter().cloned());
        let (team_max, _) = pk.limit_of("tournament_team_size");
        let (places_max, _) = pk.limit_of("tournament_participants");
        let team_hint = if self.team_size == 1 {
            t("1 means solo: everyone plays for themselves.").into_owned()
        } else {
            crate::ui::tf(
                "Teams of {0}: a captain registers and invites the others.",
                &[self.team_size.into()],
            )
        };
        let sizes = grid()
            .child(
                field(
                    p,
                    t("Players per entry").into_owned(),
                    stepper(
                        p,
                        "field-team-size",
                        &inputs.team_size,
                        self.team_size,
                        (
                            limits::TEAM_SIZE.0,
                            team_max.map_or(limits::TEAM_SIZE.1, |m| m as i64),
                        ),
                        locked,
                        shown("teamSize").is_some(),
                    ),
                    Some(team_hint),
                    shown("teamSize"),
                )
                .when_some(hint("tournament_team_size"), |d, h| d.child(h)),
            )
            .child(
                field(
                    p,
                    t("Places").into_owned(),
                    stepper(
                        p,
                        "field-max",
                        &inputs.places,
                        self.max_participants,
                        (
                            limits::MAX_PARTICIPANTS.0,
                            places_max.map_or(limits::MAX_PARTICIPANTS.1, |m| m as i64),
                        ),
                        locked,
                        shown("maxParticipants").is_some(),
                    ),
                    Some(t("When it is full, new entries join the waitlist.").into_owned()),
                    shown("maxParticipants"),
                )
                .when_some(hint("tournament_participants"), |d, h| d.child(h)),
            );
        let mut format_grid = grid();
        if self.format == "GroupsKnockout" {
            format_grid = format_grid
                .child(field(
                    p,
                    t("Groups").into_owned(),
                    stepper(
                        p,
                        "field-groups",
                        &inputs.groups,
                        self.group_count,
                        limits::GROUPS,
                        locked,
                        shown("groupCount").is_some(),
                    ),
                    None,
                    shown("groupCount"),
                ))
                .child(field(
                    p,
                    t("Go on from each group").into_owned(),
                    stepper(
                        p,
                        "field-advance",
                        &inputs.advance,
                        self.group_advance,
                        limits::ADVANCE,
                        locked,
                        shown("groupAdvance").is_some(),
                    ),
                    None,
                    shown("groupAdvance"),
                ));
        }
        format_grid = format_grid.child(field(
            p,
            t("Matches").into_owned(),
            select(
                "field-best-of",
                self.best_of.to_string(),
                best_of.clone(),
                false,
                this.clone(),
                |f, v| f.best_of = v.parse().unwrap_or(1),
            ),
            None,
            None,
        ));
        if has_final(&self.format) {
            format_grid = format_grid.child(field(
                p,
                t("The final").into_owned(),
                select(
                    "field-final-best-of",
                    self.final_best_of.unwrap_or(0).to_string(),
                    final_choices,
                    false,
                    this.clone(),
                    |f, v| f.final_best_of = v.parse::<i64>().ok().filter(|n| *n != 0),
                ),
                None,
                None,
            ));
        }
        let match_times = rounds_scheduled(&self.format).then(|| {
            let mut days = vec![("0".to_owned(), t("All at the start, one round after another").into_owned())];
            days.extend(ROUND_DAY_CHOICES.iter().map(|n| {
                (
                    n.to_string(),
                    t_args(
                        "{n, plural, one {Players pick a time, # day per round} other {Players pick a time, # days per round}}",
                        &[("n", Arg::from(*n))],
                    ),
                )
            }));
            field(
                p,
                t("Match times").into_owned(),
                select("field-round-days", self.round_days.to_string(), days, locked, this.clone(), |f, v| f.round_days = v.parse().unwrap_or(0)),
                Some(t("Captains agree on a time for each match inside its round; organisers and referees can set it.").into_owned()),
                shown("roundDays"),
            )
        });
        stack = on_step(
            stack,
            step == 1,
            v_flex()
                .w_full()
                .gap(px(16.))
                .child(
                    v_flex()
                        .w_full()
                        .gap(px(8.))
                        .child(event_parts::tiles(formats))
                        .child(event_parts::hint(p, describe.into_owned()))
                        .when_some(shown("format"), |d, pr| d.child(problem_line(pr))),
                )
                .child(format_grid)
                .children(match_times),
        );

        // ---- the dates
        let checkin: Vec<(String, String)> = CHECKIN_CHOICES
            .iter()
            .map(|n| {
                let label = if *n == 0 {
                    t("No check-in").into_owned()
                } else {
                    t_args("Opens {n, plural, one {# minute before the start} other {# minutes before the start}}", &[("n", Arg::from(*n))])
                };
                (n.to_string(), label)
            })
            .collect();
        let no_show: Vec<(String, String)> = NO_SHOW_CHOICES
            .iter()
            .map(|n| {
                (
                    n.to_string(),
                    t_args(
                        "{n, plural, one {# minute} other {# minutes}}",
                        &[("n", Arg::from(*n))],
                    ),
                )
            })
            .collect();
        let dates = v_flex().w_full().gap(px(16.))
            .child(date_time_card(
                p,
                DateFieldProps {
                    id: "field-opens",
                    label: t("Registration opens").into_owned(),
                    value: Some(self.opens),
                    min: None,
                    disabled: locked,
                    helper: None,
                    error: None,
                    pick: self.opens_pick,
                },
                false,
                this.clone(),
                |f: &mut Self| &mut f.opens_pick,
                |f: &mut Self, v, _, _| f.opens = v,
            ))
            .child(date_time_card(
                p,
                DateFieldProps {
                    id: "field-closes",
                    label: t("Registration closes").into_owned(),
                    value: Some(self.closes),
                    min: None,
                    disabled: locked,
                    helper: None,
                    error: shown("closesAt"),
                    pick: self.closes_pick,
                },
                false,
                this.clone(),
                |f: &mut Self| &mut f.closes_pick,
                |f: &mut Self, v, _, _| f.closes = v,
            ))
            .child(date_time_card(
                p,
                DateFieldProps {
                    id: "field-starts",
                    label: t("Play starts").into_owned(),
                    value: Some(self.starts),
                    min: None,
                    disabled: locked,
                    helper: None,
                    error: shown("startsAt"),
                    pick: self.starts_pick,
                },
                true,
                this.clone(),
                |f: &mut Self| &mut f.starts_pick,
                |f: &mut Self, v, _, _| f.starts = v,
            ))
            .child(
                grid()
                    .child(field(
                        p,
                        t("Check-in").into_owned(),
                        select("field-checkin", self.checkin.to_string(), checkin, locked, this.clone(), |f, v| f.checkin = v.parse().unwrap_or(0)),
                        (!locked).then(|| t("Who hasn't checked in when play starts loses their place to the waitlist.").into_owned()),
                        shown("checkinMinutes"),
                    ))
                    .child(field(
                        p,
                        t("No-show after").into_owned(),
                        select("field-no-show", self.no_show.to_string(), no_show, false, this.clone(), |f, v| f.no_show = v.parse().unwrap_or(10)),
                        // under way the note says what stays: one line less here
                        (!locked).then(|| t("A side not ready this long after its match is ready loses the match.").into_owned()),
                        None,
                    )),
            );
        let repeat_locked = pk.locked("tournament_repeat")
            && !self
                .original
                .as_ref()
                .is_some_and(|o| data::b(o, "repeat_weekly"));
        stack = on_step(stack, step == 3,
            v_flex().w_full().gap(px(16.))
                .when(locked, |d| d.child(parts::note(t("The tournament is under way: its dates, size and format stay as they are.").into_owned())))
                .child(dates),
        );

        // ---- who can take part
        let regions: Vec<(String, String)> = {
            let mut list: Vec<String> = REGIONS.iter().map(|r| (*r).to_owned()).collect();
            if !list.contains(&self.region) {
                list.push(self.region.clone());
            }
            list.into_iter()
                .map(|r| (r.clone(), labels::region(&r)))
                .collect()
        };
        let set = |f: fn(&mut Self, bool)| {
            let w = this.clone();
            move |on: bool, _: &mut Window, cx: &mut App| {
                let _ = w.update(cx, |v, cx| {
                    f(v, on);
                    cx.notify();
                });
            }
        };
        let who = sp::untitled()
            .row(
                sp::row("field-members-only", t("Members only").into_owned())
                    .description(t("Only members of this server can register.").into_owned())
                    .control(sp::toggle(
                        p,
                        "field-members-only-toggle",
                        self.members_only,
                        set(|f, on| f.members_only = on),
                    )),
            )
            .row(
                sp::row("field-approval", t("Approve each entry").into_owned())
                    .description(t("Entries wait until an organiser approves them.").into_owned())
                    .control(sp::toggle(
                        p,
                        "field-approval-toggle",
                        self.approval,
                        set(|f, on| f.approval = on),
                    )),
            );
        stack = on_step(
            stack,
            step == 2,
            v_flex()
                .w_full()
                .gap(px(16.))
                .child(sizes)
                .child(who.render(p))
                .child(
                    grid()
                        .child(field(
                            p,
                            t("Account at least this many days old").into_owned(),
                            stepper(
                                p,
                                "field-age",
                                &inputs.age,
                                self.min_age,
                                limits::ACCOUNT_AGE,
                                false,
                                shown("minAccountAgeDays").is_some(),
                            ),
                            Some(
                                t("0 lets every account in. Keeps out new throwaway accounts.")
                                    .into_owned(),
                            ),
                            shown("minAccountAgeDays"),
                        ))
                        .child(field(
                            p,
                            t("Region").into_owned(),
                            select(
                                "field-region",
                                self.region.clone(),
                                regions,
                                false,
                                this.clone(),
                                |f, v| f.region = v.to_owned(),
                            ),
                            Some(t("A label for Discover; nobody is kept out by it.").into_owned()),
                            None,
                        )),
                ),
        );

        // ---- rules and prize
        let rules_shown = shown("rules");
        stack = on_step(stack, step == 4,
            v_flex().w_full().gap(px(16.))
                .child(
                    v_flex()
                        .gap(px(6.))
                        .child(
                            hrow()
                                .justify_between()
                                .child(event_parts::label(p, t("Rules").into_owned(), false))
                                .when(rules_len * 10 >= limits::RULES * 8, |d| d.child(counter(rules_len, limits::RULES))),
                        )
                        .child(textarea("field-rules", &inputs.rules, p, false, rules_shown.is_some(), window, cx))
                        .when_some(rules_shown, |d, pr| d.child(problem_line(pr))),
                )
                .child(
                    v_flex()
                        .gap(px(6.))
                        .child(
                            crate::ui::modals::kit::field("field-prize", &inputs.prize)
                                .label(t("Prize (optional)").into_owned())
                                .card()
                                .counter(limits::PRIZE)
                                .invalid(shown("prize").is_some())
                                .render(window, cx),
                        )
                        .when_some(shown("prize"), |d, pr| d.child(problem_line(pr))),
                )
                .child(
                    hrow()
                        .items_start()
                        .gap(px(6.))
                        .child(div().pt(px(3.)).child(kit::icon("info", 16., tok::fg_secondary())))
                        .child(parts::note(t("The prize is your server's own: players see what you write here. Zrzur takes no part in it and handles no entry fees, bets or payments.").into_owned()).flex_1().min_w_0()),
                )
                .child(switch_box(
                    p,
                    "field-rules-acceptance",
                    None,
                    t("Players accept the rules").into_owned(),
                    t("Registering needs a tick on \"I have read the rules and accept them\".").into_owned(),
                    self.rules_acceptance,
                    set(|f, on| f.rules_acceptance = on),
                ))
                .when_some(shown("rulesAcceptance"), |d, pr| d.child(problem_line(pr))),
        );

        // ---- questions
        let mut reg = v_flex().w_full().gap(px(8.))
            .child(parts::note(t("Questions players answer when they register, such as an in-game name or a rank. Organisers and referees see the answers.").into_owned()));
        for (i, q) in self.questions.iter().enumerate() {
            let (w_req, w_del) = (this.clone(), this.clone());
            reg = reg.child(
                hrow()
                    .w_full()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div().flex_1().min_w_0().child(
                            crate::ui::modals::kit::field(
                                SharedString::from(format!("question-{i}")),
                                &q.input,
                            )
                            // its number stands in the field: five fit on the card
                            .prefix(div().child((i + 1).to_string()))
                            .disabled(locked)
                            .render(window, cx),
                        ),
                    )
                    .child(
                        hrow()
                            .h(px(44.))
                            .items_center()
                            .gap(px(8.))
                            .child(sp::toggle(
                                p,
                                SharedString::from(format!("question-{i}-required")),
                                q.required,
                                move |on, _, cx| {
                                    let _ = w_req.update(cx, |f, cx| {
                                        if !f.locked()
                                            && let Some(q) = f.questions.get_mut(i)
                                        {
                                            q.required = on;
                                        }
                                        cx.notify();
                                    });
                                },
                            ))
                            .child(div().text_size(px(14.)).child(t("Required").into_owned())),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("question-{i}-remove")))
                            .size(px(44.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(10.))
                            .when(locked, |d| d.opacity(0.4))
                            .when(!locked, |d| {
                                d.cursor_pointer().hover(|d| d.bg(tok::nav_hover()))
                            })
                            .tooltip(crate::ui::kit::tooltip::tooltip(
                                t("Remove question").into_owned(),
                            ))
                            .child(
                                gpui_component::Icon::new(gpui_kit_assets::IconName::Trash)
                                    .size(px(16.))
                                    .text_color(tok::fg_secondary()),
                            )
                            .on_click(move |_, _, cx| {
                                let _ = w_del.update(cx, |f, cx| {
                                    if !f.locked() && i < f.questions.len() {
                                        f.questions.remove(i);
                                    }
                                    cx.notify();
                                });
                            }),
                    ),
            );
        }
        reg = reg.when_some(shown("questions"), |d, pr| d.child(problem_line(pr)));
        if self.questions.len() < limits::QUESTIONS && !locked {
            let w = this.clone();
            reg = reg.child(
                hrow().child(
                    sp::button(
                        p,
                        "question-add",
                        t("Add a question").into_owned(),
                        Variant::Tonal,
                    )
                    .on_click(move |_, window, cx| {
                        let _ = w.update(cx, |f, cx| {
                            f.add_question(window, cx);
                            cx.notify();
                        });
                    }),
                ),
            );
        }
        let tabs = {
            let w = this.clone();
            event_parts::part_tabs(
                p,
                "tournament-extra",
                self.extra,
                vec![
                    (
                        Extra::Questions,
                        t_ctx("server applications", "Questions").into_owned(),
                    ),
                    (Extra::Veto, t("Map veto").into_owned()),
                    (Extra::Commentary, t("Live commentary").into_owned()),
                ],
                move |part, _, cx| {
                    let _ = w.update(cx, |f, cx| {
                        f.extra = part;
                        cx.notify();
                    });
                },
            )
        };
        let extra = (step == EXTRA_STEP).then_some(self.extra);
        stack = on_step(stack, extra.is_some(), tabs);
        stack = on_step(stack, extra == Some(Extra::Questions), reg);

        // ---- map veto
        let w = this.clone();
        let mut veto = v_flex().w_full().gap(px(16.)).child(switch_box(
            p,
            "field-veto",
            None,
            t("Veto before each match").into_owned(),
            t("The two captains ban maps in turn, then pick one for each game. The last map left decides.").into_owned(),
            self.veto,
            move |on, _, cx| {
                let _ = w.update(cx, |f, cx| {
                    if !f.locked() {
                        f.veto = on;
                    }
                    cx.notify();
                });
            },
        ));
        if self.veto {
            let maps = self.maps(cx);
            let bans: Vec<(String, String)> = VETO_BAN_CHOICES
                .iter()
                .map(|n| {
                    let label = if *n == 0 {
                        t("No bans: pick only").into_owned()
                    } else {
                        t_args(
                            "{n, plural, one {# ban in all} other {# bans in all}}",
                            &[("n", Arg::from(*n))],
                        )
                    };
                    (n.to_string(), label)
                })
                .collect();
            let maps_shown = shown("vetoMaps");
            veto = veto.child(
                grid()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(200.))
                            .gap(px(8.))
                            .child(event_parts::label(p, t("Maps (one per line)").into_owned(), false))
                            .child(textarea("field-veto-maps", &inputs.maps, p, locked, maps_shown.is_some(), window, cx))
                            .when_some(maps_shown, |d, pr| d.child(problem_line(pr))),
                    )
                    .child(field(
                        p,
                        t("Bans").into_owned(),
                        select("field-veto-bans", self.veto_bans.to_string(), bans, locked, this.clone(), |f, v| {
                            f.veto_bans = v.parse().unwrap_or(0);
                            f.left.insert("vetoBans");
                        }),
                        Some(crate::ui::tf(
                            "{0, plural, one {# map} other {# maps}}. The side listed first in each match bans first, then the sides take turns.",
                            &[maps.len().into()],
                        )),
                        shown("vetoBans"),
                    )),
            );
        }
        veto = veto.when(pk.locked("tournament_match_rooms"), |d| {
            d.child(
                hrow()
                    .items_center()
                    .gap(px(8.))
                    .child(parts::note(t("Automatic match rooms (a private text and voice channel for every match) come with level 3.").into_owned()).flex_1().min_w_0())
                    .child(lock(&self.state)),
            )
        });
        stack = on_step(stack, extra == Some(Extra::Veto), veto);

        // ---- in this server
        let (channels, roles) = {
            let s = self.state.read(cx);
            let channels: Vec<(String, String)> = s
                .store
                .servers
                .get(&self.server)
                .map(|sv| {
                    sv.channels
                        .iter()
                        .filter_map(|id| match s.store.channels.get(id) {
                            Some(v0::Channel::TextChannel {
                                name, voice: None, ..
                            }) => Some((id.clone(), format!("#{name}"))),
                            _ => None,
                        })
                        .collect()
                })
                .unwrap_or_default();
            let roles: Vec<(String, String)> =
                crate::ui::settings::server::channel::ordered_roles(s, &self.server)
                    .into_iter()
                    .map(|(id, r)| (id, r.name))
                    .collect();
            (channels, roles)
        };
        let mut announce = vec![(String::new(), t("No announcements").into_owned())];
        announce.extend(channels);
        let mut role_list = vec![(String::new(), t("No role").into_owned())];
        role_list.extend(roles);
        let public_note = pk.below_top() && pk.locked("tournament_featured") && self.public;
        stack = on_step(stack, step == LAST_STEP,
            v_flex().w_full().gap(px(16.))
                .child(
                    grid()
                        .child(field(
                            p,
                            t("Announcement channel").into_owned(),
                            select("field-announce", self.announce.clone().unwrap_or_default(), announce, false, this.clone(), |f, v| {
                                f.announce = Some(v.to_owned()).filter(|v| !v.is_empty())
                            }),
                            Some(t("Registration opening, the start, results and the champion are posted here.").into_owned()),
                            None,
                        )
                        .min_w(px(400.)))
                        .child(field(
                            p,
                            t("Role for participants").into_owned(),
                            select("field-participant-role", self.participant_role.clone().unwrap_or_default(), role_list.clone(), false, this.clone(), |f, v| {
                                f.participant_role = Some(v.to_owned()).filter(|v| !v.is_empty())
                            }),
                            None,
                            None,
                        ))
                        .child(field(
                            p,
                            t("Role for the champion").into_owned(),
                            select("field-champion-role", self.champion_role.clone().unwrap_or_default(), role_list, false, this.clone(), |f, v| {
                                f.champion_role = Some(v.to_owned()).filter(|v| !v.is_empty())
                            }),
                            None,
                            None,
                        )),
                )
                .child(
                    sp::untitled()
                        .row(
                            sp::row("field-public", t("List on Discover").into_owned())
                                .description(t("Anyone on Zrzur can find it in Discover → Tournaments.").into_owned())
                                .control(sp::toggle(p, "field-public-toggle", self.public, set(|f, on| {
                                    f.public_chosen = true;
                                    f.public = on;
                                }))),
                        )
                        .row(
                            sp::row("field-repeat", t("Run it every week").into_owned())
                                .description(t("A week after the final, a new edition with the same settings opens by itself.").into_owned())
                                .control(
                                    hrow()
                                        .items_center()
                                        .gap(px(8.))
                                        .when(repeat_locked, |d| d.child(lock(&self.state)))
                                        .child({
                                            let turn = set(|f, on| f.repeat_weekly = on);
                                            sp::toggle(p, "field-repeat-toggle", self.repeat_weekly, move |on, window, cx| {
                                                if !repeat_locked {
                                                    turn(on, window, cx)
                                                }
                                            })
                                        }),
                                ),
                        )
                        .render(p),
                )
                .when(public_note, |d| {
                    d.child(
                        hrow()
                            .items_center()
                            .gap(px(8.))
                            .child(parts::note(t("Listed on Discover. A place in Discover's featured row comes with level 3.").into_owned()).flex_1().min_w_0())
                            .child(lock(&self.state)),
                    )
                }),
        );

        // ---- the commentary room
        let w = this.clone();
        let mut room = v_flex().w_full().gap(px(16.)).child(switch_box(
            p,
            "field-commentary",
            None,
            t("Live commentary").into_owned(),
            t("A voice room where commentators talk over the matches. Everyone else listens without a microphone and reacts in the room's chat.").into_owned(),
            self.commentary,
            move |on, _, cx| {
                let _ = w.update(cx, |f, cx| {
                    f.commentary = on;
                    cx.notify();
                });
            },
        ));
        if self.commentary {
            let (listeners, raised) = pk.limit_of("tournament_listeners");
            room = room
                .when_some(self.picker.clone(), |d, picker| d.child(picker))
                .when_some(hint("tournament_commentators"), |d, h| d.child(h))
                .when_some(shown("commentators"), |d, pr| d.child(problem_line(pr)))
                .when_some(listeners, |d, max| {
                    d.child(
                        hrow()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.))
                            .child(parts::note(crate::ui::tf(
                                "The room holds {0, plural, one {# listener} other {# listeners}}.",
                                &[(max as i64).into()],
                            )))
                            .when(raised, |d| d.child(lock(&self.state))),
                    )
                })
                .child(parts::note(
                    t("Commentators can share their screen to show the game.").into_owned(),
                ));
        }
        stack = on_step(stack, extra == Some(Extra::Commentary), room);

        // ---- (lane events) the art it needs, like a Discover listing
        stack = on_step(
            stack,
            step == 0,
            super::super::art_rule::checklist(&[
                (t("Picture").into_owned(), self.has_picture()),
                (
                    zrzur_i18n::t_ctx(crate::ui::discover_listing::LISTING_CTX, "Banner")
                        .into_owned(),
                    self.has_banner() || self.has_picture(),
                ),
            ]),
        );

        // ---- trouble
        if let Some(e) = &self.error {
            stack = stack.child(parts::problem().child(parts::error_line(
                &self.state,
                e,
                server.clone(),
            )));
        }
        if self.editing.is_none() && step == LAST_STEP {
            stack = stack.child(event_parts::hint(
                p,
                t("It stays a draft, seen by organisers only, until you open registration or its opening time comes.").into_owned(),
            ));
        }
        stack.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever is wrong opens the step (and the part of it) where it is fixed.
    #[test]
    fn a_problem_has_its_step() {
        for key in ["name", "game", "picture"] {
            assert_eq!(step_of(key), 0, "{key}");
        }
        for key in ["format", "groupCount", "groupAdvance", "roundDays"] {
            assert_eq!(step_of(key), 1, "{key}");
        }
        for key in ["teamSize", "maxParticipants", "minAccountAgeDays"] {
            assert_eq!(step_of(key), 2, "{key}");
        }
        for key in ["closesAt", "startsAt", "checkinMinutes", "noShowMinutes"] {
            assert_eq!(step_of(key), 3, "{key}");
        }
        for key in ["rules", "prize", "rulesAcceptance"] {
            assert_eq!(step_of(key), 4, "{key}");
        }
        for (key, part) in [
            ("questions", Extra::Questions),
            ("vetoMaps", Extra::Veto),
            ("vetoBans", Extra::Veto),
            ("commentators", Extra::Commentary),
        ] {
            assert_eq!(step_of(key), EXTRA_STEP, "{key}");
            assert_eq!(extra_of(key), Some(part), "{key}");
        }
    }
}
