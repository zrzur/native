//! (lane dmove) "Move your server from Discord", ported 1:1 from the web's
//! `src/interface/discordMove/DiscordMovePage.tsx` (lane web-dmove) and the
//! pure parts of `discordMove.ts`: one page for the whole way, from the
//! Discord sign-in to the announcement in the old server (proposal 0047,
//! API contract v1.1). Route [`crate::state::Route::DiscordMove`].
//!
//! Discord sends the owner back twice, to `zrzur://app/discord-move/return`
//! and `…/bot-return` (origin [`ORIGIN`]); `platform/links.rs` hands those
//! to [`super::on_return`]. Progress comes as `DiscordMoveUpdate` events
//! ([`super::on_gateway`]) with a slow look every 5 s in case one was
//! missed, like the web. Every REST call is a named `zrzur-core` method
//! (`routes_dmove.rs`).

use std::collections::BTreeSet;
use std::time::Duration;

use gpui::{
    AnyElement, App, AppContext, ClipboardItem, Context, Entity, FontWeight, InteractiveElement,
    IntoElement, ObjectFit, ParentElement, Render, SharedString, StatefulInteractiveElement,
    Styled, StyledImage, Subscription, Task, Window, div, img, prelude::FluentBuilder, px,
};
use gpui_component::{
    input::{InputEvent, InputState, TextareaState},
    v_flex,
};
use serde_json::Value;
use zrzur_core::routes_dmove::DISCORD_MOVE_ORIGIN as ORIGIN;
use zrzur_core::types::discord_move::{
    DataDiscordMoveBuild, DiscordAnnounceChannel, DiscordGuild, DiscordGuildRole, DiscordMove,
    DiscordMoveChoice, DiscordMoveGroup, DiscordMoveItem, DiscordMoveLink, DiscordMovePreview,
    DiscordMoveSkip, DiscordMoveState,
};
use zrzur_i18n::{t, t_args};

use crate::state::AppState;
use crate::ui::home_kit::tok;
use crate::ui::kit::icon::icon;
use crate::ui::kit::presence::{self, Curve};
use crate::ui::modals::frame;
use crate::ui::settings::parts::{self, Variant, hrow};
use crate::ui::{arg, colors, is_rtl, tf};

const NAME_LIMIT: usize = 32;
const ANNOUNCE_LIMIT: usize = 2000;
const SERVER_RULES: &str = "https://zrzur.com/legal/server-owner-rules";
/// `setInterval(…, 5000)`: the slow look while a step runs
const LOOK: Duration = Duration::from_secs(5);

/// `Stage`
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stage {
    Loading,
    Intro,
    Pick,
    Move,
}

/// `MoveStep` (`stepOf`)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Step {
    Bot,
    Reading,
    Preview,
    Building,
    Announce,
    Done,
    Failed,
    Cancelled,
}

pub fn step_of(s: DiscordMoveState) -> Step {
    match s {
        DiscordMoveState::AwaitingBot => Step::Bot,
        DiscordMoveState::Queued | DiscordMoveState::Reading => Step::Reading,
        DiscordMoveState::PreviewReady => Step::Preview,
        DiscordMoveState::Building => Step::Building,
        DiscordMoveState::Announcing => Step::Announce,
        DiscordMoveState::Done => Step::Done,
        DiscordMoveState::Cancelled => Step::Cancelled,
        DiscordMoveState::Failed => Step::Failed,
    }
}

/// `MoveFailure` (`moveFailure`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Disabled,
    LinkFailed,
    GuildNotAllowed,
    WrongGuild,
    MoveActive,
    MoveState,
    CannotPost,
    Unavailable,
    Limited,
    NotEmpty,
    TooManyServers,
    /// (v1.2) `TooManyServerCreations`: the pace of new servers
    CreationLimit,
    NotFound,
    Other,
}

/// An API error: its kind, the usual text, and `DiscordMoveActive`'s id
#[derive(Clone, Debug)]
pub struct Fault {
    pub kind: Failure,
    pub text: String,
    pub active: Option<String>,
    /// (v1.2) `TooManyServerCreations.resets_at`
    pub resets_at: Option<i64>,
}

