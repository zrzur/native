//! The account settings the menus read and change, synced like the web's
//! stores (`components/state/stores/*`, `Sync.ts`): each is one JSON string
//! under its key in `/sync/settings`, newest revision wins.
//!
//! - `notifications` (`NotificationOptions.ts`, `notificationLevels.ts`):
//!   per server and channel level, mutes with an end, suppress options
//! - `server-folders`: the rail's store
//! - `pins` (`Pins.ts`): pinned conversations and channels
//!
//! (lane core) These three live in the shared stores
//! (`crate::logic::stores()`, `zrzur_core::stores`), which load, save and
//! sync them for every app; the functions here only read and change them.
//! - ignored people (`client/ignored.ts`): `/users/@me/ignored`
//! - `advanced:copy_id` (`Settings.ts`, a setting of this device)
//!
//! Read with [`get`]; change with the setters, which save at once.

use std::collections::HashSet;

use gpui::{App, AppContext, Entity};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use zrzur_logic::state::notification_levels::NotificationState;
use zrzur_logic::state::notification_options::{MuteState, NotificationOptions, SuppressKind};

use crate::state::AppState;

/// `"all" | "mention" | "none"`
pub type Level = String;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Mute {
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub until: Option<i64>,
}

/// A server folder: the app's one `server-folders` store
/// (`crate::logic::stores()`), which the rail draws from.
pub use zrzur_logic::state::server_folders::ServerFolder as Folder;

/// `PINS_MAX`
pub const PINS_MAX: usize = zrzur_logic::state::pins::PINS_MAX;

#[derive(Default)]
pub struct Prefs {
    pub ignored: HashSet<String>,
    /// (lane gaps) the same people in the server's order (oldest first)
    ignored_order: Vec<String>,
    fetched: bool,
}

struct PrefsGlobal(Entity<Prefs>);
impl gpui::Global for PrefsGlobal {}

/// The store (made on first use).
pub fn entity(cx: &mut App) -> Entity<Prefs> {
    if let Some(g) = cx.try_global::<PrefsGlobal>() {
        return g.0.clone();
    }
    let e = cx.new(|_| Prefs::default());
    cx.set_global(PrefsGlobal(e.clone()));
    e
}

/// Reads the store.
pub fn get(cx: &App) -> Option<&Prefs> {
    cx.try_global::<PrefsGlobal>().map(|g| g.0.read(cx))
}

