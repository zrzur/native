//! Bots' commands, buttons and forms, ported from the web client's
//! `components/app/interface/channels/text/interactions/`:
//!
//! - `store.ts`, `api.ts`, `errorText.ts`: what this person's interactions
//!   are doing, the bots' private answers, the commands of a server
//!   ([`on_gateway`], [`run_command`], [`use_component`], [`submit_modal`],
//!   [`run_start`], [`error_text`])
//! - `InteractionHeader.tsx`: "<user> used /command" above an answer
//!   ([`interaction_header`])
//! - `EphemeralMessages.tsx`: private answers and progress at the end of
//!   the timeline, as rows of the message list ([`timeline_entries`], [`timeline_row`])
//! - `CommandPicker.tsx`, `commandList.ts`, `builtinCommands.ts`: the list
//!   over the message box while a `/command` is typed ([`command_picker`],
//!   [`run_typed_command`])
//! - `BotStart.tsx`, `botStartParts.tsx`: Start and Restart in a DM with a
//!   bot ([`bot_start_bar`], [`bot_stopped`])
//! - `MessageComponents.tsx`, `MediaBlocks.tsx`: buttons, menus and blocks
//!   under a bot's message (`components.rs`)
//! - `InteractionModal.tsx`, `InteractionModalForm.tsx`: a bot's form
//!   (`modal.rs`)

pub mod builtins;
pub mod command_text;
pub mod components;
pub mod modal;
pub mod picker;
pub mod tickets;

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use gpui::{
    AnyElement, AnyView, App, AppContext, Context, Entity, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window,
    div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use serde_json::{Value, json};
use zrzur_core::models as v0;
use zrzur_core::types::EventV1;
use zrzur_i18n::t;

use super::panels::{self, Docs, Size, Variant, icon, row, z};
use super::{arg, colors, tf};
use crate::state::AppState;

pub use components::message_components;

// ------------------------------------------------------------------ store

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PendingState {
    Pending,
    Deferred,
    Failed,
}

/// One interaction this person started (`PendingInteraction`).
#[derive(Clone, Debug)]
pub struct Pending {
    pub id: String,
    pub channel: String,
    pub application: String,
    /// What to show while waiting, e.g. `/hello`
    pub label: Option<String>,
    pub state: PendingState,
    pub error: Option<String>,
    /// `messageId:customId` of the button or menu that started it
    pub component: Option<String>,
    pub created_ms: i64,
}

/// A bot's form waiting for this person.
#[derive(Clone)]
pub struct OpenModal {
    pub id: String,
    pub channel: String,
    pub modal: v0::Modal,
    pub application: Option<String>,
}

/// `interactionState`: kept for this session only.
#[derive(Default)]
pub struct Interactions {
    pub ephemeral: HashMap<String, Vec<v0::EphemeralMessage>>,
    pub pending: HashMap<String, Pending>,
    pub busy: HashSet<String>,
    pub component_errors: HashMap<String, String>,
    pub modal: Option<OpenModal>,
    /// Commands per server (or `bot:<id>` for a DM), when loaded
    pub commands: HashMap<String, CommandsLoad>,
    /// What started each interaction, for the answer's header
    pub labels: HashMap<String, String>,
    /// States that arrived before the API answered with the id
    early: HashMap<String, v0::InteractionState>,
    /// (0067) answered a moment ago: id and bot, for an activity that comes
    /// as the answer
    answered: HashMap<String, String>,
    /// (0067) a bot's activity that came before the API answered with the id
    launches: HashMap<String, String>,
    /// A bot link's payload waiting for Start, by DM channel
    pub waiting_start: HashMap<String, Option<String>>,
    /// Raised when commands change: a list asked for before is dropped
    generation: u64,
}
impl gpui::Global for Interactions {}

#[derive(Clone)]
pub enum CommandsLoad {
    Loading,
    Failed,
    Ready(v0::ServerCommands),
}

pub fn store(cx: &App) -> Option<&Interactions> {
    cx.try_global::<Interactions>()
}

fn store_mut(cx: &mut App) -> &mut Interactions {
    if !cx.has_global::<Interactions>() {
        cx.set_global(Interactions::default());
    }
    cx.global_mut::<Interactions>()
}

fn changed(cx: &mut App) {
    cx.refresh_windows();
}

/// Unique per click or submit, so retries never run an action twice.
pub fn nonce() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0),
    );
    let a = h.finish();
    let mut h2 = std::collections::hash_map::RandomState::new().build_hasher();
    h2.write_u64(a);
    format!("{:016x}{:016x}", a, h2.finish())
}

/// The language bots answer in (`interactionLocale`).
pub fn locale() -> String {
    zrzur_i18n::locale().code().to_owned()
}

fn finish(id: &str, cx: &mut App) {
    let s = store_mut(cx);
    if let Some(p) = s.pending.remove(id) {
        if let Some(k) = p.component {
            s.busy.remove(&k);
        }
        s.answered.insert(id.to_owned(), p.application);
        forget_soon(id, cx);
    }
    changed(cx);
}

/// (0067) what was kept of an interaction for its activity goes after 10 s
fn forget_soon(id: &str, cx: &mut App) {
    let id = id.to_owned();
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        cx.background_executor()
            .timer(Duration::from_secs(10))
            .await;
        cx.update(|cx| {
            if cx.has_global::<Interactions>() {
                let s = store_mut(cx);
                s.answered.remove(&id);
                s.launches.remove(&id);
            }
        });
    })
    .detach();
}

/// (0067) A bot answered with its activity: the start card, if this person
/// pressed something of that bot here just now. Nothing opens otherwise.
fn on_launch(id: &str, app: &str, state: &Entity<AppState>, cx: &mut App) {
    let s = store_mut(cx);
    let of = s
        .pending
        .get(id)
        .map(|p| p.application.clone())
        .or_else(|| s.answered.get(id).cloned());
    match of {
        Some(of) if of == app => {
            finish(id, cx);
            store_mut(cx).answered.remove(id);
            crate::ui::room_apps::launch(state, app, cx);
        }
        Some(_) => log::warn!("an activity of another bot came as an answer: left out"),
        None => {
            s.launches.insert(id.to_owned(), app.to_owned());
            forget_soon(id, cx);
        }
    }
}

/// Development builds: a pressed button whose bot answers with its activity
#[cfg(debug_assertions)]
pub fn dev_launch(state: &Entity<AppState>, app: &str, mine: bool, cx: &mut App) {
    let id = nonce();
    if mine {
        let p = Pending {
            id: id.clone(),
            channel: String::new(),
            application: app.to_owned(),
            label: None,
            state: PendingState::Pending,
            error: None,
            component: None,
            created_ms: 0,
        };
        store_mut(cx).pending.insert(id.clone(), p);
    }
    on_gateway(
        &EventV1::InteractionLaunchActivity {
            interaction_id: id,
            channel_id: String::new(),
            app_id: app.to_owned(),
        },
        state.clone(),
        cx,
    );
}

fn fail(id: &str, error: String, cx: &mut App) {
    let s = store_mut(cx);
    let key = s.pending.get(id).and_then(|p| p.component.clone());
    if let Some(k) = &key {
        s.busy.remove(k);
        s.component_errors.insert(k.clone(), error.clone());
    }
    if let Some(p) = s.pending.get_mut(id) {
        p.state = PendingState::Failed;
        p.error = Some(error.clone());
    }
    changed(cx);
    // the message stays a little while so it can be read
    let id = id.to_owned();
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        cx.background_executor().timer(Duration::from_secs(8)).await;
        let _ = cx.update(|cx| {
            let s = store_mut(cx);
            if s.pending
                .get(&id)
                .is_some_and(|p| p.state == PendingState::Failed)
            {
                s.pending.remove(&id);
            }
            if let Some(k) = key
                && s.component_errors.get(&k) == Some(&error)
            {
                s.component_errors.remove(&k);
            }
            changed(cx);
        });
    })
    .detach();
}

