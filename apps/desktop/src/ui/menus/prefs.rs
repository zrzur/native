//! The account settings the menus read and change, synced like the web's
//! stores (`components/state/stores/*`, `Sync.ts`): each is one JSON string
//! under its key in `/sync/settings`, newest revision wins.
//!
//! - `notifications` (`NotificationOptions.ts`, `notificationLevels.ts`):
//!   per server and channel level, mutes with an end, suppress options
//! - `server-folders` (`ServerFolders.ts`, through `Ordering.ts`)
//! - `pins` (`Pins.ts`): pinned conversations and channels
//! - ignored people (`client/ignored.ts`): `/users/@me/ignored`
//! - `advanced:copy_id` (`Settings.ts`, a setting of this device)
//!
//! Read with [`get`]; change with the setters, which save at once.

use std::collections::{BTreeMap, HashSet};

use gpui::{App, AppContext, Entity};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::state::AppState;

/// `"all" | "mention" | "none"`
pub type Level = String;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Mute {
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub until: Option<i64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Notifications {
    #[serde(default)]
    pub server: BTreeMap<String, Level>,
    #[serde(default)]
    pub channel: BTreeMap<String, Level>,
    #[serde(default)]
    pub server_mutes: BTreeMap<String, Mute>,
    #[serde(default)]
    pub channel_mutes: BTreeMap<String, Mute>,
    #[serde(default)]
    pub suppress_everyone: BTreeMap<String, bool>,
    #[serde(default)]
    pub suppress_roles: BTreeMap<String, bool>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Folder {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub colour: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub collapsed: Option<bool>,
    #[serde(default)]
    pub servers: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Folders {
    #[serde(default)]
    folders: Vec<Folder>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Pins {
    #[serde(default)]
    channels: Vec<String>,
}

/// `PINS_MAX`
pub const PINS_MAX: usize = 20;

#[derive(Default)]
pub struct Prefs {
    pub notifications: Notifications,
    pub folders: Vec<Folder>,
    pub pins: Vec<String>,
    pub ignored: HashSet<String>,
    revision: BTreeMap<String, i64>,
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
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

const KEYS: [&str; 3] = ["notifications", "server-folders", "pins"];

/// Takes the synced values the app already has (Ready, settings events) and,
/// the first time, fetches the keys and the ignored list. Call before a menu
/// opens; cheap when nothing changed.
pub fn ensure(state: &Entity<AppState>, cx: &mut App) {
    let prefs = entity(cx);
    let settings = state.read(cx).store.settings.clone();
    prefs.update(cx, |p, cx| {
        if p.merge_all(&settings) {
            cx.notify();
        }
    });
    if prefs.read(cx).fetched {
        return;
    }
    let Some(api) = state.read(cx).api.clone() else { return };
    prefs.update(cx, |p, _| p.fetched = true);
    let weak = prefs.downgrade();
    cx.spawn(async move |cx| {
        let a = api.clone();
        let settings = crate::runtime::run(async move { a.fetch_settings(&KEYS).await }).await;
        let a = api.clone();
        let ignored = crate::runtime::run(async move { a.get::<Value>("/users/@me/ignored").await }).await;
        let _ = weak.update(cx, |p, cx| {
            if let Ok(Ok(s)) = settings {
                p.merge_all(&s);
            }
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
    fn merge_all(&mut self, settings: &zrzur_core::models::UserSettings) -> bool {
        let mut changed = false;
        for key in KEYS {
            if let Some((ts, data)) = settings.get(key)
                && self.revision.get(key).is_none_or(|old| ts > old)
                && let Ok(v) = serde_json::from_str::<Value>(data)
            {
                self.revision.insert(key.to_owned(), *ts);
                match key {
                    "notifications" => self.notifications = clean_notifications(&v),
                    "server-folders" => {
                        self.folders = serde_json::from_value::<Folders>(v).map(|f| f.folders).unwrap_or_default();
                        self.folders.retain(|f| !f.servers.is_empty());
                    }
                    "pins" => {
                        let list = serde_json::from_value::<Pins>(v).map(|p| p.channels).unwrap_or_default();
                        let mut out: Vec<String> = Vec::new();
                        for id in list {
                            if !id.is_empty() && !out.contains(&id) && out.len() < PINS_MAX {
                                out.push(id);
                            }
                        }
                        self.pins = out;
                    }
                    _ => {}
                }
                changed = true;
            }
        }
        changed
    }

    fn take_ignored(&mut self, v: &Value) {
        if let Some(users) = v.get("users").and_then(|u| u.as_array()) {
            self.ignored = users.iter().filter_map(|u| u.as_str().map(str::to_owned)).collect();
        }
    }

    fn value_of(&self, key: &str) -> Value {
        match key {
            "notifications" => serde_json::to_value(&self.notifications).unwrap_or(Value::Null),
            "server-folders" => serde_json::to_value(Folders { folders: self.folders.clone() }).unwrap_or(Value::Null),
            "pins" => serde_json::to_value(Pins { channels: self.pins.clone() }).unwrap_or(Value::Null),
            _ => Value::Null,
        }
    }
}

/// `NotificationOptions.clean`
fn clean_notifications(v: &Value) -> Notifications {
    let mut out = Notifications::default();
    let now = now_ms();
    let levels = ["all", "mention", "none"];
    let mut level_map = |field: &str, mutes: &mut BTreeMap<String, Mute>| -> BTreeMap<String, Level> {
        let mut map = BTreeMap::new();
        if let Some(obj) = v.get(field).and_then(|o| o.as_object()) {
            for (id, entry) in obj {
                match entry.as_str() {
                    Some("muted") => {
                        mutes.insert(id.clone(), Mute::default());
                    }
                    Some(l) if levels.contains(&l) => {
                        map.insert(id.clone(), l.to_owned());
                    }
                    _ => {}
                }
            }
        }
        map
    };
    let mut server_mutes = BTreeMap::new();
    let mut channel_mutes = BTreeMap::new();
    out.server = level_map("server", &mut server_mutes);
    out.channel = level_map("channel", &mut channel_mutes);
    let mutes = |field: &str, into: &mut BTreeMap<String, Mute>| {
        if let Some(obj) = v.get(field).and_then(|o| o.as_object()) {
            for (id, entry) in obj {
                if !entry.is_object() {
                    continue;
                }
                match entry.get("until") {
                    None | Some(Value::Null) => {
                        into.insert(id.clone(), Mute::default());
                    }
                    Some(u) => {
                        if let Some(until) = u.as_f64().map(|f| f as i64)
                            && until > now
                        {
                            into.insert(id.clone(), Mute { until: Some(until) });
                        }
                    }
                }
            }
        }
    };
    mutes("server_mutes", &mut server_mutes);
    mutes("channel_mutes", &mut channel_mutes);
    out.server_mutes = server_mutes;
    out.channel_mutes = channel_mutes;
    let flags = |field: &str| -> BTreeMap<String, bool> {
        v.get(field)
            .and_then(|o| o.as_object())
            .map(|o| o.iter().filter_map(|(k, b)| b.as_bool().map(|b| (k.clone(), b))).collect())
            .unwrap_or_default()
    };
    out.suppress_everyone = flags("suppress_everyone");
    out.suppress_roles = flags("suppress_roles");
    out
}

/// Changes the store and sends the key (`Sync.save`).
fn change(state: &Entity<AppState>, key: &'static str, cx: &mut App, f: impl FnOnce(&mut Prefs)) {
    let prefs = entity(cx);
    let ts = now_ms();
    let value = prefs.update(cx, |p, cx| {
        f(p);
        p.revision.insert(key.to_owned(), ts);
        cx.notify();
        p.value_of(key)
    });
    crate::ui::menus::refresh(cx);
    let Some(api) = state.read(cx).api.clone() else { return };
    let mut map = serde_json::Map::new();
    map.insert(key.to_owned(), Value::String(value.to_string()));
    let st = state.downgrade();
    cx.spawn(async move |cx| {
        if let Ok(Err(e)) = crate::runtime::run(async move { api.set_settings(&map, Some(ts)).await }).await {
            let _ = st.update(cx, |s, cx| s.show_error(crate::errors::error_text(&e), cx));
        }
    })
    .detach();
}

// ------------------------------------------------------------ notifications

/// `muteActive`
pub fn mute_active(m: Option<&Mute>) -> bool {
    m.is_some_and(|m| m.until.is_none_or(|u| u > now_ms()))
}

fn notif(cx: &App) -> Notifications {
    get(cx).map(|p| p.notifications.clone()).unwrap_or_default()
}

pub fn server_level(cx: &App, server: &str) -> Option<Level> {
    get(cx).and_then(|p| p.notifications.server.get(server).cloned())
}
pub fn channel_level(cx: &App, channel: &str) -> Option<Level> {
    get(cx).and_then(|p| p.notifications.channel.get(channel).cloned())
}
pub fn server_mute(cx: &App, server: &str) -> Option<Mute> {
    get(cx).and_then(|p| p.notifications.server_mutes.get(server).cloned()).filter(|m| mute_active(Some(m)))
}
pub fn channel_mute(cx: &App, channel: &str) -> Option<Mute> {
    get(cx).and_then(|p| p.notifications.channel_mutes.get(channel).cloned()).filter(|m| mute_active(Some(m)))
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
    server.is_some_and(|s| is_server_muted(cx, s)) || parent.is_some_and(|p| is_channel_muted(cx, p)) || is_channel_muted(cx, channel)
}

/// `computeForServer`: own choice, else the server's default ("All" → all, else mention).
pub fn compute_for_server(cx: &App, server: &zrzur_core::models::Server) -> Level {
    if let Some(own) = server_level(cx, &server.id) {
        return own;
    }
    match server.default_notifications.as_ref().map(|d| format!("{d:?}")) {
        Some(d) if d == "All" => "all".into(),
        _ => "mention".into(),
    }
}

pub fn set_server_level(state: &Entity<AppState>, server: &str, level: Option<&str>, cx: &mut App) {
    let id = server.to_owned();
    let level = level.map(str::to_owned);
    change(state, "notifications", cx, move |p| match level {
        Some(l) => {
            p.notifications.server.insert(id, l);
        }
        None => {
            p.notifications.server.remove(&id);
        }
    });
}

pub fn set_channel_level(state: &Entity<AppState>, channel: &str, level: Option<&str>, cx: &mut App) {
    let id = channel.to_owned();
    let level = level.map(str::to_owned);
    change(state, "notifications", cx, move |p| match level {
        Some(l) => {
            p.notifications.channel.insert(id, l);
        }
        None => {
            p.notifications.channel.remove(&id);
        }
    });
}

/// `setServerMute(server, { until })`; `None` unmutes.
pub fn set_server_mute(state: &Entity<AppState>, server: &str, mute: Option<Mute>, cx: &mut App) {
    let id = server.to_owned();
    change(state, "notifications", cx, move |p| match mute {
        Some(m) => {
            p.notifications.server_mutes.insert(id, m);
        }
        None => {
            p.notifications.server_mutes.remove(&id);
        }
    });
}

pub fn set_channel_mute(state: &Entity<AppState>, channel: &str, mute: Option<Mute>, cx: &mut App) {
    let id = channel.to_owned();
    change(state, "notifications", cx, move |p| match mute {
        Some(m) => {
            p.notifications.channel_mutes.insert(id, m);
        }
        None => {
            p.notifications.channel_mutes.remove(&id);
        }
    });
}

/// `"everyone" | "roles"`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Suppress {
    Everyone,
    Roles,
}

/// `getSuppress` (own choice for a server or channel)
pub fn get_suppress(cx: &App, kind: Suppress, target: &str) -> Option<bool> {
    let n = notif(cx);
    let map = match kind {
        Suppress::Everyone => &n.suppress_everyone,
        Suppress::Roles => &n.suppress_roles,
    };
    map.get(target).copied()
}

/// `isSuppressed` for a channel (inherits its server)
pub fn is_suppressed(cx: &App, kind: Suppress, channel: &str, server: Option<&str>) -> bool {
    get_suppress(cx, kind, channel).or_else(|| server.and_then(|s| get_suppress(cx, kind, s))).unwrap_or(false)
}

pub fn set_suppress(state: &Entity<AppState>, kind: Suppress, target: &str, value: Option<bool>, cx: &mut App) {
    let id = target.to_owned();
    change(state, "notifications", cx, move |p| {
        let map = match kind {
            Suppress::Everyone => &mut p.notifications.suppress_everyone,
            Suppress::Roles => &mut p.notifications.suppress_roles,
        };
        match value {
            Some(v) => {
                map.insert(id, v);
            }
            None => {
                map.remove(&id);
            }
        }
    });
}

// ------------------------------------------------------------ folders

pub fn folders(cx: &App) -> Vec<Folder> {
    get(cx).map(|p| p.folders.clone()).unwrap_or_default()
}

/// `folderOf`
pub fn folder_of(cx: &App, server: &str) -> Option<Folder> {
    get(cx).and_then(|p| p.folders.iter().find(|f| f.servers.iter().any(|s| s == server)).cloned())
}

fn write_folders(p: &mut Prefs, folders: Vec<Folder>) {
    p.folders = folders.into_iter().filter(|f| !f.servers.is_empty()).collect();
}

/// `createFolder(name, servers)`: takes the servers out of other folders.
pub fn create_folder(state: &Entity<AppState>, name: String, servers: Vec<String>, cx: &mut App) -> String {
    let id = format!("folder-{}", ulid());
    let fid = id.clone();
    change(state, "server-folders", cx, move |p| {
        let claimed: HashSet<&String> = servers.iter().collect();
        let mut list: Vec<Folder> = p
            .folders
            .iter()
            .map(|f| Folder { servers: f.servers.iter().filter(|s| !claimed.contains(s)).cloned().collect(), ..f.clone() })
            .collect();
        list.push(Folder { id: fid, name, colour: None, collapsed: Some(false), servers: servers.clone() });
        write_folders(p, list);
    });
    id
}

/// `addToFolder`
pub fn add_to_folder(state: &Entity<AppState>, folder: &str, server: &str, cx: &mut App) {
    let (folder, server) = (folder.to_owned(), server.to_owned());
    change(state, "server-folders", cx, move |p| {
        let list = p
            .folders
            .iter()
            .map(|f| {
                if f.id == folder {
                    let mut f = f.clone();
                    f.collapsed = Some(false);
                    if !f.servers.contains(&server) {
                        f.servers.push(server.clone());
                    }
                    f
                } else {
                    Folder { servers: f.servers.iter().filter(|s| **s != server).cloned().collect(), ..f.clone() }
                }
            })
            .collect();
        write_folders(p, list);
    });
}

/// `removeFromFolder`
pub fn remove_from_folder(state: &Entity<AppState>, server: &str, cx: &mut App) {
    let server = server.to_owned();
    change(state, "server-folders", cx, move |p| {
        let list = p.folders.iter().map(|f| Folder { servers: f.servers.iter().filter(|s| **s != server).cloned().collect(), ..f.clone() }).collect();
        write_folders(p, list);
    });
}

/// `deleteFolder`: the servers stay where they are in the list.
pub fn delete_folder(state: &Entity<AppState>, folder: &str, cx: &mut App) {
    let folder = folder.to_owned();
    change(state, "server-folders", cx, move |p| {
        let list = p.folders.iter().filter(|f| f.id != folder).cloned().collect();
        write_folders(p, list);
    });
}

/// `editFolder` (name, colour)
pub fn edit_folder(state: &Entity<AppState>, folder: &str, name: Option<String>, colour: Option<Option<String>>, cx: &mut App) {
    let folder = folder.to_owned();
    change(state, "server-folders", cx, move |p| {
        let list = p
            .folders
            .iter()
            .map(|f| {
                let mut f = f.clone();
                if f.id == folder {
                    if let Some(n) = &name {
                        f.name = n.clone();
                    }
                    if let Some(c) = &colour {
                        f.colour = c.clone();
                    }
                }
                f
            })
            .collect();
        write_folders(p, list);
    });
}

// ------------------------------------------------------------ pins

pub fn is_pinned(cx: &App, channel: &str) -> bool {
    get(cx).is_some_and(|p| p.pins.iter().any(|c| c == channel))
}

/// `Pins.toggle`: false when the pin did not fit ([`PINS_MAX`]).
pub fn toggle_pin(state: &Entity<AppState>, channel: &str, cx: &mut App) -> bool {
    let current = get(cx).map(|p| p.pins.clone()).unwrap_or_default();
    let channel = channel.to_owned();
    if current.contains(&channel) {
        change(state, "pins", cx, move |p| p.pins.retain(|c| *c != channel));
        return true;
    }
    let known: Vec<String> = {
        let s = state.read(cx);
        current.into_iter().filter(|c| s.store.channels.contains_key(c)).collect()
    };
    if known.len() >= PINS_MAX {
        return false;
    }
    change(state, "pins", cx, move |p| {
        let mut list = known;
        list.push(channel);
        p.pins = list;
    });
    true
}

// ------------------------------------------------------------ ignored

pub fn is_ignored(cx: &App, user: &str) -> bool {
    get(cx).is_some_and(|p| p.ignored.contains(user))
}

/// `toggleIgnore`: PUT or DELETE `/users/{id}/ignore`, the answer is the new list.
pub fn toggle_ignore(state: &Entity<AppState>, user: &str, cx: &mut App) {
    let Some(api) = state.read(cx).api.clone() else { return };
    let ignored = is_ignored(cx, user);
    let path = format!("/users/{}/ignore", zrzur_core::api::seg(user));
    let prefs = entity(cx).downgrade();
    let st = state.downgrade();
    cx.spawn(async move |cx| {
        let result = crate::runtime::run(async move {
            if ignored {
                api.request::<Value>(reqwest::Method::DELETE, &path, None, &zrzur_core::api::Extra::default()).await
            } else {
                api.put::<Value>(&path, &serde_json::json!({})).await
            }
        })
        .await;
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

fn device_flag(name: &str) -> bool {
    std::fs::read_to_string(crate::session::data_dir().join(name)).is_ok_and(|v| v.trim() == "on")
}

/// `advanced:copy_id` (off by default, as on the web). A file `advanced-copy-id`
/// with `on` in the app's data folder turns it on until the Advanced page does.
pub fn copy_id() -> bool {
    device_flag("advanced-copy-id")
}

/// `advanced:own_window`
pub fn own_window() -> bool {
    device_flag("advanced-own-window")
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
