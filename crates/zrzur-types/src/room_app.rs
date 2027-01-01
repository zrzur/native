//! Activities of bots (proposal 0067): a web page of a developer that people
//! open together in a voice room. Not in the pinned models yet; the names are
//! the backend's (`models/src/v0/room_apps.rs`).

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};
use serde_json::Value;

/// A list from a newer server: what this app does not know is left out
fn known<'de, T: DeserializeOwned, D: Deserializer<'de>>(d: D) -> Result<Vec<T>, D::Error> {
    Ok(Vec::<Value>::deserialize(d)?
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect())
}

fn known_one<'de, T: DeserializeOwned, D: Deserializer<'de>>(d: D) -> Result<Option<T>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).ok())
}

fn known_if_said<'de, T: DeserializeOwned, D: Deserializer<'de>>(
    d: D,
) -> Result<Option<Vec<T>>, D::Error> {
    Ok(Option::<Vec<Value>>::deserialize(d)?.map(|l| {
        l.into_iter()
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect()
    }))
}

/// Where the activity of a bot stands
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RoomAppState {
    #[default]
    Draft,
    /// The owner and the testers can open it
    Testing,
    /// Sent in; the owner and the testers can still open it
    Review,
    Published,
    Paused,
}

/// What an activity may ask a person for
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RoomAppPermission {
    #[serde(rename = "voice.read")]
    VoiceRead,
    #[serde(rename = "place.read")]
    PlaceRead,
    #[serde(rename = "presence.write")]
    PresenceWrite,
    /// Which of their friends play it too
    #[serde(rename = "friends.read")]
    FriendsRead,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RoomAppPlatform {
    Desktop,
    Phone,
    Web,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RoomAppPlace {
    Voice,
    Chat,
    Private,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RoomAppOrientation {
    #[default]
    Any,
    Portrait,
    Landscape,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RoomAppAge {
    #[default]
    #[serde(rename = "all")]
    All,
    #[serde(rename = "16")]
    Sixteen,
    #[serde(rename = "18")]
    Adult,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RoomAppProof {
    /// A TXT record at `_zrzur-verification.<host>`
    Dns,
    /// A line in `https://<host>/.well-known/zrzur-verification.txt`
    Website,
}

/// Where requests to a path of the activity go
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomAppMapping {
    pub prefix: String,
    pub target: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RoomAppPermissionAsk {
    pub id: RoomAppPermission,
    /// The developer's one line about it
    #[serde(default)]
    pub reason: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RoomAppVerifiedHost {
    pub host: String,
    pub method: RoomAppProof,
    #[serde(default)]
    pub at: i64,
    /// Since when the proof is gone (ms): after a week the activity pauses
    #[serde(default)]
    pub lost_at: Option<i64>,
}

/// The activity as its owner sees it
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct RoomApp {
    pub state: RoomAppState,
    pub developer: String,
    pub description: String,
    /// a file object
    pub cover: Option<Value>,
    pub max_people: i32,
    pub mappings: Vec<RoomAppMapping>,
    pub test_target: Option<String>,
    pub testers: Vec<String>,
    #[serde(deserialize_with = "known")]
    pub platforms: Vec<RoomAppPlatform>,
    #[serde(deserialize_with = "known")]
    pub places: Vec<RoomAppPlace>,
    pub orientation: RoomAppOrientation,
    #[serde(deserialize_with = "known")]
    pub permissions: Vec<RoomAppPermissionAsk>,
    pub age: RoomAppAge,
    pub verified_hosts: Vec<RoomAppVerifiedHost>,
    pub paused_from: Option<RoomAppState>,
    /// Paused by the platform: its owner cannot start it again
    pub stopped: bool,
    pub revision: i64,
    pub colour: Option<String>,
    /// a file object
    pub preview: Option<Value>,
    pub kind: Option<String>,
    pub tags: Vec<String>,
    pub min_people: Option<i32>,
    pub purchases: bool,
    /// The platform's word to its owner, when it was sent back or stopped
    pub note: Option<String>,
    /// What that was about: `sign_in`, `description`, `age`, `links`, `permissions`
    pub returned_for: Vec<String>,
    /// A name and picture that wait for the platform
    pub new_look: Option<Value>,
}

/// `GET`/`PUT /bots/:bot/room_app`
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct RoomAppOwned {
    pub app: RoomApp,
    #[serde(default)]
    pub unproved_hosts: Vec<String>,
    /// The line that proves a host
    #[serde(default)]
    pub proof: String,
    /// The bot is called or looks other than what people see: `submit` sends
    /// that in
    #[serde(default)]
    pub look_changed: bool,
}

/// The whole activity, as it is sent
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct DataRoomApp {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<RoomAppState>,
    pub developer: String,
    pub description: String,
    pub cover: Option<String>,
    pub max_people: i32,
    pub mappings: Vec<RoomAppMapping>,
    pub test_target: Option<String>,
    pub testers: Vec<String>,
    pub platforms: Vec<RoomAppPlatform>,
    pub places: Vec<RoomAppPlace>,
    pub orientation: RoomAppOrientation,
    pub permissions: Vec<RoomAppPermissionAsk>,
    pub age: RoomAppAge,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colour: Option<String>,
    /// the file's id
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_people: Option<i32>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub purchases: bool,
}

/// An activity as people see it before they open it
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RoomAppCard {
    /// The bot's id
    pub app_id: String,
    pub name: String,
    #[serde(default)]
    pub developer: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub cover: Option<Value>,
    #[serde(default)]
    pub max_people: i32,
    #[serde(default, deserialize_with = "known")]
    pub platforms: Vec<RoomAppPlatform>,
    #[serde(default)]
    pub orientation: RoomAppOrientation,
    #[serde(default)]
    pub age: RoomAppAge,
    #[serde(default, deserialize_with = "known")]
    pub permissions: Vec<RoomAppPermissionAsk>,
    #[serde(default)]
    pub terms_of_service_url: String,
    #[serde(default)]
    pub privacy_policy_url: String,
    /// Tried by its owner and testers: not reviewed yet
    #[serde(default)]
    pub test: bool,
    /// Published, and this person may also open its test version: only its
    /// owner and testers
    #[serde(default)]
    pub can_test: bool,
    /// Its bot is on this server
    #[serde(default)]
    pub installed: bool,
    /// The bot's picture, a file object
    #[serde(default)]
    pub icon: Option<Value>,
    /// `#rrggbb`
    #[serde(default)]
    pub colour: Option<String>,
    /// A picture or a silent video, a file object
    #[serde(default)]
    pub preview: Option<Value>,
    /// Fixed words; the app has the texts and leaves out what it does not know
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub min_people: Option<i32>,
    #[serde(default)]
    pub purchases: bool,
    #[serde(default, deserialize_with = "known")]
    pub places: Vec<RoomAppPlace>,
    #[serde(default)]
    pub support_url: Option<String>,
}

impl RoomAppCard {
    /// The card of the test version of a published activity: a session of its
    /// own. One that is not published yet has no other.
    pub fn beside(&self) -> bool {
        self.test && self.can_test
    }
}

/// Something paid for in the shelf
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct RoomAppAd {
    #[serde(rename = "_id")]
    pub id: String,
    pub advertiser: String,
    /// Said only when it is somebody else
    #[serde(default)]
    pub payer: Option<String>,
    #[serde(flatten)]
    pub what: RoomAppAdKind,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RoomAppAdKind {
    /// Of an activity here
    Activity { app: Box<RoomAppCard> },
    /// Of a game or a thing in a shop elsewhere
    Outside(Box<RoomAppOutside>),
}

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct RoomAppOutside {
    pub name: String,
    pub line: String,
    pub text: String,
    pub icon: Option<Value>,
    pub cover: Option<Value>,
    pub preview: Option<Value>,
    pub colour: Option<String>,
    pub tags: Vec<String>,
    pub age: RoomAppAge,
    pub shop: String,
    pub url: String,
    pub host: String,
}

/// `GET /room_apps/shelf`
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct RoomAppShelf {
    #[serde(deserialize_with = "known_one")]
    pub place: Option<RoomAppPlace>,
    pub can_start: bool,
    /// Our own that may be started here: `watch`, `draw`
    pub ours: Vec<String>,
    #[serde(deserialize_with = "known")]
    pub apps: Vec<RoomAppCard>,
    #[serde(deserialize_with = "known")]
    pub testing: Vec<RoomAppCard>,
    pub activity: Option<Value>,
    /// The test versions that run here and that this person may see
    #[serde(deserialize_with = "known")]
    pub tests: Vec<crate::room_activity::RoomActivity>,
    #[serde(deserialize_with = "known")]
    pub ads: Vec<RoomAppAd>,
}

/// What is counted of an ad, without a name
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RoomAppAdSeen {
    Shown,
    Opened,
    Pressed,
}

/// `GET /channels/:room/room_apps`
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct RoomAppList {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default, deserialize_with = "known")]
    pub apps: Vec<RoomAppCard>,
    /// What is open there now (a `RoomActivity`)
    #[serde(default)]
    pub activity: Option<Value>,
    /// The test versions that run here and that this person may see
    #[serde(default, deserialize_with = "known")]
    pub tests: Vec<crate::room_activity::RoomActivity>,
}

/// `POST /channels/:room/room_apps/:app`
#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct DataStartRoomApp {
    /// What the person allowed on the card, maybe nothing. Left out: use
    /// what was allowed before, or ask
    #[serde(skip_serializing_if = "Option::is_none")]
    pub consents: Option<Vec<RoomAppPermission>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub join: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform: Option<RoomAppPlatform>,
    /// The person's language: the page hears it
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
    /// From a shared link, for the page: what the page itself put there
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_id: Option<String>,
    /// From a shared link: who shared it, as [`RoomAppOpened::referrer`]
    /// said it. Only the server can read it
    #[serde(skip_serializing_if = "Option::is_none")]
    pub referrer_id: Option<String>,
    /// The test version beside the published one
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub test: bool,
}

/// `GET /channels/:room/room_apps/:app/friends`
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct RoomAppFriends {
    #[serde(default)]
    pub friends: Vec<RoomAppFriend>,
}

/// A friend who plays it too, by their number in this activity
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct RoomAppFriend {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub here: bool,
}

/// The answer to a person who wants to open an activity
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum RoomAppStarted {
    /// Show the card first, then send `consents`. Nothing was started
    ConsentNeeded {
        app: Box<RoomAppCard>,
        #[serde(default, deserialize_with = "known")]
        allowed: Vec<RoomAppPermission>,
    },
    /// The person is in it now
    Opened(RoomAppOpened),
}

#[derive(Deserialize, Clone, PartialEq)]
pub struct RoomAppOpened {
    /// The room's activity (`RoomActivity`, `kind: app`)
    pub session: Value,
    /// The address to open, once and only for half a minute
    pub open: String,
    /// For the page, to show to its own server
    pub launch_token: String,
    /// The person's number in this activity
    pub person: String,
    /// For the links they share: them, sealed, so that a link in a chat never
    /// shows the number. An older server says none
    #[serde(default)]
    pub referrer: Option<String>,
    /// The number of who shared the link the person came by
    #[serde(default)]
    pub referrer_id: Option<String>,
    #[serde(default, deserialize_with = "known")]
    pub allowed: Vec<RoomAppPermission>,
}

/// `GET /room_apps/:app/links/:link`: a link with words of its own
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct RoomAppLinkCard {
    /// The activity as the platform approved it
    pub app: RoomAppCard,
    pub link: RoomAppLink,
}

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct RoomAppLink {
    #[serde(rename = "_id", default)]
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    /// A file object (`banners`)
    #[serde(default)]
    pub picture: Option<Value>,
    #[serde(default)]
    pub custom_id: Option<String>,
}

/// `POST /bots/:bot/room_app_links`
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct DataCreateRoomAppLink {
    pub title: String,
    pub description: String,
    /// an uploaded file (`banners`)
    pub picture: Option<String>,
    pub custom_id: Option<String>,
}

/// The address and the token let somebody in: never in a log
impl std::fmt::Debug for RoomAppOpened {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoomAppOpened")
            .field("allowed", &self.allowed)
            .finish_non_exhaustive()
    }
}

/// `Server.room_apps`, and the answer of `PATCH /servers/:id/room_apps`
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct ServerRoomApps {
    pub enabled: bool,
    /// Those that may not be opened here
    pub blocked: Vec<String>,
}

impl RoomAppAllowed {
    /// The answer that counts for this version of an activity. `beside`: the
    /// test version next to a published one
    pub fn of(known: Vec<Self>, card: &RoomAppCard, beside: bool) -> Option<Self> {
        let test = beside || card.test;
        let mut its: Vec<_> = known
            .into_iter()
            .filter(|k| k.app_id == card.app_id)
            .collect();
        // one that was never published may have an older entry
        let at = its.iter().position(|k| k.test == test).or_else(|| {
            its.iter()
                .position(|_| card.test && !beside && !card.can_test)
        })?;
        Some(its.swap_remove(at))
    }

    /// One row for an activity: taking it back takes back both versions
    pub fn by_app(known: Vec<Self>) -> Vec<Self> {
        let mut all: Vec<Self> = vec![];
        for k in known {
            let Some(a) = all.iter_mut().find(|a| a.app_id == k.app_id) else {
                all.push(k);
                continue;
            };
            k.allowed.into_iter().for_each(|p| {
                if !a.allowed.contains(&p) {
                    a.allowed.push(p)
                }
            });
            k.signed_in.into_iter().for_each(|s| {
                if !a.signed_in.contains(&s) {
                    a.signed_in.push(s)
                }
            });
            a.test &= k.test;
        }
        all
    }
}

/// What a person allowed an activity (`GET /users/@me/room_apps`)
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct RoomAppAllowed {
    pub app_id: String,
    /// Given to a version that is not reviewed: it says nothing about the
    /// published one, which has an entry of its own
    #[serde(default)]
    pub test: bool,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub developer: String,
    #[serde(default, deserialize_with = "known")]
    pub allowed: Vec<RoomAppPermission>,
    /// What it asked for when the person answered; an older server does not
    /// say it
    #[serde(default, deserialize_with = "known_if_said")]
    pub asked: Option<Vec<RoomAppPermission>>,
    /// Who the person is, if they told it (OAuth2 scopes)
    #[serde(default)]
    pub signed_in: Vec<String>,
}

/// An activity wants to know who the person is (OAuth2)
#[derive(Serialize, Clone)]
pub struct DataRoomAppAuthorize {
    pub session: String,
    pub scopes: Vec<String>,
    /// PKCE, S256
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code_challenge: Option<String>,
    /// The person was shown the scopes and said yes
    pub approve: bool,
}

/// Without `Debug`: a code never reaches a log
#[derive(Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum RoomAppAuthorized {
    /// Ask the person first, then send `approve`
    ConsentNeeded { scopes: Vec<String> },
    /// For the page: its server exchanges it within a minute, once
    Code { code: String },
}

/// Whom an access token stands for
#[derive(Deserialize)]
pub struct RoomAppAuthenticated {
    /// With `identify` only: `_id`, `username`, `discriminator`, …
    #[serde(default)]
    pub user: Option<Value>,
    #[serde(default)]
    pub scopes: Vec<String>,
    /// Milliseconds since 1970
    #[serde(default)]
    pub expires_at: i64,
}

/// Commands that open their bot's activity (`EntryPoint`), by id. The pinned
/// models do not know the type: they are listed as slash commands.
static ENTRIES: LazyLock<Mutex<std::collections::HashSet<String>>> =
    LazyLock::new(Default::default);

pub fn note_entry(command: &str) {
    if let Ok(mut e) = ENTRIES.lock() {
        e.insert(command.to_owned());
    }
}

/// Pressing this command opens the activity; nothing is sent to the bot
pub fn is_entry(command: &str) -> bool {
    ENTRIES.lock().is_ok_and(|e| e.contains(command))
}

/// Servers that have (or had) activities of bots switched on
static SERVERS: LazyLock<Mutex<HashMap<String, ServerRoomApps>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn set_server(server: &str, to: ServerRoomApps) {
    if let Ok(mut s) = SERVERS.lock() {
        if to == ServerRoomApps::default() {
            s.remove(server);
        } else {
            s.insert(server.to_owned(), to);
        }
    }
}

/// The server's switch and its blocked activities (off when it never said)
pub fn of_server(server: &str) -> ServerRoomApps {
    SERVERS
        .lock()
        .ok()
        .and_then(|s| s.get(server).cloned())
        .unwrap_or_default()
}

/// Looks through any JSON (an events frame, a REST answer) for the field
pub fn note_value(v: &Value) {
    match v {
        Value::Object(o) => {
            let text = |k: &str| o.get(k).and_then(Value::as_str);
            let read =
                |v: &Value| serde_json::from_value::<ServerRoomApps>(v.clone()).unwrap_or_default();
            // a whole server: without the field it is off
            if let (Some(id), Some(_), Some(true)) = (
                text("_id"),
                text("owner"),
                o.get("channels").map(Value::is_array),
            ) {
                return set_server(id, o.get("room_apps").map(read).unwrap_or_default());
            }
            if let (Some("ServerUpdate"), Some(id)) = (text("type"), text("id")) {
                if let Some(apps) = o.get("data").and_then(|d| d.get("room_apps")) {
                    set_server(id, read(apps));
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

/// The frames that can carry the field
pub fn frame_matters(kind: &str) -> bool {
    matches!(kind, "Ready" | "ServerCreate" | "ServerUpdate")
}

/// A REST answer's bytes: looked through only when they hold the field
pub fn note_bytes(bytes: &[u8]) {
    const FIELD: &[u8] = b"\"room_apps\"";
    if bytes.windows(FIELD.len()).any(|w| w == FIELD)
        && let Ok(v) = serde_json::from_slice::<Value>(bytes)
    {
        note_value(&v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_servers_switch() {
        let server = |apps: Value| json!({"type": "Ready", "servers": [{"_id": "R1", "owner": "u", "channels": [], "room_apps": apps}]});
        note_value(&server(json!({"enabled": true, "blocked": ["B"]})));
        assert!(
            of_server("R1").enabled && of_server("R1").blocked == ["B"] && !of_server("R2").enabled
        );
        note_value(&json!({"type": "ServerUpdate", "id": "R1", "data": {"name": "x"}}));
        assert!(of_server("R1").enabled);
        note_value(
            &json!({"type": "ServerUpdate", "id": "R1", "data": {"room_apps": {"enabled": false}}}),
        );
        assert!(!of_server("R1").enabled);
        note_bytes(br#"{"features":{"room_apps":true}}"#);
    }

    #[test]
    fn a_newer_server_is_understood() {
        let l: RoomAppList = serde_json::from_value(json!({"enabled": true, "apps": [
            {"app_id": "A", "name": "Draw", "permissions": [{"id": "voice.read", "reason": "r"}, {"id": "camera.read", "reason": "x"}], "platforms": ["desktop", "tv"]}
        ]}))
        .unwrap();
        assert_eq!(l.apps[0].permissions.len(), 1);
        assert_eq!(l.apps[0].platforms, [RoomAppPlatform::Desktop]);
    }

    #[test]
    fn a_test_version_stands_beside_the_published_one() {
        let l: RoomAppList = serde_json::from_value(json!({"enabled": true, "apps": [{"app_id": "A", "name": "Draw", "can_test": true}, {"app_id": "B", "name": "Owls"}],
            "tests": [{"_id": "T", "kind": "app", "host": "u", "people": ["u"], "app": {"app_id": "A", "test": true}}]}))
        .unwrap();
        assert!(
            l.apps[0].can_test && !l.apps[0].test && !l.apps[1].can_test && l.activity.is_none()
        );
        let test = RoomAppCard {
            test: true,
            ..l.apps[0].clone()
        };
        assert!(
            test.beside()
                && !l.apps[0].beside()
                && !RoomAppCard {
                    test: true,
                    ..l.apps[1].clone()
                }
                .beside()
        );
        assert!(
            l.tests[0]
                .app
                .as_ref()
                .is_some_and(|a| a.app_id == "A" && a.test)
        );
        assert_eq!(
            serde_json::to_value(DataStartRoomApp {
                test: true,
                ..Default::default()
            })
            .unwrap(),
            json!({"test": true})
        );
        let e: crate::EventV1 = serde_json::from_value(
            json!({"type": "RoomTestActivityUpdate", "id": "R", "app_id": "A", "now": 5}),
        )
        .unwrap();
        assert!(matches!(
            e,
            crate::EventV1::RoomTestActivityUpdate {
                activity: None,
                now: 5,
                ..
            }
        ));
    }

    #[test]
    fn the_two_answers() {
        let a: RoomAppStarted = serde_json::from_value(json!({"result": "consent_needed", "app": {"app_id": "A", "name": "Draw"}, "allowed": []})).unwrap();
        assert!(matches!(a, RoomAppStarted::ConsentNeeded { .. }));
        let b: RoomAppStarted =
            serde_json::from_value(json!({"result": "opened", "session": {}, "open": "https://a/secret", "launch_token": "secret", "person": "1", "allowed": ["voice.read"]})).unwrap();
        assert!(
            matches!(&b, RoomAppStarted::Opened(o) if o.allowed == [RoomAppPermission::VoiceRead])
        );
        assert!(!format!("{b:?}").contains("secret"));
        // an empty answer is an answer; none is not sent
        assert_eq!(
            serde_json::to_value(DataStartRoomApp {
                consents: Some(vec![]),
                ..Default::default()
            })
            .unwrap(),
            json!({"consents": []})
        );
        assert_eq!(
            serde_json::to_value(DataStartRoomApp::default()).unwrap(),
            json!({})
        );
    }

    #[test]
    fn a_yes_to_the_published_one_is_none_to_its_test_version() {
        let known = |v: Value| serde_json::from_value::<Vec<RoomAppAllowed>>(v).unwrap();
        let card = |v: Value| serde_json::from_value::<RoomAppCard>(v).unwrap();
        let both = || {
            known(
                json!([{"app_id": "A", "allowed": ["voice.read"], "signed_in": ["identify"]}, {"app_id": "A", "test": true, "allowed": ["place.read", "voice.read"]}, {"app_id": "B"}]),
            )
        };
        let published = card(json!({"app_id": "A", "name": "Draw", "can_test": true}));
        assert_eq!(
            RoomAppAllowed::of(both(), &published, false)
                .unwrap()
                .allowed,
            [RoomAppPermission::VoiceRead]
        );
        assert!(RoomAppAllowed::of(both(), &published, true).unwrap().test);
        let one = || known(json!([{"app_id": "A", "allowed": ["voice.read"]}]));
        assert_eq!(RoomAppAllowed::of(one(), &published, true), None);
        // the card of the test version, as the launch shows it
        assert_eq!(
            RoomAppAllowed::of(
                one(),
                &card(json!({"app_id": "A", "name": "Draw", "can_test": true, "test": true})),
                true
            ),
            None
        );
        // never published: an answer from before still counts
        assert!(
            RoomAppAllowed::of(
                one(),
                &card(json!({"app_id": "A", "name": "Draw", "test": true})),
                false
            )
            .is_some()
        );
        let rows = RoomAppAllowed::by_app(both());
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].allowed.len(), 2);
        assert_eq!((rows[0].test, rows[0].signed_in.len()), (false, 1));
    }
}