/// A ULID (`ulid()`): 48 bits of time, 80 bits of noise, Crockford base 32.
pub fn ulid() -> String {
    use std::hash::{BuildHasher, Hasher};
    const ABC: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let time = now_ms() as u128 & ((1u128 << 48) - 1);
    let mut noise: u128 = 0;
    for i in 0..2u64 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(i ^ now_ms() as u64);
        noise = (noise << 64) | h.finish() as u128;
    }
    let mut v = (time << 80) | (noise & ((1u128 << 80) - 1));
    let mut out = [0u8; 26];
    for slot in out.iter_mut().rev() {
        *slot = ABC[(v & 31) as usize];
        v >>= 5;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// The first time, fetches the ignored list. Call before a menu opens;
/// cheap after that.
pub fn ensure(state: &Entity<AppState>, cx: &mut App) {
    let prefs = entity(cx);
    if prefs.read(cx).fetched {
        return;
    }
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    prefs.update(cx, |p, _| p.fetched = true);
    let weak = prefs.downgrade();
    cx.spawn(async move |cx| {
        let ignored = crate::runtime::run(async move { api.ignored_users().await }).await;
        let _ = weak.update(cx, |p, cx| {
            if let Ok(Ok(v)) = ignored {
                p.take_ignored(&v);
            }
            cx.notify();
        });
        crate::ui::menus::refresh_async(cx);
    })
    .detach();
}

impl Prefs {
    /// (lane gaps) `ignoredUsers()`: the people ignored, oldest first.
    pub fn ignored_order(&self) -> Vec<String> {
        self.ignored_order.clone()
    }

    fn take_ignored(&mut self, v: &Value) {
        if let Some(users) = v.get("users").and_then(|u| u.as_array()) {
            self.ignored_order = users
                .iter()
                .filter_map(|u| u.as_str().map(str::to_owned))
                .collect();
            self.ignored = self.ignored_order.iter().cloned().collect();
        }
    }
}

/// Reads the shared `notifications` store.
fn notif<R>(f: impl FnOnce(&NotificationOptions) -> R) -> R {
    f(&crate::logic::stores().lock().notifications)
}

/// Changes the shared `notifications` store; it is saved and synced
/// (`Sync.save`) by the shared stores.
fn change_notif(cx: &mut App, f: impl FnOnce(&mut NotificationOptions)) {
    crate::logic::stores()
        .lock()
        .update("notifications", |st| f(&mut st.notifications));
    crate::ui::menus::refresh(cx);
}

// ------------------------------------------------------------ notifications

/// `muteActive`
pub fn mute_active(m: Option<&Mute>) -> bool {
    m.is_some_and(|m| m.until.is_none_or(|u| u > now_ms()))
}

pub fn server_level(_cx: &App, server: &str) -> Option<Level> {
    notif(|n| n.get_server(server)).map(|l| l.as_str().to_owned())
}
pub fn channel_level(_cx: &App, channel: &str) -> Option<Level> {
    notif(|n| n.get_channel(channel)).map(|l| l.as_str().to_owned())
}
pub fn server_mute(_cx: &App, server: &str) -> Option<Mute> {
    notif(|n| n.get_server_mute(server).map(|m| Mute { until: m.until }))
        .filter(|m| mute_active(Some(m)))
}
pub fn channel_mute(_cx: &App, channel: &str) -> Option<Mute> {
    notif(|n| n.get_channel_mute(channel).map(|m| Mute { until: m.until }))
        .filter(|m| mute_active(Some(m)))
}

/// `isMuted(server)`
pub fn is_server_muted(cx: &App, server: &str) -> bool {
    server_mute(cx, server).is_some()
}

/// `isChannelMuted`
pub fn is_channel_muted(cx: &App, channel: &str) -> bool {
    channel_mute(cx, channel).is_some()
}

/// `isMuted(channel)`: by its server, its parent (threads) or itself.
pub fn is_muted(cx: &App, store: &zrzur_core::Store, channel: &str) -> bool {
    let c = store.channels.get(channel);
    let server = c.and_then(server_of);
    let parent = c.and_then(parent_of);
    server.is_some_and(|s| is_server_muted(cx, s))
        || parent.is_some_and(|p| is_channel_muted(cx, p))
        || is_channel_muted(cx, channel)
}

/// `computeForServer`: own choice, else the server's default ("All" → all, else mention).
pub fn compute_for_server(cx: &App, server: &zrzur_core::models::Server) -> Level {
    if let Some(own) = server_level(cx, &server.id) {
        return own;
    }
    match server
        .default_notifications
        .as_ref()
        .map(|d| format!("{d:?}"))
    {
        Some(d) if d == "All" => "all".into(),
        _ => "mention".into(),
    }
}

pub fn set_server_level(
    _state: &Entity<AppState>,
    server: &str,
    level: Option<&str>,
    cx: &mut App,
) {
    let level = level.and_then(NotificationState::parse);
    change_notif(cx, |n| n.set_server(server, level));
}

pub fn set_channel_level(
    _state: &Entity<AppState>,
    channel: &str,
    level: Option<&str>,
    cx: &mut App,
) {
    let level = level.and_then(NotificationState::parse);
    change_notif(cx, |n| n.set_channel(channel, level));
}

/// `setServerMute(server, { until })`; `None` unmutes.
pub fn set_server_mute(_state: &Entity<AppState>, server: &str, mute: Option<Mute>, cx: &mut App) {
    change_notif(cx, |n| {
        n.set_server_mute(server, mute.map(|m| MuteState { until: m.until }))
    });
}

pub fn set_channel_mute(
    _state: &Entity<AppState>,
    channel: &str,
    mute: Option<Mute>,
    cx: &mut App,
) {
    change_notif(cx, |n| {
        n.set_channel_mute(channel, mute.map(|m| MuteState { until: m.until }))
    });
}

/// `"everyone" | "roles"`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Suppress {
    Everyone,
    Roles,
}

impl Suppress {
    fn kind(self) -> SuppressKind {
        match self {
            Suppress::Everyone => SuppressKind::Everyone,
            Suppress::Roles => SuppressKind::Roles,
        }
    }
}

/// `getSuppress` (own choice for a server or channel)
pub fn get_suppress(_cx: &App, kind: Suppress, target: &str) -> Option<bool> {
    notif(|n| n.get_suppress(kind.kind(), target))
}

/// `isSuppressed` for a channel (inherits its server)
pub fn is_suppressed(cx: &App, kind: Suppress, channel: &str, server: Option<&str>) -> bool {
    get_suppress(cx, kind, channel)
        .or_else(|| server.and_then(|s| get_suppress(cx, kind, s)))
        .unwrap_or(false)
}

pub fn set_suppress(
    _state: &Entity<AppState>,
    kind: Suppress,
    target: &str,
    value: Option<bool>,
    cx: &mut App,
) {
    change_notif(cx, |n| n.set_suppress(kind.kind(), target, value));
}

// ------------------------------------------------------------ folders
//
// Written through `crate::logic::stores()` (`state.set("server-folders")`):
// the rail reads the same store, so it changes at once, and the logic's
// sync uploads it.

fn update_folders<R>(
    cx: &mut App,
    f: impl FnOnce(&mut zrzur_logic::state::server_folders::ServerFolders) -> R,
) -> R {
    let out = crate::logic::stores()
        .lock()
        .update("server-folders", |st| f(&mut st.server_folders));
    cx.refresh_windows();
    out
}

pub fn folders(_cx: &App) -> Vec<Folder> {
    crate::logic::stores().lock().server_folders.list().to_vec()
}

