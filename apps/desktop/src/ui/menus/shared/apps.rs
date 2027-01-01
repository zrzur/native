//! `AppsSubMenu.tsx`: the user and message commands of the bots in this
//! server (or, in a DM with a bot, that bot's), run on the user or message
//! the menu was opened for. The lists come from `/servers/{id}/commands`
//! (`?channel=` applies the channel's rules) or `/bots/{id}/commands`,
//! fetched once per key (`interactions/store.ts` `loadCommands`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{App, Entity, IntoElement, SharedString};
use serde_json::{Value, json};
use zrzur_core::models as v0;
use zrzur_i18n::t;

use crate::state::AppState;
use crate::ui::menus::{Entry, Glyph, Item};

#[derive(Clone, Default)]
struct Commands {
    commands: Vec<Value>,
    applications: Vec<Value>,
}

thread_local! {
    static CACHE: RefCell<HashMap<String, Option<Commands>>> = RefCell::new(HashMap::new());
    /// lists that did not load, and when: a menu is drawn again on every
    /// answer, so asking again at once never stopped while it was open
    static FAILED: RefCell<HashMap<String, std::time::Instant>> = RefCell::new(HashMap::new());
    /// raised by [`forget`]: a list asked for before it is not kept
    static ROUND: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// The cached lists go: a bot changed its commands, or the account changed
/// (before 27.0.1 they stayed for the life of the app)
pub fn forget() {
    CACHE.with(|c| c.borrow_mut().clear());
    FAILED.with(|f| f.borrow_mut().clear());
    ROUND.with(|r| r.set(r.get() + 1));
}

/// `commandsKey`: a server channel's list (a thread uses its parent's), or a
/// bot's own in a DM with it.
fn commands_key(s: &AppState, channel: Option<&str>, server: Option<&str>) -> Option<String> {
    if let Some(c) = channel.and_then(|c| s.store.channels.get(c)) {
        match c {
            v0::Channel::TextChannel {
                id, server, parent, ..
            } => {
                return Some(format!("{server}#{}", parent.as_deref().unwrap_or(id)));
            }
            v0::Channel::DirectMessage { .. } => {
                if let Some(bot) = s.store.dm_partner(c).filter(|u| u.bot.is_some()) {
                    return Some(format!("dm:{}", bot.id));
                }
                return server.map(str::to_owned);
            }
            _ => {}
        }
    }
    server.map(str::to_owned)
}

fn load(state: &Entity<AppState>, key: String, cx: &mut App) {
    if CACHE.with(|c| c.borrow().contains_key(&key)) {
        return;
    }
    if FAILED.with(|f| {
        f.borrow()
            .get(&key)
            .is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(15))
    }) {
        return;
    }
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    CACHE.with(|c| c.borrow_mut().insert(key.clone(), None));
    let round = ROUND.with(|r| r.get());
    // (lane core) a bot's commands in a conversation, else the server's
    let (server, channel) = match key.split_once('#') {
        Some((s, c)) => (s.to_owned(), Some(c.to_owned())),
        None => (key.clone(), None),
    };
    let dm = key.strip_prefix("dm:").map(str::to_owned);
    let bot = key.strip_prefix("dm:").map(str::to_owned);
    let bot_user = bot
        .as_ref()
        .and_then(|b| state.read(cx).store.user(b).cloned());
    cx.spawn(async move |cx| {
        let result = crate::runtime::run(async move { api.commands_for(dm.as_deref(), &server, channel.as_deref()).await }).await;
        let list = match result {
            Ok(Ok(v)) => {
                if bot.is_some() {
                    // a bot's global commands: one application, the bot
                    let commands = v.as_array().cloned().unwrap_or_default();
                    let app = bot_user
                        .as_ref()
                        .map(|u| json!({ "_id": u.id, "username": u.username, "display_name": u.display_name }))
                        .into_iter()
                        .collect();
                    Some(Commands { commands, applications: app })
                } else {
                    Some(Commands {
                        commands: v.get("commands").and_then(|c| c.as_array()).cloned().unwrap_or_default(),
                        applications: v.get("applications").and_then(|c| c.as_array()).cloned().unwrap_or_default(),
                    })
                }
            }
            _ => None,
        };
        if ROUND.with(|r| r.get()) != round {
            return;
        }
        let failed = list.is_none();
        FAILED.with(|f| {
            let mut f = f.borrow_mut();
            if failed { f.insert(key.clone(), std::time::Instant::now()) } else { f.remove(&key) }
        });
        CACHE.with(|c| {
            let mut c = c.borrow_mut();
            if failed {
                c.remove(&key);
            } else {
                c.insert(key, list);
            }
        });
        crate::ui::menus::refresh_async(cx);
    })
    .detach();
}