pub fn fault_of(e: &zrzur_core::ApiError) -> Fault {
    let v = match e {
        zrzur_core::ApiError::Server { error, .. } => serde_json::to_value(error).ok(),
        zrzur_core::ApiError::Status { body, .. } => serde_json::from_str::<Value>(body).ok(),
        _ => None,
    };
    let found = v.as_ref().and_then(|v| {
        if v.get("type").is_some_and(Value::is_string) {
            Some(v.clone())
        } else {
            v.as_object()?
                .values()
                .find(|x| x.get("type").is_some_and(Value::is_string))
                .cloned()
        }
    });
    let ty = found
        .as_ref()
        .and_then(|v| v.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let kind = match ty {
        "FeatureDisabled" => Failure::Disabled,
        "LinkedSignInFailed" => Failure::LinkFailed,
        "DiscordGuildNotAllowed" => Failure::GuildNotAllowed,
        "DiscordWrongGuild" => Failure::WrongGuild,
        "DiscordMoveActive" => Failure::MoveActive,
        "DiscordMoveState" => Failure::MoveState,
        "DiscordCannotPost" => Failure::CannotPost,
        "DiscordUnavailable" => Failure::Unavailable,
        "RateLimited" => Failure::Limited,
        "ImportTargetNotEmpty" => Failure::NotEmpty,
        "TooManyServers" | "CantCreateServers" => Failure::TooManyServers,
        "TooManyServerCreations" => Failure::CreationLimit,
        "NotFound" => Failure::NotFound,
        _ => Failure::Other,
    };
    let active = found
        .as_ref()
        .and_then(|v| v.get("id"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let resets_at = found
        .as_ref()
        .and_then(|v| v.get("resets_at"))
        .and_then(Value::as_i64)
        .filter(|t| *t > 0);
    Fault {
        kind,
        text: crate::ui::modals::error_message(e),
        active,
        resets_at,
    }
}

/// `failureText`
fn failure_text(f: &Fault) -> String {
    match f.kind {
        Failure::Disabled => t("Moving a server from Discord is not switched on here yet."),
        Failure::LinkFailed => t("The Discord sign-in did not work or ran out. Sign in again."),
        Failure::GuildNotAllowed => {
            t("You need to own this Discord server or be an administrator there. If you are, sign in again.")
        }
        Failure::WrongGuild => t(
            "The bot was added to another server than the one you picked. It left that server again. Add it to the right one.",
        ),
        Failure::MoveState => t("This step is already done. The page shows where the move is now."),
        Failure::CannotPost => t("The bot may not post in that channel. Pick another one."),
        Failure::Unavailable => t("Discord did not answer. Try again in a moment."),
        Failure::Limited => t("Too many tries. Wait a little and try again."),
        Failure::TooManyServers => t("You can't make another server right now. Leave or delete one first."),
        Failure::CreationLimit => return creation_limit(f.resets_at),
        _ => return f.text.clone(),
    }
    .into_owned()
}

/// `CreationLimit`: when the next new server may be made, in the
/// reader's language (`formatResetTime`: the day and the hour)
fn creation_limit(at: Option<i64>) -> String {
    match at.and_then(chrono::DateTime::from_timestamp_millis) {
        Some(at) => {
            let local = at.with_timezone(&chrono::Local);
            let when = format!("{} {}", local.format("%Y-%m-%d"), local.format("%H:%M"));
            tf(
                "You have made as many new servers as you can for now. You can make the next one from {0}.",
                &[arg(format!("\u{2068}{when}\u{2069}"))],
            )
        }
        None => {
            t("You have made as many new servers as you can for now. Try again later.").into_owned()
        }
    }
}

// ------------------------------------------------------- discordMove.ts

/// `READ_PHASES`, `BUILD_PHASES`
const READ_PHASES: [&str; 6] = [
    "guild",
    "channels",
    "onboarding",
    "welcome",
    "automod",
    "events",
];
const BUILD_PHASES: [&str; 8] = [
    "structure",
    "look",
    "emoji",
    "stickers",
    "rules",
    "events_build",
    "automod_build",
    "carry_over",
];

/// `overallProgress`: 0..1
pub fn overall_progress(m: &DiscordMove) -> f32 {
    if matches!(
        m.state,
        DiscordMoveState::Announcing | DiscordMoveState::Done
    ) {
        return 1.;
    }
    let phases: &[&str] = if m.state == DiscordMoveState::Building {
        &BUILD_PHASES
    } else {
        &READ_PHASES
    };
    let Some(index) = phases.iter().position(|p| Some(*p) == m.phase.as_deref()) else {
        return 0.;
    };
    let part = if m.progress.total > 0 {
        (m.progress.done as f32 / m.progress.total as f32).min(1.)
    } else {
        0.
    };
    ((index as f32 + part) / phases.len() as f32).min(1.)
}

/// `phaseStates`: (phase, 0 done / 1 now / 2 next)
fn phase_states(m: &DiscordMove) -> Vec<(&'static str, u8)> {
    let finished = matches!(
        m.state,
        DiscordMoveState::Announcing | DiscordMoveState::Done
    );
    let index = BUILD_PHASES
        .iter()
        .position(|p| Some(*p) == m.phase.as_deref());
    BUILD_PHASES
        .iter()
        .enumerate()
        .map(|(at, p)| {
            let s = if finished || index.is_some_and(|i| at < i) {
                0
            } else if Some(at) == index {
                1
            } else {
                2
            };
            (*p, s)
        })
        .collect()
}

/// `mergeMove`: events leave the preview out once it was sent
fn merge_move(current: Option<&DiscordMove>, mut incoming: DiscordMove) -> DiscordMove {
    if let Some(c) = current.filter(|c| c.id == incoming.id) {
        if incoming.preview.is_none() {
            incoming.preview = c.preview.clone();
        }
        if incoming.result.is_none() {
            incoming.result = c.result.clone();
        }
    }
    incoming
}

/// `movingCount`
fn moving_count(group: &DiscordMoveGroup, skip: &BTreeSet<String>, on: bool) -> u32 {
    if !on {
        return 0;
    }
    let left = group.items.iter().filter(|i| !skip.contains(&i.id)).count() as u32;
    left.min(group.fits.unwrap_or(left))
}

/// `trimStructure`: unticked channels go, a category left with none goes
/// too, unticked roles go along with the rights channels gave them.
pub fn trim_structure(structure: &Value, skip: &BTreeSet<String>) -> Value {
    let keep_rights = |holder: &Value| -> Value {
        let mut h = holder.clone();
        if let Some(rp) = h.get_mut("role_permissions").and_then(Value::as_object_mut) {
            rp.retain(|k, _| !skip.contains(k));
        }
        h
    };
    let channels = |list: Option<&Value>| -> Vec<Value> {
        list.and_then(Value::as_array)
            .map(|l| {
                l.iter()
                    .filter(|c| {
                        !c.get("key")
                            .and_then(Value::as_str)
                            .is_some_and(|k| skip.contains(k))
                    })
                    .map(keep_rights)
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut out = structure.clone();
    let Some(obj) = out.as_object_mut() else {
        return out;
    };
    obj.insert(
        "channels".into(),
        Value::Array(channels(structure.get("channels"))),
    );
    if let Some(cats) = structure.get("categories").and_then(Value::as_array) {
        let kept: Vec<Value> = cats
            .iter()
            .filter_map(|cat| {
                let had = cat
                    .get("channels")
                    .and_then(Value::as_array)
                    .is_some_and(|l| !l.is_empty());
                let mut c = keep_rights(cat);
                let left = channels(cat.get("channels"));
                let empty = left.is_empty();
                if let Some(o) = c.as_object_mut() {
                    o.insert("channels".into(), Value::Array(left));
                }
                (!empty || !had).then_some(c)
            })
            .collect();
        obj.insert("categories".into(), Value::Array(kept));
    }
    if let Some(roles) = structure.get("roles").and_then(Value::as_array) {
        let kept: Vec<Value> = roles
            .iter()
            .filter(|r| {
                !r.get("key")
                    .and_then(Value::as_str)
                    .is_some_and(|k| skip.contains(k))
            })
            .cloned()
            .collect();
        obj.insert("roles".into(), Value::Array(kept));
    }
    if structure
        .get("system_channel")
        .and_then(Value::as_str)
        .is_some_and(|k| skip.contains(k))
    {
        obj.insert("system_channel".into(), Value::Null);
    }
    out
}

/// `MoveChoices`
#[derive(Clone, Debug)]
pub struct Choices {
    pub look: bool,
    pub emoji: bool,
    pub stickers: bool,
    pub welcome: bool,
    pub safety: bool,
    pub events: bool,
    pub skip: BTreeSet<String>,
    pub carry_over: bool,
    pub no_carry: BTreeSet<String>,
    /// (v1.3) moderation roles switched on (they start off)
    pub carry: BTreeSet<String>,
}

/// Which set a switch writes to: `Skip` and `NoCarry` hold what is off,
/// `Carry` holds what is on
#[derive(Clone, Copy, PartialEq, Eq)]
enum ItemSet {
    Skip,
    NoCarry,
    Carry,
}

/// `defaultChoices`
fn default_choices(p: &DiscordMovePreview, manage_server: bool, carry_over: bool) -> Choices {
    Choices {
        look: true,
        emoji: true,
        stickers: true,
        welcome: true,
        safety: manage_server && p.groups.safety.read,
        events: true,
        skip: BTreeSet::new(),
        carry_over,
        no_carry: BTreeSet::new(),
        carry: BTreeSet::new(),
    }
}

/// `buildRequest`
pub fn build_request(
    p: &DiscordMovePreview,
    c: &Choices,
    name: &str,
    into: Option<String>,
) -> DataDiscordMoveBuild {
    let structure = trim_structure(&p.structure, &c.skip);
    let roles: BTreeSet<String> = structure
        .get("roles")
        .and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .filter_map(|r| r.get("key").and_then(Value::as_str).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let held: BTreeSet<&str> = p
        .groups
        .roles
        .items
        .iter()
        .filter(|i| i.held_back)
        .map(|i| i.id.as_str())
        .collect();
    let moderation: BTreeSet<&str> = p
        .groups
        .roles
        .items
        .iter()
        .filter(|i| i.moderation)
        .map(|i| i.id.as_str())
        .collect();
    let skipped = |g: &DiscordMoveGroup| {
        g.items
            .iter()
            .map(|i| i.id.clone())
            .filter(|id| c.skip.contains(id))
            .collect::<Vec<_>>()
    };
    DataDiscordMoveBuild {
        name: name.trim().to_owned(),
        structure,
        groups: DiscordMoveChoice {
            look: c.look,
            emoji: c.emoji,
            stickers: c.stickers,
            welcome: c.welcome,
            safety: c.safety,
            events: c.events,
        },
        skip: DiscordMoveSkip {
            emoji: skipped(&p.groups.emoji),
            stickers: skipped(&p.groups.stickers),
            events: skipped(&p.groups.events),
        },
        carry_over: c.carry_over,
        no_carry: c
            .no_carry
            .iter()
            .filter(|k| roles.contains(*k) && !held.contains(k.as_str()))
            .cloned()
            .collect(),
        carry: c
            .carry
            .iter()
            .filter(|k| {
                roles.contains(*k) && !held.contains(k.as_str()) && moderation.contains(k.as_str())
            })
            .cloned()
            .collect(),
        into,
    }
}

/// `skippedGroups`: (kind, reason, names)
fn skipped_groups(m: &DiscordMove) -> Vec<(String, String, Vec<String>)> {
    let mut out: Vec<(String, String, Vec<String>)> = vec![];
    for s in m.result.iter().flat_map(|r| r.skipped.iter()) {
        match out
            .iter_mut()
            .find(|(k, r, _)| *k == s.kind && *r == s.reason)
        {
            Some(g) => g.2.push(s.name.clone()),
            None => out.push((s.kind.clone(), s.reason.clone(), vec![s.name.clone()])),
        }
    }
    out
}

/// `listed`: names joined the way the app's language joins a list
fn listed(names: &[String]) -> String {
    let names: Vec<String> = names.iter().map(|n| isolate(n)).collect();
    let sep = match zrzur_i18n::locale() {
        zrzur_i18n::Locale::Ar => "، ",
        zrzur_i18n::Locale::ZhHans => "、",
        _ => ", ",
    };
    names.join(sep)
}

/// `<Bidi>`: a name keeps its own direction inside a sentence
fn isolate(s: &str) -> String {
    format!("\u{2068}{s}\u{2069}")
}

/// A name on its own (`<Bidi>` in a flex item): its own direction, at the
/// start of the line, cut with an ellipsis
fn name_el(s: &str) -> AnyElement {
    hrow()
        .min_w_0()
        .child(crate::ui::dir_text::says_one(s))
        .into_any_element()
}

/// A rich msgid (`… <0>link</0> …`) split around its one tag
fn split_rich(s: &str) -> (String, String, String) {
    match (s.find("<0>"), s.find("</0>")) {
        (Some(a), Some(b)) if b > a => (
            s[..a].to_owned(),
            s[a + 3..b].to_owned(),
            s[b + 4..].to_owned(),
        ),
        _ => (s.to_owned(), String::new(), String::new()),
    }
}

// ----------------------------------------------------------------- page

pub struct MovePage {
    state: Entity<AppState>,
    pub(super) stage: Stage,
    pub(super) link: Option<DiscordMoveLink>,
    pub(super) mv: Option<DiscordMove>,
    pub(super) busy: bool,
    pub(super) failure: Option<Fault>,
    /// `notice`: a short line about what just happened
    pub(super) notice: Option<String>,
    /// `moveSession.pending`: the move waiting for its bot, and the address
    pub(super) pending: Option<(String, String)>,
    /// an empty server of the owner to build into (the API's `into`)
    pub(super) into: Option<String>,
    // Pick
    pub(super) automod: bool,
    // Preview
    name: Entity<InputState>,
    pub(super) choices: Option<Choices>,
    pub(super) agreed: bool,
    pub(super) open: Option<&'static str>,
    // Announce
    pub(super) channels: Option<Vec<DiscordAnnounceChannel>>,
    pub(super) channel: Option<String>,
    text: Entity<TextareaState>,
    pub(super) invite: Option<String>,
    invite_asked: bool,
    copied: Option<&'static str>,
    /// `postedIn`
    pub(super) posted_in: Option<String>,
    /// canned data: nothing is sent (dev commands)
    pub(super) demo: bool,
    _look: Option<Task<()>>,
    looking: Option<String>,
    /// field values set at the next paint (it has the window)
    pending_name: Option<String>,
    pending_text: Option<String>,
    _subs: Vec<Subscription>,
}

thread_local! {
    /// The page entity (one per app, like the web's route component)
    static PAGE: std::cell::RefCell<Option<Entity<MovePage>>> = const { std::cell::RefCell::new(None) };
    /// The window it draws in (for socket events and field values)
    static WINDOW: std::cell::Cell<Option<gpui::AnyWindowHandle>> = const { std::cell::Cell::new(None) };
}

/// The page, made on first use
pub fn page(state: &Entity<AppState>, window: &mut Window, cx: &mut App) -> Entity<MovePage> {
    WINDOW.with(|w| w.set(Some(window.window_handle())));
    if let Some(p) = PAGE.with(|p| p.borrow().clone()) {
        return p;
    }
    let p = cx.new(|cx| MovePage::new(state.clone(), window, cx));
    PAGE.with(|slot| *slot.borrow_mut() = Some(p.clone()));
    p
}

/// The page and its window, if it was made
pub fn current() -> Option<(Entity<MovePage>, Option<gpui::AnyWindowHandle>)> {
    PAGE.with(|p| p.borrow().clone())
        .map(|p| (p, WINDOW.with(|w| w.get())))
}

/// Runs an API call off the UI thread; the error keeps its kind.
fn run<T, Fut>(
    this: &MovePage,
    cx: &mut Context<MovePage>,
    call: impl FnOnce(zrzur_core::Api) -> Fut,
    done: impl FnOnce(&mut MovePage, Result<T, Fault>, &mut Context<MovePage>) + 'static,
) where
    T: Send + 'static,
    Fut: std::future::Future<Output = Result<T, zrzur_core::ApiError>> + Send + 'static,
{
    let Some(api) = this.state.read(cx).api.clone() else {
        return;
    };
    let fut = call(api);
    cx.spawn(async move |this, cx| {
        let result = match crate::runtime::run(fut).await {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(e)) => Err(fault_of(&e)),
            Err(e) => Err(Fault {
                kind: Failure::Other,
                text: e.to_string(),
                active: None,
                resets_at: None,
            }),
        };
        let _ = this.update(cx, |view, cx| {
            done(view, result, cx);
            cx.notify();
        });
    })
    .detach();
}

impl MovePage {
    fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx));
        let text = cx.new(|cx| {
            TextareaState::new(window, cx)
                .spell_checker(crate::ui::spellcheck::checker())
                .auto_grow(4, 8)
        });
        let subs = vec![
            cx.subscribe_in(
                &name,
                window,
                |_: &mut Self, input, ev: &InputEvent, window, cx| {
                    if let InputEvent::Change = ev {
                        // `maxlength`
                        let v = input.read(cx).value().to_string();
                        if v.chars().count() > NAME_LIMIT {
                            let cut: String = v.chars().take(NAME_LIMIT).collect();
                            input.update(cx, |s, cx| s.set_value(cut, window, cx));
                        }
                        cx.notify();
                    }
                },
            ),
            cx.observe(&text, |_, _, cx| cx.notify()),
        ];
        let mut this = Self {
            state,
            stage: Stage::Loading,
            link: None,
            mv: None,
            busy: false,
            failure: None,
            notice: None,
            pending: None,
            into: None,
            automod: false,
            name,
            choices: None,
            agreed: false,
            open: None,
            channels: None,
            channel: None,
            text,
            invite: None,
            invite_asked: false,
            copied: None,
            posted_in: None,
            demo: false,
            _look: None,
            looking: None,
            pending_name: None,
            pending_text: None,
            _subs: subs,
        };
        this.begin(cx);
        this
    }

    fn fail(&mut self, f: Fault) {
        log::warn!("discord move: {:?}", f.kind);
        self.failure = Some(f);
    }

    /// `begin`: an open move first, else the kept link, else the intro
    pub(super) fn begin(&mut self, cx: &mut Context<Self>) {
        if self.demo {
            return;
        }
        run(
            self,
            cx,
            |api| async move { api.discord_moves().await },
            |this, r, cx| {
                // canned data took over meanwhile
                if this.demo {
                    return;
                }
                match r {
                    Ok(list) => {
                        if let Some(open) = list.into_iter().find(|m| m.state.open()) {
                            this.show_move(open, cx);
                            return;
                        }
                    }
                    // not switched on here: the page says so itself
                    Err(f) if matches!(f.kind, Failure::NotFound | Failure::Disabled) => {}
                    Err(f) => this.fail(f),
                }
                this.stage = if this.link.is_some() {
                    Stage::Pick
                } else {
                    Stage::Intro
                };
            },
        );
    }

    /// The page opened again from an entry point: where the move is now
    pub(super) fn reopen(&mut self, into: Option<String>, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.demo = false;
        self.into = into;
        self.failure = None;
        self.notice = None;
        if self.mv.as_ref().is_none_or(|m| !m.state.open()) {
            self.mv = None;
            self.stage = Stage::Loading;
            self.begin(cx);
        }
        cx.notify();
    }

    fn fetch(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.demo {
            return;
        }
        let id = id.to_owned();
        run(
            self,
            cx,
            move |api| async move { api.discord_move(&id).await },
            |this, r, cx| match r {
                Ok(m) => this.show_move(m, cx),
                Err(f) => this.fail(f),
            },
        );
    }

    /// `showMove`: from the list, a return, a look or an event
    pub(super) fn show_move(&mut self, next: DiscordMove, cx: &mut Context<Self>) {
        let entered = self.mv.as_ref().map(|m| (m.id.clone(), m.state))
            != Some((next.id.clone(), next.state));
        let next = merge_move(self.mv.as_ref(), next);
        let id = next.id.clone();
        let state = next.state;
        // the preview opens with everything on (`defaultChoices`)
        if state == DiscordMoveState::PreviewReady
            && let Some(p) = next.preview.as_ref()
            && (entered || self.choices.is_none())
        {
            let carry = super::carry_over_open(&self.state, cx);
            self.choices = Some(default_choices(p, next.manage_server, carry));
            self.agreed = false;
            self.open = None;
            let name: String = p.name.chars().take(NAME_LIMIT).collect();
            self.set_name(name, cx);
        }
        if entered && state == DiscordMoveState::Announcing {
            self.channels = None;
            self.channel = None;
        }
        let missing_preview = state == DiscordMoveState::PreviewReady && next.preview.is_none();
        self.mv = Some(next);
        self.stage = Stage::Move;
        // the preview is left out of later events: fetch it once when missing
        if missing_preview && entered {
            self.fetch(&id, cx);
        }
        if state == DiscordMoveState::Announcing && self.channels.is_none() {
            self.load_announce(cx);
        }
        if state == DiscordMoveState::Done {
            self.load_invite(cx);
        }
        self.slow_look(cx);
        cx.notify();
    }

    fn set_name(&mut self, name: String, cx: &mut Context<Self>) {
        self.pending_name = Some(name);
        cx.notify();
    }

    /// The slow look every 5 s while the move reads or builds
    fn slow_look(&mut self, cx: &mut Context<Self>) {
        let running = self.mv.as_ref().filter(|m| {
            matches!(
                m.state,
                DiscordMoveState::Queued | DiscordMoveState::Reading | DiscordMoveState::Building
            )
        });
        let Some(m) = running.filter(|_| !self.demo) else {
            self.looking = None;
            return;
        };
        if self.looking.as_deref() == Some(m.id.as_str()) {
            return;
        }
        let id = m.id.clone();
        self.looking = Some(id.clone());
        self._look = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(LOOK).await;
                let go_on = this
                    .update(cx, |this, cx| {
                        if this.looking.as_deref() != Some(id.as_str()) {
                            return false;
                        }
                        let id = id.clone();
                        run(
                            this,
                            cx,
                            move |api| async move { api.discord_move(&id).await },
                            |this, r, cx| {
                                // the next look tries again
                                if let Ok(m) = r {
                                    this.show_move(m, cx);
                                }
                            },
                        );
                        true
                    })
                    .unwrap_or(false);
                if !go_on {
                    break;
                }
            }
        }));
    }

    // -------------------------------------------------------- actions

    /// `signIn`: Discord's sign-in page in the system browser
    fn sign_in(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.demo {
            return;
        }
        self.busy = true;
        self.failure = None;
        self.notice = None;
        cx.notify();
        run(
            self,
            cx,
            |api| async move { api.discord_move_link_start(ORIGIN).await },
            |this, r, cx| {
                this.busy = false;
                match r {
                    Ok(url) if safe_url(&url) => {
                        super::started(false, &url);
                        super::open_discord(&url, cx);
                    }
                    Ok(_) => this.fail(Fault {
                        kind: Failure::Other,
                        text: t("That did not work.").into_owned(),
                        active: None,
                        resets_at: None,
                    }),
                    Err(f) => this.fail(f),
                }
            },
        );
    }

    /// `signInReturned`
    pub(super) fn sign_in_returned(&mut self, query: &[(String, String)], cx: &mut Context<Self>) {
        let get = |k: &str| {
            query
                .iter()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        let (code, state) = (get("code"), get("state"));
        if query.iter().any(|(k, _)| k == "error") || code.is_empty() || state.is_empty() {
            self.notice =
                Some(t("The Discord sign-in was cancelled. Nothing was read.").into_owned());
            self.stage = if self.link.is_some() {
                Stage::Pick
            } else {
                Stage::Intro
            };
            cx.notify();
            return;
        }
        if self.demo {
            self.link = Some(super::demo::link());
            self.stage = Stage::Pick;
            cx.notify();
            return;
        }
        self.busy = true;
        self.stage = Stage::Loading;
        cx.notify();
        run(
            self,
            cx,
            move |api| async move { api.discord_move_link_finish(&code, &state).await },
            |this, r, _| {
                this.busy = false;
                match r {
                    Ok(link) => {
                        this.link = Some(link);
                        this.stage = Stage::Pick;
                    }
                    Err(f) => {
                        this.fail(f);
                        this.stage = Stage::Intro;
                    }
                }
            },
        );
    }

    /// `pickGuild`: start the move, then Discord's page to add the bot
    fn pick_guild(&mut self, guild: String, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.failure = None;
        if self.demo {
            self.pending = Some((super::demo::MOVE_ID.into(), super::demo::BOT_URL.into()));
            self.mv = super::demo::a_move("awaiting_bot");
            self.stage = Stage::Move;
            cx.notify();
            return;
        }
        self.busy = true;
        cx.notify();
        let manage = self.automod;
        run(
            self,
            cx,
            move |api| async move { api.discord_move_create(&guild, ORIGIN, manage).await },
            |this, r, cx| {
                this.busy = false;
                match r {
                    Ok(made) => {
                        let url = made.bot_url.clone();
                        this.pending = Some((made.discord_move.id.clone(), url.clone()));
                        this.show_move(made.discord_move, cx);
                        if safe_url(&url) {
                            super::started(true, &url);
                            super::open_discord(&url, cx);
                        }
                    }
                    // one open move at a time: carry on with the one already there
                    Err(f) if f.active.is_some() => {
                        let id = f.active.clone().unwrap_or_default();
                        this.fetch(&id, cx);
                    }
                    Err(f) => this.fail(f),
                }
            },
        );
    }

    /// `botReturned`
    pub(super) fn bot_returned(&mut self, query: &[(String, String)], cx: &mut Context<Self>) {
        let get = |k: &str| {
            query
                .iter()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        let (code, state, guild) = (get("code"), get("state"), get("guild_id"));
        let denied = query.iter().any(|(k, _)| k == "error") || code.is_empty() || state.is_empty();
        if self.demo {
            if denied {
                self.notice = Some(t("The bot was not added, so nothing was read.").into_owned());
                self.mv = None;
                self.stage = Stage::Pick;
            } else {
                self.mv = super::demo::a_move("reading");
            }
            cx.notify();
            return;
        }
        let pending = self.pending.as_ref().map(|(id, _)| id.clone());
        self.busy = true;
        self.failure = None;
        cx.notify();
        // `botReturnMove`: the one started here, else the open one waiting
        run(
            self,
            cx,
            move |api| async move {
                let list = api.discord_moves().await?;
                let target = list
                    .iter()
                    .find(|m| Some(&m.id) == pending.as_ref())
                    .or_else(|| {
                        list.iter().find(|m| {
                            m.state == DiscordMoveState::AwaitingBot
                                && (guild.is_empty() || m.guild_id == guild)
                        })
                    })
                    .cloned();
                let Some(target) = target else {
                    return Ok((None, false));
                };
                if denied {
                    // said no at Discord: this move ends, nothing was read
                    let _ = api.discord_move_cancel(&target.id).await;
                    return Ok((None, true));
                }
                api.discord_move_bot(&target.id, &code, &state, &guild)
                    .await
                    .map(|m| (Some(m), false))
            },
            |this, r, cx| {
                this.busy = false;
                match r {
                    Ok((Some(m), _)) => {
                        this.pending = None;
                        this.show_move(m, cx);
                    }
                    Ok((None, cancelled)) => {
                        if cancelled {
                            this.pending = None;
                            this.notice =
                                Some(t("The bot was not added, so nothing was read.").into_owned());
                        }
                        this.mv = None;
                        this.begin(cx);
                    }
                    Err(f) => this.fail(f),
                }
            },
        );
    }

    /// `act`: a call on the move on screen that answers with the move
    fn act<Fut>(
        &mut self,
        cx: &mut Context<Self>,
        call: impl FnOnce(zrzur_core::Api, String) -> Fut + 'static,
    ) where
        Fut: std::future::Future<Output = Result<DiscordMove, zrzur_core::ApiError>>
            + Send
            + 'static,
    {
        let Some(id) = self.mv.as_ref().map(|m| m.id.clone()) else {
            return;
        };
        if self.busy {
            return;
        }
        self.busy = true;
        self.failure = None;
        cx.notify();
        run(
            self,
            cx,
            move |api| call(api, id),
            |this, r, cx| {
                this.busy = false;
                match r {
                    Ok(m) => this.show_move(m, cx),
                    Err(f) => this.fail(f),
                }
            },
        );
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.demo {
            return self.demo_state("cancelled", cx);
        }
        self.act(
            cx,
            |api, id| async move { api.discord_move_cancel(&id).await },
        );
    }

    fn build(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.mv.as_ref().and_then(|m| m.preview.clone()) else {
            return;
        };
        let Some(c) = self.choices.clone() else {
            return;
        };
        let body = build_request(&p, &c, &self.name.read(cx).value(), self.into.clone());
        if self.demo {
            return self.demo_state("building", cx);
        }
        self.act(cx, move |api, id| async move {
            api.discord_move_build(&id, &body).await
        });
    }

    fn resume(&mut self, cx: &mut Context<Self>) {
        if self.demo {
            return self.demo_state("building", cx);
        }
        self.act(
            cx,
            |api, id| async move { api.discord_move_resume(&id).await },
        );
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        self.posted_in = None;
        if self.demo {
            return self.demo_state("done", cx);
        }
        self.act(
            cx,
            |api, id| async move { api.discord_move_finish(&id).await },
        );
    }

    fn announce(&mut self, cx: &mut Context<Self>) {
        let Some(channel) = self.channel.clone() else {
            return;
        };
        let text = self.text.read(cx).value().trim().to_owned();
        if text.is_empty() {
            return;
        }
        self.posted_in = self
            .channels
            .as_ref()
            .and_then(|l| l.iter().find(|c| c.id == channel))
            .map(|c| c.name.clone());
        if self.demo {
            return self.demo_state("done", cx);
        }
        self.act(cx, move |api, id| async move {
            api.discord_move_announce(&id, &channel, &text).await
        });
    }

    fn demo_state(&mut self, state: &str, cx: &mut Context<Self>) {
        let posted = self.posted_in.clone();
        if let Some(m) = super::demo::a_move(state) {
            self.show_move(m, cx);
        }
        self.posted_in = posted;
    }

    /// `startAgain`
    fn start_again(&mut self, cx: &mut Context<Self>) {
        self.mv = None;
        self.failure = None;
        self.notice = None;
        self.pending = None;
        self.choices = None;
        self.invite = None;
        self.invite_asked = false;
        self.posted_in = None;
        self.stage = if self.link.is_some() {
            Stage::Pick
        } else {
            Stage::Intro
        };
        cx.notify();
    }

    /// The channels the bot may post in, then the invite and the message
    fn load_announce(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.mv.as_ref().map(|m| m.id.clone()) else {
            return;
        };
        if self.demo {
            let list = super::demo::channels();
            self.channel = list.first().map(|c| c.id.clone());
            self.channels = Some(list);
            self.invite = Some(crate::ui::modals::invite_link("zrzurLounge"));
            self.fill_text(self.invite.clone(), cx);
            return;
        }
        run(
            self,
            cx,
            move |api| async move { api.discord_move_channels(&id).await },
            |this, r, _| match r {
                Ok(list) => {
                    this.channel = list
                        .iter()
                        .find(|c| c.kind == "announcement")
                        .or(list.first())
                        .map(|c| c.id.clone());
                    this.channels = Some(list);
                }
                Err(f) => {
                    this.channels = Some(vec![]);
                    this.fail(f);
                }
            },
        );
        self.load_invite(cx);
    }

    /// A lasting invite to the built server's first text channel
    fn load_invite(&mut self, cx: &mut Context<Self>) {
        if self.invite_asked || self.demo {
            return;
        }
        self.invite_asked = true;
        let server = self.mv.as_ref().and_then(|m| {
            m.server
                .clone()
                .or(m.result.as_ref().map(|r| r.server.clone()))
        });
        let channel = server
            .as_deref()
            .and_then(|s| first_text_channel(&self.state, s, cx));
        let Some(channel) = channel else {
            self.fill_text(None, cx);
            return;
        };
        run(
            self,
            cx,
            move |api| async move {
                api.create_invite_with(&channel, &serde_json::json!({ "never_expires": true }))
                    .await
            },
            |this, r, cx| {
                let code = match r {
                    Ok(
                        zrzur_core::models::Invite::Server { code, .. }
                        | zrzur_core::models::Invite::Group { code, .. },
                    ) => Some(code),
                    _ => None,
                };
                this.invite = code.map(|c| crate::ui::modals::invite_link(&c));
                this.fill_text(this.invite.clone(), cx);
            },
        );
    }

    pub(super) fn fill_text(&mut self, link: Option<String>, cx: &mut Context<Self>) {
        let text = match link {
            Some(link) => t_args(
                "We are moving to Zrzur! The channels, roles and emoji are already there. Join us here: {link}",
                &[("link", arg(link))],
            ),
            None => t("We are moving to Zrzur! The channels, roles and emoji are already there.")
                .into_owned(),
        };
        self.pending_text = Some(text);
        cx.notify();
    }

    fn copy(&mut self, what: &'static str, value: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(value));
        self.copied = Some(what);
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = this.update(cx, |v, cx| {
                v.copied = None;
                cx.notify();
            });
        })
        .detach();
    }

    fn open_server(&mut self, cx: &mut Context<Self>) {
        let server = self.mv.as_ref().and_then(|m| {
            m.server
                .clone()
                .or(m.result.as_ref().map(|r| r.server.clone()))
        });
        if let Some(server) = server.filter(|s| !s.is_empty()) {
            self.state.update(cx, |s, cx| s.open_server(&server, cx));
        }
    }

    /// Development commands (`dmove <cmd> [arg]`): see [`super::demo`].
    pub fn dev(&mut self, cmd: &str, arg: &str, cx: &mut Context<Self>) {
        match cmd {
            "open" => self.open = super::demo::group_key(arg),
            "agree" => self.agreed = !self.agreed,
            "return" => {
                let q: Vec<(String, String)> = url::form_urlencoded::parse(arg.as_bytes())
                    .into_owned()
                    .collect();
                self.sign_in_returned(&q, cx);
            }
            "bot-return" => {
                let q: Vec<(String, String)> = url::form_urlencoded::parse(arg.as_bytes())
                    .into_owned()
                    .collect();
                self.bot_returned(&q, cx);
            }
            step => super::demo::stage(self, step, cx),
        }
        cx.notify();
    }
}

