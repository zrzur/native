//! Back and forward through the places visited, as Discord's desktop app
//! and the web in a browser: Alt+Left and Alt+Right, and the mouse's side
//! buttons (the shell). `AppState::navigate` records each move; a step back
//! or forward goes through `navigate` too, without recording itself.

use std::sync::Mutex;

use gpui::{App, Entity};

use crate::state::{AppState, Route};

/// How many places are kept behind (and ahead)
const LIMIT: usize = 50;

struct History {
    back: Vec<Route>,
    forward: Vec<Route>,
    /// A step of ours is going through `navigate`: not a new visit
    stepping: bool,
}

static HISTORY: Mutex<History> = Mutex::new(History {
    back: Vec::new(),
    forward: Vec::new(),
    stepping: false,
});

/// From `AppState::navigate`: the person moves from `from` to `to`.
pub fn record(from: &Route, to: &Route) {
    let Ok(mut h) = HISTORY.lock() else { return };
    if h.stepping || from == to {
        return;
    }
    // a server's page and the same server's channel are one place
    if matches!((from, to), (Route::Server(a), Route::Channel { server: b, .. }) if a == b) {
        return;
    }
    // a tournament's form is a card over the page now: a link to it only
    // opens the card, so going back must not land on that link again
    if matches!(from, Route::ServerTournaments { path, .. }
        if path.first().is_some_and(|a| a == "new") || path.get(1).is_some_and(|b| b == "edit"))
    {
        return;
    }
    h.back.push(from.clone());
    if h.back.len() > LIMIT {
        h.back.remove(0);
    }
    h.forward.clear();
}

/// Can a place still be opened (the server or conversation is still there)?
fn still_there(s: &AppState, route: &Route) -> bool {
    match route {
        Route::Conversation(c) | Route::Channel { channel: c, .. } => {
            s.store.channels.contains_key(c)
        }
        Route::Server(id) | Route::Lobby { server: id } => s.store.servers.contains_key(id),
        Route::ServerEvents { server, .. }
        | Route::ServerTournaments { server, .. }
        | Route::ServerApplications { server, .. } => s.store.servers.contains_key(server),
        Route::ConnectionReturn { .. } => false,
        _ => true,
    }
}

fn step(state: &Entity<AppState>, back: bool, cx: &mut App) {
    // (0058 tabs) with tabs on, back and forward are the tab's own history,
    // as the bar's arrows: the app-wide one crossed from tab to tab (a step
    // back after a switch went to the other tab's place, in this tab)
    if crate::ui::tabs::bar_visible() {
        if state.read(cx).settings.is_some() {
            state.update(cx, |s, cx| s.close_settings(cx));
        }
        crate::ui::tabs::go(if back { -1 } else { 1 }, cx);
        return;
    }
    let current = state.read(cx).route.clone();
    let target = {
        let Ok(mut h) = HISTORY.lock() else { return };
        let s = state.read(cx);
        loop {
            let next = if back { h.back.pop() } else { h.forward.pop() };
            match next {
                Some(r) if r == current || !still_there(s, &r) => continue,
                Some(r) => break Some(r),
                None => break None,
            }
        }
    };
    let Some(target) = target else { return };
    if let Ok(mut h) = HISTORY.lock() {
        if back {
            h.forward.push(current);
        } else {
            h.back.push(current);
        }
        h.stepping = true;
    }
    state.update(cx, |s, cx| {
        // settings drawn over the app close, as a browser's back would leave them
        if s.settings.is_some() {
            s.close_settings(cx);
        }
        s.navigate(target, cx)
    });
    if let Ok(mut h) = HISTORY.lock() {
        h.stepping = false;
    }
}

pub fn back(state: &Entity<AppState>, cx: &mut App) {
    step(state, true, cx);
}

pub fn forward(state: &Entity<AppState>, cx: &mut App) {
    step(state, false, cx);
}

/// Forget everything (another account was opened).
#[allow(dead_code)]
pub fn clear() {
    if let Ok(mut h) = HISTORY.lock() {
        h.back.clear();
        h.forward.clear();
    }
}
