//! Activities in voice rooms and chats (proposals 0067, 0072), as `revolt_models::v0::
//! room_activities` on the server. The pinned backend models do not know
//! them yet: the types are here, and a server's own switch
//! (`activities_enabled`) is read from the raw JSON and kept by server, like
//! [`crate::role_name_style`]. An old server sends none of it: all off.

use std::collections::{BTreeMap, HashSet};
use std::sync::{LazyLock, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::room_app::RoomAppPlace;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum RoomActivityKind {
    /// draw and guess, a game of our own
    Draw,
    /// one video at the same moment for everybody
    Watch,
    /// the activity of a bot, see [`RoomActivityApp`]
    App,
}

impl RoomActivityKind {
    pub fn path(self) -> &'static str {
        match self {
            Self::Draw => "draw",
            Self::Watch => "watch",
            Self::App => "app",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WatchSource {
    Youtube,
    File,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct WatchItem {
    #[serde(rename = "_id")]
    pub id: String,
    pub source: WatchSource,
    /// a YouTube id, or `<id>/<name>` on the file server
    pub media: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub added_by: String,
}

/// While it plays, the moment is `position_ms` plus the time since `at`
/// (in the server's clock).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct WatchState {
    #[serde(default)]
    pub current: Option<WatchItem>,
    #[serde(default)]
    pub next: Vec<WatchItem>,
    #[serde(default)]
    pub playing: bool,
    #[serde(default)]
    pub position_ms: u64,
    #[serde(default)]
    pub at: u64,
    #[serde(default)]
    pub host_only: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RoomActivity {
    #[serde(rename = "_id")]
    pub id: String,
    pub kind: RoomActivityKind,
    /// `Chat` or `Private`; none in a voice room
    #[serde(default, deserialize_with = "known_place")]
    pub place: Option<RoomAppPlace>,
    /// Nobody is in it: it ends then (the server's clock, ms) unless somebody
    /// joins. Only in chats
    #[serde(default)]
    pub ends_at: Option<u64>,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub people: Vec<String>,
    #[serde(default)]
    pub revision: u64,
    #[serde(default)]
    pub watch: Option<WatchState>,
    /// which one, while `kind` is `app`
    #[serde(default)]
    pub app: Option<RoomActivityApp>,
}

/// The activity of a bot that is open in a room
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RoomActivityApp {
    pub app_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub developer: String,
    /// a file, as the server sends it
    #[serde(default)]
    pub cover: Option<Value>,
    /// the bot's picture, a file
    #[serde(default)]
    pub icon: Option<Value>,
    /// `#rrggbb`
    #[serde(default)]
    pub colour: Option<String>,
    /// 0: the server did not say
    #[serde(default)]
    pub max_people: u32,
    /// tried by its owner and testers, not reviewed
    #[serde(default)]
    pub test: bool,
    /// The number a private chat is known by to the developer, never its id;
    /// only for the people in it
    #[serde(default)]
    pub room: Option<String>,
    /// by user id: the number and the name the page knows somebody by
    #[serde(default)]
    pub known_as: BTreeMap<String, RoomAppPerson>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RoomAppPerson {
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// lets the others in it and their pages know when they speak
    #[serde(default)]
    pub voice: bool,
}

/// `GET /channels/:id/activity`
#[derive(Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomActivityInfo {
    /// kinds this app does not know are left out
    #[serde(default, deserialize_with = "known")]
    pub available: Vec<RoomActivityKind>,
    #[serde(default)]
    pub activity: Option<RoomActivity>,
    /// test versions beside it, for their owner and testers alone
    #[serde(default)]
    pub tests: Vec<RoomActivity>,
    #[serde(default)]
    pub open: Option<String>,
    #[serde(default)]
    pub now: u64,
}

/// `GET /servers/:id/activities`, `GET /users/@me/activities`: what runs, by
/// channel, as somebody sees it who is not in it. One this app does not know
/// is left out.
#[derive(Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomActivities {
    #[serde(default, deserialize_with = "known_by_channel")]
    pub activities: BTreeMap<String, RoomActivity>,
}

fn known_by_channel<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<BTreeMap<String, RoomActivity>, D::Error> {
    Ok(BTreeMap::<String, Value>::deserialize(d)?
        .into_iter()
        .filter_map(|(id, v)| Some((id, serde_json::from_value(v).ok()?)))
        .collect())
}

fn known_place<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<RoomAppPlace>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).ok())
}

fn known<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<RoomActivityKind>, D::Error> {
    Ok(Vec::<Value>::deserialize(d)?
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect())
}

