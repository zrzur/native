//! `CommandPicker.tsx` and its `CommandBar`: the list over the message box
//! while a `/command` is typed (a rail of the bots on the side, their
//! commands, then the app's own), and once one is chosen the bar with its
//! options as chips, the sub-commands to choose from, the values suggested
//! for the option the cursor is in, a bot's own suggestions and the file of
//! an attachment option. Options are typed in the message box as
//! `name:value`; the rules are in `command_text.rs`.
//!
//! Keys go to the picker before the message box (an app-wide keystroke
//! interceptor, as `messages/autocomplete.rs`): Up / Down move, Enter or Tab
//! pick, Tab / Shift+Tab go from option to option, Enter runs the command,
//! Escape closes. Enter and the send button call [`run_active`] first.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Entity, EntityId, Focusable as _, FontWeight, InteractiveElement, IntoElement,
    MouseButton, ParentElement, SharedString, StatefulInteractiveElement, Styled, Subscription,
    WeakEntity, Window, div, px,
};
use gpui_component::input::TextareaState;
use gpui_component::v_flex;
use serde_json::{Value, json};
use zrzur_core::models as v0;
use zrzur_core::permissions::{self as perms, Permission};
use zrzur_i18n::t;

use super::command_text::{self as ct, Directory, Held, Lang, OptionSpan, Suggestion};
use super::{CommandsLoad, builtins, commands_key, load_commands, locale, store, store_mut};
use crate::state::AppState;
use crate::ui::chat::tokens;
use crate::ui::panels::{self, row, z};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Note {
    Loading,
    Missing,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Auto {
    Idle,
    Loading,
    Empty,
    Silent,
    Failed,
}

#[derive(Clone)]
enum Entry {
    Bot(v0::ApplicationCommand, String),
    Builtin(builtins::Builtin),
}

/// The bar of the chosen command (`CommandBar`'s signals).
struct Bar {
    error: Option<String>,
    sending: bool,
    show_missing: bool,
    highlight: usize,
    held: Held,
    uploading: bool,
    auto: Auto,
    auto_choices: Vec<v0::CommandOptionChoice>,
    /// the option and value the suggestions were asked for
    auto_key: Option<(String, String)>,
    auto_gen: u64,
    /// the interaction id the bot's suggestions will come back with
    auto_wait: Option<(String, u64)>,
    // what the last drawing worked out, for the keys
    suggestions: Vec<Suggestion>,
    here: Option<OptionSpan>,
    fill: Vec<v0::ApplicationCommandOption>,
    spans: Vec<OptionSpan>,
}

impl Bar {
    fn new() -> Self {
        // each bar counts its rounds from its own start: an answer for a bar
        // since closed never lands in a newer one
        static BARS: AtomicU64 = AtomicU64::new(1);
        Self {
            error: None,
            sending: false,
            show_missing: false,
            highlight: 0,
            held: Held::default(),
            uploading: false,
            auto: Auto::Idle,
            auto_choices: vec![],
            auto_key: None,
            auto_gen: BARS.fetch_add(1, Ordering::Relaxed) << 32,
            auto_wait: None,
            suggestions: vec![],
            here: None,
            fill: vec![],
            spans: vec![],
        }
    }
}

#[derive(Default)]
struct Picker {
    composer: Option<WeakEntity<TextareaState>>,
    state: Option<WeakEntity<AppState>>,
    channel: String,
    text: String,
    dismissed: bool,
    active: usize,
    /// where the pointer was when the keys or new text last chose the row: a
    /// mouse lying still over the list as it opens or scrolls chooses nothing
    /// (Enter ran the command under it instead of the first one)
    rest: gpui::Point<gpui::Pixels>,
    app_filter: Option<String>,
    chosen: Option<(v0::ApplicationCommand, Option<v0::CommandApplication>)>,
    bar: Option<Bar>,
    typed_note: Option<(String, Note)>,
    // the list as last drawn, for the keys
    entries: Vec<Entry>,
    show_list: bool,
    /// the command list's scroll: back to the top when the text changes,
    /// the highlighted row kept in view with the arrow keys
    scroll: gpui::ScrollHandle,
    /// the option values' list, the same way
    values_scroll: gpui::ScrollHandle,
}

/// One picker per message box: a thread beside the chat, a split view and a
/// call's chat are drawn in the same frame, each with its own command. (With
/// one for all, the last one drawn took it over, and Enter in the others
/// posted the command as a message.)
#[derive(Default)]
struct Pickers {
    by: HashMap<EntityId, Picker>,
    /// the message box being drawn, clicked or typed in ([`select`])
    current: Option<EntityId>,
    /// when no message box is known (never drawn)
    spare: Picker,
    /// suggestions that came before the request's answer
    early: Vec<(String, Vec<v0::CommandOptionChoice>)>,
    _interceptor: Option<Subscription>,
}
impl gpui::Global for Pickers {}

fn all(cx: &mut App) -> &mut Pickers {
    if !cx.has_global::<Pickers>() {
        cx.set_global(Pickers::default());
    }
    if cx.global::<Pickers>()._interceptor.is_none() {
        let sub = cx.intercept_keystrokes(|ev, window, cx| {
            on_key(&ev.keystroke.key, &ev.keystroke.modifiers, window, cx)
        });
        cx.global_mut::<Pickers>()._interceptor = Some(sub);
    }
    cx.global_mut::<Pickers>()
}

/// The current message box's picker.
fn g(cx: &mut App) -> &mut Picker {
    let p = all(cx);
    match p.current.and_then(|id| p.by.get_mut(&id)) {
        Some(one) => one,
        None => &mut p.spare,
    }
}

/// [`g`], to read.
fn now(cx: &App) -> Option<&Picker> {
    let p = cx.try_global::<Pickers>()?;
    p.by.get(&p.current?)
}

/// What follows is about this message box; false when its picker is gone.
fn select(who: Option<EntityId>, cx: &mut App) -> bool {
    let p = all(cx);
    let known = who.is_some_and(|id| p.by.contains_key(&id));
    if known {
        p.current = who;
    }
    known
}

fn current_box(cx: &App) -> Option<EntityId> {
    cx.try_global::<Pickers>()?.current
}

/// Signed out or another account: no chosen command stays.
pub fn forget(cx: &mut App) {
    if cx.has_global::<Pickers>() {
        let p = all(cx);
        p.by.clear();
        p.early.clear();
        p.current = None;
        p.spare = Picker::default();
    }
}

fn lang() -> Lang {
    Lang { locale: locale() }
}

fn composer(cx: &App) -> Option<Entity<TextareaState>> {
    now(cx)?.composer.as_ref()?.upgrade()
}

fn app_state(cx: &App) -> Option<Entity<AppState>> {
    now(cx)?.state.as_ref()?.upgrade()
}

/// Whether the bar of a chosen command is shown: the mention list then
/// stays closed, the bar suggests the values itself.
pub fn bar_open(composer: &Entity<TextareaState>, cx: &App) -> bool {
    cx.try_global::<Pickers>()
        .and_then(|p| p.by.get(&composer.entity_id()))
        .is_some_and(|p| p.chosen.is_some())
}

// ---------------------------------------------------------------- edits

/// `editCommandText`: the text from `from` to `to` becomes `insert`, the
/// cursor after it.
fn edit(from: usize, to: usize, insert: String, window: &mut Window, cx: &mut App) {
    let Some(c) = composer(cx) else { return };
    c.update(cx, |s, cx| {
        s.set_selected_range(from..to, cx);
        s.replace(insert, window, cx);
        s.focus(window, cx);
    });
}

/// `moveCommandCursor`.
fn move_cursor(at: usize, window: &mut Window, cx: &mut App) {
    let Some(c) = composer(cx) else { return };
    c.update(cx, |s, cx| {
        s.set_selected_range(at..at, cx);
        s.focus(window, cx);
    });
}

/// `setContent`: the whole text, the cursor at its end.
fn set_text(text: String, window: &mut Window, cx: &mut App) {
    let Some(c) = composer(cx) else { return };
    c.update(cx, |s, cx| {
        s.set_value(text, window, cx);
        let end = s.value().len();
        s.set_selected_range(end..end, cx);
        s.focus(window, cx);
    });
}

fn current_text(cx: &App) -> String {
    composer(cx)
        .map(|c| c.read(cx).value().to_string())
        .unwrap_or_default()
}

// --------------------------------------------------------------- picking

/// `pick(command, path)`: the bar for the command, its start in the box.
fn pick(command: v0::ApplicationCommand, path: &[String], window: &mut Window, cx: &mut App) {
    // (0067) it opens its bot's activity: the start card, nothing is sent
    if zrzur_core::room_app::is_entry(&command.id) {
        let state = now(cx).and_then(|p| p.state.as_ref()?.upgrade());
        if current_text(cx).starts_with('/') {
            g(cx).dismissed = true;
            set_text(String::new(), window, cx);
            // a text set from here is no edit: its draft would come back
            let channel = g(cx).channel.clone();
            crate::logic::stores()
                .lock()
                .update("draft", |st| st.draft.clear_draft(&channel));
        }
        if let Some(state) = state {
            crate::ui::room_apps::launch(&state, &command.application_id, cx);
        }
        return;
    }
    let app = application_of(&command, cx);
    let start = ct::command_start(&command, path, &lang());
    {
        let p = g(cx);
        p.dismissed = false;
        p.chosen = Some((command, app));
        p.bar = Some(Bar::new());
        // the text below is the bar's own, not an edit that resets it
        p.text = start.clone();
    }
    set_text(start, window, cx);
    cx.refresh_windows();
}

/// `pickBuiltin`: its word, then the text after it.
fn pick_builtin(b: &builtins::Builtin, window: &mut Window, cx: &mut App) {
    g(cx).dismissed = true;
    set_text(format!("/{} ", b.name), window, cx);
}

fn pick_entry(e: Entry, window: &mut Window, cx: &mut App) {
    match e {
        Entry::Bot(c, _) => pick(c, &[], window, cx),
        Entry::Builtin(b) => pick_builtin(&b, window, cx),
    }
}

/// `close`: Escape or Cancel; the text stays.
fn close(cx: &mut App) {
    let p = g(cx);
    p.dismissed = true;
    p.chosen = None;
    p.bar = None;
    cx.refresh_windows();
}

fn loaded(cx: &App, key: &str) -> Option<v0::ServerCommands> {
    match store(cx)?.commands.get(key)? {
        CommandsLoad::Ready(list) => Some(list.clone()),
        _ => None,
    }
}

fn application_of(c: &v0::ApplicationCommand, cx: &App) -> Option<v0::CommandApplication> {
    let p = now(cx)?;
    let state = p.state.as_ref()?.upgrade()?;
    let key = commands_key(state.read(cx), &p.channel)?;
    loaded(cx, &key)?
        .applications
        .into_iter()
        .find(|a| a.id == c.application_id)
}

fn channel_nsfw(s: &AppState, channel: &str) -> bool {
    match s.store.channels.get(channel) {
        Some(v0::Channel::TextChannel { nsfw, .. }) | Some(v0::Channel::Group { nsfw, .. }) => {
            *nsfw
        }
        _ => false,
    }
}

/// Every copy usable here (for a command found by its id).
fn every_usable(list: &v0::ServerCommands, nsfw: bool) -> Vec<v0::ApplicationCommand> {
    list.commands
        .iter()
        .filter(|c| matches!(c.kind, v0::ApplicationCommandType::ChatInput) && (!c.nsfw || nsfw))
        .cloned()
        .collect()
}

// ------------------------------------------------------------------ keys

fn on_key(key: &str, mods: &gpui::Modifiers, window: &mut Window, cx: &mut App) {
    if mods.control || mods.alt || mods.platform {
        return;
    }
    // the message box being typed in
    let focused = cx.try_global::<Pickers>().and_then(|all| {
        all.by
            .iter()
            .find(|(_, p)| {
                p.composer
                    .as_ref()
                    .and_then(|w| w.upgrade())
                    .is_some_and(|c| c.read(cx).focus_handle(cx).is_focused(window))
            })
            .map(|(id, _)| *id)
    });
    if !select(focused, cx) {
        return;
    }
    let Some(p) = now(cx) else { return };
    if p.show_list && p.chosen.is_none() {
        let n = p.entries.len();
        let picked = p.entries.get(p.active).cloned();
        match key {
            "up" | "down" if n > 0 => {
                let at = window.mouse_position();
                let p = g(cx);
                p.rest = at;
                p.active = if key == "down" {
                    (p.active + 1) % n
                } else {
                    (p.active + n - 1) % n
                };
                // the title is the list's first child: row i is child i + 1
                p.scroll.scroll_to_item(p.active + 1);
            }
            "enter" | "tab" if !mods.shift => {
                if let Some(e) = picked {
                    pick_entry(e, window, cx);
                }
            }
            "escape" => close(cx),
            _ => return,
        }
        cx.stop_propagation();
        cx.refresh_windows();
        return;
    }
    let Some(bar) = p.bar.as_ref().filter(|_| p.chosen.is_some()) else {
        return;
    };
    let n = bar.suggestions.len();
    let (suggestions, highlight, here, fill, spans) = (
        bar.suggestions.clone(),
        bar.highlight,
        bar.here.clone(),
        bar.fill.clone(),
        bar.spans.clone(),
    );
    match key {
        "up" | "down" if n > 0 => {
            let at = window.mouse_position();
            let p = g(cx);
            p.rest = at;
            if let Some(b) = p.bar.as_mut() {
                b.highlight = if key == "down" {
                    (b.highlight + 1) % n
                } else {
                    (b.highlight + n - 1) % n
                };
                // after the title
                p.values_scroll.scroll_to_item(b.highlight + 1);
            }
        }
        "enter" | "tab" if n > 0 && !mods.shift => {
            let s = suggestions.get(highlight).or(suggestions.first()).cloned();
            if let (Some(s), Some(span)) = (s, here) {
                choose(&span, &s.insert, window, cx);
            }
        }
        "tab" if !fill.is_empty() => {
            let all = fill;
            let l = lang();
            let index = here
                .as_ref()
                .and_then(|h| all.iter().position(|o| l.option(o) == h.name));
            let has = |o: &v0::ApplicationCommandOption| {
                spans
                    .iter()
                    .any(|s| s.name == l.option(o) && !s.value.is_empty())
            };
            let next = match index {
                None => all
                    .iter()
                    .find(|o| o.required && !has(o))
                    .unwrap_or(&all[0])
                    .clone(),
                Some(i) => {
                    let n = all.len();
                    all[if mods.shift {
                        (i + n - 1) % n
                    } else {
                        (i + 1) % n
                    }]
                    .clone()
                }
            };
            go_to(&next, window, cx);
        }
        "enter" if !mods.shift => run(window, cx),
        "escape" => close(cx),
        _ => return,
    }
    cx.stop_propagation();
    cx.refresh_windows();
}

/// `runActiveCommand`: the message box asks before sending its text. Runs
/// the chosen command, or chooses one typed in full (`/close`), and says
/// whether it took the text.
pub fn run_active(
    state: &Entity<AppState>,
    channel: &str,
    composer: &Entity<TextareaState>,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    if !select(Some(composer.entity_id()), cx) {
        return false;
    }
    if now(cx).is_some_and(|p| p.chosen.is_some() && p.channel == channel) {
        run(window, cx);
        return true;
    }
    choose_typed(state, channel, window, cx)
}

/// `chooseTyped`: `/name` then Enter with nothing chosen (the list closed or
/// not loaded yet) chooses that command; a second Enter after a note sends
/// the text.
fn choose_typed(
    state: &Entity<AppState>,
    channel: &str,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let Some(key) = commands_key(state.read(cx), channel) else {
        return false;
    };
    let text = current_text(cx);
    let one_word = text.strip_prefix('/').is_some_and(|r| {
        let r = r.trim_end();
        !r.is_empty() && !r.contains(char::is_whitespace)
    });
    if !one_word || text.contains('\n') {
        return false;
    }
    let nsfw = channel_nsfw(state.read(cx), channel);
    let list = loaded(cx, &key);
    let usable = list
        .as_ref()
        .map(|l| ct::usable(&l.commands, nsfw))
        .unwrap_or_default();
    let l = lang();
    // `/shrug` alone is sent at once, unless a bot here has that name
    if builtins::command(&text).is_some()
        && !(list.is_some() && ct::typed_in_full(&text, &usable, &l).is_some())
    {
        return false;
    }
    let note = now(cx).and_then(|p| p.typed_note.clone());
    if let Some((t_, n)) = &note
        && *t_ == text
        && *n != Note::Loading
    {
        g(cx).typed_note = None;
        return false;
    }
    if note.as_ref().is_some_and(|(_, n)| *n == Note::Loading) {
        return true;
    }
    if list.is_none() {
        // still loading: the list comes, then the command is chosen
        g(cx).typed_note = Some((text.clone(), Note::Loading));
        if let Some(CommandsLoad::Failed) = store(cx).and_then(|s| s.commands.get(&key)) {
            store_mut(cx).commands.remove(&key);
        }
        load_commands(state, channel, cx);
        let (who, handle) = (current_box(cx), window.window_handle());
        cx.spawn(async move |cx: &mut gpui::AsyncApp| {
            for _ in 0..200 {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                let done = cx.update(|cx| match store(cx).and_then(|s| s.commands.get(&key)) {
                    Some(CommandsLoad::Ready(_)) => Some(true),
                    Some(CommandsLoad::Failed) => Some(false),
                    _ => None,
                });
                let Some(ok) = done else { continue };
                let _ = cx.update(|cx| {
                    if !select(who, cx) {
                        return;
                    }
                    let still = now(cx).is_some_and(|p| {
                        p.typed_note
                            .as_ref()
                            .is_some_and(|(t_, n)| *t_ == text && *n == Note::Loading)
                    });
                    if !still {
                        return;
                    }
                    let found = ok.then(|| loaded(cx, &key)).flatten().and_then(|l| {
                        ct::typed_in_full(&text, &ct::usable(&l.commands, nsfw), &lang()).cloned()
                    });
                    match found {
                        Some(command) => {
                            g(cx).typed_note = None;
                            // its own window, in front or not
                            let _ =
                                handle.update(cx, |_, window, cx| pick(command, &[], window, cx));
                        }
                        None => {
                            g(cx).typed_note =
                                Some((text.clone(), if ok { Note::Missing } else { Note::Failed }))
                        }
                    }
                    cx.refresh_windows();
                });
                return;
            }
        })
        .detach();
        cx.refresh_windows();
        return true;
    }
    let Some(command) = ct::typed_in_full(&text, &usable, &l).cloned() else {
        return false;
    };
    pick(command, &[], window, cx);
    true
}

// ------------------------------------------------------------- the bar

/// `goTo`: the cursor into an option, `name:` added at the end if needed.
fn go_to(option: &v0::ApplicationCommandOption, window: &mut Window, cx: &mut App) {
    let label = lang().option(option);
    let text = current_text(cx);
    let span = now(cx)
        .and_then(|p| p.bar.as_ref())
        .and_then(|b| b.spans.iter().find(|s| s.name == label).cloned());
    match ct::go_to(&text, span.as_ref(), &label) {
        ct::GoTo::Cursor(at) => move_cursor(at, window, cx),
        ct::GoTo::Append(add) => {
            // the bar's own edit: what it says stays
            g(cx).text = format!("{text}{add}");
            edit(text.len(), text.len(), add, window, cx)
        }
    }
}

/// `choose(suggestion)`: the value of the option the cursor is in.
fn choose(span: &OptionSpan, insert: &str, window: &mut Window, cx: &mut App) {
    let text = current_text(cx);
    let (range, insert) = ct::fill(&text, span, insert);
    edit(range.start, range.end, insert, window, cx);
}

/// `chooseSub`: the sub-command's words and its first required option.
fn choose_sub(sub: &v0::ApplicationCommandOption, window: &mut Window, cx: &mut App) {
    let Some((command, _)) = now(cx).and_then(|p| p.chosen.clone()) else {
        return;
    };
    let text = current_text(cx);
    let l = lang();
    let mut path: Vec<String> = ct::level(&command, &text, &l)
        .path
        .iter()
        .map(|o| l.option(o))
        .collect();
    path.push(l.option(sub));
    let start = ct::command_start(&command, &path, &l);
    g(cx).text = start.clone();
    set_text(start, window, cx);
}

/// What the person can pick values from here.
fn directory(state: &AppState, channel: &str) -> Directory {
    let mut d = Directory {
        yes: t("Yes").into_owned(),
        no: t("No").into_owned(),
        ..Default::default()
    };
    let Some(server) = crate::ui::settings::server::channel::server_of(state, channel) else {
        return d;
    };
    if let Some(sv) = state.store.servers.get(&server) {
        d.channels = sv
            .channels
            .iter()
            .filter_map(|id| match state.store.channels.get(id)? {
                v0::Channel::TextChannel { name, voice, .. }
                    if perms::can(&state.store, id, Permission::ViewChannel) =>
                {
                    Some((id.clone(), name.clone(), voice.is_some()))
                }
                _ => None,
            })
            .collect();
    }
    d.members = state
        .store
        .members
        .keys()
        .filter(|(sv, _)| *sv == server)
        .map(|(_, u)| {
            let user = state.store.users.get(u).map(|x| x.username.clone());
            (
                u.clone(),
                crate::ui::people::name_in(&state.store, u, Some(server.as_str())),
                user,
            )
        })
        .collect();
    d.members
        .sort_by(|a, b| zrzur_logic::common::arabic_fold::compare_names(&a.1, &b.1));
    d.roles = crate::ui::settings::server::channel::ordered_roles(state, &server)
        .into_iter()
        .map(|(id, r)| (id, r.name))
        .collect();
    d
}

/// `run`: checks the values, then sends the command; the text stays and
/// the bar says what is wrong when something is.
fn run(window: &mut Window, cx: &mut App) {
    let Some(p) = now(cx) else { return };
    let Some((command, _)) = p.chosen.clone() else {
        return;
    };
    let channel = p.channel.clone();
    let Some(state) = app_state(cx) else { return };
    if p.bar.as_ref().is_some_and(|b| b.sending) {
        return;
    }
    let text = current_text(cx);
    let l = lang();
    let level = ct::level(&command, &text, &l);
    let set_error = |e: String, cx: &mut App| {
        if let Some(b) = g(cx).bar.as_mut() {
            b.error = Some(e);
        }
        cx.refresh_windows();
    };
    if level.choosing_sub() {
        set_error(t("Choose a sub-command first.").into_owned(), cx);
        return;
    }
    let names: Vec<String> = level.fill().iter().map(|o| l.option(o)).collect();
    let spans = ct::parse_options(&text, level.prefix, &names);
    let held = p.bar.as_ref().map(|b| b.held.clone()).unwrap_or_default();
    let dir = directory(state.read(cx), &channel);
    match ct::collect(level.fill(), &spans, &dir, &held, &l, false) {
        Err((e, i)) => {
            let option = level.fill()[i].clone();
            if let Some(b) = g(cx).bar.as_mut() {
                b.show_missing = true;
            }
            set_error(e, cx);
            go_to(&option, window, cx);
        }
        Ok(leaf) => {
            let options = ct::wrap(&level.path, leaf);
            if let Some(b) = g(cx).bar.as_mut() {
                b.sending = true;
                b.error = None;
            }
            cx.refresh_windows();
            let id = command.id.clone();
            let (who, handle) = (current_box(cx), window.window_handle());
            let (ch, sent) = (channel.clone(), text.clone());
            super::run_command_then(
                &state,
                &channel,
                &command,
                options,
                Box::new(move |result, cx| {
                    // the command is not kept as this channel's draft, also
                    // when the person has gone to another one meanwhile
                    if result.is_ok() {
                        let stores = crate::logic::stores();
                        let mut stores = stores.lock();
                        if stores.draft.get_draft(&ch).content.as_deref() == Some(sent.as_str()) {
                            stores.draft.clear_draft(&ch);
                        }
                    }
                    let same = select(who, cx)
                        && now(cx).is_some_and(|p| {
                            p.channel == ch && p.chosen.as_ref().is_some_and(|(c, _)| c.id == id)
                        });
                    if !same {
                        return;
                    }
                    match result {
                        Ok(()) => {
                            {
                                let p = g(cx);
                                p.chosen = None;
                                p.bar = None;
                                p.text = String::new();
                            }
                            // its own window: `active_window()` is none while
                            // another app is in front, and the command stayed
                            let _ = handle
                                .update(cx, |_, window, cx| set_text(String::new(), window, cx));
                        }
                        Err(kind) => {
                            if let Some(b) = g(cx).bar.as_mut() {
                                b.sending = false;
                                b.error = Some(if kind.as_deref() == Some("FailedValidation") {
                                    super::error_text(kind.as_deref())
                                } else {
                                    t("The command could not be used.").into_owned()
                                });
                            }
                        }
                    }
                    cx.refresh_windows();
                }),
                cx,
            );
        }
    }
}

/// A bot's suggestions arrived (`InteractionAutocompleteResult`).
pub fn on_autocomplete(id: &str, choices: &[v0::CommandOptionChoice], cx: &mut App) {
    let all = all(cx);
    let waiting = all
        .by
        .values_mut()
        .filter_map(|p| p.bar.as_mut())
        .find(|b| b.auto_wait.as_ref().is_some_and(|(w, _)| w == id));
    match waiting {
        Some(b) => {
            if b.auto_wait
                .as_ref()
                .is_some_and(|(_, round)| *round == b.auto_gen)
            {
                got_choices(b, choices.to_vec());
            }
        }
        None => {
            all.early.retain(|(i, _)| i != id);
            all.early.push((id.to_owned(), choices.to_vec()));
            if all.early.len() > 8 {
                all.early.remove(0);
            }
        }
    }
    cx.refresh_windows();
}

fn got_choices(b: &mut Bar, choices: Vec<v0::CommandOptionChoice>) {
    let l = lang();
    for c in &choices {
        b.held.auto.insert(
            l.choice(c),
            match &c.value {
                v0::CommandOptionValue::Integer(i) => json!(i),
                v0::CommandOptionValue::Number(n) => json!(n),
                v0::CommandOptionValue::String(s) => json!(s),
            },
        );
    }
    b.auto = if choices.is_empty() {
        Auto::Empty
    } else {
        Auto::Idle
    };
    b.auto_choices = choices;
    b.auto_wait = None;
}

/// Asks the bot for suggestions 250 ms after the last keystroke; a newer
/// one wins (`requestAutocomplete`).
fn ask_bot(
    state: &Entity<AppState>,
    channel: &str,
    command: &v0::ApplicationCommand,
    options: Vec<Value>,
    focused: String,
    round: u64,
    cx: &mut App,
) {
    let Some(api) = panels::api(state, cx) else {
        return;
    };
    let body = json!({
        "type": "Autocomplete",
        "application_id": command.application_id,
        "channel_id": channel,
        "command_id": command.id,
        "command_version": command.version,
        "options": options,
        "focused": focused,
        "nonce": super::nonce(),
        "locale": locale(),
    });
    let who = current_box(cx);
    let current = move |cx: &mut App| {
        select(who, cx)
            && now(cx)
                .and_then(|p| p.bar.as_ref())
                .is_some_and(|b| b.auto_gen == round)
    };
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        cx.background_executor()
            .timer(Duration::from_millis(250))
            .await;
        if !cx.update(|cx| current(cx)) {
            return;
        }
        let result = panels::call(async move { api.interaction_autocomplete(&body).await }).await;
        let id = cx.update(|cx| {
            if !current(cx) {
                return None;
            }
            match result {
                Ok(accepted) => {
                    let id = accepted["_id"].as_str().unwrap_or_default().to_owned();
                    let early = &mut all(cx).early;
                    let came = early
                        .iter()
                        .position(|(e, _)| *e == id)
                        .map(|i| early.remove(i).1);
                    let b = g(cx).bar.as_mut()?;
                    if let Some(choices) = came {
                        got_choices(b, choices);
                        cx.refresh_windows();
                        return None;
                    }
                    b.auto_wait = Some((id.clone(), round));
                    Some(id)
                }
                Err(_) => {
                    let b = g(cx).bar.as_mut()?;
                    b.auto = Auto::Failed;
                    b.auto_choices.clear();
                    cx.refresh_windows();
                    None
                }
            }
        });
        let Some(id) = id else { return };
        // `3000 + GRACE_MS`: the bot did not answer
        cx.background_executor()
            .timer(Duration::from_millis(4500))
            .await;
        let _ = cx.update(|cx| {
            if select(who, cx)
                && let Some(b) = g(cx).bar.as_mut()
                && b.auto_wait
                    .as_ref()
                    .is_some_and(|(w, gn)| *w == id && *gn == round)
            {
                b.auto_wait = None;
                b.auto = Auto::Silent;
                b.auto_choices.clear();
                cx.refresh_windows();
            }
        });
    })
    .detach();
}

