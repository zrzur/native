//! (lane coresdk) Test bots for the build-on-core examples, debug builds
//! only (the `devtools` module is `#[cfg(debug_assertions)]`):
//!
//! - `dev-bot-token <name> [server]`: as the signed-in account, reuses its
//!   bot named `<name>` (or creates it), adds it to `server` when given, and
//!   writes the bot's token to `bot.token` (its id to `bot.id`) next to the
//!   dev commands file (`native-test/lanes/<lane>/`). The token is never
//!   printed or logged. Without `server` it logs the account's servers.
//! - `dev-delete <channel> <message>...`: deletes messages as the signed-in
//!   account (clean-up after a test).

use std::path::PathBuf;

use gpui::{App, Entity};
use serde_json::{Value, json};

use crate::state::AppState;

pub fn run(state: &Entity<AppState>, cmd: &str, rest: &str, cx: &mut App) {
    let s = state.read(cx);
    let Some(api) = s.api.clone() else {
        log::warn!("{cmd}: not signed in");
        return;
    };
    let mut args = rest.split_whitespace().map(str::to_owned);
    if cmd == "dev-delete" {
        let Some(channel) = args.next() else { return };
        let ids: Vec<String> = args.collect();
        zrzur_core::runtime::spawn(async move {
            for id in ids {
                match api.delete_message(&channel, &id).await {
                    Ok(()) => log::warn!("dev-delete: deleted {id}"),
                    Err(e) => log::warn!("dev-delete: {id}: {e}"),
                }
            }
        });
        return;
    }
    let name = args.next().unwrap_or_else(|| "coresdk-bot".into());
    let server = args.next();
    if server.is_none() {
        let me = s.store.me.clone().unwrap_or_default();
        for srv in s.store.servers.values() {
            log::warn!("dev-bot-token: server {} owner={} {}", srv.id, srv.owner == me, srv.name);
        }
    }
    let Some(dir) = std::env::var("ZRZUR_DEV_COMMANDS").ok().and_then(|p| PathBuf::from(p).parent().map(PathBuf::from)) else {
        log::warn!("dev-bot-token: no ZRZUR_DEV_COMMANDS folder to write to");
        return;
    };
    zrzur_core::runtime::spawn(async move {
        // a bot of this account with that name, else a new one
        let own = api.discover_own_bots().await.unwrap_or(Value::Null);
        let user_id = own["users"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|u| u["username"].as_str() == Some(name.as_str()))
            .and_then(|u| u["_id"].as_str().map(str::to_owned));
        let existing = own["bots"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|b| user_id.is_some() && b["_id"].as_str() == user_id.as_deref())
            .cloned();
        let bot = match existing {
            Some(b) => b,
            None => match api.create_bot(&name).await {
                Ok(b) => b,
                Err(e) => return log::warn!("dev-bot-token: could not create {name}: {e}"),
            },
        };
        let (Some(id), Some(token)) = (bot["_id"].as_str(), bot["token"].as_str()) else {
            return log::warn!("dev-bot-token: the answer has no bot id or token");
        };
        if let Err(e) = std::fs::write(dir.join("bot.token"), token).and_then(|_| std::fs::write(dir.join("bot.id"), id)) {
            return log::warn!("dev-bot-token: could not write the files: {e}");
        }
        log::warn!("dev-bot-token: bot {id} ({name}) ready; token written to {}", dir.join("bot.token").display());
        if let Some(server) = server {
            match api.invite_bot(id, None, &json!({ "server": server })).await {
                Ok(()) => log::warn!("dev-bot-token: added to server {server}"),
                Err(e) => log::warn!("dev-bot-token: adding to {server}: {e} (already in?)"),
            }
        }
    });
}