fn safe_url(url: &str) -> bool {
    url.starts_with("https://") || crate::platform::update::is_loopback_http(url)
}

/// `openingChannel`: the first text channel of a server in the store
fn first_text_channel(state: &Entity<AppState>, server: &str, cx: &App) -> Option<String> {
    let s = state.read(cx);
    let srv = s.store.servers.get(server)?;
    srv.channels
        .iter()
        .find(|c| {
            matches!(
                s.store.channels.get(c.as_str()),
                Some(zrzur_core::models::Channel::TextChannel { .. })
            )
        })
        .cloned()
}

// ---------------------------------------------------------------- parts

/// `Stack`: column, gap 16
fn stack() -> gpui::Div {
    v_flex().w_full().min_w_0().gap(px(16.))
}

/// `Lead`: 15/22 secondary
fn lead(s: impl AsRef<str>) -> gpui::Div {
    div()
        .w_full()
        .text_size(px(15.))
        .line_height(px(22.))
        .text_color(tok::fg_secondary())
        .child(crate::ui::dir_text::says_wrap(s))
}

/// `Fine`: 13/20 muted
fn fine(s: impl AsRef<str>) -> gpui::Div {
    div()
        .w_full()
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(tok::fg_muted())
        .child(crate::ui::dir_text::says_wrap(s))
}