/// `folderOf`
pub fn folder_of(_cx: &App, server: &str) -> Option<Folder> {
    crate::logic::stores()
        .lock()
        .server_folders
        .of(server)
        .cloned()
}

/// `createFolder(name, servers)`: takes the servers out of other folders.
pub fn create_folder(
    _state: &Entity<AppState>,
    name: String,
    servers: Vec<String>,
    cx: &mut App,
) -> String {
    let id = ulid();
    update_folders(cx, |f| f.create(&name, &servers, &id))
}

/// `addToFolder`
pub fn add_to_folder(_state: &Entity<AppState>, folder: &str, server: &str, cx: &mut App) {
    update_folders(cx, |f| f.add_server(folder, server));
}

/// `removeFromFolder`
pub fn remove_from_folder(_state: &Entity<AppState>, server: &str, cx: &mut App) {
    update_folders(cx, |f| f.remove_server(server));
}

/// `deleteFolder`: the servers stay where they are in the list.
pub fn delete_folder(_state: &Entity<AppState>, folder: &str, cx: &mut App) {
    update_folders(cx, |f| f.remove(folder));
}

/// `editFolder` (name, colour)
pub fn edit_folder(
    _state: &Entity<AppState>,
    folder: &str,
    name: Option<String>,
    colour: Option<Option<String>>,
    cx: &mut App,
) {
    let changes = zrzur_logic::state::server_folders::FolderChanges { name, colour };
    update_folders(cx, |f| f.edit(folder, &changes));
}

// ------------------------------------------------------------ pins

pub fn is_pinned(_cx: &App, channel: &str) -> bool {
    crate::logic::stores().lock().pins.is_pinned(channel)
}

/// `Pins.toggle`: false when the pin did not fit ([`PINS_MAX`]); pins of
/// channels that are gone make room.
pub fn toggle_pin(state: &Entity<AppState>, channel: &str, cx: &mut App) -> bool {
    let pinned: Vec<String> = crate::logic::stores().lock().pins.list().to_vec();
    let known: HashSet<String> = {
        let s = state.read(cx);
        pinned
            .into_iter()
            .filter(|c| s.store.channels.contains_key(c))
            .collect()
    };
    let is_known = |id: &str| known.contains(id);
    let done = crate::logic::stores()
        .lock()
        .update("pins", |st| st.pins.toggle(channel, Some(&is_known)));
    crate::ui::menus::refresh(cx);
    done
}

// ------------------------------------------------------------ ignored

pub fn is_ignored(cx: &App, user: &str) -> bool {
    get(cx).is_some_and(|p| p.ignored.contains(user))
}

/// `toggleIgnore`: PUT or DELETE `/users/{id}/ignore`, the answer is the new list.
pub fn toggle_ignore(state: &Entity<AppState>, user: &str, cx: &mut App) {
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let ignored = is_ignored(cx, user);
    // (lane people) the name stays known on this device, also once the
    // server stops showing this person
    state.update(cx, |s, _| crate::ui::people::remember(s, user));
    let who = user.to_owned();
    let prefs = entity(cx).downgrade();
    let st = state.downgrade();
    cx.spawn(async move |cx| {
        let result =
            crate::runtime::run(async move { api.set_ignored(&who, !ignored).await }).await;
        match result {
            Ok(Ok(v)) => {
                let _ = prefs.update(cx, |p, cx| {
                    p.take_ignored(&v);
                    cx.notify();
                });
                crate::ui::menus::refresh_async(cx);
            }
            Ok(Err(e)) => {
                let _ = st.update(cx, |s, cx| s.show_error(crate::errors::error_text(&e), cx));
            }
            Err(_) => {}
        }
    })
    .detach();
}

// ------------------------------------------------------------ device settings

#[allow(dead_code)]
fn device_flag(name: &str) -> bool {
    std::fs::read_to_string(crate::session::data_dir().join(name)).is_ok_and(|v| v.trim() == "on")
}

/// `advanced:copy_id` (off by default, as on the web). A file `advanced-copy-id`
/// with `on` in the app's data folder turns it on until the Advanced page does.
pub fn copy_id() -> bool {
    // (lane toggles) the settings store (Settings › Advanced) decides now
    crate::logic::stores().lock().settings.copy_id
}

/// `advanced:own_window`
pub fn own_window() -> bool {
    crate::logic::stores().lock().settings.own_window
}

// ------------------------------------------------------------ channel helpers

/// The server a channel belongs to.
pub fn server_of(c: &zrzur_core::models::Channel) -> Option<&str> {
    match c {
        zrzur_core::models::Channel::TextChannel { server, .. } => Some(server.as_str()),
        _ => None,
    }
}

/// The channel a thread belongs to.
pub fn parent_of(c: &zrzur_core::models::Channel) -> Option<&str> {
    match c {
        zrzur_core::models::Channel::TextChannel { parent, .. } => parent.as_deref(),
        _ => None,
    }
}
