//! A profile that opens filled in: the newest ones are kept in the account's
//! encrypted cache from one run to the next, and the one under the pointer
//! is asked for before the click, its banner with it.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::{App, Entity, SharedString, Window};
use zrzur_core::models as v0;

use crate::state::AppState;

/// The entry of the account's cache
const KEY: &str = "profiles";
/// Kept from one run to the next
const KEPT: usize = 60;
/// The pointer rests this long before anything is asked for: passing over a
/// list asks for nothing
const REST: Duration = Duration::from_millis(90);
/// A profile asked for this recently is not asked for again by the pointer
const FRESH: Duration = Duration::from_secs(120);
/// At most this many by the pointer in [`FRESH`]
const MOST: usize = 24;

thread_local! {
    /// The account the kept profiles belong to
    static OWNER: RefCell<Option<String>> = const { RefCell::new(None) };
    static ASKED: RefCell<HashMap<String, Instant>> = RefCell::new(HashMap::new());
    /// Counts the pointer's moves from person to person
    static OVER: Cell<u64> = const { Cell::new(0) };
    static SAVING: Cell<bool> = const { Cell::new(false) };
}

/// The profiles of the signed-in account: another account's are dropped, the
/// ones of the last run come from its cache.
pub(crate) fn restore(state: &Entity<AppState>, cx: &App) {
    let s = state.read(cx);
    let Some(me) = s.store.me.clone() else { return };
    if OWNER.with(|o| o.borrow().as_deref() == Some(&me)) {
        return;
    }
    OWNER.with(|o| *o.borrow_mut() = Some(me));
    ASKED.with(|a| a.borrow_mut().clear());
    super::replace_profiles(s.cached_value::<Vec<(String, v0::UserProfile)>>(KEY).unwrap_or_default());
}

/// A profile came from the server: kept for this run and, a moment later,
/// for the next.
pub(crate) fn keep(state: &Entity<AppState>, user: &str, profile: &v0::UserProfile, cx: &mut App) {
    restore(state, cx);
    super::keep_profile(user, profile);
    ASKED.with(|a| a.borrow_mut().insert(user.to_owned(), Instant::now()));
    if SAVING.replace(true) {
        return;
    }
    let state = state.downgrade();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_secs(2)).await;
        SAVING.set(false);
        let _ = state.update(cx, |s, _| {
            // signed out or changed meanwhile: these are not that account's
            if s.store.me.is_some() && OWNER.with(|o| *o.borrow() == s.store.me) {
                s.set_cached_value(KEY, Some(&super::newest_profiles(KEPT)));
            }
        });
    })
    .detach();
}

/// Whether the pointer may ask for `user` now
fn may_ask(asked: &mut HashMap<String, Instant>, user: &str, now: Instant) -> bool {
    asked.retain(|_, at| now.duration_since(*at) < FRESH);
    !asked.contains_key(user) && asked.len() < MOST
}

/// For `.on_hover` of whatever opens a profile.
pub fn on_hover(state: &Entity<AppState>, user: &str) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
    let (state, user) = (state.clone(), user.to_owned());
    move |on, _, cx| {
        let turn = OVER.get() + 1;
        OVER.set(turn);
        if !*on {
            return;
        }
        let (state, user) = (state.clone(), user.clone());
        cx.spawn(async move |cx| {
            cx.background_executor().timer(REST).await;
            if OVER.get() == turn {
                let _ = cx.update(|cx| ask(&state, &user, cx));
            }
        })
        .detach();
    }
}

/// Asks for a profile and its banner before it is opened.
pub fn ask(state: &Entity<AppState>, user: &str, cx: &mut App) {
    restore(state, cx);
    if !ASKED.with(|a| may_ask(&mut a.borrow_mut(), user, Instant::now())) {
        return;
    }
    let Some(api) = state.read(cx).api.clone() else { return };
    ASKED.with(|a| a.borrow_mut().insert(user.to_owned(), Instant::now()));
    let (state, user) = (state.clone(), user.to_owned());
    cx.spawn(async move |cx| {
        let who = user.clone();
        let Ok(Ok(profile)) = crate::runtime::run(async move { api.profile(&who).await }).await else { return };
        let _ = cx.update(|cx| {
            keep(&state, &user, &profile, cx);
            banner(&state, &profile, cx);
        });
    })
    .detach();
}

/// The banner's file onto the disk, where the profile takes it from.
fn banner(state: &Entity<AppState>, profile: &v0::UserProfile, cx: &App) {
    let Some(url) = profile.background.as_ref().and_then(|f| crate::ui::avatar::file_url(state.read(cx), f)) else { return };
    let load = crate::runtime::fetch_start(cx, SharedString::from(url).to_string(), 8 * 1024 * 1024);
    cx.background_executor().spawn(async move { drop(load.await) }).detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_asks_once_and_not_without_end() {
        let now = Instant::now();
        let mut asked = HashMap::new();
        assert!(may_ask(&mut asked, "a", now));
        asked.insert("a".to_owned(), now);
        assert!(!may_ask(&mut asked, "a", now));
        assert!(may_ask(&mut asked, "b", now));
        for i in 0..MOST {
            asked.insert(format!("p{i}"), now);
        }
        assert!(!may_ask(&mut asked, "b", now));
        // later all of them may be asked for again
        assert!(may_ask(&mut asked, "a", now + FRESH));
    }
}