/// A private answer lives as long as its interaction token: 15 minutes from
/// its id (`EPHEMERAL_LIFETIME_MS`); `None` for an id that is no ULID.
pub fn ephemeral_expiry_ms(id: &str) -> Option<i64> {
    let at = crate::ui::time::ulid_ms(id);
    (at > 0).then_some(at + 15 * 60 * 1000)
}

/// Signed out or another account opened: nothing of this one's commands,
/// answers or forms stays (`forgetStoredEphemeral`, the store's reset).
pub fn forget_account(cx: &mut App) {
    crate::ui::menus::shared::apps::forget();
    picker::forget(cx);
    components::forget(cx);
    if cx.has_global::<Interactions>() {
        // a list the last account asked for is dropped when it comes
        let generation = store_mut(cx).generation + 1;
        cx.set_global(Interactions {
            generation,
            ..Default::default()
        });
        changed(cx);
    }
}

fn add_ephemeral(m: v0::EphemeralMessage, cx: &mut App) {
    // an expired one is not shown; one that is gets dropped when it expires
    let now = chrono::Utc::now().timestamp_millis();
    let expiry = ephemeral_expiry_ms(&m.id).unwrap_or(now + 15 * 60 * 1000);
    if expiry <= now {
        return;
    }
    let (ch, id) = (m.channel_id.clone(), m.id.clone());
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        cx.background_executor()
            .timer(Duration::from_millis((expiry - now) as u64))
            .await;
        cx.update(|cx| dismiss_ephemeral(&ch, &id, cx));
    })
    .detach();
    let list = store_mut(cx)
        .ephemeral
        .entry(m.channel_id.clone())
        .or_default();
    match list.iter_mut().find(|x| x.id == m.id) {
        Some(x) => *x = m,
        None => list.push(m),
    }
    changed(cx);
}

/// "Dismiss message" on a private answer.
pub fn dismiss_ephemeral(channel: &str, id: &str, cx: &mut App) {
    if let Some(list) = store_mut(cx).ephemeral.get_mut(channel) {
        list.retain(|m| m.id != id);
    }
    changed(cx);
}

fn on_state(id: &str, state: v0::InteractionState, cx: &mut App) {
    if !store_mut(cx).pending.contains_key(id) {
        store_mut(cx).early.insert(id.to_owned(), state);
        // (B8) a state for an interaction never seen here is kept 10 s only
        let id = id.to_owned();
        cx.spawn(async move |cx: &mut gpui::AsyncApp| {
            cx.background_executor()
                .timer(Duration::from_secs(10))
                .await;
            cx.update(|cx| {
                if cx.has_global::<Interactions>() {
                    store_mut(cx).early.remove(&id);
                }
            });
        })
        .detach();
        return;
    }
    match state {
        v0::InteractionState::Deferred => {
            // "thinking…" until the answer arrives; a button stops waiting
            let s = store_mut(cx);
            if let Some(p) = s.pending.get_mut(id) {
                p.state = PendingState::Deferred;
                if let Some(k) = p.component.clone() {
                    s.busy.remove(&k);
                }
            }
            changed(cx);
        }
        v0::InteractionState::Failed => fail(id, "Timeout".into(), cx),
        _ => finish(id, cx),
    }
}

/// A bot that comes or goes brings or takes its commands; no event says so
/// (somebody not known yet may be one).
fn bot_moved(server: &str, user: &str, state: &Entity<AppState>, cx: &mut App) {
    if state
        .read(cx)
        .store
        .users
        .get(user)
        .is_none_or(|u| u.bot.is_some())
        && store(cx).is_some_and(|s| !s.commands.is_empty())
    {
        let s = store_mut(cx);
        s.commands.retain(|key, _| !key_of_server(key, server));
        s.generation += 1;
        changed(cx);
    }
}

/// The gateway's interaction events (`onEvent`). Hooked additively in
/// `state.rs` `on_gateway`, before the store applies the event
/// (`crate::ui::interactions::on_gateway(&e, cx.entity(), cx);`).
pub fn on_gateway(e: &EventV1, state: Entity<AppState>, cx: &mut App) {
    match e {
        EventV1::InteractionStateUpdate { id, state, .. } => on_state(id, state.clone(), cx),
        EventV1::EphemeralMessageCreate { message }
        | EventV1::EphemeralMessageUpdate { message } => add_ephemeral(message.clone(), cx),
        EventV1::EphemeralMessageDelete { id, channel_id } => dismiss_ephemeral(channel_id, id, cx),
        EventV1::InteractionModal {
            id,
            channel_id,
            modal,
        } => {
            let s = store_mut(cx);
            let application = s.pending.get(id).map(|p| p.application.clone());
            s.modal = Some(OpenModal {
                id: id.clone(),
                channel: channel_id.clone(),
                modal: modal.clone(),
                application,
            });
            changed(cx);
            // after the state's own update: the form reads it
            cx.defer(move |cx| modal::open_pending(&state, cx));
        }
        EventV1::InteractionLaunchActivity {
            interaction_id,
            app_id,
            ..
        } => on_launch(interaction_id, app_id, &state, cx),
        EventV1::InteractionAutocompleteResult { id, choices } => {
            picker::on_autocomplete(id, choices, cx)
        }
        EventV1::ApplicationCommandsUpdate { server_id, .. } => {
            crate::ui::menus::shared::apps::forget();
            // loaded again the next time they are needed, in every channel;
            // a bot's global commands may have changed, so the DM lists too;
            // answers still on their way are dropped (`generations`)
            let s = store_mut(cx);
            s.commands
                .retain(|key, _| !key_of_server(key, server_id) && !key.starts_with("bot:"));
            s.generation += 1;
            changed(cx);
        }
        EventV1::ServerMemberJoin { id, member, .. } => bot_moved(id, &member.id.user, &state, cx),
        EventV1::ServerMemberLeave { id, user, .. } => bot_moved(id, user, &state, cx),
        _ => {}
    }
}

