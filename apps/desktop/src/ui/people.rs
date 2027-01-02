//! (lane people) One way to show a person: never a raw user id.
//!
//! Every place that names a user goes through [`name`] (or [`chip`]): the
//! nickname or display name when known; otherwise the person is asked for
//! (`GET /users/:id`, queued, de-duplicated and fetched in small batches),
//! a name remembered on this device is used meanwhile, and only then
//! "Loading…" or, when the server will not say (403/404), "Unknown user".

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use futures::StreamExt;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Entity, SharedString, div, px};
use zrzur_i18n::t;

use crate::state::AppState;

/// Where the names remembered on this device live (encrypted local cache).
const CACHE_KEY: &str = "people.known";
/// At most this many remembered names.
const KEEP: usize = 300;
/// At most this many requests in one batch.
const BATCH: usize = 24;

#[derive(Default)]
struct Book {
    /// asked once this run (in flight or answered)
    asked: HashSet<String>,
    /// the server would not say who this is
    missing: HashSet<String>,
    /// id -> (shown name, username), remembered on this device
    known: HashMap<String, (String, String)>,
    known_loaded: bool,
    known_order: Vec<String>,
    /// failed tries without an answer
    tries: HashMap<String, u8>,
}

fn book() -> &'static Mutex<Book> {
    static B: OnceLock<Mutex<Book>> = OnceLock::new();
    B.get_or_init(Default::default)
}

fn sender() -> &'static Mutex<Option<UnboundedSender<String>>> {
    static S: OnceLock<Mutex<Option<UnboundedSender<String>>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(None))
}

/// A user id as the server makes them (a ULID): nothing else is ever asked for.
fn looks_like_id(id: &str) -> bool {
    id.len() == 26 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Asks for this person once (no-op when already known or asked).
pub fn want(id: &str) {
    if !looks_like_id(id) {
        return;
    }
    let mut b = book().lock().unwrap_or_else(|e| e.into_inner());
    if !b.asked.insert(id.to_owned()) {
        return;
    }
    drop(b);
    if let Some(tx) = sender().lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        let _ = tx.unbounded_send(id.to_owned());
    }
}

/// Whether the server refused to say who this is.
pub fn is_missing(id: &str) -> bool {
    book()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .missing
        .contains(id)
}

fn load_known(s: &AppState, b: &mut Book) {
    if b.known_loaded {
        return;
    }
    b.known_loaded = true;
    if let Some(list) = s.cached_value::<Vec<(String, String, String)>>(CACHE_KEY) {
        for (id, name, username) in list {
            b.known_order.push(id.clone());
            b.known.insert(id, (name, username));
        }
    }
}

/// A name remembered on this device for someone the server no longer shows.
pub fn remembered(s: &AppState, id: &str) -> Option<(String, String)> {
    let mut b = book().lock().unwrap_or_else(|e| e.into_inner());
    load_known(s, &mut b);
    b.known.get(id).cloned()
}

/// Keeps this person's name on this device (they are known now), so a later
/// run can still name them when the server will not (ignored people).
pub fn remember(s: &mut AppState, id: &str) {
    let Some(u) = s.store.user(id) else { return };
    let entry = (
        u.display_name.clone().unwrap_or_else(|| u.username.clone()),
        u.username.clone(),
    );
    let list = {
        let mut b = book().lock().unwrap_or_else(|e| e.into_inner());
        load_known(s, &mut b);
        if b.known.get(id) == Some(&entry) {
            return;
        }
        b.known_order.retain(|x| x != id);
        b.known_order.push(id.to_owned());
        b.known.insert(id.to_owned(), entry);
        while b.known_order.len() > KEEP {
            let old = b.known_order.remove(0);
            b.known.remove(&old);
        }
        b.known_order
            .iter()
            .filter_map(|i| {
                b.known
                    .get(i)
                    .map(|(n, u)| (i.clone(), n.clone(), u.clone()))
            })
            .collect::<Vec<_>>()
    };
    s.set_cached_value(CACHE_KEY, Some(&list));
}

/// The state of a person's name.
pub enum Who {
    /// a name to show (nickname, display name, username or a remembered one)
    Known(String),
    /// asked for, not answered yet
    Loading,
    /// the server will not say
    Unknown,
}

/// What we know about `id` (asks for them when nothing).
pub fn who(s: &AppState, id: &str, server: Option<&str>) -> Who {
    let n = s.store.display_name(id, server);
    if !n.is_empty() {
        return Who::Known(n);
    }
    if let Some((n, _)) = remembered(s, id) {
        want(id);
        return Who::Known(n);
    }
    if !looks_like_id(id) || is_missing(id) {
        return Who::Unknown;
    }
    want(id);
    if is_missing(id) {
        Who::Unknown
    } else {
        Who::Loading
    }
}