/// `Failure` / `Note`: the app's box
fn boxed() -> gpui::Div {
    div()
        .w_full()
        .p(px(12.))
        .rounded(px(frame::box_radius()))
        .bg(frame::box_bg())
        .border_1()
        .border_color(frame::box_border())
        .text_size(px(13.))
        .line_height(px(20.))
}

/// `Actions`: at the end, wrapping, gap 8, buttons 44 high
fn actions(buttons: Vec<gpui::Stateful<gpui::Div>>) -> gpui::Div {
    hrow()
        .w_full()
        .map(crate::ui::kit::justify_row_end)
        .flex_wrap()
        .gap(px(8.))
        .children(buttons.into_iter().map(|b| b.min_h(px(44.))))
}

/// `Button size="md"`
fn button(
    id: &'static str,
    label: String,
    variant: Variant,
    disabled: bool,
    cx: &App,
) -> gpui::Stateful<gpui::Div> {
    let p = colors(cx);
    parts::button(&p, id, label, variant).when(disabled, |d| d.opacity(0.5).cursor_default())
}

/// `StateDot`: 8 px, never a check mark
fn state_dot(c: gpui::Hsla) -> gpui::Div {
    div()
        .mx(px(6.))
        .size(px(8.))
        .flex_none()
        .rounded_full()
        .bg(c)
}

/// A settings row the web draws with its own parts (`Line`, an item of a
/// group, a phase): 52 high, 12/16 padding, optional indent.
#[allow(clippy::too_many_arguments)]
fn row_el(
    id: impl Into<gpui::ElementId>,
    icon_el: Option<AnyElement>,
    title: AnyElement,
    weight: FontWeight,
    secondary: Option<AnyElement>,
    control: Option<AnyElement>,
    indent: bool,
    disabled: bool,
) -> gpui::Stateful<gpui::Div> {
    hrow()
        .id(id)
        .w_full()
        .min_h(px(52.))
        .py(px(12.))
        .px(px(16.))
        .when(indent, |d| {
            if is_rtl() {
                d.pr(px(40.))
            } else {
                d.pl(px(40.))
            }
        })
        .gap(px(12.))
        .items_center()
        .when(disabled, |d| d.opacity(0.5))
        .when_some(icon_el, |d, i| {
            d.child(
                div()
                    .flex_none()
                    .min_w(px(20.))
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(i),
            )
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(14.))
                .line_height(px(20.))
                .font_weight(weight)
                .text_color(tok::fg_primary())
                .child(title),
        )
        .when_some(secondary, |d, s| d.child(div().flex_none().child(s)))
        .when_some(control, |d, c| d.child(div().flex_none().child(c)))
}

/// `Line`: a small coloured dot, then the words
fn line(
    id: impl Into<gpui::ElementId>,
    tone: gpui::Hsla,
    s: impl AsRef<str>,
) -> gpui::Stateful<gpui::Div> {
    row_el(
        id,
        Some(state_dot(tone).into_any_element()),
        crate::ui::dir_text::says_wrap(s),
        FontWeight::NORMAL,
        None,
        None,
        false,
        false,
    )
}

/// `GuildPicture`: through Zrzur's own proxy, or the first letter
fn guild_picture(state: &Entity<AppState>, name: &str, url: Option<&str>, cx: &App) -> AnyElement {
    let initial = name
        .trim()
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".into());
    let letter = move || {
        div()
            .size(px(40.))
            .flex_none()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(tok::accent())
            .text_color(gpui::white())
            .text_size(px(16.))
            .font_weight(FontWeight::BOLD)
            .child(initial.clone())
            .into_any_element()
    };
    let src = url.and_then(|u| crate::ui::avatar::proxy_file(state.read(cx), u));
    match src {
        Some(src) => img(SharedString::from(src))
            .size(px(40.))
            .flex_none()
            .rounded_full()
            .object_fit(ObjectFit::Cover)
            .with_fallback(letter)
            .into_any_element(),
        None => letter(),
    }
}

/// `PhaseName`
fn phase_name(phase: Option<&str>) -> String {
    match phase.unwrap_or("") {
        "guild" => t("The server and its roles"),
        "channels" | "structure" => t("Categories, channels and roles"),
        "onboarding" | "welcome" | "rules" => t("Rules and welcome"),
        "automod" | "automod_build" => t("AutoMod rules"),
        "events" | "events_build" => t("Events"),
        "look" => t("Icon and banner"),
        "emoji" => t("Emoji"),
        "stickers" => t("Stickers"),
        "carry_over" => t("Member roles"),
        _ => t("Getting ready"),
    }
    .into_owned()
}