/// `start`: sends an interaction, tracks it until the bot answers or the
/// time is up. `label` shows in the timeline (commands); `component` marks
/// the button or menu busy.
fn start(
    state: &Entity<AppState>,
    body: Value,
    label: Option<String>,
    component: Option<String>,
    sent: Option<Sent>,
    cx: &mut App,
) {
    let Some(api) = panels::api(state, cx) else {
        if let Some(done) = sent {
            done(Err(Some("Unknown".into())), cx);
        }
        return;
    };
    let channel = body["channel_id"].as_str().unwrap_or_default().to_owned();
    let application = body["application_id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    if let Some(k) = &component {
        let s = store_mut(cx);
        s.busy.insert(k.clone());
        s.component_errors.remove(k);
        changed(cx);
    }
    let st = state.clone();
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let result = panels::call(async move { api.send_interaction(&body).await }).await;
        let _ = cx.update(|cx| {
            let now = chrono::Utc::now().timestamp_millis();
            if let Some(done) = sent {
                done(result.as_ref().map(|_| ()).map_err(|e| e.kind.clone()), cx);
            }
            match result {
                Ok(accepted) => {
                    let id = accepted["_id"].as_str().unwrap_or_default().to_owned();
                    let app = accepted["application_id"]
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or(application);
                    let s = store_mut(cx);
                    if let Some(m) = s
                        .modal
                        .as_mut()
                        .filter(|m| m.id == id && m.application.is_none())
                    {
                        m.application = Some(app.clone());
                    }
                    if s.pending.contains_key(&id) {
                        return;
                    }
                    // (B8) no id: nothing will finish it, so the button is free again
                    if id.is_empty() {
                        if let Some(k) = &component {
                            s.busy.remove(k);
                        }
                        changed(cx);
                        return;
                    }
                    s.pending.insert(
                        id.clone(),
                        Pending {
                            id: id.clone(),
                            channel,
                            application: app,
                            label: label.clone(),
                            state: PendingState::Pending,
                            error: None,
                            component,
                            created_ms: now,
                        },
                    );
                    if let Some(l) = label {
                        s.labels.insert(id.clone(), l);
                    }
                    let ms = |k: &str| {
                        accepted[k]
                            .as_str()
                            .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
                            .map(|t| t.timestamp_millis())
                            .unwrap_or(now)
                    };
                    let respond = (ms("respond_by") - now + 2000).max(2000) as u64;
                    let expires = (ms("expires_at") - now).max(2000) as u64;
                    let early = s.early.remove(&id);
                    changed(cx);
                    let (i1, i2) = (id.clone(), id.clone());
                    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
                        cx.background_executor()
                            .timer(Duration::from_millis(respond))
                            .await;
                        let _ = cx.update(|cx| {
                            if store(cx)
                                .and_then(|s| s.pending.get(&i1))
                                .is_some_and(|p| p.state == PendingState::Pending)
                            {
                                fail(&i1, "Timeout".into(), cx);
                            }
                        });
                    })
                    .detach();
                    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
                        cx.background_executor()
                            .timer(Duration::from_millis(expires))
                            .await;
                        let _ = cx.update(|cx| {
                            if store(cx)
                                .and_then(|s| s.pending.get(&i2))
                                .is_some_and(|p| p.state == PendingState::Deferred)
                            {
                                fail(&i2, "Timeout".into(), cx);
                            }
                        });
                    })
                    .detach();
                    if let Some(st) = early {
                        on_state(&id, st, cx);
                    }
                    if let Some(app) = store_mut(cx).launches.remove(&id) {
                        on_launch(&id, &app, &st, cx);
                    }
                }
                Err(e) => {
                    if let Some(k) = &component {
                        store_mut(cx).busy.remove(k);
                    }
                    // shown where the answer would have appeared
                    let id = format!("local-{}", nonce());
                    store_mut(cx).pending.insert(
                        id.clone(),
                        Pending {
                            id: id.clone(),
                            channel,
                            application,
                            label,
                            state: PendingState::Pending,
                            error: None,
                            component,
                            created_ms: now,
                        },
                    );
                    fail(&id, e.kind.clone().unwrap_or_else(|| "Unknown".into()), cx);
                }
            }
        });
    })
    .detach();
}

/// What `start` tells its caller: sent, or the error's kind.
pub type Sent = Box<dyn FnOnce(Result<(), Option<String>>, &mut App)>;

/// `runCommand`.
pub fn run_command(
    state: &Entity<AppState>,
    channel: &str,
    command: &v0::ApplicationCommand,
    options: Vec<Value>,
    target: Option<String>,
    cx: &mut App,
) {
    run_command_with(state, channel, command, options, target, None, cx)
}

/// `runCommand` from the command bar: `sent` hears whether the bot got it.
pub fn run_command_then(
    state: &Entity<AppState>,
    channel: &str,
    command: &v0::ApplicationCommand,
    options: Vec<Value>,
    sent: Sent,
    cx: &mut App,
) {
    run_command_with(state, channel, command, options, None, Some(sent), cx)
}

fn run_command_with(
    state: &Entity<AppState>,
    channel: &str,
    command: &v0::ApplicationCommand,
    options: Vec<Value>,
    target: Option<String>,
    sent: Option<Sent>,
    cx: &mut App,
) {
    let chat_input = matches!(command.kind, v0::ApplicationCommandType::ChatInput);
    let label = if chat_input {
        format!("/{}", command.name)
    } else {
        command.name.clone()
    };
    start(
        state,
        json!({
            "type": "Command",
            "application_id": command.application_id,
            "channel_id": channel,
            "command_id": command.id,
            "command_version": command.version,
            "options": options,
            "target_id": target,
            "nonce": nonce(),
            "locale": locale(),
        }),
        Some(label),
        None,
        sent,
        cx,
    );
}

/// `useComponent`: a button or menu under a bot's message.
pub fn use_component(
    state: &Entity<AppState>,
    channel: &str,
    message: &str,
    custom_id: &str,
    values: Option<Vec<String>>,
    cx: &mut App,
) {
    let key = format!("{message}:{custom_id}");
    // double clicks while the first one is on its way do nothing
    if store(cx).is_some_and(|s| s.busy.contains(&key)) {
        return;
    }
    start(
        state,
        json!({
            "type": "Component",
            "channel_id": channel,
            "message_id": message,
            "custom_id": custom_id,
            "values": values,
            "nonce": nonce(),
            "locale": locale(),
        }),
        None,
        Some(key),
        None,
        cx,
    );
}

/// `submitModal`.
pub fn submit_modal(
    state: &Entity<AppState>,
    parent: &str,
    channel: &str,
    custom_id: &str,
    fields: Vec<Value>,
    sent: Option<Sent>,
    cx: &mut App,
) {
    start(
        state,
        json!({
            "type": "ModalSubmit",
            "channel_id": channel,
            "parent_id": parent,
            "custom_id": custom_id,
            "fields": fields,
            "nonce": nonce(),
            "locale": locale(),
        }),
        None,
        None,
        sent,
        cx,
    );
}

/// `runStart`: Start in a DM with a bot, with the bot link's payload.
pub fn run_start(
    state: &Entity<AppState>,
    channel: &str,
    bot: &str,
    payload: Option<String>,
    cx: &mut App,
) {
    let key = format!("start:{channel}");
    if store(cx).is_some_and(|s| s.busy.contains(&key)) {
        return;
    }
    let ch = channel.to_owned();
    // `markStarted` once the bot has it: on failure Start stays to try again
    let sent: Sent = Box::new(move |r, cx| {
        if r.is_ok() {
            store_mut(cx).waiting_start.remove(&ch);
            changed(cx);
        }
    });
    start(
        state,
        json!({
            "type": "Start",
            "application_id": bot,
            "channel_id": channel,
            "payload": payload,
            "nonce": nonce(),
            "locale": locale(),
        }),
        None,
        Some(key),
        Some(sent),
        cx,
    );
}

/// Plain words for why an interaction failed (`useInteractionErrorText`).
pub fn error_text(error: Option<&str>) -> String {
    t(match error {
        Some("Timeout") => "The bot did not respond in time.",
        Some("ApplicationOffline") => "The bot is offline right now.",
        Some("ApplicationNotInstalled") => "This bot is not available in this channel.",
        Some("UnknownCommand") => "This command no longer exists.",
        Some("MissingPermission") => "You are not allowed to do this.",
        Some("Unknown") => "Couldn't reach the bot. Try again.",
        Some("FailedValidation") => "Some of the values are not valid.",
        Some("InteractionExpired") => "This has expired.",
        Some("TooManyRequests") => "Slow down a little and try again.",
        _ => "Something went wrong.",
    })
    .into_owned()
}

// --------------------------------------------------------------- commands

/// Where a channel's commands come from (`commandsKey`): its server, asked
/// for this channel so the server's channel rules apply (`<server>#<channel>`,
/// a thread follows its channel), or the bot of a DM (`bot:<id>`). A list is
/// never shared between channels: a command the server turned off in one
/// channel must not show there because another channel loaded first.
pub fn commands_key(s: &AppState, channel: &str) -> Option<String> {
    match s.store.channels.get(channel)? {
        v0::Channel::TextChannel {
            id, server, parent, ..
        } => Some(format!("{server}#{}", parent.as_deref().unwrap_or(id))),
        v0::Channel::DirectMessage { recipients, .. } => {
            let me = s.store.me().map(|u| u.id.clone())?;
            let other = recipients.iter().find(|r| **r != me)?;
            s.store
                .users
                .get(other)
                .filter(|u| u.bot.is_some())
                .map(|_| format!("bot:{other}"))
        }
        _ => None,
    }
}

