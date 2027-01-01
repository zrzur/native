//! (lane dmove) "Move your server from Discord" (proposal 0047, API
//! contract v1.1 in `native-test/release/discord-move-api.md`).
//!
//! - [`flow`]: the owner's page `/discord-move` (sign in, pick, bot,
//!   preview, build, announce, done), ported 1:1 from the web's
//!   `DiscordMovePage.tsx`; opened from Add a server, Server settings ›
//!   Discord and Home.
//! - [`settings`]: Server settings › Discord (`DiscordMoveSettings.tsx`):
//!   where the server came from, and the roles members get back.
//! - [`member`]: Settings › Connections, the Discord card (a member links
//!   Discord to get their roles back in moved servers).
//! - [`demo`]: canned data for the dev commands.
//!
//! Returns from Discord arrive as `zrzur://app/discord-move/return`,
//! `…/bot-return` (and `zrzur://app/connections/discord/return` for the
//! member link, finished by `pages::service_return`). A return is accepted
//! only for a sign-in this app started, once, within 15 minutes.

pub mod demo;
pub mod flow;
pub mod member;
pub mod settings;

use std::sync::Mutex;
use std::time::{Duration, Instant};

use gpui::{App, Entity, Window};
use zrzur_core::types::EventV1;
use zrzur_core::types::discord_move::ServerMovedFrom;

use crate::state::AppState;

const PENDING_FOR: Duration = Duration::from_secs(15 * 60);

/// Sign-ins this app started: (bot step, the flow's `state`, when)
static STARTED: Mutex<Vec<(bool, Option<String>, Instant)>> = Mutex::new(Vec::new());

fn state_of(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    u.query_pairs()
        .find(|(k, _)| k == "state")
        .map(|(_, v)| v.into_owned())
}

/// A Discord page was opened for this step: its return may come now.
pub fn started(bot: bool, url: &str) {
    let mut list = STARTED.lock().unwrap_or_else(|e| e.into_inner());
    list.retain(|(b, _, at)| *b != bot && at.elapsed() < PENDING_FOR);
    list.push((bot, state_of(url), Instant::now()));
}

/// The return of a sign-in this app started (taken: once). A return is
/// refused when no `state` was recorded for that sign-in (security L4).
fn take_started(bot: bool, link_state: &str) -> bool {
    let mut list = STARTED.lock().unwrap_or_else(|e| e.into_inner());
    list.retain(|(_, _, at)| at.elapsed() < PENDING_FOR);
    let Some(i) = list.iter().position(|(b, st, _)| {
        *b == bot && !link_state.is_empty() && st.as_deref() == Some(link_state)
    }) else {
        return false;
    };
    list.remove(i);
    true
}

/// Is the move open on this server (`moveAvailability(client).open`,
/// root config `features.discord_move`)?
pub fn available(state: &Entity<AppState>, cx: &App) -> bool {
    feature(state, "discord_move", cx)
}

/// `moveAvailability(client).carryOver` (`features.discord_move_carry_over`)
pub fn carry_over_open(state: &Entity<AppState>, cx: &App) -> bool {
    feature(state, "discord_move_carry_over", cx)
}

fn feature(state: &Entity<AppState>, key: &str, cx: &App) -> bool {
    let s = state.read(cx);
    s.config
        .as_ref()
        .is_some_and(|c| c.features.get(key).and_then(|v| v.as_bool()) == Some(true))
}

/// Opens the page (`navigate("/discord-move")`). `into`: an empty server
/// of the owner to build into.
pub fn open(window: &mut Window, cx: &mut App, state: &Entity<AppState>, into: Option<String>) {
    let page = flow::page(state, window, cx);
    page.update(cx, |p, cx| p.reopen(into, cx));
    state.update(cx, |s, cx| s.navigate(crate::state::Route::DiscordMove, cx));
}

/// A `zrzur://app/discord-move/(bot-)return` link arrived.
pub fn on_return(
    state: &Entity<AppState>,
    bot: bool,
    query: Vec<(String, String)>,
    window: &mut Window,
    cx: &mut App,
) {
    let link_state = query
        .iter()
        .find(|(k, _)| k == "state")
        .map(|(_, v)| v.clone())
        .unwrap_or_default();
    // only the return of a sign-in started here, once: a link from a
    // message or a page cannot drive someone's move
    if !take_started(bot, &link_state) {
        log::warn!("discord move: a return link for a sign-in this app did not start; ignored");
        return;
    }
    let page = flow::page(state, window, cx);
    state.update(cx, |s, cx| s.navigate(crate::state::Route::DiscordMove, cx));
    page.update(cx, |v, cx| {
        if bot {
            v.bot_returned(&query, cx);
        } else {
            v.sign_in_returned(&query, cx);
        }
    });
}