fn channel_icon(kind: Option<&str>) -> &'static str {
    match kind {
        Some("voice" | "stage") => "speaker-high",
        Some("forum") => "chats-circle",
        Some("announcement") => "megaphone",
        _ => "hash",
    }
}

fn channel_label(c: &DiscordAnnounceChannel) -> String {
    match &c.category {
        Some(cat) => format!("#{} · {}", isolate(&c.name), isolate(cat)),
        None => format!("#{}", isolate(&c.name)),
    }
}

/// `Loading`: 120 high, the ring in the middle
fn loading(cx: &App) -> gpui::Div {
    div()
        .w_full()
        .h(px(120.))
        .flex()
        .items_center()
        .justify_center()
        .child(crate::ui::kit::progress::spinner(
            "dm-loading",
            28.,
            tok::accent(),
            cx,
        ))
}

/// Which switch of the preview changes
#[derive(Clone, Copy)]
enum Switch {
    Look,
    Emoji,
    Stickers,
    Welcome,
    Safety,
    Events,
    Carry,
}

impl Switch {
    fn set(self, c: &mut Choices, on: bool) {
        match self {
            Switch::Look => c.look = on,
            Switch::Emoji => c.emoji = on,
            Switch::Stickers => c.stickers = on,
            Switch::Welcome => c.welcome = on,
            Switch::Safety => c.safety = on,
            Switch::Events => c.events = on,
            Switch::Carry => c.carry_over = on,
        }
    }
}

// --------------------------------------------------------------- render

impl MovePage {
    /// The step of the list at the top (0 sign in … 5 done)
    fn step_index(&self) -> usize {
        let Some(m) = self.mv.as_ref().filter(|_| self.stage == Stage::Move) else {
            return if self.stage == Stage::Pick { 1 } else { 0 };
        };
        match step_of(m.state) {
            Step::Bot | Step::Reading => 2,
            Step::Preview => 3,
            Step::Building => 4,
            _ => 5,
        }
    }

