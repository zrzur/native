//! (lane coresdk) Test bots for the build-on-core examples, debug builds
//! only (the `devtools` module is `#[cfg(debug_assertions)]`):
//!
//! - `dev-bot-token <name> [server]`: as the signed-in account, reuses its
//!   bot named `<name>` (or creates it), adds it to `server` when given, and
//!   writes the bot's token to `bot.token` (its id to `bot.id`) next to the
//!   dev commands file (`native-test/lanes/<lane>/`). The token is never
//!   printed or logged. Without `server` it logs the account's servers.
//!   When the server refuses a new bot (creation limit), the account's
//!   first bot is used. The bot's MESSAGE_CONTENT intent is switched on
//!   (the echo bot reads message text).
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
            log::warn!(
                "dev-bot-token: server {} owner={} {}",
                srv.id,
                srv.owner == me,
                srv.name
            );
        }
    }
    let Some(dir) = std::env::var("ZRZUR_DEV_COMMANDS")
        .ok()
        .and_then(|p| PathBuf::from(p).parent().map(PathBuf::from))
    else {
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
        let first = own["bots"].as_array().and_then(|b| b.first()).cloned();
        let bot = match existing {
            Some(b) => b,
            None => match api.create_bot(&name).await {
                Ok(b) => b,
                // creation refused (limit): the account's first bot (devportal test bots)
                Err(e) => match first {
                    Some(b) => {
                        log::warn!(
                            "dev-bot-token: could not create {name} ({e}); using the account's first bot"
                        );
                        b
                    }
                    None => return log::warn!("dev-bot-token: could not create {name}: {e}"),
                },
            },
        };
        let Some(id) = bot["_id"].as_str() else {
            return log::warn!("dev-bot-token: the answer has no bot id");
        };
        // the examples read message text: switch MESSAGE_CONTENT on (owner only)
        match api
            .edit_bot(id, &json!({ "privileged_intents": 1 << 10 }))
            .await
        {
            Ok(_) => log::warn!("dev-bot-token: MESSAGE_CONTENT switched on for {id}"),
            Err(e) => log::warn!("dev-bot-token: switching MESSAGE_CONTENT on: {e}"),
        }
        // the list hides tokens: ask for the bot itself
        let mut token = bot["token"].as_str().unwrap_or_default().to_owned();
        if token.is_empty()
            && let Ok(full) = api.fetch_bot(id).await
        {
            token = full["bot"]["token"]
                .as_str()
                .or(full["token"].as_str())
                .unwrap_or_default()
                .to_owned();
        }
        // never overwrite a kept token with nothing
        if token.is_empty() {
            log::warn!(
                "dev-bot-token: the server shows no token for bot {id} (only at creation); files left as they are"
            );
            if let Some(server) = server {
                match api.invite_bot(id, None, &json!({ "server": server })).await {
                    Ok(()) => log::warn!("dev-bot-token: added to server {server}"),
                    Err(e) => log::warn!("dev-bot-token: adding to {server}: {e} (already in?)"),
                }
            }
            return;
        }
        let token = token.as_str();
        if let Err(e) = std::fs::write(dir.join("bot.token"), token)
            .and_then(|_| std::fs::write(dir.join("bot.id"), id))
        {
            return log::warn!("dev-bot-token: could not write the files: {e}");
        }
        log::warn!(
            "dev-bot-token: bot {id} ready (asked for {name}); token written to {}",
            dir.join("bot.token").display()
        );
        if let Some(server) = server {
            match api.invite_bot(id, None, &json!({ "server": server })).await {
                Ok(()) => log::warn!("dev-bot-token: added to server {server}"),
                Err(e) => log::warn!("dev-bot-token: adding to {server}: {e} (already in?)"),
            }
        }
    });
}