/// What a key from [`commands_key`] asks for: a DM bot, or a server and the
/// channel whose rules apply.
fn command_source(key: &str) -> (Option<&str>, &str, Option<&str>) {
    if let Some(bot) = key.strip_prefix("bot:") {
        return (Some(bot), "", None);
    }
    match key.split_once('#') {
        Some((server, channel)) => (None, server, Some(channel)),
        None => (None, key, None),
    }
}

/// Whether a loaded list belongs to `server` (any of its channels).
fn key_of_server(key: &str, server: &str) -> bool {
    key == server
        || key
            .strip_prefix(server)
            .is_some_and(|rest| rest.starts_with('#'))
}

/// Loads the commands for `channel` once (`loadCommands`).
pub fn load_commands(state: &Entity<AppState>, channel: &str, cx: &mut App) {
    let Some(key) = commands_key(state.read(cx), channel) else {
        return;
    };
    // a failed list is asked for again when the text changes (the picker
    // drops it), not on every drawing
    if store(cx).is_some_and(|s| s.commands.contains_key(&key)) {
        return;
    }
    let Some(api) = panels::api(state, cx) else {
        return;
    };
    store_mut(cx)
        .commands
        .insert(key.clone(), CommandsLoad::Loading);
    // (lane core) a bot's commands, else the server's for this channel
    let (dm, sv, ch) = command_source(&key);
    let (dm, sv, ch) = (dm.map(str::to_owned), sv.to_owned(), ch.map(str::to_owned));
    let generation = store_mut(cx).generation;
    // the bot of a DM, for its picture and name in the bar
    let dm_app = dm
        .as_deref()
        .and_then(|bot| state.read(cx).store.users.get(bot))
        .map(|u| v0::CommandApplication {
            id: u.id.clone(),
            username: u.username.clone(),
            display_name: u.display_name.clone(),
            avatar: u.avatar.clone(),
        });
    // (0067) with the commands that open an activity, where the host has them
    let entries = crate::ui::room_apps::offered(state.read(cx));
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        // a DM bot answers with its commands alone (`GET /bots/:id/commands`
        // is an array); before 27.0.1 it was read as a server's list and
        // failed, so commands never showed in a DM with a bot
        let result = panels::call(async move {
            let list = if entries {
                api.commands_with_entries(dm.as_deref(), &sv, ch.as_deref())
                    .await?
            } else {
                api.commands_for(dm.as_deref(), &sv, ch.as_deref()).await?
            };
            Ok((list, dm.is_some()))
        })
        .await
        .map(|(list, in_dm)| {
            #[cfg(debug_assertions)]
            let list = crate::ui::room_apps::dev::with_entry(list);
            // one of a type this version does not know is left out
            let list = zrzur_core::routes_room_apps::read_commands(list);
            if in_dm {
                v0::ServerCommands {
                    applications: dm_app.into_iter().collect(),
                    commands: command_text::dm_commands(list.commands),
                }
            } else {
                list
            }
        });
        let _ = cx.update(|cx| {
            if store_mut(cx).generation != generation {
                store_mut(cx).commands.remove(&key);
                changed(cx);
                return;
            }
            store_mut(cx).commands.insert(
                key,
                match result {
                    Ok(c) => CommandsLoad::Ready(c),
                    Err(_) => CommandsLoad::Failed,
                },
            );
            changed(cx);
        });
    })
    .detach();
}

thread_local! {
    /// (G-036) a command mention that was clicked (commands.tsx
    /// `requestedCommand`): its id and the sub-command words after its name
    static REQUESTED: std::cell::RefCell<Option<Request>> = const { std::cell::RefCell::new(None) };
}

struct Request {
    id: String,
    path: Vec<String>,
    at: std::time::Instant,
    /// the chat that takes it: the first one drawn after the click
    channel: Option<String>,
}

/// A command mention in a message was clicked: the open chat starts it.
/// `name` is the mention's words, `ayah show` for a sub-command.
pub fn request_command(id: &str, name: &str) {
    let path = name.split_whitespace().skip(1).map(str::to_owned).collect();
    REQUESTED.with(|r| {
        *r.borrow_mut() = Some(Request {
            id: id.to_owned(),
            path,
            at: std::time::Instant::now(),
            channel: None,
        })
    });
}

/// Whether a clicked command waits for the chat of `channel`. It is that
/// chat's from its first drawing on, and forgotten after ten seconds, so it
/// never fills in another chat's message box later.
pub fn has_request(channel: &str) -> bool {
    REQUESTED.with(|r| {
        let mut r = r.borrow_mut();
        if r.as_ref()
            .is_some_and(|q| q.at.elapsed() > Duration::from_secs(10))
        {
            *r = None;
        }
        r.as_mut()
            .is_some_and(|q| q.channel.get_or_insert_with(|| channel.to_owned()) == channel)
    })
}

/// The clicked command: its id and sub-command path (`pick(command, path)`).
pub(crate) fn take_request(channel: &str) -> Option<(String, Vec<String>)> {
    if !has_request(channel) {
        return None;
    }
    REQUESTED
        .with(|r| r.borrow_mut().take())
        .map(|q| (q.id, q.path))
}

// ------------------------------------------------------------ header

/// `InteractionHeader`: "<user> used /command" (or "started the bot")
/// above a bot's answer. For a stored message, pass its `interaction`.
pub fn interaction_header(
    state: &Entity<AppState>,
    user: &str,
    name: &str,
    server: Option<&str>,
    started: bool,
    cx: &App,
) -> AnyElement {
    let s = state.read(cx);
    let p = colors(cx);
    // (C3) someone this app has not met yet: asked for (`users.fetch`)
    if !user.is_empty() && !s.store.users.contains_key(user) {
        crate::ui::people::want(user);
    }
    let who = crate::ui::people::name_in(&s.store, user, server);
    let picture = crate::ui::avatar::user_avatar(s, user, server);
    // an Apps command (on a person or a message) has no slash on the web;
    // a typed one does. LRMs: "/help" reads as typed inside Arabic
    let bare = name.trim_start_matches('/');
    let apps_command = store(cx).is_some_and(|st| {
        let mut found = st
            .commands
            .values()
            .filter_map(|l| match l {
                CommandsLoad::Ready(l) => Some(
                    l.commands
                        .iter()
                        .filter(|c| c.name == bare)
                        .collect::<Vec<_>>(),
                ),
                _ => None,
            })
            .flatten()
            .peekable();
        found.peek().is_some()
            && found.all(|c| !matches!(c.kind, v0::ApplicationCommandType::ChatInput))
    });
    let command = if apps_command {
        format!("\u{200E}{bare}\u{200E}")
    } else {
        format!("\u{200E}/{bare}\u{200E}")
    };
    let words: AnyElement = if started {
        div()
            .child(t("started the bot").into_owned())
            .into_any_element()
    } else {
        // "used <0>{0}</0>": the command in its own left-to-right box
        let template = zrzur_i18n::t("used <0>{0}</0>").into_owned();
        // the formatter may have emptied {0}: cut at the tags themselves
        let before = template.split("<0>").next().unwrap_or("").to_owned();
        let after = if template.contains("</0>") {
            template.rsplit("</0>").next().unwrap_or("").to_owned()
        } else {
            String::new()
        };
        let (before, after) = (before.as_str(), after.as_str());
        row()
            .gap(px(4.))
            .when(!before.trim().is_empty(), |d| {
                d.child(before.trim().to_owned())
            })
            .child(
                div()
                    .text_color(z::link())
                    .font_weight(FontWeight::MEDIUM)
                    .child(format!("\u{2066}{command}\u{2069}")),
            )
            .when(!after.trim().is_empty(), |d| {
                d.child(after.trim().to_owned())
            })
            .into_any_element()
    };
    // `Base::before`: the elbow from the avatar column up to the line
    // (margin-inline 30/2, 22 x 12, start and top border 2, start-top
    // radius 4), so the line starts over the message's words, not over its
    // avatar; mirrored in Arabic
    let rtl = panels::rtl();
    let elbow = div()
        .flex_none()
        .self_end()
        .w(px(22.))
        .h(px(12.))
        .when(!rtl, |d| {
            d.ml(px(30.)).mr(px(2.)).border_l(px(2.)).rounded_tl(px(4.))
        })
        .when(rtl, |d| {
            d.mr(px(30.)).ml(px(2.)).border_r(px(2.)).rounded_tr(px(4.))
        })
        .border_t(px(2.))
        .border_color(z::border_strong());
    row()
        .items_center()
        .gap(px(4.))
        .mb(px(2.))
        .text_size(px(13.))
        .text_color(z::fg_secondary())
        .child(elbow)
        .child(crate::ui::avatar::avatar(picture, 16., &p, None))
        .child({
            // (C3) `floatingUserMenus`: the profile card on a click, the
            // person's menu on a right click
            let (st, uid, sv) = (state.clone(), user.to_owned(), server.map(str::to_owned));
            let (st2, uid2, sv2) = (st.clone(), uid.clone(), sv.clone());
            div()
                .id(SharedString::from(format!("ix-who-{user}-{name}")))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(z::fg_primary())
                .cursor_pointer()
                .hover(|d| d.underline())
                .on_click(move |ev, window, cx| {
                    cx.stop_propagation();
                    crate::ui::profile::open_card(window, cx, &st, &uid, sv.clone(), ev.position());
                })
                .on_mouse_down(gpui::MouseButton::Right, move |ev, window, cx| {
                    cx.stop_propagation();
                    crate::ui::menus::open_user_menu(
                        &st2,
                        crate::ui::menus::UserMenuTarget {
                            user: uid2.clone(),
                            server: sv2.clone(),
                            ..Default::default()
                        },
                        ev.position,
                        window,
                        cx,
                    );
                })
                .child(who)
        })
        .child(words)
        .into_any_element()
}