    fn head(&self) -> gpui::Div {
        let now = self.step_index();
        let labels = [
            t("Sign in"),
            t("Pick a server"),
            t("Add the bot"),
            t("Check"),
            t("Build"),
            t("Done"),
        ];
        let steps = hrow()
            .w_full()
            .flex_wrap()
            .gap_x(px(16.))
            .gap_y(px(6.))
            .text_size(px(13.))
            .line_height(px(20.))
            .children(labels.into_iter().enumerate().map(|(i, l)| {
                let (c, w) = if i < now {
                    (tok::fg_secondary(), FontWeight::NORMAL)
                } else if i == now {
                    (tok::accent(), FontWeight::SEMIBOLD)
                } else {
                    (tok::fg_muted(), FontWeight::NORMAL)
                };
                hrow()
                    .items_center()
                    .gap(px(6.))
                    .text_color(c)
                    .font_weight(w)
                    .child(div().size(px(6.)).rounded_full().bg(c))
                    .child(l.into_owned())
            }));
        v_flex()
            .w_full()
            .gap(px(12.))
            .child(
                div()
                    .w_full()
                    .when(is_rtl(), |d| d.text_right())
                    .text_size(px(22.))
                    .line_height(px(30.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(tok::fg_primary())
                    .child(crate::ui::dir_text::says(t(
                        "Move your server from Discord",
                    ))),
            )
            .child(steps)
    }

    fn intro(&self, cx: &mut Context<Self>) -> gpui::Div {
        let p = colors(cx);
        stack()
            .child(lead(t(
                "Sign in with Discord, pick your server and Zrzur builds it here: channels, roles, emoji and more, in a few clicks.",
            )))
            .child(
                parts::section(t("Moves over").into_owned())
                    .child(line("dm-i1", tok::success(), t("Categories, channels and their permissions, roles with their colours")))
                    .child(line("dm-i2", tok::success(), t("Emoji, stickers, the icon, banner and description")))
                    .child(line(
                        "dm-i3",
                        tok::success(),
                        t("The rules channel, events still to come and AutoMod rules Zrzur has a match for"),
                    ))
                    .child(line("dm-i4", tok::success(), t("Later, members who link Discord get their old roles back")))
                    .render(&p),
            )
            .child(
                parts::section(t("Stays behind").into_owned())
                    .child(line(
                        "dm-i5",
                        tok::fg_muted(),
                        t("Messages, members, bans, invites, webhooks, bots and nicknames. Nothing about a person is copied."),
                    ))
                    .render(&p),
            )
            .child(fine(t(
                "Zrzur never sees your Discord password and keeps no Discord sign-in. Only servers you own or run as an administrator are listed. Zrzur is not affiliated with Discord.",
            )))
            .child(actions(vec![
                button("dm-sign-in", t("Sign in with Discord").into_owned(), Variant::Filled, self.busy, cx)
                    .on_click(cx.listener(|this, _, _, cx| this.sign_in(cx))),
            ]))
    }

    fn pick(&self, link: &DiscordMoveLink, cx: &mut Context<Self>) -> gpui::Div {
        let p = colors(cx);
        let (before, _, after) = split_rich(&t(
            "Signed in to Discord as <0>{0}</0>. Pick the server to move.",
        ));
        let who = isolate(&link.discord_user.name);
        let lead_line = div()
            .w_full()
            .text_size(px(15.))
            .line_height(px(22.))
            .text_color(tok::fg_secondary())
            .child(crate::ui::dir_text::says_wrap(format!(
                "{before}{who}{after}"
            )));
        let mut col = stack().child(lead_line);
        if link.guilds.is_empty() {
            col = col.child(fine(t(
                "No server you own or run as an administrator was found on this Discord account.",
            )));
        } else {
            let mut list = v_flex().w_full().gap(px(8.));
            for g in &link.guilds {
                list = list.child(self.guild_button(g, cx));
            }
            col = col.child(list);
        }
        if link.hidden > 0 {
            col = col.child(fine(tf(
                "Servers where you are only a member are not listed: {0}",
                &[(link.hidden as i64).into()],
            )));
        }
        let automod = self.automod;
        let busy = self.busy;
        let w = cx.entity().downgrade();
        let w2 = w.clone();
        col.child(
            parts::untitled()
                .row(
                    parts::row("dm-automod", t("Also move AutoMod rules and the welcome screen").into_owned())
                        .icon_el(icon("shield", 20., tok::icon_neutral()))
                        .description(t("The bot then also asks for Manage Server, only to read them.").into_owned())
                        .disabled(busy)
                        .on_click(move |_, cx| {
                            let _ = w.update(cx, |v, cx| {
                                v.automod = !v.automod;
                                cx.notify();
                            });
                        })
                        .control(parts::toggle(&p, "dm-automod-toggle", automod, move |on, _, cx| {
                            let _ = w2.update(cx, |v, cx| {
                                v.automod = on;
                                cx.notify();
                            });
                        })),
                )
                .render(&p),
        )
        .child(fine(t(
            "Next, Discord asks you to add the Zrzur bot to that server. It only reads, posts nothing unless you ask, and leaves when the move ends.",
        )))
        .child(actions(vec![
            button("dm-other-account", t("Use another Discord account").into_owned(), Variant::Text, busy, cx)
                .on_click(cx.listener(|this, _, _, cx| this.sign_in(cx))),
        ]))
    }

    /// `GuildButton`: the app's one box, like the create-server rows
    fn guild_button(&self, g: &DiscordGuild, cx: &mut Context<Self>) -> AnyElement {
        let p = colors(cx);
        let hover_border = tok::accent().opacity(0.45);
        let id = g.id.clone();
        let busy = self.busy;
        hrow()
            .id(SharedString::from(format!("dm-guild-{}", g.id)))
            .w_full()
            .min_h(px(60.))
            .py(px(10.))
            .px(px(12.))
            .gap(px(12.))
            .items_center()
            .rounded(px(frame::box_radius()))
            .bg(frame::box_bg())
            .border_1()
            .border_color(frame::box_border())
            .text_size(px(15.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(tok::fg_primary())
            .when(busy, |d| d.opacity(0.6))
            .when(!busy, |d| {
                d.cursor_pointer()
                    .hover(move |d| d.bg(tok::card_bg_hover()).border_color(hover_border))
                    .on_click(cx.listener(move |this, _, _, cx| this.pick_guild(id.clone(), cx)))
            })
            .child(guild_picture(
                &self.state,
                &g.name,
                g.icon_url.as_deref(),
                cx,
            ))
            .child(div().flex_1().min_w_0().child(name_el(&g.name)))
            .child(parts::status(
                &p,
                match g.role {
                    DiscordGuildRole::Owner => t("Owner"),
                    DiscordGuildRole::Admin => t("Administrator"),
                }
                .into_owned(),
                None,
            ))
            .child(icon(
                if is_rtl() {
                    "caret-left"
                } else {
                    "caret-right"
                },
                16.,
                tok::icon_muted(),
            ))
            .into_any_element()
    }

    fn move_view(
        &mut self,
        m: &DiscordMove,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let head = hrow()
            .w_full()
            .items_center()
            .gap(px(12.))
            .child(guild_picture(
                &self.state,
                &m.guild_name,
                m.guild_icon_url.as_deref(),
                cx,
            ))
            .child(
                v_flex()
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .text_size(px(16.))
                            .line_height(px(22.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(tok::fg_primary())
                            .child(name_el(&m.guild_name)),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .text_color(tok::fg_muted())
                            .child(crate::ui::dir_text::says(match m.role {
                                DiscordGuildRole::Owner => t("On Discord, you are the owner"),
                                DiscordGuildRole::Admin => {
                                    t("On Discord, you are an administrator")
                                }
                            })),
                    ),
            );
        let body: AnyElement = match step_of(m.state) {
            Step::Bot => self.bot_step(cx).into_any_element(),
            Step::Reading => stack()
                .child(self.working(m, t("Reading your server…").into_owned(), window, cx))
                .child(actions(vec![
                    self.cancel_button(t("Cancel the move").into_owned(), cx),
                ]))
                .into_any_element(),
            Step::Preview if m.preview.is_some() => {
                self.preview_step(m, window, cx).into_any_element()
            }
            Step::Preview => loading(cx).into_any_element(),
            Step::Building => self.build_step(m, window, cx).into_any_element(),
            Step::Announce => self.announce_step(m, window, cx).into_any_element(),
            Step::Done => self.done_step(m, cx).into_any_element(),
            Step::Failed => self.failed_step(m, cx).into_any_element(),
            Step::Cancelled => {
                let p = colors(cx);
                stack()
                    .child(
                        parts::untitled()
                            .child(line(
                                "dm-cancelled",
                                tok::fg_muted(),
                                t("The move was cancelled. Anything half built was removed and the bot left your Discord server."),
                            ))
                            .render(&p),
                    )
                    .child(actions(vec![
                        button("dm-again", t("Start again").into_owned(), Variant::Filled, false, cx)
                            .on_click(cx.listener(|this, _, _, cx| this.start_again(cx))),
                    ]))
                    .into_any_element()
            }
        };
        stack().child(head).child(body)
    }

    fn cancel_button(&self, label: String, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        button("dm-cancel", label, Variant::Text, self.busy, cx).on_click(cx.listener(
            |this, _, _, cx| {
                if !this.busy {
                    this.cancel(cx)
                }
            },
        ))
    }

    fn bot_step(&self, cx: &mut Context<Self>) -> gpui::Div {
        let url = self
            .pending
            .as_ref()
            .filter(|(id, _)| self.mv.as_ref().is_some_and(|m| &m.id == id))
            .map(|(_, u)| u.clone());
        let busy = self.busy;
        let next = match url {
            Some(url) => button(
                "dm-add-bot",
                t("Add the bot on Discord").into_owned(),
                Variant::Filled,
                busy,
                cx,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.busy && !this.demo && safe_url(&url) {
                    super::started(true, &url);
                    super::open_discord(&url, cx);
                }
            })),
            // the bot address is gone (another device, a restart): this move
            // ends and a new one starts
            None => button(
                "dm-again",
                t("Start again").into_owned(),
                Variant::Filled,
                busy,
                cx,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                if !this.busy {
                    this.cancel(cx);
                    this.start_again(cx);
                }
            })),
        };
        stack()
            .child(lead(t("Add the Zrzur bot to your Discord server. Discord shows what it may do; it only reads the server.")))
            .child(actions(vec![self.cancel_button(t("Cancel the move").into_owned(), cx), next]))
    }

    /// `Working`: progress of reading or building, with the step it is on
    fn working(
        &self,
        m: &DiscordMove,
        title: String,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let p = colors(cx);
        let value = (overall_progress(m) * 100.).round();
        // `transition: width 0.4s ease`
        let shown = presence::tween(
            ("dm-meter", m.state as usize),
            value / 100.,
            400,
            Curve::Ease,
            window,
            cx,
        );
        let mut small = hrow()
            .gap(px(4.))
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(tok::fg_secondary())
            .child(crate::ui::dir_text::says(phase_name(m.phase.as_deref())));
        if m.progress.total > 1 {
            small = small.child("·").child(crate::ui::dir_text::says(tf(
                "{0} of {1}",
                &[
                    (m.progress.done as i64).into(),
                    (m.progress.total as i64).into(),
                ],
            )));
        }
        parts::untitled()
            .child(
                v_flex()
                    .w_full()
                    .gap(px(8.))
                    .py(px(14.))
                    .px(px(16.))
                    .child(
                        hrow()
                            .w_full()
                            .justify_between()
                            .gap(px(12.))
                            .text_size(px(15.))
                            .text_color(tok::fg_primary())
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .child(crate::ui::dir_text::says(title)),
                            )
                            .child(crate::ui::dir_text::says(tf(
                                "{0}%",
                                &[(value as i64).into()],
                            ))),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(6.))
                            .rounded(px(999.))
                            .bg(tok::fg_primary().opacity(0.08))
                            .overflow_hidden()
                            .flex()
                            .when(is_rtl(), |d| d.flex_row_reverse())
                            .child(
                                div()
                                    .h_full()
                                    .w(gpui::relative(shown))
                                    .rounded(px(999.))
                                    .bg(tok::accent()),
                            ),
                    )
                    .child(small),
            )
            .render(&p)
    }

    /// A switch of the preview
    fn switch(
        &self,
        id: SharedString,
        on: bool,
        which: Switch,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = colors(cx);
        let w = cx.entity().downgrade();
        parts::toggle(&p, id, on, move |value, _, cx| {
            let _ = w.update(cx, |v, cx| {
                if let Some(c) = v.choices.as_mut() {
                    which.set(c, value);
                }
                cx.notify();
            });
        })
        .into_any_element()
    }

    /// A switch for one item, in `skip`, `no_carry` or `carry`
    fn item_switch(
        &self,
        id: SharedString,
        key: String,
        which: ItemSet,
        on: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = colors(cx);
        let w = cx.entity().downgrade();
        parts::toggle(&p, id, on, move |value, _, cx| {
            let _ = w.update(cx, |v, cx| {
                if let Some(c) = v.choices.as_mut() {
                    let set = match which {
                        ItemSet::Skip => &mut c.skip,
                        ItemSet::NoCarry => &mut c.no_carry,
                        ItemSet::Carry => &mut c.carry,
                    };
                    if value == (which == ItemSet::Carry) {
                        set.insert(key.clone());
                    } else {
                        set.remove(&key);
                    }
                }
                cx.notify();
            });
        })
        .into_any_element()
    }

    /// One group row: icon, name, how many move, its switch or its list
    #[allow(clippy::too_many_arguments)]
    fn group_row(
        &self,
        id: &'static str,
        icon_name: &'static str,
        title: String,
        count: u32,
        total: Option<u32>,
        toggle: Option<(bool, Switch)>,
        description: Option<String>,
        list: bool,
        cx: &mut Context<Self>,
    ) -> parts::Row {
        let count_text = match total.filter(|t| *t != count) {
            Some(total) => tf(
                "{0} of {1}",
                &[(count as i64).into(), (total as i64).into()],
            ),
            None => zrzur_i18n::current().format_number(count as i64),
        };
        let mut row = parts::row(SharedString::from(format!("dm-group-{id}")), title)
            .icon_el(icon(icon_name, 20., tok::icon_neutral()))
            .disabled(self.busy)
            .secondary(
                div()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tok::fg_primary())
                    .whitespace_nowrap()
                    .child(crate::ui::dir_text::says(count_text)),
            );
        if let Some(d) = description {
            row = row.description(d);
        }
        let w = cx.entity().downgrade();
        if list {
            let open = self.open == Some(id);
            row = row
                .on_click(move |_, cx| {
                    let _ = w.update(cx, |v, cx| {
                        v.open = if v.open == Some(id) { None } else { Some(id) };
                        cx.notify();
                    });
                })
                .control(icon(
                    if open {
                        "caret-down"
                    } else if is_rtl() {
                        "caret-left"
                    } else {
                        "caret-right"
                    },
                    16.,
                    tok::icon_neutral(),
                ));
        } else if let Some((on, which)) = toggle {
            row = row
                .on_click(move |_, cx| {
                    let _ = w.update(cx, |v, cx| {
                        if let Some(c) = v.choices.as_mut() {
                            which.set(c, !on);
                        }
                        cx.notify();
                    });
                })
                .control(self.switch(SharedString::from(format!("dm-toggle-{id}")), on, which, cx));
        }
        row
    }

    /// The items of an open group, each with its own switch
    fn group_items(
        &self,
        group: &str,
        items: &[DiscordMoveItem],
        colours: &std::collections::HashMap<String, gpui::Hsla>,
        roles: bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(c) = self.choices.clone() else {
            return vec![];
        };
        let p = colors(cx);
        items
            .iter()
            .map(|it| {
                let on = !c.skip.contains(&it.id);
                let lead_el = if roles {
                    div()
                        .size(px(12.))
                        .rounded_full()
                        .bg(colours.get(&it.id).copied().unwrap_or(tok::fg_muted()))
                        .into_any_element()
                } else {
                    icon(channel_icon(it.kind.as_deref()), 18., tok::icon_neutral())
                        .into_any_element()
                };
                let held = it.held_back.then(|| {
                    parts::status(
                        &p,
                        t("Control held back").into_owned(),
                        Some(tok::warning()),
                    )
                });
                let toggle = self.item_switch(
                    SharedString::from(format!("dm-item-t-{}", it.id)),
                    it.id.clone(),
                    ItemSet::Skip,
                    on,
                    cx,
                );
                row_el(
                    SharedString::from(format!("dm-item-{group}-{}", it.id)),
                    Some(lead_el),
                    name_el(&it.name),
                    FontWeight::NORMAL,
                    held,
                    Some(toggle),
                    true,
                    self.busy,
                )
                .into_any_element()
            })
            .collect()
    }

    fn preview_step(
        &mut self,
        m: &DiscordMove,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let Some(pv) = m.preview.clone() else {
            return loading(cx);
        };
        let Some(c) = self.choices.clone() else {
            return loading(cx);
        };
        let p = colors(cx);
        let g = &pv.groups;
        let busy = self.busy;
        let has = |w: &str| pv.warnings.iter().any(|x| x == w);
        let name = self.name.read(cx).value().trim().to_owned();
        let can_build = !busy
            && !name.is_empty()
            && self.agreed
            && moving_count(&g.channels, &c.skip, true) > 0;
        let colours: std::collections::HashMap<String, gpui::Hsla> = pv
            .structure
            .get("roles")
            .and_then(Value::as_array)
            .map(|l| {
                l.iter()
                    .filter_map(|r| {
                        let key = r.get("key")?.as_str()?.to_owned();
                        let colour = crate::ui::chat::css_colour(r.get("colour")?.as_str()?)?;
                        Some((key, colour))
                    })
                    .collect()
            })
            .unwrap_or_default();

        // what moves
        let mut moves = parts::section(t("What moves").into_owned()).row(self.group_row(
            "channels",
            "hash",
            t("Channels and categories").into_owned(),
            moving_count(&g.channels, &c.skip, true),
            Some(g.channels.count),
            None,
            None,
            true,
            cx,
        ));
        if self.open == Some("channels") {
            for e in self.group_items("channels", &g.channels.items, &colours, false, cx) {
                moves = moves.child(e);
            }
        }
        moves = moves.row(self.group_row(
            "roles",
            "users",
            t("Roles and their colours").into_owned(),
            moving_count(&g.roles, &c.skip, true),
            Some(g.roles.count),
            None,
            None,
            true,
            cx,
        ));
        if self.open == Some("roles") {
            for e in self.group_items("roles", &g.roles.items, &colours, true, cx) {
                moves = moves.child(e);
            }
        }
        moves = moves
            .row(self.group_row(
                "emoji",
                "smiley",
                t("Emoji").into_owned(),
                moving_count(&g.emoji, &c.skip, c.emoji),
                Some(g.emoji.count),
                Some((c.emoji, Switch::Emoji)),
                has("emoji_over_limit").then(|| {
                    t("More than this server holds here: the first ones move.").into_owned()
                }),
                false,
                cx,
            ))
            .row(
                self.group_row(
                    "stickers",
                    "image",
                    t("Stickers").into_owned(),
                    moving_count(&g.stickers, &c.skip, c.stickers),
                    Some(g.stickers.count),
                    Some((c.stickers, Switch::Stickers)),
                    has("lottie_stickers_skipped")
                        .then(|| t("Animated Lottie stickers can't move.").into_owned()),
                    false,
                    cx,
                ),
            )
            .row(self.group_row(
                "events",
                "calendar",
                t("Events still to come").into_owned(),
                moving_count(&g.events, &c.skip, c.events),
                Some(g.events.count),
                Some((c.events, Switch::Events)),
                None,
                false,
                cx,
            ))
            .row(self.group_row(
                "look",
                "palette",
                t("Icon, banner and description").into_owned(),
                if c.look {
                    [g.look.icon, g.look.banner, g.look.description]
                        .iter()
                        .filter(|x| **x)
                        .count() as u32
                } else {
                    0
                },
                None,
                Some((c.look, Switch::Look)),
                None,
                false,
                cx,
            ))
            .row(self.group_row(
                "welcome",
                "sign-in",
                t("Rules channel and welcome questions").into_owned(),
                if c.welcome {
                    u32::from(g.welcome.rules_channel.is_some()) + g.welcome.onboarding_questions
                } else {
                    0
                },
                None,
                Some((c.welcome, Switch::Welcome)),
                None,
                false,
                cx,
            ));
        moves = if g.safety.read {
            moves.row(self.group_row(
                "safety",
                "shield",
                t("AutoMod rules Zrzur has a match for").into_owned(),
                if c.safety { g.safety.automod_rules } else { 0 },
                None,
                Some((c.safety, Switch::Safety)),
                None,
                false,
                cx,
            ))
        } else {
            moves.row(
                parts::row("dm-group-safety", t("AutoMod rules").into_owned())
                    .icon_el(icon("shield", 20., tok::icon_neutral()))
                    .description(
                        t("Not read: the bot did not get Manage Server. Start again with AutoMod switched on to move them.")
                            .into_owned(),
                    ),
            )
        };

        // member roles
        let carry_open = super::carry_over_open(&self.state, cx);
        let w = cx.entity().downgrade();
        let mut members = parts::section(t("Member roles").into_owned())
            .description(
                format!(
                    "{} {}",
                    t("When a member links Discord in Settings › Connections, they get the roles they hold there. Roles with control of the server are never given this way."),
                    t("Roles that can moderate (kick, ban, manage messages and the like) stay off unless you switch them on.")
                ),
            )
            .row(
                parts::row("dm-carry", t("Give members their roles back").into_owned())
                    .icon_el(icon("key", 20., tok::icon_neutral()))
                    .disabled(busy || !carry_open)
                    .on_click(move |_, cx| {
                        let _ = w.update(cx, |v, cx| {
                            if let Some(c) = v.choices.as_mut() {
                                c.carry_over = !c.carry_over;
                            }
                            cx.notify();
                        });
                    })
                    .control(self.switch("dm-carry-toggle".into(), c.carry_over, Switch::Carry, cx)),
            );
        if c.carry_over {
            for r in g
                .roles
                .items
                .iter()
                .filter(|r| !r.held_back && !c.skip.contains(&r.id))
            {
                let (which, on) = if r.moderation {
                    (ItemSet::Carry, c.carry.contains(&r.id))
                } else {
                    (ItemSet::NoCarry, !c.no_carry.contains(&r.id))
                };
                let toggle = self.item_switch(
                    SharedString::from(format!("dm-carry-t-{}", r.id)),
                    r.id.clone(),
                    which,
                    on,
                    cx,
                );
                let moderation = r
                    .moderation
                    .then(|| parts::status(&p, t("Moderation").into_owned(), None));
                members = members.child(row_el(
                    SharedString::from(format!("dm-carry-{}", r.id)),
                    Some(
                        div()
                            .size(px(12.))
                            .rounded_full()
                            .bg(colours.get(&r.id).copied().unwrap_or(tok::fg_muted()))
                            .into_any_element(),
                    ),
                    name_el(&r.name),
                    FontWeight::NORMAL,
                    moderation,
                    Some(toggle),
                    true,
                    busy,
                ));
            }
        }

        // can't move
        let report = &pv.report;
        let held: Vec<String> = g
            .roles
            .items
            .iter()
            .filter(|r| r.held_back)
            .map(|r| r.name.clone())
            .collect();
        let strs = |k: &str| -> Vec<String> {
            report
                .get(k)
                .and_then(Value::as_array)
                .map(|l| {
                    l.iter()
                        .filter_map(|x| {
                            x.as_str()
                                .map(str::to_owned)
                                .or_else(|| x.get("name")?.as_str().map(str::to_owned))
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        let num = |k: &str| report.get(k).and_then(Value::as_u64).unwrap_or(0);
        let mut wont = parts::section(t("Can't move").into_owned());
        if !held.is_empty() {
            wont = wont.child(line(
                "dm-w-held",
                tok::warning(),
                tf("Control of the server is not copied. You switch it on yourself in Roles for: {0}", &[arg(listed(&held))]),
            ));
        }
        let skipped_channels = strs("skipped_channels");
        if !skipped_channels.is_empty() {
            wont = wont.child(line(
                "dm-w-kind",
                tok::warning(),
                tf(
                    "Channels of a kind Zrzur can't build: {0}",
                    &[arg(listed(&skipped_channels))],
                ),
            ));
        }
        if num("over_limit_channels") + num("over_limit_roles") > 0 {
            wont = wont.child(line(
                "dm-w-over",
                tok::warning(),
                tf(
                    "Beyond what one server holds here and left out: {0} channels, {1} roles",
                    &[
                        num("over_limit_channels").into(),
                        num("over_limit_roles").into(),
                    ],
                ),
            ));
        }
        if has("stage_channels_as_voice") {
            wont = wont.child(line(
                "dm-w-stage",
                tok::fg_muted(),
                t("Stage channels become voice channels."),
            ));
        }
        if has("member_overwrites_dropped") {
            wont = wont.child(line(
                "dm-w-member",
                tok::fg_muted(),
                t("Permissions set for single members are left out."),
            ));
        }
        if has("welcome_screen_not_readable") {
            wont = wont.child(line(
                "dm-w-welcome",
                tok::fg_muted(),
                t("The welcome screen could not be read."),
            ));
        }
        let unmatched = report
            .get("unmatched_permissions")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        if unmatched > 0 {
            wont = wont.child(line(
                "dm-w-perm",
                tok::fg_muted(),
                tf(
                    "Kinds of permission Zrzur has no match for: {0}",
                    &[(unmatched as i64).into()],
                ),
            ));
        }
        wont = wont.child(line(
            "dm-w-never",
            tok::fg_muted(),
            t("Messages, members, bans, invites, webhooks, bots and nicknames"),
        ));

        // "I agree to Zrzur's rules for server owners"
        let (before, link, after) =
            split_rich(&t("I agree to <0>Zrzur's rules for server owners</0>"));
        let w = cx.entity().downgrade();
        let agree_title = hrow()
            .flex_wrap()
            .child(crate::ui::dir_text::says(before.trim_end().to_owned()))
            .child(div().w(px(4.)))
            .child(
                div()
                    .id("dm-rules-link")
                    .text_color(p.link)
                    .underline()
                    .cursor_pointer()
                    .on_click(|_, _, cx| {
                        cx.stop_propagation();
                        cx.open_url(SERVER_RULES)
                    })
                    .child(crate::ui::dir_text::says(link)),
            )
            .when(!after.trim().is_empty(), |d| {
                d.child(crate::ui::dir_text::says(after))
            })
            .into_any_element();
        let agree = row_el(
            "dm-agree",
            None,
            agree_title,
            FontWeight::MEDIUM,
            None,
            Some(
                parts::toggle(&p, "dm-agree-toggle", self.agreed, move |on, _, cx| {
                    let _ = w.update(cx, |v, cx| {
                        v.agreed = on;
                        cx.notify();
                    });
                })
                .into_any_element(),
            ),
            false,
            busy,
        );

        stack()
            .child(lead(t(
                "Nothing is built yet. Check what moves, then build.",
            )))
            .child(frame::text_field(
                window,
                cx,
                Some(t("Server name").into_owned().into()),
                &self.name,
                Some(NAME_LIMIT),
            ))
            .child(moves.render(&p))
            .child(members.render(&p))
            .child(wont.render(&p))
            .child(parts::untitled().child(agree).render(&p))
            .child(actions(vec![
                self.cancel_button(t("Cancel the move").into_owned(), cx),
                button(
                    "dm-build",
                    t("Build the server").into_owned(),
                    Variant::Filled,
                    !can_build,
                    cx,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if can_build {
                        this.build(cx)
                    }
                })),
            ]))
    }

    fn build_step(
        &self,
        m: &DiscordMove,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let p = colors(cx);
        let mut phases = parts::untitled();
        for (phase, s) in phase_states(m) {
            let c = match s {
                0 => tok::success(),
                1 => tok::accent(),
                _ => tok::fg_muted(),
            };
            phases = phases.child(row_el(
                SharedString::from(format!("dm-phase-{phase}")),
                Some(state_dot(c).into_any_element()),
                crate::ui::dir_text::says(phase_name(Some(phase))),
                FontWeight::MEDIUM,
                None,
                None,
                false,
                false,
            ));
        }
        stack()
            .child(self.working(m, t("Building your server…").into_owned(), window, cx))
            .child(phases.render(&p))
            .child(fine(t(
                "You can leave this page: the move goes on, and it is here when you come back.",
            )))
            .child(actions(vec![self.cancel_button(
                t("Cancel and remove what was built").into_owned(),
                cx,
            )]))
    }

    /// `Built`: what was built, in numbers
    fn built(&self, m: &DiscordMove, cx: &App) -> AnyElement {
        let p = colors(cx);
        let mut sec = parts::untitled();
        if let Some(r) = m.preview.as_ref().map(|p| &p.report) {
            let n = |k: &str| r.get(k).and_then(Value::as_u64).unwrap_or(0);
            sec = sec.child(line(
                "dm-b-layout",
                tok::success(),
                tf(
                    "Categories: {0} · Channels: {1} · Roles: {2}",
                    &[
                        n("categories").into(),
                        n("channels").into(),
                        n("roles").into(),
                    ],
                ),
            ));
        }
        if let Some(r) = &m.result {
            sec = sec.child(line(
                "dm-b-files",
                tok::success(),
                tf(
                    "Emoji: {0} · Stickers: {1} · Events: {2}",
                    &[
                        (r.emoji as i64).into(),
                        (r.stickers as i64).into(),
                        (r.events as i64).into(),
                    ],
                ),
            ));
            if r.automod_rules > 0 {
                sec = sec.child(line(
                    "dm-b-automod",
                    tok::success(),
                    tf("AutoMod rules: {0}", &[(r.automod_rules as i64).into()]),
                ));
            }
            for (i, (kind, reason, names)) in skipped_groups(m).into_iter().enumerate() {
                // the icon and banner have no name of their own
                let names = match kind.as_str() {
                    "icon" => vec![t("Icon").into_owned()],
                    "banner" => vec![t("Banner").into_owned()],
                    _ => names,
                };
                let s = if reason == "too_large" {
                    tf("Too large to move: {0}", &[arg(listed(&names))])
                } else {
                    tf("Could not be moved: {0}", &[arg(listed(&names))])
                };
                sec = sec.child(line(("dm-b-skip", i), tok::warning(), s));
            }
        }
        sec.render(&p)
    }

    /// `CopyField`
    fn copy_field(
        &self,
        id: &'static str,
        label: String,
        value: String,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let p = colors(cx);
        let copied = self.copied == Some(id);
        let v = value.clone();
        v_flex()
            .w_full()
            .gap(px(6.))
            .child(
                div()
                    .when(is_rtl(), |d| d.text_right())
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tok::fg_secondary())
                    .child(label),
            )
            .child(
                hrow()
                    .w_full()
                    .gap(px(8.))
                    .min_w_0()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h(px(44.))
                            .px(px(12.))
                            .flex()
                            .items_center()
                            .rounded(px(crate::ui::kit::shape::field()))
                            .border_1()
                            .border_color(parts::field_border())
                            .bg(p.field)
                            .text_color(p.fg_primary)
                            .text_size(px(14.))
                            .child(div().w_full().truncate().child(value)),
                    )
                    .child(
                        parts::button(
                            &p,
                            id,
                            if copied { t("Copied") } else { t("Copy") }.into_owned(),
                            Variant::Tonal,
                        )
                        .min_h(px(44.))
                        .on_click(cx.listener(move |this, _, _, cx| this.copy(id, v.clone(), cx))),
                    ),
            )
    }

    fn announce_step(
        &mut self,
        m: &DiscordMove,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let p = colors(cx);
        let busy = self.busy;
        let mut col = stack()
            .child(lead(t(
                "Your server is built. Tell your Discord members where to find it: the bot posts your message once, then leaves.",
            )))
            .child(self.built(m, cx));
        if let Some(invite) = self.invite.clone() {
            col =
                col.child(self.copy_field("dm-invite", t("Invite link").into_owned(), invite, cx));
        }
        match &self.channels {
            Some(list) if !list.is_empty() => {
                let chosen = self.channel.clone();
                let label = list
                    .iter()
                    .find(|c| Some(&c.id) == chosen.as_ref())
                    .map(channel_label)
                    .unwrap_or_default();
                let entries: Vec<(String, String)> = list
                    .iter()
                    .map(|c| (c.id.clone(), channel_label(c)))
                    .collect();
                let weak = cx.entity().downgrade();
                col = col.child(frame::select_field(
                    &p,
                    "dm-post-in",
                    Some(t("Post in").into_owned().into()),
                    label,
                    360.,
                    move |mut menu, _, _| {
                        for (id, label) in entries.clone() {
                            let w = weak.clone();
                            let checked = chosen.as_deref() == Some(id.as_str());
                            menu = menu.item(
                                crate::ui::kit::select::SelectItem::new(label)
                                    .checked(checked)
                                    .on_click(move |_, _, cx| {
                                        let _ = w.update(cx, |v, cx| {
                                            v.channel = Some(id.clone());
                                            cx.notify();
                                        });
                                    }),
                            );
                        }
                        menu
                    },
                ));
            }
            Some(_) => {
                col = col.child(fine(t("The bot can't post in any channel there. Copy the message and post it yourself.")));
            }
            None => {}
        }
        let focused = gpui::Focusable::focus_handle(self.text.read(cx), cx).is_focused(window);
        let text = self.text.read(cx).value().trim().to_owned();
        let ok = !busy
            && self.channel.is_some()
            && !text.is_empty()
            && text.chars().count() <= ANNOUNCE_LIMIT;
        col.child(
            v_flex()
                .w_full()
                .gap(px(8.))
                .child(
                    div()
                        .when(is_rtl(), |d| d.text_right())
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if focused {
                            p.fg_primary
                        } else {
                            p.fg_secondary
                        })
                        .child(t("Your message").into_owned()),
                )
                .child(crate::ui::kit::text_field::textarea_field(
                    "dm-message",
                    &self.text,
                    crate::ui::kit::text_field::FieldLook::default().height(96.),
                    window,
                    cx,
                )),
        )
        .child(fine(t(
            "Posted with every mention switched off, so nobody is pinged.",
        )))
        .child(actions(vec![
            button(
                "dm-self",
                t("I'll post it myself").into_owned(),
                Variant::Text,
                busy,
                cx,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                if !this.busy {
                    this.finish(cx)
                }
            })),
            button(
                "dm-announce",
                t("Post in Discord").into_owned(),
                Variant::Filled,
                !ok,
                cx,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if ok {
                    this.announce(cx)
                }
            })),
        ]))
    }

    fn done_step(&mut self, m: &DiscordMove, cx: &mut Context<Self>) -> gpui::Div {
        let p = colors(cx);
        let mut col = stack()
            .child(lead(t("Your server has moved. Welcome to Zrzur!")))
            .child(self.built(m, cx));
        if let Some(name) = self.posted_in.clone() {
            col = col.child(
                parts::untitled()
                    .child(line(
                        "dm-posted",
                        tok::success(),
                        tf(
                            "Your message was posted in #{0} on Discord. The bot has left.",
                            &[arg(isolate(&name))],
                        ),
                    ))
                    .render(&p),
            );
        }
        if let Some(invite) = self.invite.clone() {
            col = col.child(self.copy_field(
                "dm-share",
                t("Share this invite").into_owned(),
                invite,
                cx,
            ));
        }
        col = col.child(fine(t(
            "Members get their roles back when they link Discord in Settings › Connections. You can change that in Server settings › Discord.",
        )));
        let has_server = m.server.as_ref().is_some_and(|s| !s.is_empty()) || m.result.is_some();
        let mut buttons = vec![];
        if has_server {
            buttons.push(
                button(
                    "dm-go",
                    t("Go to the server").into_owned(),
                    Variant::Filled,
                    false,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| this.open_server(cx))),
            );
        }
        col.child(actions(buttons))
    }

    fn failed_step(&self, m: &DiscordMove, cx: &mut Context<Self>) -> gpui::Div {
        let p = colors(cx);
        let e = m.error.clone();
        let text: std::borrow::Cow<'static, str> =
            match e.as_ref().map(|e| e.code.as_str()).unwrap_or("") {
                "server_creation_limit" => {
                    creation_limit(e.as_ref().and_then(|e| e.resets_at)).into()
                }
                "rate_limited" => t("Discord asked Zrzur to slow down."),
                "discord_unavailable" => t("Discord did not answer."),
                "bot_removed" | "discord_forbidden" => {
                    t("The bot can't read the server any more. Was it removed?")
                }
                "server_limit" => t("You can't make another server right now."),
                "expired" => t("The move waited too long and ran out."),
                _ => t("Something went wrong while moving."),
            };
        let resumable = e.as_ref().is_some_and(|e| e.resumable);
        let mut col = stack().child(
            parts::untitled()
                .child(line("dm-failed", tok::warning(), text))
                .render(&p),
        );
        if resumable {
            col = col.child(fine(t(
                "Nothing done so far is lost: it goes on from where it stopped.",
            )));
        }
        let buttons = if resumable {
            vec![
                self.cancel_button(t("Cancel the move").into_owned(), cx),
                button(
                    "dm-resume",
                    t("Try again").into_owned(),
                    Variant::Filled,
                    self.busy,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    if !this.busy {
                        this.resume(cx)
                    }
                })),
            ]
        } else {
            vec![
                button(
                    "dm-again",
                    t("Start again").into_owned(),
                    Variant::Filled,
                    false,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| this.start_again(cx))),
            ]
        };
        col.child(actions(buttons))
    }
}