/// Servers that switched activities on
static ON: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

fn set(server: &str, on: bool) {
    if let Ok(mut s) = ON.lock() {
        if on {
            s.insert(server.to_owned());
        } else {
            s.remove(server);
        }
    }
}

/// Looks through any JSON (an events frame, a REST answer) for the switch
pub fn note_value(v: &Value) {
    match v {
        Value::Object(o) => {
            let text = |k: &str| o.get(k).and_then(Value::as_str);
            let switch = o.get("activities_enabled").and_then(Value::as_bool);
            // a whole server: without the field it is off
            if let (Some(id), Some(_), Some(true)) = (
                text("_id"),
                text("owner"),
                o.get("channels").map(Value::is_array),
            ) {
                return set(id, switch.unwrap_or(false));
            }
            if let (Some("ServerUpdate"), Some(id)) = (text("type"), text("id")) {
                if let Some(on) = o
                    .get("data")
                    .and_then(|d| d.get("activities_enabled"))
                    .and_then(Value::as_bool)
                {
                    set(id, on);
                }
                return;
            }
            o.values()
                .filter(|v| v.is_object() || v.is_array())
                .for_each(note_value);
        }
        Value::Array(a) => a
            .iter()
            .filter(|v| v.is_object() || v.is_array())
            .for_each(note_value),
        _ => {}
    }
}

/// A REST answer's bytes: looked through only when they hold the field
pub fn note_bytes(bytes: &[u8]) {
    const FIELD: &[u8] = b"\"activities_enabled\"";
    if bytes.windows(FIELD.len()).any(|w| w == FIELD)
        && let Ok(v) = serde_json::from_slice::<Value>(bytes)
    {
        note_value(&v);
    }
}

/// The server switched activities on (the switch in its settings)
pub fn enabled_in(server: &str) -> bool {
    ON.lock().is_ok_and(|s| s.contains(server))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_switch() {
        let server = |on: Value| json!({"type": "Ready", "servers": [{"_id": "A1", "owner": "u", "channels": [], "activities_enabled": on}]});
        note_value(&server(json!(true)));
        assert!(enabled_in("A1") && !enabled_in("A2"));
        note_value(&json!({"type": "ServerUpdate", "id": "A1", "data": {"name": "x"}}));
        assert!(enabled_in("A1"));
        note_value(
            &json!({"type": "ServerUpdate", "id": "A1", "data": {"activities_enabled": false}}),
        );
        assert!(!enabled_in("A1"));
    }

    #[test]
    fn a_newer_kind_is_left_out() {
        let i: RoomActivityInfo =
            serde_json::from_value(json!({"available": ["watch", "chess"], "now": 5})).unwrap();
        assert_eq!(i.available, [RoomActivityKind::Watch]);
        let a: RoomActivity = serde_json::from_value(json!({"_id": "x", "kind": "app", "host": "u", "people": ["u"],
            "app": {"app_id": "b", "name": "Chess", "developer": "Studio", "server": "s", "max_people": 4, "known_as": {"u": {"id": "7", "name": "Lina"}}}})).unwrap();
        let app = a.app.unwrap();
        assert_eq!((app.known_as["u"].id.as_str(), app.max_people), ("7", 4));
        assert!(
            serde_json::from_value::<RoomActivity>(
                json!({"_id": "x", "kind": "chess", "host": "u"})
            )
            .is_err()
        );
    }

    #[test]
    fn where_it_runs() {
        let read = |more: Value| {
            let mut v = json!({"_id": "x", "kind": "watch", "host": "u"});
            v.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            serde_json::from_value::<RoomActivity>(v).unwrap()
        };
        assert_eq!(
            (read(json!({})).place, read(json!({})).ends_at),
            (None, None),
            "a voice room says nothing"
        );
        let empty = read(json!({"place": "private", "ends_at": 1766666666000u64, "people": []}));
        assert_eq!(
            (empty.place, empty.ends_at),
            (Some(RoomAppPlace::Private), Some(1766666666000))
        );
        assert_eq!(
            read(json!({"place": "moon"})).place,
            None,
            "a newer word does not lose the activity"
        );
        let all: RoomActivities = serde_json::from_value(json!({"activities": {
            "A": {"_id": "x", "kind": "watch", "host": "u", "place": "chat"}, "B": {"_id": "y", "kind": "chess", "host": "u"}}}))
        .unwrap();
        assert_eq!(all.activities.keys().collect::<Vec<_>>(), ["A"]);
    }
}