/// The header for a stored bot message, from `message.interaction`.
pub fn message_header(
    state: &Entity<AppState>,
    message: &v0::Message,
    server: Option<&str>,
    cx: &App,
) -> Option<AnyElement> {
    let i = message.interaction.as_ref()?;
    let started = matches!(i.kind, v0::InteractionType::Start);
    // a Start has no command: "started the bot" (before 27.0.1 it was never
    // shown, the missing name ended the header)
    let name = i
        .name
        .clone()
        .or_else(|| store(cx).and_then(|s| s.labels.get(&i.id).cloned()));
    let name = if started {
        name.unwrap_or_default()
    } else {
        name?
    };
    Some(interaction_header(
        state, &i.user, &name, server, started, cx,
    ))
}

// ------------------------------------------------------------- ephemeral

/// An ephemeral answer's embed as a message's text embed; its uploaded
/// media are ids the client cannot fetch, the links are kept.
fn sendable_embed(e: &v0::SendableEmbed) -> v0::Embed {
    v0::Embed::Text(v0::Text {
        icon_url: e.icon_url.clone(),
        url: e.url.clone(),
        title: e.title.clone(),
        description: e.description.clone(),
        media: None,
        colour: e.colour.clone(),
        author: e.author.clone(),
        fields: e.fields.clone(),
        thumbnail: None,
        footer: e.footer.clone(),
        timestamp: e.timestamp.clone(),
        image_url: e.image_url.clone(),
        thumbnail_url: e.thumbnail_url.clone(),
        // the progress bar, once the models know it
        ..Default::default()
    })
}

/// What sits at the end of `channel`'s timeline (`EphemeralMessages`
/// `entries`): this person's commands in progress and the bots' private
/// answers, oldest first, each with a key for its row (`ix-p:` / `ix-e:`)
/// and a signature that changes when what it shows does.
pub fn timeline_entries(channel: &str, cx: &App) -> Vec<(String, u64)> {
    use std::hash::{Hash, Hasher};
    let Some(st) = store(cx) else { return vec![] };
    let mut out: Vec<(i64, String, u64)> = st
        .pending
        .values()
        .filter(|e| {
            e.channel == channel
                // commands show their progress; buttons and menus only
                // "thinking" (their own wait and failures show at the button)
                && (e.label.is_some()
                    || (e.state == PendingState::Failed && e.component.is_none())
                    || e.state == PendingState::Deferred)
        })
        .map(|e| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (e.state as u8, &e.error, &e.label).hash(&mut h);
            (e.created_ms, format!("ix-p:{}", e.id), h.finish())
        })
        .collect();
    for m in st.ephemeral.get(channel).into_iter().flatten() {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (
            &m.content,
            &m.edited,
            m.embeds.len(),
            m.components.len(),
            st.labels.get(&m.interaction_id),
        )
            .hash(&mut h);
        format!("{:?}", m.components).hash(&mut h);
        out.push((
            crate::ui::time::ulid_ms(&m.id),
            format!("ix-e:{}", m.id),
            h.finish(),
        ));
    }
    out.sort_by_key(|(at, _, _)| *at);
    out.into_iter().map(|(_, k, h)| (k, h)).collect()
}