impl Render for MovePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        WINDOW.with(|w| w.set(Some(window.window_handle())));
        if let Some(n) = self.pending_name.take() {
            self.name.update(cx, |s, cx| s.set_value(n, window, cx));
        }
        if let Some(v) = self.pending_text.take() {
            self.text.update(cx, |s, cx| s.set_value(v, window, cx));
        }
        let available = super::available(&self.state, cx) || self.demo;
        let content: AnyElement = if !available && self.stage != Stage::Loading {
            fine(t(
                "Moving a server from Discord is not switched on here yet.",
            ))
            .into_any_element()
        } else {
            match self.stage {
                Stage::Loading => loading(cx).into_any_element(),
                Stage::Intro => self.intro(cx).into_any_element(),
                Stage::Pick => match self.link.clone() {
                    Some(link) => self.pick(&link, cx).into_any_element(),
                    None => self.intro(cx).into_any_element(),
                },
                Stage::Move => match self.mv.clone() {
                    Some(m) => self.move_view(&m, window, cx).into_any_element(),
                    None => loading(cx).into_any_element(),
                },
            }
        };
        // each step comes in like a page change
        let key = (self.stage, self.mv.as_ref().map(|m| step_of(m.state)));
        let content = presence::enter_on_change(
            div().w_full().child(content),
            "dm-step",
            key,
            crate::ui::kit::motion::MotionArea::Channels,
            cx,
        );
        let failure = self.failure.as_ref().map(failure_text);
        // `Base` / `Page`
        div()
            .id("discord-move-page")
            .size_full()
            .min_h_0()
            .overflow_y_scroll()
            .bg(tok::bg_page())
            .child(
                hrow()
                    .w_full()
                    .justify_center()
                    .px(px(16.))
                    .py(px(32.))
                    .child(
                        v_flex()
                            .w_full()
                            .max_w(px(640.))
                            .gap(px(16.))
                            .child(self.head())
                            .when_some(self.notice.clone(), |d, n| {
                                d.child(
                                    boxed()
                                        .text_color(tok::fg_secondary())
                                        .child(crate::ui::dir_text::says_wrap(n)),
                                )
                            })
                            .child(content)
                            .when_some(failure, |d, f| {
                                d.child(
                                    boxed()
                                        .text_color(tok::danger())
                                        .child(crate::ui::dir_text::says_wrap(f)),
                                )
                            }),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn trims_the_layout_like_the_web() {
        let s = json!({
            "channels": [ { "key": "c1", "role_permissions": { "r1": {}, "r2": {} } }, { "key": "c2" } ],
            "categories": [ { "key": "k1", "channels": [ { "key": "c3" } ] }, { "key": "k2", "channels": [] } ],
            "roles": [ { "key": "r1" }, { "key": "r2" } ],
            "system_channel": "c2"
        });
        let skip: BTreeSet<String> = ["c2", "c3", "r2"].into_iter().map(String::from).collect();
        let out = trim_structure(&s, &skip);
        assert_eq!(out["channels"].as_array().unwrap().len(), 1);
        assert!(out["channels"][0]["role_permissions"].get("r2").is_none());
        // a category left with none goes; one that was empty stays
        assert_eq!(out["categories"].as_array().unwrap().len(), 1);
        assert_eq!(out["roles"].as_array().unwrap().len(), 1);
        assert!(out["system_channel"].is_null());
    }

    #[test]
    fn moderation_roles_carry_only_when_switched_on() {
        let p: DiscordMovePreview = serde_json::from_value(json!({
            "name": "S", "structure": { "roles": [ { "key": "mod" }, { "key": "boss" }, { "key": "fan" } ] }, "report": {},
            "groups": { "roles": { "count": 3, "items": [
                { "id": "mod", "name": "Mods", "moderation": true },
                { "id": "boss", "name": "Boss", "held_back": true, "moderation": true },
                { "id": "fan", "name": "Fans" } ] } },
            "warnings": ["moderation_roles_off"]
        }))
        .unwrap();
        let mut c = default_choices(&p, false, true);
        assert!(build_request(&p, &c, "S", None).carry.is_empty());
        c.carry.extend(["mod", "boss", "fan"].map(String::from));
        // a held-back role never carries; a role that is not a moderation one needs no switch
        assert_eq!(
            build_request(&p, &c, "S", None).carry,
            vec!["mod".to_owned()]
        );
    }

    #[test]
    fn splits_a_rich_line() {
        assert_eq!(
            split_rich("a <0>b</0> c"),
            ("a ".into(), "b".into(), " c".into())
        );
    }
}