/// The name to show for a person: never their id. "Loading…" while asked
/// for, "Unknown user" when the server will not say.
pub fn name(s: &AppState, id: &str, server: Option<&str>) -> String {
    match who(s, id, server) {
        Who::Known(n) => n,
        Who::Loading => t("Loading…").into_owned(),
        Who::Unknown => t("Unknown user").into_owned(),
    }
}

/// [`name`] for places that only hold the store (message text, mentions):
/// names remembered on this device count once loaded.
pub fn name_in(store: &zrzur_core::store::Store, id: &str, server: Option<&str>) -> String {
    let n = store.display_name(id, server);
    if !n.is_empty() {
        return n;
    }
    let b = book().lock().unwrap_or_else(|e| e.into_inner());
    if let Some((n, _)) = b.known.get(id) {
        return n.clone();
    }
    let missing = b.missing.contains(id);
    drop(b);
    if !looks_like_id(id) || missing {
        return t("Unknown user").into_owned();
    }
    want(id);
    t("Loading…").into_owned()
}

/// The name a message carries itself, before any person (`Message.username`):
/// the masquerade name, then the webhook's name. Blank names do not count.
pub fn carried_name(m: &zrzur_core::models::Message) -> Option<String> {
    let usable = |n: &String| !n.trim().is_empty();
    m.masquerade
        .as_ref()
        .and_then(|q| q.name.clone())
        .filter(usable)
        .or_else(|| m.webhook.as_ref().map(|w| w.name.clone()).filter(usable))
}

/// The SDK's `Message.username`: masquerade name, else the webhook's name,
/// else the person (nickname, display name, username). A webhook is never
/// asked for as a person (its id is no user: that gave "Unknown user").
pub fn message_name(
    store: &zrzur_core::store::Store,
    m: &zrzur_core::models::Message,
    server: Option<&str>,
) -> String {
    if let Some(n) = carried_name(m) {
        return n;
    }
    if m.webhook.is_some() {
        return t("Webhook").into_owned();
    }
    name_in(store, &m.author, server)
}

/// `Reactions.tsx` `peopleList`: who reacted, by username (two at most),
/// the rest counted; unknown people are asked for.
pub fn reacted<'a>(s: &AppState, users: impl IntoIterator<Item = &'a String>) -> String {
    use zrzur_i18n::{Arg, t_args};
    let mut list = vec![];
    let mut missing = 0usize;
    for id in users {
        match username(s, id) {
            Some(u) => list.push(u),
            None => {
                want(id);
                missing += 1;
            }
        }
    }
    let unknown = missing + list.len().saturating_sub(3);
    let usernames = list.iter().take(2).cloned().collect::<Vec<_>>().join(", ");
    if unknown > 0 {
        if !usernames.is_empty() {
            t_args(
                "{usernames} and {unknown} others reacted",
                &[
                    ("usernames", Arg::Str(usernames.into())),
                    ("unknown", Arg::Int(unknown as i64)),
                ],
            )
        } else if unknown == 1 {
            t("1 person reacted").into_owned()
        } else {
            t_args(
                "{unknown} reacted",
                &[("unknown", Arg::Int(unknown as i64))],
            )
        }
    } else {
        t_args(
            "{usernames} reacted",
            &[("usernames", Arg::Str(usernames.into()))],
        )
    }
}

/// `@username` when known (store or remembered), else nothing.
pub fn username(s: &AppState, id: &str) -> Option<String> {
    s.store
        .user(id)
        .map(|u| u.username.clone())
        .or_else(|| remembered(s, id).map(|(_, u)| u))
}

/// A list's person (picture, or picture and name): a click opens their whole
/// profile. A row around it that does something else does not react to it.
pub fn opens_profile(
    key: impl Into<gpui::ElementId>,
    state: &Entity<AppState>,
    id: &str,
    server: Option<&str>,
    person: impl IntoElement,
) -> gpui::Stateful<gpui::Div> {
    let open = profile_click(state, id, server);
    div()
        .id(key)
        .min_w_0()
        .cursor_pointer()
        .hover(|d| d.opacity(0.85))
        .active(|d| d.opacity(0.7))
        .child(person)
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            open(window, cx)
        })
}

/// What [`opens_profile`] does, for a settings row (`Row::person`)
pub fn profile_click(
    state: &Entity<AppState>,
    id: &str,
    server: Option<&str>,
) -> impl Fn(&mut gpui::Window, &mut App) + 'static {
    let (st, user, server) = (state.clone(), id.to_owned(), server.map(str::to_owned));
    move |window, cx| {
        if looks_like_id(&user) {
            crate::ui::profile::open(window, cx, &st, &user, server.clone());
        }
    }
}