/// `dedupeCommands`: one per app, type and name; a server's own wins.
fn dedupe(commands: &[Value]) -> Vec<Value> {
    let mut kept: Vec<(String, Value)> = Vec::new();
    for c in commands {
        let key = format!(
            "{}\u{0}{}\u{0}{}",
            c.get("application_id")
                .and_then(|v| v.as_str())
                .unwrap_or(""),
            c.get("type").and_then(|v| v.as_str()).unwrap_or(""),
            c.get("name").and_then(|v| v.as_str()).unwrap_or("")
        );
        match kept.iter().position(|(k, _)| *k == key) {
            None => kept.push((key, c.clone())),
            Some(i) => {
                if kept[i].1.get("server_id").is_none_or(|v| v.is_null())
                    && c.get("server_id").is_some_and(|v| !v.is_null())
                {
                    kept.remove(i);
                    kept.push((key, c.clone()));
                }
            }
        }
    }
    kept.into_iter().map(|(_, v)| v).collect()
}

/// The name in the reader's language (`localized`).
fn localized(c: &Value) -> String {
    let name = c
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_owned();
    let code = zrzur_i18n::locale().code();
    let short = code.split('-').next().unwrap_or(code);
    c.get("name_localizations")
        .and_then(|l| l.get(code).or_else(|| l.get(short)))
        .and_then(|v| v.as_str())
        .map(str::to_owned)
        .unwrap_or(name)
}

/// The "Apps" submenu (`kind`: "User" or "Message"), when there is anything in it.
pub fn apps_entries(
    state: &Entity<AppState>,
    kind: &'static str,
    server: Option<&str>,
    channel: Option<&str>,
    target: &str,
    cx: &mut App,
) -> Option<Entry> {
    let key = commands_key(state.read(cx), channel, server)?;
    load(state, key.clone(), cx);
    let channel = channel?.to_owned();
    let data = CACHE.with(|c| c.borrow().get(&key).cloned().flatten())?;
    let mut entries: Vec<(String, Value, Option<Value>)> = dedupe(&data.commands)
        .into_iter()
        .filter(|c| c.get("type").and_then(|v| v.as_str()) == Some(kind))
        .map(|c| {
            let app = data
                .applications
                .iter()
                .find(|a| {
                    a.get("_id").and_then(|v| v.as_str())
                        == c.get("application_id").and_then(|v| v.as_str())
                })
                .cloned();
            (localized(&c), c, app)
        })
        .collect();
    if entries.is_empty() {
        return None;
    }
    entries.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    let children = entries
        .into_iter()
        .enumerate()
        .map(|(i, (name, command, app))| {
            let app_id = command
                .get("application_id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_owned();
            let fallback = app
                .as_ref()
                .and_then(|a| {
                    a.get("display_name")
                        .and_then(|v| v.as_str())
                        .or_else(|| a.get("username").and_then(|v| v.as_str()))
                })
                .unwrap_or("")
                .to_owned();
            let st = state.clone();
            let pic_state = state.clone();
            let pic_id = app_id.clone();
            let (c, target, cmd) = (channel.clone(), target.to_owned(), command.clone());
            Item::new(SharedString::from(format!("app-{i}")), name)
                .glyph(Glyph::Any(Rc::new(move |_, _, cx| {
                    let s = pic_state.read(cx);
                    let url = crate::ui::avatar::user_avatar(s, &pic_id, None);
                    // a bot is a person: round, as every avatar (Maher 2026-12-18)
                    crate::ui::frame::round_icon(url, &fallback, 18.).into_any_element()
                })))
                .on(move |_, cx| run_command(&st, &c, &cmd, &target, cx))
                .into()
        })
        .collect();
    Some(Entry::Sub(
        Item::new("apps", t("Apps").into_owned()).icon("robot"),
        children,
    ))
}

/// `runCommand`: through the interactions store as the command bar's, so
/// the "used /command" line, its waiting dots and its error show under the
/// message as on the web (before 27.0.1 a bare POST with an error toast).
fn run_command(
    state: &Entity<AppState>,
    channel: &str,
    command: &Value,
    target: &str,
    cx: &mut App,
) {
    match serde_json::from_value::<zrzur_core::models::ApplicationCommand>(command.clone()) {
        Ok(c) => crate::ui::interactions::run_command(
            state,
            channel,
            &c,
            vec![],
            Some(target.to_owned()),
            cx,
        ),
        Err(e) => log::warn!("[apps] command not read: {e}"),
    }
}
