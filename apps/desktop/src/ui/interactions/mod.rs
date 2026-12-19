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
//!   the timeline ([`ephemeral_messages`])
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
pub mod components;
pub mod modal;

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use gpui::{
    AnyElement, AnyView, App, AppContext, Context, Entity, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window,
    div, img, prelude::FluentBuilder, px,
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
    /// A bot link's payload waiting for Start, by DM channel
    pub waiting_start: HashMap<String, Option<String>>,
    /// The command picked from the list, by channel: two bots may both
    /// have a `/help`, and the one picked is the one that runs
    picked: HashMap<String, String>,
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
    if let Some(p) = s.pending.remove(id)
        && let Some(k) = p.component
    {
        s.busy.remove(&k);
    }
    changed(cx);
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

fn add_ephemeral(m: v0::EphemeralMessage, cx: &mut App) {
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
        EventV1::ApplicationCommandsUpdate { server_id, .. } => {
            // loaded again the next time they are needed, in every channel
            store_mut(cx)
                .commands
                .retain(|key, _| !key_of_server(key, server_id));
            changed(cx);
        }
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
    cx: &mut App,
) {
    let Some(api) = panels::api(state, cx) else {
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
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let result =
            panels::call(async move { api.send_interaction(&body).await }).await;
        let _ = cx.update(|cx| {
            let now = chrono::Utc::now().timestamp_millis();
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
                    if s.pending.contains_key(&id) || id.is_empty() {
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

/// `runCommand`.
pub fn run_command(
    state: &Entity<AppState>,
    channel: &str,
    command: &v0::ApplicationCommand,
    options: Vec<Value>,
    target: Option<String>,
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
    store_mut(cx).waiting_start.remove(channel);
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
    if store(cx).is_some_and(|s| {
        matches!(
            s.commands.get(&key),
            Some(CommandsLoad::Loading | CommandsLoad::Ready(_))
        )
    }) {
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
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let result = panels::call(async move { api.commands_for_as::<v0::ServerCommands>(dm.as_deref(), &sv, ch.as_deref()).await }).await;
        let _ = cx.update(|cx| {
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

/// The bot's localised name of a command, or its own.
fn localized(name: &str, l: &Option<HashMap<String, String>>) -> String {
    l.as_ref()
        .and_then(|m| m.get(&locale()).cloned())
        .unwrap_or_else(|| name.to_owned())
}

thread_local! {
    /// (G-036) a command mention that was clicked (commands.tsx
    /// `requestedCommand`): its id and its words, for the open chat
    static REQUESTED: std::cell::RefCell<Option<(String, String)>> = const { std::cell::RefCell::new(None) };
}

/// A command mention in a message was clicked: the open chat starts it.
pub fn request_command(id: &str, name: &str) {
    REQUESTED.with(|r| *r.borrow_mut() = Some((id.to_owned(), name.to_owned())));
}

/// The clicked command for `channel`'s message box (`pick(command, path)`):
/// remembered as picked, and the text `/name sub ` to put in the box.
pub fn take_requested_command(channel: &str, cx: &mut App) -> Option<String> {
    let (id, name) = REQUESTED.with(|r| r.borrow_mut().take())?;
    store_mut(cx).picked.insert(channel.to_owned(), id);
    Some(command_start(&name))
}

/// `commandStart`: `/` and the command's words, then a space.
pub fn command_start(name: &str) -> String {
    format!("/{} ", name.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// The typed `/name` at the start of the message box, if any.
pub fn typed_command(text: &str) -> Option<(&str, &str)> {
    let rest = text.strip_prefix('/')?;
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    Some((&rest[..end], rest[end..].trim_start()))
}

/// The slash commands matching what is typed, best first (`commandList`):
/// names starting with the text, then names containing it.
pub fn matching(cx: &App, key: &str, typed: &str) -> Vec<(v0::ApplicationCommand, String)> {
    let Some(CommandsLoad::Ready(list)) = store(cx).and_then(|s| s.commands.get(key)) else {
        return vec![];
    };
    let typed = typed.to_lowercase();
    let app_name = |id: &str| {
        list.applications
            .iter()
            .find(|a| a.id == id)
            .map(|a| a.display_name.clone().unwrap_or_else(|| a.username.clone()))
            .unwrap_or_default()
    };
    let mut out: Vec<(u8, v0::ApplicationCommand, String)> = list
        .commands
        .iter()
        .filter(|c| matches!(c.kind, v0::ApplicationCommandType::ChatInput))
        .filter_map(|c| {
            let n = c.name.to_lowercase();
            let rank = if n.starts_with(&typed) {
                0
            } else if n.contains(&typed) {
                1
            } else {
                return None;
            };
            Some((rank, c.clone(), app_name(&c.application_id)))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.name.cmp(&b.1.name)));
    out.into_iter().map(|(_, c, a)| (c, a)).collect()
}

/// Options typed after the command as `name:value` (quotes for spaces);
/// a command's required option missing is said in words.
pub fn parse_options(command: &v0::ApplicationCommand, rest: &str) -> Result<Vec<Value>, String> {
    let mut given: HashMap<String, String> = HashMap::new();
    let mut chars = rest.trim().chars().peekable();
    let mut word = String::new();
    let mut quoted = false;
    let mut words = vec![];
    while let Some(c) = chars.next() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            c => word.push(c),
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    let mut loose = vec![];
    for w in words {
        match w.split_once(':') {
            Some((k, v)) if command.options.iter().any(|o| o.name == k) => {
                given.insert(k.to_owned(), v.to_owned());
            }
            _ => loose.push(w),
        }
    }
    // the words without a name go to the first text option
    if !loose.is_empty()
        && let Some(o) = command.options.iter().find(|o| {
            matches!(o.kind, v0::CommandOptionType::String) && !given.contains_key(&o.name)
        })
    {
        given.insert(o.name.clone(), loose.join(" "));
    }
    let mut out = vec![];
    for o in &command.options {
        let label = localized(&o.name, &o.name_localizations);
        let Some(v) = given.get(&o.name) else {
            if o.required {
                return Err(zrzur_i18n::t_args("Fill in \"{0}\".", &[("0", arg(label))]));
            }
            continue;
        };
        let (kind, value) = match o.kind {
            v0::CommandOptionType::Integer => (
                "Integer",
                json!(v.parse::<i64>().map_err(|_| zrzur_i18n::t_args(
                    "\"{name}\" needs a number.",
                    &[("name", arg(label.clone()))]
                ))?),
            ),
            v0::CommandOptionType::Number => (
                "Number",
                json!(v.parse::<f64>().map_err(|_| zrzur_i18n::t_args(
                    "\"{name}\" needs a number.",
                    &[("name", arg(label.clone()))]
                ))?),
            ),
            v0::CommandOptionType::Boolean => (
                "Boolean",
                json!(matches!(v.to_lowercase().as_str(), "true" | "yes" | "1")),
            ),
            v0::CommandOptionType::User => (
                "User",
                json!(v.trim_start_matches("<@").trim_end_matches('>')),
            ),
            v0::CommandOptionType::Channel => (
                "Channel",
                json!(v.trim_start_matches("<#").trim_end_matches('>')),
            ),
            v0::CommandOptionType::Role => (
                "Role",
                json!(v.trim_start_matches("<%").trim_end_matches('>')),
            ),
            v0::CommandOptionType::Mentionable => ("Mentionable", json!(v)),
            _ => ("String", json!(v)),
        };
        if let Some(choices) = &o.choices
            && !choices.is_empty()
            && !choices
                .iter()
                .any(|c| serde_json::to_value(&c.value).ok().as_ref() == Some(&value))
        {
            return Err(zrzur_i18n::t_args(
                "Choose one of the listed values for \"{name}\".",
                &[("name", arg(label))],
            ));
        }
        out.push(json!({ "name": o.name, "type": kind, "value": value }));
    }
    Ok(out)
}

/// Enter on a `/command` in the message box: runs it when the bot has it
/// (`true`: the text was taken). An unknown name returns `false` so the
/// text goes out as a message, as the web's second Enter does.
pub fn run_typed_command(
    state: &Entity<AppState>,
    channel: &str,
    text: &str,
    cx: &mut App,
) -> bool {
    let Some((name, rest)) = typed_command(text) else {
        return false;
    };
    let Some(key) = commands_key(state.read(cx), channel) else {
        return false;
    };
    let picked = store_mut(cx).picked.remove(channel);
    let same: Vec<v0::ApplicationCommand> = matching(cx, &key, name)
        .into_iter()
        .map(|(c, _)| c)
        .filter(|c| c.name.eq_ignore_ascii_case(name))
        .collect();
    let Some(command) = same
        .iter()
        .find(|c| picked.as_deref() == Some(c.id.as_str()))
        .or(same.first())
        .cloned()
    else {
        return false;
    };
    match parse_options(&command, rest) {
        Ok(options) => run_command(state, channel, &command, options, None, cx),
        Err(words) => state.update(cx, |s, cx| s.show_error(words, cx)),
    }
    true
}

/// `CommandPicker`: over the message box while the text starts with `/`.
/// `None` otherwise. `on_pick` puts `/name ` in the message box.
pub fn command_picker(
    state: &Entity<AppState>,
    channel: &str,
    text: &str,
    active: usize,
    on_pick: impl Fn(String, &mut Window, &mut App) + 'static,
    cx: &mut App,
) -> Option<AnyElement> {
    let (typed, rest) = typed_command(text)?;
    // the picker closes once options are being typed
    if !rest.is_empty() || text.ends_with(' ') {
        return None;
    }
    let on_pick = std::rc::Rc::new(on_pick);
    // (G-049) the app's own commands, in every chat, after the bots'
    let builtins = builtins::matches(typed);
    let Some(key) = commands_key(state.read(cx), channel) else {
        return (!builtins.is_empty()).then(|| picker_panel(None, builtin_rows(&builtins, 0, active, &on_pick)));
    };
    load_commands(state, channel, cx);
    let load = store(cx).and_then(|s| s.commands.get(&key).cloned());
    let mut bot_count = 0;
    let note = |words: &str| {
        div()
            .px(px(12.))
            .py(px(10.))
            .text_size(px(14.))
            .text_color(z::fg_secondary())
            .child(t(words).into_owned())
    };
    let body: AnyElement = match load {
        Some(CommandsLoad::Loading) | None => note("Loading the commands…").into_any_element(),
        Some(CommandsLoad::Failed) => {
            note("Couldn't load the commands. Press Enter again to send it as a message.")
                .into_any_element()
        }
        Some(CommandsLoad::Ready(_)) => {
            let list = matching(cx, &key, typed);
            bot_count = list.len().min(25);
            if list.is_empty() && !builtins.is_empty() {
                div().into_any_element()
            } else if list.is_empty() {
                note("No commands match").into_any_element()
            } else {
                // Discord: each command beside its app's picture
                let pictures: Vec<Option<String>> = list
                    .iter()
                    .take(25)
                    .map(|(c, _)| crate::ui::avatar::user_avatar(state.read(cx), &c.application_id, None))
                    .collect();
                v_flex()
                    .p(px(4.))
                    .children(list.into_iter().take(25).zip(pictures).enumerate().map(|(i, ((c, app), picture))| {
                        let pick = on_pick.clone();
                        let insert = format!("/{} ", c.name);
                        let (pick_channel, pick_id) = (channel.to_owned(), c.id.clone());
                        row()
                            .id(SharedString::from(format!("command-{}", c.id)))
                            .items_center()
                            .gap(px(12.))
                            .min_h(px(44.))
                            .px(px(12.))
                            .py(px(6.))
                            .rounded(px(8.))
                            .cursor_pointer()
                            .when(i == active, |d| d.bg(z::float_hover()))
                            .hover(|s| s.bg(z::float_hover()))
                            .on_click(move |_, window, cx| {
                                store_mut(cx).picked.insert(pick_channel.clone(), pick_id.clone());
                                pick(insert.clone(), window, cx)
                            })
                            .child(
                                img(SharedString::from(picture.unwrap_or_default()))
                                    .size(px(32.))
                                    .flex_none()
                                    .rounded_full(),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        row()
                                            .gap(px(6.))
                                            .text_size(px(14.))
                                            .child(
                                                div()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(z::fg_primary())
                                                    .child(format!(
                                                        // LRMs: "/ayah" reads "/ayah" in Arabic too
                                                        "\u{200E}/{}\u{200E}",
                                                        localized(&c.name, &c.name_localizations)
                                                    )),
                                            )
                                            .children(c.options.iter().filter(|o| o.required).map(
                                                |o| {
                                                    div().text_color(z::fg_muted()).child(
                                                        localized(&o.name, &o.name_localizations),
                                                    )
                                                },
                                            )),
                                    )
                                    .child(
                                        panels::start_text(div())
                                            .text_size(px(13.))
                                            .text_color(z::fg_secondary())
                                            .truncate()
                                            .child(localized(
                                                &c.description,
                                                &c.description_localizations,
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(12.))
                                    .text_color(z::fg_muted())
                                    .child(app),
                            )
                    }))
                    .into_any_element()
            }
        }
    };
    Some(picker_panel(Some(body), builtin_rows(&builtins, bot_count, active, &on_pick)))
}

/// The picker's box: "Commands", the bots' list, then the app's own.
fn picker_panel(body: Option<AnyElement>, builtins: Vec<AnyElement>) -> AnyElement {
    v_flex()
        .id("command-picker")
        .mx(px(16.))
        .mb(px(8.))
        .max_h(px(360.))
        .overflow_y_scroll()
        .rounded(px(10.))
        .border_1()
        .border_color(z::popover_border())
        .bg(z::popover_bg())
        .shadow_lg()
        .child(
            div()
                .px(px(12.))
                .pt(px(10.))
                .pb(px(4.))
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(z::fg_muted())
                .child(t("Commands").into_owned()),
        )
        .children(body)
        .when(!builtins.is_empty(), |d| d.child(v_flex().px(px(4.)).pb(px(4.)).children(builtins)))
        .into_any_element()
}

/// (G-049) The app's own commands in the picker (CommandPicker.tsx
/// `kind: "builtin"`): its mark where a bot's picture goes (bare, no disc),
/// `/name`, what it does, and "Zrzur". A click writes `/name ` and the text
/// follows (`pickBuiltin`).
fn builtin_rows(
    list: &[builtins::Builtin],
    first: usize,
    active: usize,
    on_pick: &std::rc::Rc<impl Fn(String, &mut Window, &mut App) + 'static>,
) -> Vec<AnyElement> {
    list.iter()
        .enumerate()
        .map(|(i, b)| {
            let pick = on_pick.clone();
            let insert = format!("/{} ", b.name);
            row()
                .id(SharedString::from(format!("builtin-command-{}", b.name)))
                .items_center()
                .gap(px(12.))
                .min_h(px(44.))
                .px(px(12.))
                .py(px(6.))
                .rounded(px(8.))
                .cursor_pointer()
                .when(first + i == active, |d| d.bg(z::float_hover()))
                .hover(|s| s.bg(z::float_hover()))
                .on_click(move |_, window, cx| pick(insert.clone(), window, cx))
                .child(
                    div()
                        .size(px(32.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(crate::ui::kit::icon::icon(b.icon(), 18., z::fg_secondary())),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(z::fg_primary())
                                // LRMs: "/shrug" reads "/shrug" in Arabic too
                                .child(format!("\u{200E}/{}\u{200E}", b.name)),
                        )
                        // laid out with its own direction: the face reads
                        // as typed inside an Arabic sentence
                        .child(
                            panels::start_text(div()).text_size(px(13.)).text_color(z::fg_secondary()).child(
                                crate::ui::bidi_text::BidiText::new(
                                    SharedString::from(format!("builtin-text-{}", b.name)),
                                    b.description(),
                                ),
                            ),
                        ),
                )
                .child(div().flex_none().text_size(px(12.)).text_color(z::fg_muted()).child("Zrzur"))
                .into_any_element()
        })
        .collect()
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
    let who = crate::ui::people::name_in(&s.store, user, server);
    let picture = crate::ui::avatar::user_avatar(s, user, server);
    // LRMs: the command reads "/help" inside an Arabic sentence
    let command = format!("\u{200E}/{}\u{200E}", name.trim_start_matches('/'));
    let words: AnyElement = if started {
        div()
            .child(t("started the bot").into_owned())
            .into_any_element()
    } else {
        // "used <0>{0}</0>": the command in its own left-to-right box
        let template = zrzur_i18n::t("used <0>{0}</0>").into_owned();
        // the formatter may have emptied {0}: cut at the tags themselves
        let before = template.split("<0>").next().unwrap_or("").to_owned();
        let after = if template.contains("</0>") { template.rsplit("</0>").next().unwrap_or("").to_owned() } else { String::new() };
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
        .when(!rtl, |d| d.ml(px(30.)).mr(px(2.)).border_l(px(2.)).rounded_tl(px(4.)))
        .when(rtl, |d| d.mr(px(30.)).ml(px(2.)).border_r(px(2.)).rounded_tr(px(4.)))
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
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(z::fg_primary())
                .child(who),
        )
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
    let name = i
        .name
        .clone()
        .or_else(|| store(cx).and_then(|s| s.labels.get(&i.id).cloned()))?;
    Some(interaction_header(
        state, &i.user, &name, server, started, cx,
    ))
}

// ------------------------------------------------------------- ephemeral

/// `EphemeralMessages`: the bots' private answers and this person's
/// interactions in progress, at the end of the timeline. Put after the
/// last message: `.children(crate::ui::interactions::ephemeral_messages(&self.state, &channel, &mut self.docs, cx))`.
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
    })
}

pub fn ephemeral_messages(
    state: &Entity<AppState>,
    channel: &str,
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
    enum Entry<'a> {
        Pending(&'a Pending),
        Ephemeral(&'a v0::EphemeralMessage),
    }
    let mut entries: Vec<(i64, Entry)> = st
        .pending
        .values()
        .filter(|e| {
            e.channel == channel
                && (e.label.is_some()
                    || (e.state == PendingState::Failed && e.component.is_none())
                    || e.state == PendingState::Deferred)
        })
        .map(|e| (e.created_ms, Entry::Pending(e)))
        .collect();
    for m in st.ephemeral.get(channel).into_iter().flatten() {
        entries.push((crate::ui::time::ulid_ms(&m.id), Entry::Ephemeral(m)));
    }
    if entries.is_empty() {
        return None;
    }
    entries.sort_by_key(|(at, _)| *at);
    let bot_line =
        |bot: &str, header: Option<AnyElement>, body: AnyElement, only_you: Option<AnyElement>| {
            let name = crate::ui::people::name_in(&s.store, bot, server.as_deref());
            let picture = crate::ui::avatar::user_avatar(s, bot, server.as_deref());
            v_flex()
                .px(px(16.))
                .py(px(4.))
                .children(header.map(|h| div().pl(px(48.)).child(h)))
                .child(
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
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(z::fg_primary())
                                                .child(name),
                                        )
                                        // (lane badges) EphemeralMessages.tsx `info`: BotLabel
                                        .child({
                                            let u = s.store.users.get(bot);
                                            crate::ui::profile::bot_label(
                                                u.is_some_and(|u| u.official_bot),
                                                u.and_then(|u| u.bot.as_ref()).is_some_and(|b| b.verified),
                                                bot,
                                            )
                                        }),
                                )
                                .child(body)
                                .children(only_you),
                        ),
                )
                .into_any_element()
        };
    let mut out = v_flex();
    for (_, entry) in entries {
        match entry {
            Entry::Pending(e) => {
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
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_color(z::fg_secondary())
                            .child(crate::ui::kit::presence::thinking_dots(
                                SharedString::from(format!("thinking:{}", e.application)),
                                z::fg_muted(),
                            ))
                            .child(crate::ui::dir_text::says_line(tf("{name} is thinking…", &[arg(name)])))
                            .into_any_element()
                    }
                    PendingState::Pending => div()
                        .text_color(z::fg_secondary())
                        .child(t("Sending command…").into_owned())
                        .into_any_element(),
                };
                out = out.child(bot_line(&e.application, header, body, None));
            }
            Entry::Ephemeral(m) => {
                let label = st.labels.get(&m.interaction_id).cloned();
                let header =
                    label.map(|l| interaction_header(state, &me, &l, server.as_deref(), false, cx));
                let mut body = v_flex().gap(px(4.));
                // (Maher 2026-12-18) the answer's direction: the interface's
                // (embeds::message_rtl)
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
                // a bot's answer is often an embed (EphemeralMessages.tsx
                // draws them as a message's); a picture there opens nothing
                if !m.embeds.is_empty() {
                    let on_view: crate::ui::embeds::OnView = std::rc::Rc::new(|_, _, _| {});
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
                    };
                    body = body.child(
                        v_flex().gap(px(4.)).mt(px(2.)).children(crate::ui::embeds::message_embeds(&ectx, Some(&list))),
                    );
                }
                if !m.components.is_empty() {
                    body = body.child(v_flex().gap(px(8.)).mt(px(4.)).children(components::with_dir(msg_rtl, || {
                        components::blocks(state, channel, &m.id, &m.components, server.as_deref(), cx)
                    })));
                }
                let (ch, id) = (channel.to_owned(), m.id.clone());
                let only = row()
                    .items_center()
                    .gap(px(6.))
                    .mt(px(4.))
                    .text_size(px(12.))
                    .text_color(z::fg_muted())
                    .child(icon("eye", 14., z::icon_muted()))
                    .child(t("Only you can see this").into_owned())
                    .child("·")
                    .child(
                        div()
                            .id(SharedString::from(format!("dismiss-{}", m.id)))
                            .text_color(z::link())
                            .cursor_pointer()
                            .hover(|s| s.underline())
                            .on_click(move |_, _, cx| dismiss_ephemeral(&ch, &id, cx))
                            .child(t("Dismiss message").into_owned()),
                    )
                    .into_any_element();
                out = out.child(div().bg(z::accent_muted().opacity(0.25)).child(bot_line(
                    &m.author,
                    header,
                    body.into_any_element(),
                    Some(only),
                )));
            }
        }
    }
    Some(out.into_any_element())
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
                    .child(crate::ui::dir_text::says_line(tf("You opened a link to {0}.", &[arg(name)]))),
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
                    st.update(cx, |s, cx| {
                        s.relation(crate::state::Relation::Unblock, &id, cx)
                    });
                    let (st, ch, id) = (st.clone(), ch.clone(), id.clone());
                    // after the unblock has gone out
                    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
                        cx.background_executor()
                            .timer(Duration::from_millis(600))
                            .await;
                        let _ = cx.update(|cx| run_start(&st, &ch, &id, None, cx));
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
    use zrzur_logic::common::link_safety::{BotLink, bot_link};
    match bot_link(url) {
        None => {}
        Some(BotLink::Open(url)) => cx.open_url(url.as_str()),
        Some(BotLink::Warn { url, host }) => {
            let view = cx.new(|_| LinkWarning {
                url: url.to_string(),
                host,
            });
            crate::ui::modals::frame::open(window, cx, crate::ui::modals::frame::Size::Md, false, view);
        }
    }
}

/// `LinkWarning.tsx` (the parts a bot's link button needs).
struct LinkWarning {
    url: String,
    host: String,
}

impl Render for LinkWarning {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        use crate::ui::modals::frame::{Action, ActionVariant, Frame};
        let insecure = self.url.to_ascii_lowercase().starts_with("http://");
        let lookalike =
            !self.host.is_ascii() || self.host.split('.').any(|p| p.starts_with("xn--"));
        let url = self.url.clone();
        let note = |words: &str| {
            div()
                .p(px(12.))
                .rounded(px(10.))
                .bg(z::box_bg())
                .border_1()
                .border_color(z::box_border())
                .text_size(px(14.))
                .text_color(z::warning())
                .child(t(words).into_owned())
        };
        Frame::new("link-warning")
            .title(t("External links can be dangerous!").into_owned())
            .action(Action::close())
            .action(Action::new(t("Continue").into_owned()).variant(ActionVariant::Primary).on_click(move |window, cx| {
                crate::ui::modals::frame::close(window, cx);
                cx.open_url(&url);
            }))
            .child(
                v_flex()
                    .gap(px(12.))
                    .child(
                        v_flex()
                            .gap(px(2.))
                            .p(px(12.))
                            .rounded(px(crate::ui::kit::shape::field()))
                            .bg(z::bg_input())
                            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(z::fg_primary()).child(self.host.clone()))
                            .child(div().text_size(px(13.)).text_color(z::fg_secondary()).child(self.url.clone())),
                    )
                    .when(insecure, |d| d.child(note("This site doesn't use a secure connection (no HTTPS). Others on your network could see or change what you send.")))
                    .when(lookalike, |d| {
                        d.child(note("This address uses special characters that can imitate another site's name. Check it carefully before you continue."))
                    }),
            )
    }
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
            let picker = command_picker(&st, &ch, "/", 0, |_, _, _| {}, cx);
            let server = match st.read(cx).store.channels.get(&ch) {
                Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
                _ => None,
            };
            let eph = ephemeral_messages(&st, &ch, &mut self.docs, cx);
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
                        .children(components::blocks(&st, &ch, "preview", &sample, server.as_deref(), cx)),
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