/// Avatar and name side by side; a click opens the person's card.
pub fn chip(
    state: &Entity<AppState>,
    id: &str,
    server: Option<&str>,
    size: f32,
    cx: &App,
) -> AnyElement {
    let p = crate::ui::colors(cx);
    let s = state.read(cx);
    let who = who(s, id, server);
    let face = crate::ui::avatar::avatar(
        crate::ui::avatar::user_avatar(s, id, server),
        size,
        &p,
        None,
    );
    // (under 24 px a picture stays plain, as everywhere)
    let face = if size < 24. {
        face.into_any_element()
    } else {
        crate::ui::profile::worn::around(s, id, size, "chip", face.into_any_element(), cx)
    };
    let (label, muted) = match who {
        Who::Known(n) => (n, false),
        Who::Loading => (t("Loading…").into_owned(), true),
        Who::Unknown => (t("Unknown user").into_owned(), true),
    };
    let (st, user, srv) = (state.clone(), id.to_owned(), server.map(str::to_owned));
    // the card beside the chip (`right-start`)
    let place = std::rc::Rc::new(std::cell::Cell::new(None::<gpui::Bounds<gpui::Pixels>>));
    let place2 = place.clone();
    crate::ui::kit::hrow()
        .id(SharedString::from(format!("person:{id}")))
        .relative()
        .child(
            gpui::canvas(move |b, _, _| place2.set(Some(b)), |_, _, _, _| {})
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
        )
        .gap(px(8.))
        .min_w_0()
        .cursor_pointer()
        .child(face)
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_color(if muted { p.fg_muted } else { p.fg_primary })
                .child(crate::ui::dir_text::name_one(&label)),
        )
        .when(looks_like_id(&user), |d| {
            d.on_hover(crate::ui::profile::warm::on_hover(&st, &user))
        })
        .on_click(move |e, window, cx| {
            if looks_like_id(&user) {
                let el = place
                    .get()
                    .unwrap_or(gpui::Bounds::new(e.position(), gpui::size(px(0.), px(0.))));
                crate::ui::profile::open_card_beside(window, cx, &st, &user, srv.clone(), el);
            }
        })
        .into_any_element()
}

/// (status) Shows a change to your own status at once (optimistic), the
/// way the web's store does before the request answers: `patch` is the
/// `PATCH /users/@me` body (`status` and/or `remove: ["StatusText"]`).
/// Returns what was there before, for [`restore_me`] when it fails.
pub fn apply_my_status(
    s: &mut AppState,
    patch: &serde_json::Value,
) -> Option<zrzur_core::models::User> {
    let me = s.store.me.clone()?;
    let before = s.store.user(&me)?.clone();
    let mut v = serde_json::to_value(&before).ok()?;
    let mut status = v
        .get("status")
        .cloned()
        .filter(|x| x.is_object())
        .unwrap_or_else(|| serde_json::json!({}));
    let clears = patch
        .get("remove")
        .and_then(|r| r.as_array())
        .is_some_and(|r| r.iter().any(|x| x == "StatusText"));
    if clears && let Some(o) = status.as_object_mut() {
        o.remove("text");
        o.remove("emoji");
        o.remove("expires_at");
    }
    if let (Some(o), Some(new)) = (
        status.as_object_mut(),
        patch.get("status").and_then(|x| x.as_object()),
    ) {
        for (k, val) in new {
            o.insert(k.clone(), val.clone());
        }
    }
    v["status"] = status;
    let next = serde_json::from_value(v).ok()?;
    s.store.upsert_user(next);
    Some(before)
}

/// Puts your own user back as it was (a status change that failed),
/// unless the server's answer already replaced it.
pub fn restore_me(s: &mut AppState, before: Option<zrzur_core::models::User>) {
    if let Some(u) = before {
        s.store.upsert_user(u);
    }
}

/// Starts the one queue that asks the server for unknown people (call once,
/// from the app state).
pub fn start(cx: &mut Context<AppState>) {
    let (tx, rx) = unbounded::<String>();
    *sender().lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
    cx.spawn(async move |this, cx| pump(rx, this, cx).await)
        .detach();
}