/// One row of [`timeline_entries`], drawn as a bot's message: a command on
/// its way ("Sending command…", "<bot> is thinking…", or why it failed), or
/// a private answer marked as such (`OnlyYou`: a light accent tint, a strip
/// at its start, "Only you can see this · Dismiss message").
pub fn timeline_row(
    state: &Entity<AppState>,
    channel: &str,
    key: &str,
    docs: &mut Docs,
    cx: &App,
) -> Option<AnyElement> {
    let st = store(cx)?;
    let s = state.read(cx);
    let p = colors(cx);
    let server = match s.store.channels.get(channel) {
        Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
        _ => None,
    };
    let me = s.store.me().map(|u| u.id.clone()).unwrap_or_default();
    let tok = crate::ui::frame::tok::current();
    // `BotMessage`: picture 36, name, BotLabel, time, "(edited)"
    let bot_message = |bot: &str,
                       at: Option<String>,
                       edited: bool,
                       header: Option<AnyElement>,
                       body: AnyElement| {
        let name = crate::ui::people::name_in(&s.store, bot, server.as_deref());
        let picture = crate::ui::avatar::user_avatar(s, bot, server.as_deref());
        let u = s.store.users.get(bot);
        v_flex().px(px(16.)).py(px(4.)).children(header).child(
            row()
                .gap(px(12.))
                .items_start()
                .child(
                    div()
                        .flex_none()
                        .child(crate::ui::avatar::avatar(picture, 36., &p, None)),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            row()
                                .gap(px(8.))
                                .items_center()
                                .child(
                                    div()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_size(px(16.))
                                        .text_color(z::fg_primary())
                                        .child(name),
                                )
                                .child(crate::ui::profile::bot_label(
                                    u.is_some_and(|u| u.official_bot),
                                    u.and_then(|u| u.bot.as_ref()).is_some_and(|b| b.verified),
                                    bot,
                                ))
                                .child(
                                    row()
                                        .gap(px(4.))
                                        .text_size(px(12.))
                                        .text_color(z::fg_muted())
                                        .children(at)
                                        .when(edited, |d| d.child(t("(edited)").into_owned())),
                                ),
                        )
                        .child(body),
                ),
        )
    };
    if let Some(id) = key.strip_prefix("ix-p:") {
        let e = st.pending.get(id)?;
        let header = e
            .label
            .as_ref()
            .map(|l| interaction_header(state, &me, l, server.as_deref(), false, cx));
        let body = match e.state {
            PendingState::Failed => row()
                .items_center()
                .gap(px(6.))
                .text_color(z::danger())
                .child(icon("warning-circle", 16., z::danger()))
                .child(error_text(e.error.as_deref()))
                .into_any_element(),
            PendingState::Deferred => {
                let name = s
                    .store
                    .users
                    .get(&e.application)
                    .map(|u| crate::ui::people::name_in(&s.store, &u.id, server.as_deref()))
                    .unwrap_or_else(|| t("The bot").into_owned());
                // `Thinking` with its `Dots` (zThinking, lane motion)
                crate::ui::kit::hrow()
                    .items_center()
                    .gap(px(8.))
                    .italic()
                    .text_color(z::fg_muted())
                    .child(crate::ui::kit::presence::thinking_dots(
                        SharedString::from(format!("thinking:{}", e.application)),
                        z::fg_muted(),
                    ))
                    .child(crate::ui::dir_text::says_line(tf(
                        "{name} is thinking…",
                        &[arg(name)],
                    )))
                    .into_any_element()
            }
            PendingState::Pending => div()
                .italic()
                .text_color(z::fg_muted())
                .child(t("Sending command…").into_owned())
                .into_any_element(),
        };
        let at = crate::ui::chat::calendar_ms(e.created_ms);
        return Some(bot_message(&e.application, at, false, header, body).into_any_element());
    }
    let id = key.strip_prefix("ix-e:")?;
    let m = st.ephemeral.get(channel)?.iter().find(|m| m.id == id)?;
    let header = st
        .labels
        .get(&m.interaction_id)
        .map(|l| interaction_header(state, &me, l, server.as_deref(), false, cx));
    let mut body = v_flex().gap(px(4.));
    // (Maher 2026-12-18) the answer's direction: the interface's
    let list: Vec<v0::Embed> = m.embeds.iter().map(sendable_embed).collect();
    let msg_rtl = crate::ui::embeds::message_rtl(panels::rtl());
    if let Some(content) = m.content.as_ref().filter(|c| !c.is_empty()) {
        let doc = docs.get(&m.id, content);
        let ctx = crate::ui::markdown::Ctx {
            store: &s.store,
            server: server.as_deref(),
            p: &p,
            key: &m.id,
        };
        body = body.child(crate::ui::markdown::with_start_side(msg_rtl, || {
            crate::ui::markdown::with_block_dir(msg_rtl, || crate::ui::markdown::render(&ctx, doc))
        }));
    }
    // a bot's answer is often an embed, drawn as a message's
    if !m.embeds.is_empty() {
        // pictures open in the chat's viewer, as in any message
        let on_view: crate::ui::embeds::OnView =
            components::viewer().unwrap_or_else(|| std::rc::Rc::new(|_, _, _| {}));
        let on_menu: crate::ui::embeds::OnMenu = std::rc::Rc::new(|_, _, _, _| {});
        let ectx = crate::ui::embeds::EmbedCtx {
            s,
            channel,
            key: &m.id,
            server: server.as_deref(),
            p: &p,
            on_view,
            on_menu,
            state: state.clone(),
            held: crate::ui::embeds::held_set(cx),
            can_remove: false,
            app: cx,
            rtl: msg_rtl,
            room: crate::ui::embeds::chat_room(),
        };
        body = body.child(
            v_flex()
                .gap(px(4.))
                .mt(px(2.))
                .children(crate::ui::embeds::message_embeds(&ectx, Some(&list))),
        );
    }
    if !m.components.is_empty() {
        body = body.child(
            v_flex()
                .gap(px(8.))
                .mt(px(4.))
                .children(components::with_dir(msg_rtl, || {
                    components::blocks(state, channel, &m.id, &m.components, server.as_deref(), cx)
                })),
        );
    }
    // `Private`: accent 55 % into the text colour, the eye, then Dismiss
    let ink = gpui::Hsla {
        h: tok.accent.h,
        s: tok.accent.s * 0.55 + tok.fg_primary.s * 0.45,
        l: tok.accent.l * 0.55 + tok.fg_primary.l * 0.45,
        a: 1.,
    };
    let (ch, mid) = (channel.to_owned(), m.id.clone());
    body = body.child(
        row()
            .items_center()
            .gap(px(4.))
            .mt(px(2.))
            .text_size(px(12.))
            .text_color(ink)
            .child(icon("eye", 14., ink))
            .child(t("Only you can see this").into_owned())
            .child("·")
            .child(
                div()
                    .id(SharedString::from(format!("dismiss-{}", m.id)))
                    .text_color(z::link())
                    .cursor_pointer()
                    .hover(|s| s.underline())
                    .on_click(move |_, _, cx| dismiss_ephemeral(&ch, &mid, cx))
                    .child(t("Dismiss message").into_owned()),
            ),
    );
    let at = Some(crate::ui::chat::calendar_time(&m.id));
    let rtl = panels::rtl();
    Some(
        div()
            .my(px(2.))
            .bg(tok.accent.opacity(0.07))
            .border_color(tok.accent)
            .when(!rtl, |d| {
                d.border_l(px(3.)).rounded_tr(px(8.)).rounded_br(px(8.))
            })
            .when(rtl, |d| {
                d.border_r(px(3.)).rounded_tl(px(8.)).rounded_bl(px(8.))
            })
            .child(bot_message(
                &m.author,
                at,
                m.edited.is_some(),
                header,
                body.into_any_element(),
            ))
            .into_any_element(),
    )
}
// ------------------------------------------------------------- bot start

/// The bot of a DM, if the other person is one (`dmBot`).
pub fn dm_bot(s: &AppState, channel: &str) -> Option<v0::User> {
    let Some(v0::Channel::DirectMessage { recipients, .. }) = s.store.channels.get(channel) else {
        return None;
    };
    let me = s.store.me().map(|u| u.id.clone())?;
    let other = recipients.iter().find(|r| **r != me)?;
    s.store
        .users
        .get(other)
        .filter(|u| u.bot.is_some())
        .cloned()
}

/// `validStartPayload`: 1-64 of `A-Z a-z 0-9 _ -`, as the server accepts.
pub fn valid_start_payload(v: &str) -> bool {
    (1..=64).contains(&v.len())
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// `startOf`: a bot link's `?start[=payload]`. `None`: no `start` key;
/// `Some(None)`: open the conversation, the payload missing or refused.
pub fn start_of(href: &str) -> Option<Option<String>> {
    let url = url::Url::parse(href).ok()?;
    let (_, v) = url.query_pairs().find(|(k, _)| k == "start")?;
    Some(Some(v.into_owned()).filter(|v| valid_start_payload(v)))
}

/// The `bot-start` link: a person's id opens their profile, never a
/// conversation; a bot's opens the DM with Start waiting (`redirects.tsx`).
pub fn open_bot_start(
    state: &Entity<AppState>,
    bot: &str,
    payload: Option<String>,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let (st, id, handle) = (state.clone(), bot.to_owned(), window.window_handle());
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let r = crate::runtime::run(async move {
            let user = api.user(&id).await?;
            if user.bot.is_none() {
                return Ok((user.id, None));
            }
            let dm = api.open_dm(&id).await?;
            Ok::<_, zrzur_core::ApiError>((user.id, Some(dm)))
        })
        .await;
        let _ = handle.update(cx, |_, window, cx| match r {
            Ok(Ok((user, None))) => crate::ui::profile::open(window, cx, &st, &user, None),
            Ok(Ok((_, Some(dm)))) => {
                let channel = dm.id().to_owned();
                set_waiting_start(&channel, payload, cx);
                st.update(cx, |s, cx| {
                    s.upsert_channel(dm, cx);
                    s.navigate(crate::state::Route::Conversation(channel), cx);
                });
            }
            Ok(Err(e)) => st.update(cx, |s, cx| s.show_error(crate::errors::error_text(&e), cx)),
            Err(_) => {}
        });
    })
    .detach();
}
/// A bot link (`/bot/<id>?start=<payload>`) was opened for this DM: the
/// Start bar shows until Start is pressed.
pub fn set_waiting_start(channel: &str, payload: Option<String>, cx: &mut App) {
    store_mut(cx)
        .waiting_start
        .insert(channel.to_owned(), payload);
    changed(cx);
}