/// `upload`: a file for the attachment option the cursor is in.
fn upload(span: OptionSpan, window: &mut Window, cx: &mut App) {
    let Some(state) = app_state(cx) else { return };
    if now(cx)
        .and_then(|p| p.bar.as_ref())
        .is_some_and(|b| b.uploading)
    {
        return;
    }
    let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some(t("Choose a file").into_owned().into()),
    });
    // where the file goes: this option of this command here
    let (who, handle) = (current_box(cx), window.window_handle());
    let Some(target) =
        now(cx).and_then(|p| Some((p.channel.clone(), p.chosen.as_ref()?.0.id.clone())))
    else {
        return;
    };
    let here = move |cx: &mut App| {
        select(who, cx)
            && now(cx).is_some_and(|p| {
                p.channel == target.0 && p.chosen.as_ref().is_some_and(|(c, _)| c.id == target.1)
            })
    };
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let Ok(Ok(Some(paths))) = rx.await else {
            return;
        };
        let Some(path) = paths.into_iter().next() else {
            return;
        };
        let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            return;
        };
        // off the main thread: a large file must not stop the app
        let Ok(bytes) = cx
            .background_executor()
            .spawn(async move { std::fs::read(&path) })
            .await
        else {
            return;
        };
        let setup = cx.update(|cx| {
            if !here(cx) {
                return None;
            }
            if let Some(b) = g(cx).bar.as_mut() {
                b.uploading = true;
                b.error = None;
            }
            cx.refresh_windows();
            let files_url = state
                .read(cx)
                .config
                .as_ref()
                .and_then(|c| c.files_url())
                .unwrap_or_default();
            panels::api(&state, cx).map(|api| (api, files_url))
        });
        let Some((api, files_url)) = setup else {
            return;
        };
        let mime = zrzur_core::client::content_type_of(&name);
        let up_name = name.clone();
        let result = panels::call(async move {
            api.upload(&files_url, "attachments", &up_name, &bytes, mime)
                .await
        })
        .await;
        let _ = cx.update(|cx| {
            // another command or channel by now: the file goes nowhere
            if !here(cx) {
                return;
            }
            let Some(b) = g(cx).bar.as_mut() else { return };
            b.uploading = false;
            match result {
                Ok(id) => {
                    b.held.uploads.insert(name.clone(), id);
                    // the text may have changed meanwhile: where the option is now
                    let Some((command, _)) = now(cx).and_then(|p| p.chosen.clone()) else {
                        return;
                    };
                    let (text, l) = (current_text(cx), lang());
                    let level = ct::level(&command, &text, &l);
                    let names: Vec<String> = level.fill().iter().map(|o| l.option(o)).collect();
                    if let Some(at) = ct::parse_options(&text, level.prefix, &names)
                        .into_iter()
                        .find(|s| s.name == span.name)
                    {
                        let _ = handle.update(cx, |_, window, cx| choose(&at, &name, window, cx));
                    }
                }
                Err(_) => {
                    b.error =
                        Some(t("The file could not be uploaded. It may be too large.").into_owned())
                }
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

// ---------------------------------------------------------------- drawing

/// The dock's look (`surface`): as the message box below.
fn surface(d: gpui::Div) -> gpui::Div {
    d.flex_none()
        .mx(px(16.))
        .mb(px(8.))
        .rounded(px(12.))
        .border_1()
        .border_color(tokens::dock_border())
        .bg(tokens::sheen(tokens::dock_bg()))
        .overflow_hidden()
}

fn title(text: String) -> gpui::Div {
    panels::start_text(div())
        .px(px(8.))
        .py(px(4.))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(z::fg_muted())
        .child(text)
}

fn empty_line(text: String) -> gpui::Div {
    panels::start_text(div())
        .px(px(8.))
        .py(px(8.))
        .text_size(px(13.))
        .text_color(z::fg_muted())
        .child(text)
}

/// Whether the pointer really moved since a key or new text chose the row.
fn moved(to: gpui::Point<gpui::Pixels>, cx: &mut App) -> bool {
    if now(cx).is_none_or(|p| p.rest == to) {
        return false;
    }
    g(cx).rest = to;
    true
}

/// The bots of this server or chat with the commands of each, for the
/// launcher; `None`: on its way, `Err`: it did not come (asked again by
/// [`apps_again`]). It keeps nothing of its own.
pub(crate) fn apps_here(
    state: &Entity<AppState>,
    channel: &str,
    cx: &mut App,
) -> Option<Result<Vec<(v0::CommandApplication, Vec<v0::ApplicationCommand>)>, ()>> {
    let Some(key) = commands_key(state.read(cx), channel) else {
        return Some(Ok(vec![]));
    };
    load_commands(state, channel, cx);
    match store(cx)?.commands.get(&key)? {
        CommandsLoad::Loading => None,
        CommandsLoad::Failed => Some(Err(())),
        CommandsLoad::Ready(list) => Some(Ok(by_app(list, channel_nsfw(state.read(cx), channel)))),
    }
}

/// Those that did not come are asked for once more
pub(crate) fn apps_again(state: &Entity<AppState>, channel: &str, cx: &mut App) {
    if let Some(key) = commands_key(state.read(cx), channel)
        && matches!(
            store(cx).and_then(|s| s.commands.get(&key)),
            Some(CommandsLoad::Failed)
        )
    {
        store_mut(cx).commands.remove(&key);
    }
    load_commands(state, channel, cx);
}

/// The bots that have a command one may use, by name, each with its commands
fn by_app(
    list: &v0::ServerCommands,
    nsfw: bool,
) -> Vec<(v0::CommandApplication, Vec<v0::ApplicationCommand>)> {
    let usable = ct::usable(&list.commands, nsfw);
    let mut apps: Vec<_> = list
        .applications
        .iter()
        .map(|a| {
            (
                a.clone(),
                usable
                    .iter()
                    .filter(|c| c.application_id == a.id)
                    .cloned()
                    .collect::<Vec<_>>(),
            )
        })
        .filter(|(_, c)| !c.is_empty())
        .collect();
    apps.sort_by_key(|(a, _)| app_name(a).to_lowercase());
    apps
}

/// Name and line of a command as the list shows them
pub(crate) fn words_of(c: &v0::ApplicationCommand) -> (String, String) {
    (lang().command(c), lang().command_text(c))
}

/// `CommandRow`: 6 × 8, radius 6, the hover colour when active: the one of
/// floating panels, as in the menus (the sidebar's is this panel's own colour
/// in some themes, so the chosen row could not be seen).
pub(crate) fn command_row(id: SharedString, active: bool) -> gpui::Stateful<gpui::Div> {
    row()
        .id(id)
        .flex_none()
        .items_center()
        .gap(px(10.))
        .px(px(8.))
        .py(px(6.))
        .rounded(px(6.))
        .cursor_pointer()
        .when(active, |d| d.bg(crate::ui::menus::look::float_hover()))
}

/// `CommandText`: the name, then a muted line.
pub(crate) fn command_text(name: String, line: Option<String>) -> gpui::Div {
    v_flex()
        .flex_1()
        .min_w_0()
        .text_color(z::fg_primary())
        .child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_size(px(14.))
                .child(match name.chars().find(|c| c.is_alphabetic()) {
                    // the slash stands before an Arabic name, not after it
                    Some('\u{590}'..='\u{8FF}') => format!("\u{200F}{name}\u{200F}"),
                    _ => format!("\u{2068}{name}\u{2069}"),
                }),
        )
        .children(line.filter(|l| !l.is_empty()).map(|l| {
            panels::start_text(div())
                .text_size(px(13.))
                .text_color(z::fg_muted())
                .truncate()
                .child(l)
        }))
}

/// `AppAvatar`: the bot's picture (its default one when it has none).
pub(crate) fn app_avatar(
    state: &AppState,
    app: Option<&v0::CommandApplication>,
    size: f32,
    p: &crate::theme::Palette,
) -> AnyElement {
    let url = app.and_then(|a| crate::ui::avatar::user_avatar(state, &a.id, None));
    crate::ui::avatar::avatar(url, size, p, None)
}

pub(crate) fn app_name(a: &v0::CommandApplication) -> String {
    a.display_name.clone().unwrap_or_else(|| a.username.clone())
}

/// The picker and the bar for `channel`'s message box, worked out from its
/// text and cursor; `None` when the text is no command.
pub fn render(
    state: &Entity<AppState>,
    channel: &str,
    composer_entity: &Entity<TextareaState>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let (text, cursor) = {
        let c = composer_entity.read(cx);
        (c.value().to_string(), c.cursor())
    };
    let l = lang();
    let changed;
    // ---- what changed since the last drawing (the web's effects)
    {
        let pointer = window.mouse_position();
        let id = composer_entity.entity_id();
        let every = all(cx);
        if !every.by.contains_key(&id) {
            // message boxes that are gone take their pickers along
            every
                .by
                .retain(|_, p| p.composer.as_ref().is_some_and(|c| c.upgrade().is_some()));
            every.by.insert(id, Picker::default());
        }
        every.current = Some(id);
        let p = g(cx);
        p.composer = Some(composer_entity.downgrade());
        p.state = Some(state.downgrade());
        if p.channel != channel {
            *p = Picker {
                composer: p.composer.take(),
                state: p.state.take(),
                rest: pointer,
                ..Default::default()
            };
            p.channel = channel.to_owned();
            p.text = text.clone();
        }
        changed = p.text != text;
        if changed {
            if !text.starts_with('/') {
                p.dismissed = false;
                p.chosen = None;
                p.bar = None;
                p.app_filter = None;
            }
            p.active = 0;
            p.rest = pointer;
            // a new search shows its first matches, never the middle
            p.scroll.set_offset(gpui::point(px(0.), px(0.)));
            if p.typed_note.as_ref().is_some_and(|(t_, _)| *t_ != text) {
                p.typed_note = None;
            }
            if let Some(b) = p.bar.as_mut() {
                b.error = None;
            }
            p.text = text.clone();
        }
        // the command word was edited away: back to the list
        if let Some((c, _)) = &p.chosen {
            if !ct::names_command(&text, c, &l) {
                p.chosen = None;
                p.bar = None;
            }
        }
    }
    let key = commands_key(state.read(cx), channel);
    if let Some(k) = &key
        && (text.starts_with('/') || super::has_request(channel))
    {
        // a list that could not load is asked for again as the person types
        if changed
            && matches!(
                store(cx).and_then(|s| s.commands.get(k)),
                Some(CommandsLoad::Failed)
            )
        {
            store_mut(cx).commands.remove(k);
        }
        load_commands(state, channel, cx);
        // a clicked command whose list cannot load is dropped (the next click
        // asks for the list again): kept, it filled in a later chat's box
        if matches!(
            store(cx).and_then(|s| s.commands.get(k)),
            Some(CommandsLoad::Failed)
        ) && super::take_request(channel).is_some()
        {
            store_mut(cx).commands.remove(k);
        }
    }
    let list = key.as_deref().and_then(|k| loaded(cx, k));
    let nsfw = channel_nsfw(state.read(cx), channel);
    let usable = list
        .as_ref()
        .map(|l| ct::usable(&l.commands, nsfw))
        .unwrap_or_default();
    // (G-036) a command mention was clicked: that command, its path
    if key.is_some()
        && let Some(list) = &list
        && let Some((id, path)) = super::take_request(channel)
    {
        if let Some(command) = every_usable(list, nsfw).into_iter().find(|c| c.id == id) {
            pick(command, &path, window, cx);
            return None;
        }
    }
    // `/name ` typed or pasted in full: chosen without the list
    {
        let p = now(cx).expect("render selects it");
        if p.chosen.is_none()
            && !p.dismissed
            && key.is_some()
            && let Some(c) = ct::typed_with_space(&text, &usable, &l).cloned()
        {
            let app = list.as_ref().and_then(|list| {
                list.applications
                    .iter()
                    .find(|a| a.id == c.application_id)
                    .cloned()
            });
            let p = g(cx);
            p.chosen = Some((c, app));
            p.bar = Some(Bar::new());
        }
    }

    let (typed_note, chosen, filter, dismissed, active) = {
        let p = now(cx).expect("render selects it");
        (
            p.typed_note.clone(),
            p.chosen.clone(),
            p.app_filter.clone(),
            p.dismissed,
            p.active,
        )
    };
    let mut out: Vec<AnyElement> = vec![];
    // ---- the note about `/name` + Enter
    if let Some((_, note)) = &typed_note {
        let words = match note {
            Note::Loading => "Loading the commands…",
            Note::Missing => "No command has this name. Press Enter again to send it as a message.",
            Note::Failed => {
                "Couldn't load the commands. Press Enter again to send it as a message."
            }
        };
        out.push(
            surface(v_flex().p(px(6.)))
                .child(empty_line(t(words).into_owned()))
                .into_any_element(),
        );
    }

    if let Some((command, app)) = chosen {
        out.extend(bar(
            state,
            channel,
            &command,
            app.as_ref(),
            &text,
            cursor,
            window,
            cx,
        ));
        g(cx).show_list = false;
    } else {
        // ---- the list
        let typing_slash = text.starts_with('/') && !text.contains('\n');
        let typing_command = key.is_some() && typing_slash;
        let q = ct::query(&text);
        let matches = if typing_command {
            ct::matching(&usable, &q, filter.as_deref(), &l)
        } else {
            vec![]
        };
        let builtins = if typing_slash && filter.is_none() && !text.contains(char::is_whitespace) {
            builtins::matches(&q)
        } else {
            vec![]
        };
        let entries: Vec<Entry> = matches
            .into_iter()
            .map(|(c, n)| Entry::Bot(c, n))
            .chain(builtins.into_iter().map(Entry::Builtin))
            .collect();
        let show = typing_slash
            && !dismissed
            && (!entries.is_empty() || (typing_command && filter.is_some()));
        let active = active.min(entries.len().saturating_sub(1));
        let apps: Vec<v0::CommandApplication> = list
            .as_ref()
            .map(|list| {
                list.applications
                    .iter()
                    .filter(|a| usable.iter().any(|c| c.application_id == a.id))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        {
            let p = g(cx);
            p.entries = entries.clone();
            p.show_list = show;
            p.active = active;
        }
        if show {
            // `min(320px, 50vh)`
            let tallest = (f32::from(window.viewport_size().height) * 0.5).min(320.);
            out.push(list_panel(
                state,
                &entries,
                active,
                &apps,
                filter.as_deref(),
                list.as_ref(),
                tallest,
                cx,
            ));
        }
    }
    let who = composer_entity.entity_id();
    (!out.is_empty()).then(|| {
        v_flex()
            .relative()
            .w_full()
            .flex_none()
            .children(out)
            .child(
                // the pointer over this picker: what its rows do is about
                // this message box (before their own listeners run)
                gpui::canvas(
                    |bounds, _, _| bounds,
                    move |_, bounds, window, _| {
                        window.on_mouse_event(move |ev: &gpui::MouseMoveEvent, phase, _, cx| {
                            if phase == gpui::DispatchPhase::Capture
                                && bounds.contains(&ev.position)
                            {
                                select(Some(who), cx);
                            }
                        });
                        window.on_mouse_event(move |ev: &gpui::MouseDownEvent, phase, _, cx| {
                            if phase == gpui::DispatchPhase::Capture
                                && bounds.contains(&ev.position)
                            {
                                select(Some(who), cx);
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
            .into_any_element()
    })
}

fn list_panel(
    state: &Entity<AppState>,
    entries: &[Entry],
    active: usize,
    apps: &[v0::CommandApplication],
    filter: Option<&str>,
    list: Option<&v0::ServerCommands>,
    tallest: f32,
    cx: &mut App,
) -> AnyElement {
    let scroll = g(cx).scroll.clone();
    let pal = crate::ui::colors(cx);
    let s = state.read(cx);
    let application = |id: &str| list.and_then(|l| l.applications.iter().find(|a| a.id == id));
    let rail = (apps.len() > 1).then(|| {
        let button =
            |id: SharedString, on: bool, tip: String, child: AnyElement, pick: Option<String>| {
                div()
                    .id(id)
                    .flex_none()
                    .size(px(36.))
                    .rounded(px(10.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .when(on, |d| d.bg(z::nav_selected()))
                    .when(!on, |d| {
                        d.hover(|d| d.bg(crate::ui::menus::look::float_hover()))
                    })
                    .tooltip(crate::ui::kit::tooltip::tooltip(tip))
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        cx.stop_propagation();
                        let p = g(cx);
                        p.app_filter = pick.clone();
                        p.active = 0;
                        p.scroll.set_offset(gpui::point(px(0.), px(0.)));
                        if let Some(c) = composer(cx) {
                            c.update(cx, |s, cx| s.focus(window, cx));
                        }
                        cx.refresh_windows();
                    })
                    .child(child)
            };
        let all_on = filter.is_none();
        // `Rail`: from the top, scrolls on its own when it is the longer one
        v_flex()
            .id("command-rail")
            .flex_none()
            .min_h_0()
            .justify_start()
            .items_center()
            .gap(px(4.))
            .p(px(6.))
            .overflow_y_scroll()
            .border_color(z::border_subtle())
            .when(!crate::ui::is_rtl(), |d| d.border_r_1())
            .when(crate::ui::is_rtl(), |d| d.border_l_1())
            .child(button(
                "command-rail-all".into(),
                all_on,
                t("All apps").into_owned(),
                crate::ui::kit::icon::icon(
                    "squares-four",
                    20.,
                    if all_on {
                        z::fg_primary()
                    } else {
                        z::fg_muted()
                    },
                ),
                None,
            ))
            .children(apps.iter().map(|a| {
                button(
                    SharedString::from(format!("command-rail-{}", a.id)),
                    filter == Some(a.id.as_str()),
                    app_name(a),
                    app_avatar(s, Some(a), 28., &pal),
                    Some(a.id.clone()),
                )
            }))
    });
    let heading = filter
        .and_then(application)
        .map(app_name)
        .unwrap_or_else(|| t("Commands").into_owned());
    let rows = entries.iter().enumerate().map(|(i, e)| {
        let entry = e.clone();
        let (id, body): (SharedString, Vec<AnyElement>) = match e {
            Entry::Bot(c, name) => {
                let app = application(&c.application_id);
                (
                    format!("command-{}", c.id).into(),
                    vec![
                        app_avatar(s, app, 28., &pal),
                        command_text(format!("/{name}"), Some(lang().command_text(c)))
                            .into_any_element(),
                        div()
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(z::fg_muted())
                            .children(app.map(app_name))
                            .into_any_element(),
                    ],
                )
            }
            Entry::Builtin(b) => (
                format!("builtin-command-{}", b.name).into(),
                vec![
                    // the mark of a built-in command, the size of a bot's picture
                    div()
                        .size(px(28.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(crate::ui::kit::icon::icon(b.icon(), 18., z::fg_secondary()))
                        .into_any_element(),
                    command_text(format!("/{}", b.name), Some(b.description())).into_any_element(),
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .text_color(z::fg_muted())
                        .child("Zrzur")
                        .into_any_element(),
                ],
            ),
        };
        command_row(id, i == active)
            .on_mouse_move(move |ev, _, cx| {
                if moved(ev.position, cx) && now(cx).is_some_and(|p| p.active != i) {
                    g(cx).active = i;
                    cx.refresh_windows();
                }
            })
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                pick_entry(entry.clone(), window, cx);
            })
            .children(body)
            .into_any_element()
    });
    // `Panel`: the rail and the list stretch to the box's height (as tall as
    // its rows, at most `tallest`), so the list starts at the top and the
    // wheel scrolls it; before, both were centred and the list was cut from
    // the middle, with nothing to scroll (Maher 2026-12-20)
    surface(div().flex().flex_row()) // ltr-ok: the rail's side follows the language through its border
        .id("command-picker")
        .max_h(px(tallest))
        .map(|mut d| {
            d.style().align_items = Some(gpui::AlignItems::Stretch);
            d
        })
        .when(crate::ui::is_rtl(), |d| d.flex_row_reverse()) // ltr-ok: mirrored for Arabic
        .occlude()
        .children(rail)
        .child(
            v_flex()
                .id("command-list")
                .flex_1()
                .min_w_0()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&scroll)
                .p(px(6.))
                .child(title(heading))
                .when(entries.is_empty(), |d| {
                    d.child(empty_line(t("No commands match").into_owned()))
                })
                .children(rows),
        )
        .into_any_element()
}

/// `CommandBar` and the panels above it.
#[allow(clippy::too_many_arguments)]
fn bar(
    state: &Entity<AppState>,
    channel: &str,
    command: &v0::ApplicationCommand,
    app: Option<&v0::CommandApplication>,
    text: &str,
    cursor: usize,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let _ = window;
    let l = lang();
    let level = ct::level(command, text, &l);
    let choosing_sub = level.choosing_sub();
    let fill: Vec<v0::ApplicationCommandOption> = level.fill().to_vec();
    let names: Vec<String> = fill.iter().map(|o| l.option(o)).collect();
    let spans = ct::parse_options(text, level.prefix, &names);
    let here = ct::span_at_cursor(&spans, cursor).cloned();
    let current = here
        .as_ref()
        .and_then(|h| fill.iter().find(|o| l.option(o) == h.name))
        .cloned();
    let dir = directory(state.read(cx), channel);

    // ---- the bot's suggestions for an autocomplete option
    let auto_key = current.as_ref().filter(|o| o.autocomplete).map(|o| {
        (
            o.name.clone(),
            here.as_ref().map(|h| h.value.clone()).unwrap_or_default(),
        )
    });
    let was = now(cx)
        .expect("render selects it")
        .bar
        .as_ref()
        .and_then(|b| b.auto_key.clone());
    let current_key = current.as_ref().map(|o| {
        (
            o.name.clone(),
            here.as_ref().map(|h| h.value.clone()).unwrap_or_default(),
        )
    });
    if current_key != was {
        let held = now(cx)
            .expect("render selects it")
            .bar
            .as_ref()
            .map(|b| b.held.clone())
            .unwrap_or_default();
        let round = {
            let b = g(cx).bar.get_or_insert_with(Bar::new);
            b.auto_key = current_key.clone();
            b.auto_gen += 1;
            b.auto_wait = None;
            if auto_key.is_none() {
                b.auto = Auto::Idle;
                b.auto_choices.clear();
            } else {
                b.auto = Auto::Loading;
            }
            b.auto_gen
        };
        if let (Some(option), Some((_, typed))) =
            (current.as_ref().filter(|o| o.autocomplete), auto_key)
        {
            let mut leaf = ct::collect(&fill, &spans, &dir, &held, &l, true).unwrap_or_default();
            leaf.retain(|o| o["name"] != option.name);
            leaf.push(json!({ "name": option.name, "type": serde_json::to_value(option.kind).unwrap_or(Value::Null), "value": typed }));
            ask_bot(
                state,
                channel,
                command,
                ct::wrap(&level.path, leaf),
                option.name.clone(),
                round,
                cx,
            );
        }
    }

    let b = now(cx).expect("render selects it").bar.as_ref();
    let auto_choices = b.map(|b| b.auto_choices.clone()).unwrap_or_default();
    let auto = b.map_or(Auto::Idle, |b| b.auto);
    let suggestions = match (&current, &here) {
        (Some(o), Some(h)) => ct::suggestions(o, &h.value, &dir, &auto_choices, &l),
        _ => vec![],
    };
    let (error, sending, show_missing, uploading) = b.map_or((None, false, false, false), |b| {
        (b.error.clone(), b.sending, b.show_missing, b.uploading)
    });
    {
        let b = g(cx).bar.get_or_insert_with(Bar::new);
        if b.suggestions != suggestions {
            b.highlight = 0;
        }
        let fresh = b.suggestions != suggestions;
        if fresh {
            let at = window.mouse_position();
            g(cx).rest = at;
            g(cx).values_scroll.set_offset(gpui::point(px(0.), px(0.)));
        }
        let b = g(cx).bar.get_or_insert_with(Bar::new);
        b.suggestions = suggestions.clone();
        b.here = here.clone();
        b.fill = fill.clone();
        b.spans = spans.clone();
    }
    let highlight = now(cx)
        .expect("render selects it")
        .bar
        .as_ref()
        .map_or(0, |b| b.highlight);
    let pal = crate::ui::colors(cx);
    let s = state.read(cx);
    let mut out: Vec<AnyElement> = vec![];
    // `Stack`: `min(320px, 50vh)`, scrolls with the wheel
    let tallest = (f32::from(window.viewport_size().height) * 0.5).min(320.);
    let values_scroll = now(cx).expect("render selects it").values_scroll.clone();
    let stack = |id: &'static str| {
        surface(v_flex())
            .id(id)
            .max_h(px(tallest))
            .overflow_y_scroll()
            .occlude()
            .p(px(6.))
    };

    // ---- the sub-commands
    if choosing_sub {
        let subs = level.options.iter().map(|o| {
            let sub = o.clone();
            command_row(
                SharedString::from(format!("sub-command-{}-{}", command.id, o.name)),
                false,
            )
            .hover(|s| s.bg(crate::ui::menus::look::float_hover()))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                choose_sub(&sub, window, cx);
            })
            .child(command_text(l.option(o), Some(l.option_text(o))))
            .into_any_element()
        });
        out.push(
            stack("command-subs")
                .child(title(t("Choose a sub-command").into_owned()))
                .children(subs)
                .into_any_element(),
        );
    }
    // ---- where the bot's suggestions are
    if let Some(o) = current
        .as_ref()
        .filter(|o| o.autocomplete && suggestions.is_empty() && auto != Auto::Idle)
    {
        let words = match auto {
            Auto::Loading => "Asking the bot for suggestions…",
            Auto::Empty => "No suggestions match. You can still type a value.",
            Auto::Silent => "The bot did not answer. Type a value yourself.",
            _ => "Couldn't get suggestions. Type a value yourself.",
        };
        out.push(
            stack("command-auto")
                .child(title(l.option(o)))
                .child(empty_line(t(words).into_owned()))
                .into_any_element(),
        );
    }
    // ---- values for the option the cursor is in
    if let (Some(o), Some(span)) = (current.as_ref(), here.as_ref())
        && !suggestions.is_empty()
    {
        let rows = suggestions.iter().enumerate().map(|(i, sg)| {
            let (span, insert) = (span.clone(), sg.insert.clone());
            command_row(
                SharedString::from(format!("command-value-{}", sg.key)),
                i == highlight,
            )
            .on_mouse_move(move |ev, _, cx| {
                if moved(ev.position, cx)
                    && let Some(b) = g(cx).bar.as_mut().filter(|b| b.highlight != i)
                {
                    b.highlight = i;
                    cx.refresh_windows();
                }
            })
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                choose(&span, &insert, window, cx);
            })
            .child(command_text(sg.label.clone(), sg.detail.clone()))
            .into_any_element()
        });
        out.push(
            stack("command-values")
                .track_scroll(&values_scroll)
                .child(title(l.option(o)))
                .children(rows)
                .into_any_element(),
        );
    }
    // ---- the file of an attachment option
    if let (Some(o), Some(span)) = (current.as_ref(), here.as_ref())
        && matches!(o.kind, v0::CommandOptionType::Attachment)
    {
        let tok = crate::ui::frame::tok::current();
        let span_c = span.clone();
        out.push(
            surface(row())
                .items_center()
                .gap(px(12.))
                .p(px(4.))
                .text_size(px(13.))
                .text_color(z::fg_secondary())
                .child(
                    div()
                        .id("command-file")
                        .flex_none()
                        .min_h(px(32.))
                        .px(px(14.))
                        .flex()
                        .items_center()
                        .rounded(px(8.))
                        .bg(tokens::accent_fill())
                        .text_color(tok.on_accent)
                        .font_weight(FontWeight::SEMIBOLD)
                        .when(uploading, |d| d.opacity(0.7))
                        .when(!uploading, |d| {
                            d.cursor_pointer().hover(|d| d.bg(tok.accent_hover))
                        })
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            cx.stop_propagation();
                            upload(span_c.clone(), window, cx);
                        })
                        .child(
                            t(if uploading {
                                "Uploading…"
                            } else {
                                "Choose a file"
                            })
                            .into_owned(),
                        ),
                )
                .when(!span.value.is_empty(), |d| {
                    d.child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(format!("\u{2068}{}\u{2069}", span.value)),
                    )
                })
                .into_any_element(),
        );
    }

    // ---- the bar
    let tok = crate::ui::frame::tok::current();
    let chip = |o: &v0::ApplicationCommandOption| {
        let label = l.option(o);
        let filled = spans
            .iter()
            .any(|sp| sp.name == label && !sp.value.is_empty());
        let on = here.as_ref().is_some_and(|h| h.name == label);
        let missing = show_missing && o.required && !filled;
        let option = o.clone();
        div()
            .id(SharedString::from(format!("command-chip-{}", o.name)))
            .flex_none()
            .min_h(px(32.))
            .px(px(12.))
            .flex()
            .items_center()
            .rounded(px(8.))
            .text_size(px(14.))
            .cursor_pointer()
            .map(|d| {
                if on {
                    d.bg(tokens::accent_fill()).text_color(tok.on_accent)
                } else {
                    d.bg(tok.bg_input)
                        .text_color(if missing {
                            z::danger()
                        } else if filled {
                            z::fg_primary()
                        } else {
                            z::fg_secondary()
                        })
                        .hover(|d| d.text_color(z::fg_primary()))
                }
            })
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                go_to(&option, window, cx);
            })
            .child(format!("\u{2068}{label}\u{2069}"))
            .into_any_element()
    };
    let required: Vec<AnyElement> = fill.iter().filter(|o| o.required).map(chip).collect();
    let optional: Vec<AnyElement> = fill.iter().filter(|o| !o.required).map(chip).collect();
    let words: Vec<String> = std::iter::once(format!("/{}", l.command(command)))
        .chain(level.path.iter().map(|o| l.option(o)))
        .collect();
    let info = match &error {
        Some(e) => div()
            .flex_1()
            .min_w_0()
            .text_color(z::danger())
            .child(e.clone()),
        None => div().flex_1().min_w_0().child(if sending {
            t("Sending…").into_owned()
        } else {
            current
                .as_ref()
                .map(|o| l.option_text(o))
                .filter(|d| !d.is_empty())
                .unwrap_or_else(|| l.command_text(command))
        }),
    };
    out.push(
        surface(v_flex())
            .id("command-bar")
            .occlude()
            .child(
                row()
                    .id("command-bar-row")
                    .items_center()
                    .gap(px(8.))
                    .px(px(12.))
                    .py(px(8.))
                    .overflow_x_scroll()
                    .child(app_avatar(s, app, 24., &pal))
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(15.))
                            .text_color(z::fg_primary())
                            .child(format!("\u{2068}{}\u{2069}", words.join(" "))),
                    )
                    .children(required)
                    .when(!optional.is_empty(), |d| {
                        d.child(
                            div()
                                .flex_none()
                                .w(px(1.))
                                .h(px(24.))
                                .mx(px(4.))
                                .bg(z::border_subtle()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(13.))
                                .text_color(z::fg_muted())
                                .child(t("optional").into_owned()),
                        )
                        .children(optional)
                    }),
            )
            .child(
                panels::start_text(row())
                    .items_center()
                    .gap(px(12.))
                    .px(px(12.))
                    .py(px(8.))
                    .border_t_1()
                    .border_color(z::border_subtle())
                    .text_size(px(13.))
                    .text_color(z::fg_secondary())
                    .child(info)
                    .child(
                        div()
                            .id("command-cancel")
                            .flex_none()
                            .cursor_pointer()
                            .text_color(tok.accent_text)
                            .hover(|d| d.underline())
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                close(cx);
                            })
                            .child(t("Cancel").into_owned()),
                    ),
            )
            .into_any_element(),
    );
    out
}

#[cfg(test)]
mod app_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn apps_are_those_with_a_command_to_use() {
        zrzur_core::room_app::note_entry("open-2");
        let cmd = |id: &str, app: &str, name: &str| json!({ "_id": id, "application_id": app, "type": "ChatInput", "name": name, "description": "does it", "version": "1" });
        let app =
            |id: &str, name: &str| json!({ "_id": id, "username": name, "display_name": name });
        let list: v0::ServerCommands = serde_json::from_value(json!({
            "applications": [app("z", "Zoo"), app("a", "ants"), app("e", "Only opens")],
            "commands": [cmd("1", "z", "feed"), cmd("2", "a", "dig"), cmd("3", "z", "count"), cmd("open-2", "e", "launch")],
        }))
        .unwrap();
        let got: Vec<_> = by_app(&list, false)
            .into_iter()
            .map(|(a, c)| (a.id, c.len()))
            .collect();
        assert_eq!(got, [("a".to_owned(), 1), ("z".to_owned(), 2)]);
    }
}