/// `DiscordMoveUpdate` from the events socket: the page follows its move.
/// (v1.2) Ready and ServerCreate: where the owner's servers came from
/// (`moved_from`), for Server settings › Discord.
pub fn on_gateway(state: &Entity<AppState>, e: &EventV1, cx: &mut App) {
    match e {
        EventV1::Ready {
            servers: Some(list),
            ..
        } => {
            let me = state.read(cx).store.me.clone();
            let owned: Vec<String> = list
                .iter()
                .filter(|s| Some(&s.owner) == me.as_ref())
                .map(|s| s.id.clone())
                .collect();
            learn_moved(state, owned, cx);
        }
        EventV1::ServerCreate { id, server, .. } => {
            if Some(&server.owner) == state.read(cx).store.me.as_ref() {
                learn_moved(state, vec![id.clone()], cx);
            }
        }
        EventV1::DiscordMoveUpdate { discord_move } => {
            let Some((view, _)) = flow::current() else {
                return;
            };
            let same = view
                .read(cx)
                .mv
                .as_ref()
                .is_some_and(|m| m.id == discord_move.id)
                && !view.read(cx).demo;
            if !same {
                return;
            }
            let m = (**discord_move).clone();
            view.update(cx, |v, cx| v.show_move(m, cx));
        }
        _ => {}
    }
}

/// `server.movedFrom`, as far as it was read (the vendored `Server` model
/// has no such field yet)
static MOVED: Mutex<Option<std::collections::HashMap<String, Option<ServerMovedFrom>>>> =
    Mutex::new(None);

pub fn moved_from(server: &str) -> Option<ServerMovedFrom> {
    MOVED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(server).cloned().flatten())
}

/// Reads `moved_from` of these servers, then draws again
pub fn learn_moved(state: &Entity<AppState>, servers: Vec<String>, cx: &mut App) {
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    if servers.is_empty() {
        return;
    }
    cx.spawn(async move |cx| {
        for server in servers {
            let api = api.clone();
            let id = server.clone();
            if let Ok(Ok(found)) =
                crate::runtime::run(async move { api.server_moved_from(&id).await }).await
            {
                MOVED
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get_or_insert_with(Default::default)
                    .insert(server, found);
            }
        }
        let _ = cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

/// The last Discord page asked for (for the debug stand-in)
static LAST_URL: Mutex<Option<String>> = Mutex::new(None);

/// Opens a Discord page (sign-in, add the bot, link) in the system browser.
/// (debug) With `ZRZUR_DISCORD_STAND_IN` set (the local stack's Discord
/// stand-in is not reachable from a browser) nothing opens: `dmove
/// stand-in <code> [guild]` gives Discord's answer instead.
pub fn open_discord(url: &str, cx: &mut App) {
    *LAST_URL.lock().unwrap_or_else(|e| e.into_inner()) = Some(url.to_owned());
    if cfg!(debug_assertions) && std::env::var_os("ZRZUR_DISCORD_STAND_IN").is_some() {
        log::info!("discord move: stand-in, browser not opened");
        return;
    }
    cx.open_url(url);
}

/// (debug) Discord's answer to the last page, as the system would hand the
/// `zrzur://` link to the app: `code` (the stand-in's `code-<user>`),
/// `guild` for the bot step, `deny` for "Cancel" at Discord.
fn stand_in(arg: &str) {
    let Some(url) = LAST_URL.lock().unwrap_or_else(|e| e.into_inner()).clone() else {
        return;
    };
    let Ok(u) = url::Url::parse(&url) else { return };
    let get = |k: &str| {
        u.query_pairs()
            .find(|(key, _)| key == k)
            .map(|(_, v)| v.into_owned())
            .unwrap_or_default()
    };
    let Ok(mut back) = url::Url::parse(&get("redirect_uri")) else {
        return;
    };
    let mut it = arg.split_whitespace();
    let code = it.next().unwrap_or_default().to_owned();
    let guild = it.next().map(str::to_owned);
    {
        let mut q = back.query_pairs_mut();
        if code == "deny" {
            q.append_pair("error", "access_denied");
        } else {
            q.append_pair("code", &code);
        }
        q.append_pair("state", &get("state"));
        if let Some(g) = guild.filter(|_| get("scope").contains("bot")) {
            q.append_pair("guild_id", &g);
            q.append_pair("permissions", &get("permissions"));
        }
    }
    crate::platform::links::from_system(vec![back.to_string()]);
}

/// `dmove [step|open <group>|agree|return <query>|bot-return <query>]`:
/// opens the page; with a step, on canned data (nothing is sent).
pub fn dev(state: &Entity<AppState>, args: &str, window: &mut Window, cx: &mut App) {
    let mut it = args.trim().splitn(2, ' ');
    let cmd = it.next().unwrap_or_default().to_owned();
    let arg = it.next().unwrap_or_default().trim().to_owned();
    if cmd == "stand-in" {
        return stand_in(&arg);
    }
    let page = flow::page(state, window, cx);
    state.update(cx, |s, cx| s.navigate(crate::state::Route::DiscordMove, cx));
    if !cmd.is_empty() {
        page.update(cx, |v, cx| v.dev(&cmd, &arg, cx));
    }
}

/// (v1.3) An API time (ISO 8601) as a long date in the person's language
pub fn long_date(iso: &str) -> Option<String> {
    let at = chrono::DateTime::parse_from_rfc3339(iso).ok()?;
    Some(
        crate::ui::time::timestamp(at.timestamp(), zrzur_markdown::TimestampStyle::LongDate)
            .trim()
            .to_owned(),
    )
}