/// `BotStartBar`: above the message box when a bot link waits for Start.
pub fn bot_start_bar(state: &Entity<AppState>, channel: &str, cx: &App) -> Option<AnyElement> {
    let payload = store(cx)?.waiting_start.get(channel)?.clone();
    let s = state.read(cx);
    let bot = dm_bot(s, channel)?;
    let p = colors(cx);
    let name = bot
        .display_name
        .clone()
        .unwrap_or_else(|| bot.username.clone());
    let busy = store(cx).is_some_and(|x| x.busy.contains(&format!("start:{channel}")));
    let (st, ch, id) = (state.clone(), channel.to_owned(), bot.id.clone());
    Some(
        row()
            .items_center()
            .gap(px(12.))
            .mx(px(16.))
            .mb(px(8.))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(crate::ui::kit::shape::field()))
            .bg(z::bg_input())
            .child(crate::ui::avatar::avatar(
                crate::ui::avatar::user_avatar(s, &bot.id, None),
                32.,
                &p,
                None,
            ))
            .child(
                panels::start_text(div())
                    .flex_1()
                    .text_size(px(14.))
                    .text_color(z::fg_primary())
                    .child(crate::ui::dir_text::says_line(tf(
                        "You opened a link to {0}.",
                        &[arg(name)],
                    ))),
            )
            .child(panels::button(
                "bot-start",
                Variant::Filled,
                Size::Sm,
                busy,
                row()
                    .items_center()
                    .gap(px(6.))
                    .child(icon("play", 16., gpui::white()))
                    .child(t("Start").into_owned()),
                move |_, _, cx| run_start(&st, &ch, &id, payload.clone(), cx),
            ))
            .into_any_element(),
    )
}

/// `BotStopped`: in place of the message box after Stop bot (the bot is
/// blocked). Restart unblocks it and presses Start again.
pub fn bot_stopped(state: &Entity<AppState>, channel: &str, cx: &App) -> Option<AnyElement> {
    let s = state.read(cx);
    let bot = dm_bot(s, channel)?;
    if !matches!(bot.relationship, v0::RelationshipStatus::Blocked) {
        return None;
    }
    let name = bot
        .display_name
        .clone()
        .unwrap_or_else(|| bot.username.clone());
    let (st, ch, id) = (state.clone(), channel.to_owned(), bot.id.clone());
    Some(
        row()
            .flex_wrap()
            .items_center()
            .gap(px(12.))
            .mx(px(16.))
            .mb(px(12.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(crate::ui::kit::shape::field()))
            .bg(z::bg_input())
            .child(
                panels::start_text(div())
                    .flex_1()
                    .text_size(px(14.))
                    .text_color(z::fg_secondary())
                    .child(crate::ui::dir_text::says(tf(
                        "You stopped {0}. It can't send you messages.",
                        &[arg(name)],
                    ))),
            )
            .child(panels::button(
                "bot-restart",
                Variant::Filled,
                Size::Sm,
                false,
                t("Restart bot").into_owned(),
                move |_, _, cx| {
                    let Some(api) = st.read(cx).api.clone() else {
                        return;
                    };
                    let (st, ch, id) = (st.clone(), ch.clone(), id.clone());
                    // unblock, then Start once the server has it (`BotStopped`)
                    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
                        let bot = id.clone();
                        let r = crate::runtime::run(async move { api.unblock(&bot).await }).await;
                        let _ = cx.update(|cx| match r {
                            Ok(Ok(user)) => {
                                st.update(cx, |s, cx| {
                                    s.store.upsert_user(user);
                                    cx.notify();
                                });
                                run_start(&st, &ch, &id, None, cx);
                            }
                            Ok(Err(e)) => st.update(cx, |s, cx| {
                                s.show_error(crate::errors::error_text(&e), cx)
                            }),
                            Err(_) => {}
                        });
                    })
                    .detach();
                },
            ))
            .into_any_element(),
    )
}

// ------------------------------------------------------------------- link

/// A link from a bot: only `http(s)`; Zrzur's own sites open at once, any
/// other site after the link warning (`warnBeforeLeaving`). The rules live
/// in `zrzur_logic::common::link_safety::bot_link` (URL-parsed host).
pub fn open_link(url: &str, window: &mut Window, cx: &mut App) {
    // only http(s) from a bot; then the app's own link handling, as any link
    // in a message (`MessageComponents.tsx` `warnBeforeLeaving`): our invite,
    // server and bot links open inside the app, trusted sites at once, the
    // rest after the warning with "trust this site" (before 27.0.1 a weaker
    // dialog of its own, and our links went to the browser)
    if zrzur_logic::common::link_safety::bot_link(url).is_none() {
        return;
    }
    crate::ui::link_open::open_user_link(url, url, window, cx);
}
// -------------------------------------------------------------------- dev

/// A view with the channel's command list, its private answers and every
/// kind of block, for `panel-preview interactions`.
pub fn dev_preview(
    state: Entity<AppState>,
    channel: String,
    _window: &mut Window,
    cx: &mut App,
) -> AnyView {
    struct Preview {
        state: Entity<AppState>,
        channel: String,
        docs: Docs,
    }
    impl Render for Preview {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let sample: Vec<v0::ComponentBlock> = serde_json::from_value(json!([
                { "type": "Text", "content": "**Pick one** of these:" },
                { "type": "ActionRow", "components": [
                    { "type": "Button", "style": "Primary", "label": "Primary", "custom_id": "a" },
                    { "type": "Button", "style": "Secondary", "label": "Secondary", "custom_id": "b" },
                    { "type": "Button", "style": "Success", "label": "Success", "custom_id": "c" },
                    { "type": "Button", "style": "Danger", "label": "Danger", "custom_id": "d" },
                    { "type": "Button", "style": "Link", "label": "Website", "url": "https://example.com" }
                ]},
                { "type": "Separator", "divider": true, "spacing": "Small" },
                { "type": "ActionRow", "components": [
                    { "type": "StringSelect", "custom_id": "s", "placeholder": "Choose a colour", "options": [
                        { "label": "Red", "value": "red", "emoji": "🍎", "description": "Warm and bright" },
                        { "label": "Blue", "value": "blue", "emoji": "🌊", "description": "Like the sky" },
                        { "label": "Green", "value": "green", "emoji": "🌿" }
                    ]}
                ]},
                { "type": "ActionRow", "components": [
                    { "type": "UserSelect", "custom_id": "u", "placeholder": "Pick a member" }
                ]},
                { "type": "ActionRow", "components": [
                    { "type": "Button", "style": "Secondary", "emoji": "🔴", "custom_id": "x1" },
                    { "type": "Button", "style": "Secondary", "emoji": "🔵", "custom_id": "o1" },
                    { "type": "Button", "style": "Primary", "emoji": "🎮", "label": "Play", "custom_id": "p" }
                ]},
                { "type": "Container", "accent": "#55DCC8", "components": [
                    { "type": "Section", "text": ["A section with a button"], "button": { "type": "Button", "style": "Secondary", "label": "More", "custom_id": "m" } }
                ]}
            ]))
            .unwrap_or_default();
            let st = self.state.clone();
            let ch = self.channel.clone();
            let picker: Option<AnyElement> = None;
            let server = match st.read(cx).store.channels.get(&ch) {
                Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
                _ => None,
            };
            let eph: Vec<AnyElement> = timeline_entries(&ch, cx)
                .into_iter()
                .filter_map(|(k, _)| timeline_row(&st, &ch, &k, &mut self.docs, cx))
                .collect();
            let me = st
                .read(cx)
                .store
                .me()
                .map(|u| u.id.clone())
                .unwrap_or_default();
            let header = interaction_header(&st, &me, "hello", None, false, cx);
            v_flex()
                .id("interactions-preview")
                .size_full()
                .overflow_y_scroll()
                .gap(px(12.))
                .p(px(16.))
                .bg(z::bg_chat())
                .child(header)
                .child(
                    v_flex()
                        .gap(px(8.))
                        .pl(px(48.))
                        .children(components::blocks(
                            &st,
                            &ch,
                            "preview",
                            &sample,
                            server.as_deref(),
                            cx,
                        )),
                )
                .children(eph)
                .children(bot_start_bar(&st, &ch, cx))
                .children(picker)
        }
    }
    let view = cx.new(|cx| {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Preview {
            state,
            channel,
            docs: Docs::default(),
        }
    });
    view.into()
}

