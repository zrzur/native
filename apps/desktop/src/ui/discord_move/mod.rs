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

use crate::state::AppState;

const PENDING_FOR: Duration = Duration::from_secs(15 * 60);

/// Sign-ins this app started: (bot step, the flow's `state`, when)
static STARTED: Mutex<Vec<(bool, Option<String>, Instant)>> = Mutex::new(Vec::new());

fn state_of(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    u.query_pairs().find(|(k, _)| k == "state").map(|(_, v)| v.into_owned())
}

/// A Discord page was opened for this step: its return may come now.
pub fn started(bot: bool, url: &str) {
    let mut list = STARTED.lock().unwrap_or_else(|e| e.into_inner());
    list.retain(|(b, _, at)| *b != bot && at.elapsed() < PENDING_FOR);
    list.push((bot, state_of(url), Instant::now()));
}

/// The return of a sign-in this app started (taken: once)
fn take_started(bot: bool, link_state: &str) -> bool {
    let mut list = STARTED.lock().unwrap_or_else(|e| e.into_inner());
    list.retain(|(_, _, at)| at.elapsed() < PENDING_FOR);
    let Some(i) = list.iter().position(|(b, st, _)| *b == bot && st.as_deref().is_none_or(|st| st == link_state)) else {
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
    s.config.as_ref().is_some_and(|c| c.features.get(key).and_then(|v| v.as_bool()) == Some(true))
}

/// Opens the page (`navigate("/discord-move")`). `into`: an empty server
/// of the owner to build into.
pub fn open(window: &mut Window, cx: &mut App, state: &Entity<AppState>, into: Option<String>) {
    let page = flow::page(state, window, cx);
    page.update(cx, |p, cx| p.reopen(into, cx));
    state.update(cx, |s, cx| s.navigate(crate::state::Route::DiscordMove, cx));
}

/// A `zrzur://app/discord-move/(bot-)return` link arrived.
pub fn on_return(state: &Entity<AppState>, bot: bool, query: Vec<(String, String)>, window: &mut Window, cx: &mut App) {
    let link_state = query.iter().find(|(k, _)| k == "state").map(|(_, v)| v.clone()).unwrap_or_default();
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
pub fn on_gateway(e: &EventV1, cx: &mut App) {
    let EventV1::DiscordMoveUpdate { discord_move } = e else { return };
    let Some((view, _)) = flow::current() else { return };
    let same = view.read(cx).mv.as_ref().is_some_and(|m| m.id == discord_move.id) && !view.read(cx).demo;
    if !same {
        return;
    }
    let m = (**discord_move).clone();
    view.update(cx, |v, cx| v.show_move(m, cx));
}

/// `dmove [step|open <group>|agree|return <query>|bot-return <query>]`:
/// opens the page; with a step, on canned data (nothing is sent).
pub fn dev(state: &Entity<AppState>, args: &str, window: &mut Window, cx: &mut App) {
    let page = flow::page(state, window, cx);
    state.update(cx, |s, cx| s.navigate(crate::state::Route::DiscordMove, cx));
    let mut it = args.trim().splitn(2, ' ');
    let cmd = it.next().unwrap_or_default().to_owned();
    let arg = it.next().unwrap_or_default().trim().to_owned();
    if !cmd.is_empty() {
        page.update(cx, |v, cx| v.dev(&cmd, &arg, cx));
    }
}