async fn pump(
    mut rx: UnboundedReceiver<String>,
    this: gpui::WeakEntity<AppState>,
    cx: &mut gpui::AsyncApp,
) {
    while let Some(first) = rx.next().await {
        // a short wait gathers what one frame asked for into one batch
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
        let mut ids = vec![first];
        while ids.len() < BATCH {
            match rx.try_next() {
                Ok(Some(id)) => ids.push(id),
                _ => break,
            }
        }
        let Ok(api) = this.read_with(cx, |s, _| s.api.clone()) else {
            return;
        };
        let Some(api) = api else {
            // not signed in yet: ask again later
            let mut b = book().lock().unwrap_or_else(|e| e.into_inner());
            for id in &ids {
                b.asked.remove(id);
            }
            continue;
        };
        let asked = ids.clone();
        let answers = crate::runtime::run(async move {
            futures::future::join_all(asked.into_iter().map(|id| {
                let api = api.clone();
                async move {
                    let r = api.user(&id).await;
                    (id, r)
                }
            }))
            .await
        })
        .await;
        let Ok(answers) = answers else {
            let mut b = book().lock().unwrap_or_else(|e| e.into_inner());
            for id in &ids {
                b.asked.remove(id);
            }
            continue;
        };
        let _ = this.update(cx, |s, cx| {
            for (id, r) in answers {
                match r {
                    Ok(user) => {
                        s.store.upsert_user(user);
                        remember(s, &id);
                    }
                    Err(e) => {
                        // the server answered (403/404…): it will not say;
                        // no answer at all: asked again, at most twice
                        let refused = e.status().is_some_and(|c| (400..500).contains(&c));
                        let mut b = book().lock().unwrap_or_else(|e| e.into_inner());
                        let tries = b.tries.entry(id.clone()).or_insert(0);
                        *tries += 1;
                        if refused || *tries >= 3 {
                            b.missing.insert(id);
                        } else {
                            b.asked.remove(&id);
                        }
                    }
                }
            }
            cx.notify();
        });
    }
}

/// (dev) `me`, `@username` (anyone the store knows) or an id.
pub fn dev_user(state: &Entity<AppState>, arg: &str, cx: &App) -> String {
    let s = state.read(cx);
    if arg == "me" {
        return s.store.me.clone().unwrap_or_default();
    }
    if let Some(name) = arg.strip_prefix('@') {
        if let Some(u) = s
            .store
            .users
            .values()
            .find(|u| u.username.eq_ignore_ascii_case(name))
        {
            return u.id.clone();
        }
        // (lane profile) or the name shown (display name)
        if let Some(u) = s.store.users.values().find(|u| {
            u.display_name
                .as_deref()
                .is_some_and(|d| d.eq_ignore_ascii_case(name))
        }) {
            return u.id.clone();
        }
    }
    arg.to_owned()
}

#[cfg(test)]
mod message_name_tests {
    use super::*;
    use zrzur_core::models::Message;

    fn msg(extra: serde_json::Value) -> Message {
        let mut v = serde_json::json!({ "_id": "01J0000000000000000000000A", "channel": "01J0000000000000000000000C", "author": "01J0000000000000000000000W" });
        for (k, x) in extra.as_object().unwrap() {
            v[k] = x.clone();
        }
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn a_webhook_message_is_named_after_the_webhook() {
        let store = zrzur_core::store::Store::default();
        let m =
            msg(serde_json::json!({ "webhook": { "name": "Lounge Updates", "avatar": "file1" } }));
        assert_eq!(carried_name(&m).as_deref(), Some("Lounge Updates"));
        assert_eq!(message_name(&store, &m, Some("srv")), "Lounge Updates");
    }

    #[test]
    fn a_masquerade_name_wins_over_the_webhook() {
        let store = zrzur_core::store::Store::default();
        let m = msg(
            serde_json::json!({ "webhook": { "name": "Lounge Updates" }, "masquerade": { "name": "Release bot" } }),
        );
        assert_eq!(message_name(&store, &m, None), "Release bot");
    }

    #[test]
    fn a_webhook_without_a_name_is_never_an_unknown_user() {
        let store = zrzur_core::store::Store::default();
        let m =
            msg(serde_json::json!({ "webhook": { "name": "  " }, "masquerade": { "name": "" } }));
        assert_eq!(carried_name(&m), None);
        let n = message_name(&store, &m, None);
        assert_eq!(n, t("Webhook").into_owned());
        assert_ne!(n, t("Unknown user").into_owned());
    }

    #[test]
    fn a_person_is_named_from_the_store() {
        let mut store = zrzur_core::store::Store::default();
        store.upsert_user(
            serde_json::from_value(serde_json::json!({ "_id": "01J0000000000000000000000W", "username": "maher", "discriminator": "0001", "display_name": "Maher", "relationship": "None", "online": false }))
                .unwrap(),
        );
        let m = msg(serde_json::json!({}));
        assert_eq!(carried_name(&m), None);
        assert_eq!(message_name(&store, &m, None), "Maher");
    }
}