#[cfg(test)]
mod command_key_tests {
    use super::{command_source, key_of_server};

    #[test]
    fn a_channel_key_asks_for_that_channel() {
        assert_eq!(command_source("SRV#ROOM"), (None, "SRV", Some("ROOM")));
        assert_eq!(command_source("bot:B1"), (Some("B1"), "", None));
        assert_eq!(command_source("SRV"), (None, "SRV", None));
    }

    #[test]
    fn an_update_of_a_server_drops_all_its_channels() {
        assert!(key_of_server("SRV#ROOM", "SRV"));
        assert!(key_of_server("SRV#TEXT", "SRV"));
        assert!(key_of_server("SRV", "SRV"));
        assert!(!key_of_server("SRV2#ROOM", "SRV"));
        assert!(!key_of_server("bot:SRV", "SRV"));
    }
}

#[cfg(test)]
mod sub_command_tests {
    use super::*;

    /// `/ayah` with the sub-commands `show` (a required `number`) and `random`
    fn ayah() -> v0::ApplicationCommand {
        let mut c: v0::ApplicationCommand = serde_json::from_value(json!({
            "_id": "C1", "application_id": "B1", "type": "ChatInput", "name": "ayah",
            "description": "Ayahs", "version": "V1", "options": []
        }))
        .expect("a command");
        let option = |v: Value| {
            serde_json::from_value::<v0::ApplicationCommandOption>(v).expect("an option")
        };
        c.options = vec![
            option(
                json!({ "type": "SubCommand", "name": "show", "description": "One ayah",
                "options": [{ "type": "String", "name": "number", "description": "2:255", "required": true }] }),
            ),
            option(json!({ "type": "SubCommand", "name": "random", "description": "Any ayah" })),
        ];
        c
    }

    /// What the command bar sends for `text` (`run`: level, options, check, wrap)
    fn send(c: &v0::ApplicationCommand, text: &str) -> Result<Vec<Value>, String> {
        let l = command_text::Lang {
            locale: "en".into(),
        };
        let level = command_text::level(c, text, &l);
        if level.choosing_sub() {
            return Err("Choose a sub-command first.".into());
        }
        let names: Vec<String> = level.fill().iter().map(|o| l.option(o)).collect();
        let spans = command_text::parse_options(text, level.prefix, &names);
        let leaf = command_text::collect(
            level.fill(),
            &spans,
            &command_text::Directory::default(),
            &command_text::Held::default(),
            &l,
            false,
        )
        .map_err(|e| e.0)?;
        Ok(command_text::wrap(&level.path, leaf))
    }

    #[test]
    fn a_sub_command_wraps_its_options() {
        let out = send(&ayah(), "/ayah show number:2:255").unwrap();
        assert_eq!(
            out,
            vec![json!({ "name": "show", "type": "SubCommand", "options": [
            { "name": "number", "type": "String", "value": "2:255" }
        ] })]
        );
        let out = send(&ayah(), "/ayah random ").unwrap();
        assert_eq!(
            out,
            vec![json!({ "name": "random", "type": "SubCommand", "options": [] })]
        );
    }

    #[test]
    fn no_sub_command_is_said_in_words() {
        assert!(send(&ayah(), "/ayah ").is_err());
        assert!(send(&ayah(), "/ayah nothing").is_err());
    }

    #[test]
    fn a_value_needs_its_name_as_on_the_web() {
        // before 27.0.1 loose words went to the first text option; the web
        // asks for `number:` and so does the bar now
        assert!(
            send(&ayah(), "/ayah show 2:255")
                .unwrap_err()
                .contains("number")
        );
    }
}

#[cfg(test)]
mod ephemeral_tests {
    use super::ephemeral_expiry_ms;

    // ephemeralStorage.test.ts: an answer lives 15 minutes from its id's time
    #[test]
    fn an_answer_expires_fifteen_minutes_after_its_id() {
        let at = crate::ui::time::ulid_ms("01ARZ3NDEKTSV4RRFFQ69G5FAV");
        assert_eq!(at, 1_469_922_850_259);
        assert_eq!(
            ephemeral_expiry_ms("01ARZ3NDEKTSV4RRFFQ69G5FAV"),
            Some(at + 900_000)
        );
    }

    #[test]
    fn a_bad_id_has_no_expiry() {
        assert_eq!(ephemeral_expiry_ms(""), None);
    }

    // botLinks.test.ts: `startOf` and `validStartPayload`
    #[test]
    fn a_bot_link_start_payload() {
        use super::{start_of, valid_start_payload};
        assert!(valid_start_payload("ref_2026-x"));
        assert!(!valid_start_payload(""));
        assert!(!valid_start_payload(&"a".repeat(65)));
        assert!(!valid_start_payload("a b"));
        assert_eq!(
            start_of("https://zrzur.cc/b/01ARZ3NDEKTSV4RRFFQ69G5FAV?start=ref"),
            Some(Some("ref".into()))
        );
        // the key alone opens the conversation; a refused payload is dropped
        assert_eq!(
            start_of("https://zrzur.cc/b/01ARZ3NDEKTSV4RRFFQ69G5FAV?start"),
            Some(None)
        );
        assert_eq!(
            start_of("https://zrzur.cc/b/01ARZ3NDEKTSV4RRFFQ69G5FAV?start=no%20way"),
            Some(None)
        );
        assert_eq!(
            start_of("https://zrzur.cc/b/01ARZ3NDEKTSV4RRFFQ69G5FAV?permissions=8"),
            None
        );
    }

    // `acceptOf`: image/video/audio by kind, `.ext` by name
    #[test]
    fn a_form_takes_only_its_file_kinds() {
        use super::modal::accepts;
        assert!(accepts(&[], "x.exe"));
        assert!(accepts(&["image".into()], "cat.PNG"));
        assert!(!accepts(&["image".into()], "notes.pdf"));
        assert!(accepts(&[".pdf".into()], "Notes.PDF"));
        assert!(!accepts(&[".pdf".into(), "audio".into()], "a.png"));
    }

    // `placedAttachments`: gallery and thumbnail pictures, inside cards too
    #[test]
    fn pictures_in_blocks_are_not_listed_twice() {
        use zrzur_core::models as v0;
        let blocks: Vec<v0::ComponentBlock> = serde_json::from_value(serde_json::json!([
            { "type": "Gallery", "items": [{ "attachment": "A" }, { "url": "https://x.test/p.png" }] },
            { "type": "Container", "components": [
                { "type": "Section", "text": ["hi"], "thumbnail": { "attachment": "B" } }
            ] },
            { "type": "File", "attachment": "C" }
        ]))
        .unwrap();
        let ids = super::components::placed_pictures(&blocks);
        assert!(ids.contains("A") && ids.contains("B"));
        // a file block's file stays in the message's list (drawn there once)
        assert!(!ids.contains("C"));
        assert_eq!(ids.len(), 2);
    }
}
