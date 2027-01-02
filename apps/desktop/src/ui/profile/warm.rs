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
    /// The account the kept profiles belong to: its server and its user
    /// (`AppState::open_account_key`), as its cache is named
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
    let Some(me) = s.open_account_key() else {
        return;
    };
    if OWNER.with(|o| o.borrow().as_deref() == Some(&me)) {
        return;
    }
    OWNER.with(|o| *o.borrow_mut() = Some(me));
    ASKED.with(|a| a.borrow_mut().clear());
    super::replace_profiles(
        s.cached_value::<Vec<(String, v0::UserProfile)>>(KEY)
            .unwrap_or_default(),
    );
}

/// The account is being left: nothing of it stays in memory.
pub(crate) fn forget() {
    OWNER.with(|o| *o.borrow_mut() = None);
    ASKED.with(|a| a.borrow_mut().clear());
    OVER.set(OVER.get() + 1);
    super::replace_profiles(Vec::new());
    super::forget_mutuals();
}

/// Who asks, taken before the request goes out: an answer is only kept for
/// the account that asked, not for one opened meanwhile.
pub(crate) fn asker(state: &Entity<AppState>, cx: &App) -> Option<String> {
    state.read(cx).open_account_key()
}

/// Whether an answer to `asker` belongs to the account open now
fn still_theirs(asker: Option<&str>, open: Option<&str>) -> bool {
    asker.is_some() && asker == open
}

/// A profile came from the server: kept for this run and, a moment later,
/// for the next. `false` when it was asked for by another account.
pub(crate) fn keep(
    state: &Entity<AppState>,
    asked_by: Option<&str>,
    user: &str,
    profile: &v0::UserProfile,
    cx: &mut App,
) -> bool {
    if !still_theirs(asked_by, asker(state, cx).as_deref()) {
        return false;
    }
    restore(state, cx);
    super::keep_profile(user, profile);
    ASKED.with(|a| a.borrow_mut().insert(user.to_owned(), Instant::now()));
    if SAVING.replace(true) {
        return true;
    }
    let state = state.downgrade();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_secs(2)).await;
        SAVING.set(false);
        let _ = state.update(cx, |s, _| {
            // signed out or changed meanwhile: these are not that account's
            if OWNER.with(|o| still_theirs(o.borrow().as_deref(), s.open_account_key().as_deref()))
            {
                s.set_cached_value(KEY, Some(&super::newest_profiles(KEPT)));
            }
        });
    })
    .detach();
    true
}

/// Whether the pointer may ask for `user` now
fn may_ask(asked: &mut HashMap<String, Instant>, user: &str, now: Instant) -> bool {
    asked.retain(|_, at| now.duration_since(*at) < FRESH);
    !asked.contains_key(user) && asked.len() < MOST
}

/// For `.on_hover` of whatever opens a profile.
pub fn on_hover(
    state: &Entity<AppState>,
    user: &str,
) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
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
    worn_files(state, user, cx);
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    ASKED.with(|a| a.borrow_mut().insert(user.to_owned(), Instant::now()));
    let (state, user, asked_by) = (state.clone(), user.to_owned(), asker(state, cx));
    cx.spawn(async move |cx| {
        let who = user.clone();
        let Ok(Ok(profile)) = crate::runtime::run(async move { api.profile(&who).await }).await
        else {
            return;
        };
        let _ = cx.update(|cx| {
            if keep(&state, asked_by.as_deref(), &user, &profile, cx) {
                banner(&state, &profile, cx);
            }
        });
    })
    .detach();
}

/// The worn effect and frame onto the disk: with the profile they came a
/// moment after it, up to 2 MB each (Maher, 2027-01-02).
fn worn_files(state: &Entity<AppState>, user: &str, cx: &App) {
    let s = state.read(cx);
    let style = s.store.user(user).and_then(|u| u.style.as_ref());
    let moving = super::looks::motion(cx);
    let files = [
        super::looks::effect_url(s, style, moving),
        super::looks::frame_url(s, style, false),
        moving
            .then(|| super::looks::frame_url(s, style, true))
            .flatten(),
    ];
    for url in files.into_iter().flatten() {
        if url.starts_with("file:") {
            continue;
        }
        let load = crate::runtime::fetch_start(cx, url, 8 * 1024 * 1024);
        cx.background_executor()
            .spawn(async move { drop(load.await) })
            .detach();
    }
}

/// The banner's file onto the disk, where the profile takes it from.
fn banner(state: &Entity<AppState>, profile: &v0::UserProfile, cx: &App) {
    let Some(url) = profile
        .background
        .as_ref()
        .and_then(|f| crate::ui::avatar::file_url(state.read(cx), f))
    else {
        return;
    };
    let load =
        crate::runtime::fetch_start(cx, SharedString::from(url).to_string(), 8 * 1024 * 1024);
    cx.background_executor()
        .spawn(async move { drop(load.await) })
        .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_kept_only_for_the_account_that_asked() {
        // the same user id on two servers is two accounts
        let (here, there) = (
            Some("https://a.example 01USER"),
            Some("https://b.example 01USER"),
        );
        assert!(still_theirs(here, here));
        assert!(!still_theirs(here, there));
        assert!(!still_theirs(here, None));
        assert!(!still_theirs(None, None));
    }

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
