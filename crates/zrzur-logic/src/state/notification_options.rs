//! `components/state/stores/NotificationOptions.ts`: the user's notification
//! preferences (synced key `notifications`).
//!
//! The web methods take SDK `Server` / `Channel` objects; here they take the
//! few fields they read ([`ServerRef`], [`ChannelRef`]). The web's
//! `datePerMinute()` clock is the `now_ms` parameter.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::notification_levels::{
    MentionInput, NotificationState, ServerNotificationLevel, effective_channel_mute,
    effective_channel_state, effective_server_state, effective_suppress, mute_active,
};
use super::store::StoreKind;

/// `SuppressKind`: what a suppress option hides from notifications.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuppressKind {
    Everyone,
    Roles,
}

/// `DEFAULT_STATES`: default level by channel type (`Channel["type"]`).
/// Text channels have none (`undefined!`): they always follow their server.
pub fn default_state(channel_type: &str) -> Option<NotificationState> {
    match channel_type {
        "SavedMessages" | "DirectMessage" | "Group" => Some(NotificationState::All),
        _ => None,
    }
}

/// `DEFAULT_SERVER_STATE`
pub const DEFAULT_SERVER_STATE: NotificationState = NotificationState::Mention;

/// `MuteState`: a mute, with its end (ms since the epoch) if it has one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MuteState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
}

/// The fields of an SDK `Server` the store reads.
#[derive(Clone, Copy, Debug)]
pub struct ServerRef<'a> {
    pub id: &'a str,
    /// `server.defaultNotifications`
    pub default_notifications: Option<ServerNotificationLevel>,
}

/// The fields of an SDK `Channel` the store reads.
#[derive(Clone, Copy, Debug)]
pub struct ChannelRef<'a> {
    pub id: &'a str,
    /// `channel.type` ("TextChannel", "DirectMessage", ...)
    pub channel_type: &'a str,
    /// `channel.serverId`
    pub server_id: Option<&'a str>,
    /// `channel.parentId` (threads and forum posts). Pass it only when the
    /// parent channel is known (`!!target.parent` on the web) if you use
    /// [`NotificationOptions::is_muted_channel`].
    pub parent_id: Option<&'a str>,
}

/// `TypeNotificationOptions`
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NotificationOptions {
    /// Per-server settings
    pub server: BTreeMap<String, NotificationState>,
    /// Per-channel settings
    pub channel: BTreeMap<String, NotificationState>,
    /// Server mute settings
    pub server_mutes: BTreeMap<String, MuteState>,
    /// Channel mute settings
    pub channel_mutes: BTreeMap<String, MuteState>,
    /// Suppress @everyone and @here, by server or channel id
    pub suppress_everyone: BTreeMap<String, bool>,
    /// Suppress role mentions, by server or channel id
    pub suppress_roles: BTreeMap<String, bool>,
}

/// JavaScript truthiness of a JSON value.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `Object.keys(x)` with values, for `typeof x === "object"` (objects, and
/// arrays by index; `null` gives nothing).
fn entries(v: Option<&Value>) -> Vec<(String, &Value)> {
    match v {
        Some(Value::Object(map)) => map.iter().map(|(k, v)| (k.clone(), v)).collect(),
        Some(Value::Array(list)) => list
            .iter()
            .enumerate()
            .map(|(i, v)| (i.to_string(), v))
            .collect(),
        _ => vec![],
    }
}

/// `cleanFlags`: keep only true/false entries of a suppress map.
fn clean_flags(input: Option<&Value>) -> BTreeMap<String, bool> {
    entries(input)
        .into_iter()
        .filter_map(|(id, v)| v.as_bool().map(|b| (id, b)))
        .collect()
}

/// The mute entries that are still valid at `now_ms`.
fn clean_mutes(input: Option<&Value>, now_ms: i64, out: &mut BTreeMap<String, MuteState>) {
    for (id, entry) in entries(input) {
        if !truthy(entry) {
            continue;
        }
        match entry.get("until") {
            // `typeof entry.until === "undefined"`
            None => {
                out.insert(id, MuteState { until: None });
            }
            Some(Value::Number(n)) => {
                if let Some(until) = n.as_f64().filter(|f| f.is_finite() && *f > now_ms as f64) {
                    out.insert(
                        id,
                        MuteState {
                            until: Some(until as i64),
                        },
                    );
                }
            }
            Some(_) => {}
        }
    }
}

/// The levels of a server/channel map, migrating legacy `"muted"` entries.
fn clean_levels(
    input: Option<&Value>,
    levels: &mut BTreeMap<String, NotificationState>,
    mutes: &mut BTreeMap<String, MuteState>,
) {
    for (id, entry) in entries(input) {
        let Some(text) = entry.as_str() else { continue };
        // migrate legacy muted channels to new dict.
        if text == "muted" {
            mutes.insert(id.clone(), MuteState::default());
        }
        if let Some(state) = NotificationState::parse(text) {
            levels.insert(id, state);
        }
    }
}

/// Milliseconds since the epoch (the `+new Date()` of `clean`).
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

impl NotificationOptions {
    /// `clean(input)` at a given time: ended mutes are dropped.
    pub fn clean_at(input: &Value, now_ms: i64) -> Self {
        let mut out = Self::default();
        clean_levels(input.get("server"), &mut out.server, &mut out.server_mutes);
        clean_levels(
            input.get("channel"),
            &mut out.channel,
            &mut out.channel_mutes,
        );
        out.suppress_everyone = clean_flags(input.get("suppress_everyone"));
        out.suppress_roles = clean_flags(input.get("suppress_roles"));
        clean_mutes(input.get("server_mutes"), now_ms, &mut out.server_mutes);
        clean_mutes(input.get("channel_mutes"), now_ms, &mut out.channel_mutes);
        out
    }

    fn flags(&self, kind: SuppressKind) -> &BTreeMap<String, bool> {
        match kind {
            SuppressKind::Everyone => &self.suppress_everyone,
            SuppressKind::Roles => &self.suppress_roles,
        }
    }

    /// `computeForServer`: the level for a server (`None` without a server).
    pub fn compute_for_server(&self, server: Option<&ServerRef<'_>>) -> Option<NotificationState> {
        server.map(|s| {
            effective_server_state(self.server.get(s.id).copied(), s.default_notifications)
        })
    }

    /// `getServer`: the member's own choice for a server, if any.
    pub fn get_server(&self, server_id: &str) -> Option<NotificationState> {
        self.server.get(server_id).copied()
    }

    /// `getSuppress`: own suppress choice for a server or channel (`None` = inherit).
    pub fn get_suppress(&self, kind: SuppressKind, target_id: &str) -> Option<bool> {
        self.flags(kind).get(target_id).copied()
    }

    /// `setSuppress` (`None` = inherit).
    pub fn set_suppress(&mut self, kind: SuppressKind, target_id: &str, value: Option<bool>) {
        let map = match kind {
            SuppressKind::Everyone => &mut self.suppress_everyone,
            SuppressKind::Roles => &mut self.suppress_roles,
        };
        set_or_remove(map, target_id, value);
    }

    /// `isSuppressed`: whether a suppress option is on for a channel (inherits its server).
    pub fn is_suppressed(&self, kind: SuppressKind, channel: &ChannelRef<'_>) -> bool {
        let values = self.flags(kind);
        effective_suppress(
            values.get(channel.id).copied(),
            channel.server_id.and_then(|s| values.get(s).copied()),
        )
    }

    /// `mentionsForNotification(message, selfId)`: whether a message mentions
    /// us, after our suppress options. `channel` is `message.channel`;
    /// `mentions_my_role` is `message.roleMentions?.some(role => role.assigned)`.
    pub fn mentions_for_notification(
        &self,
        channel: Option<&ChannelRef<'_>>,
        self_id: Option<&str>,
        mention_ids: Option<&[String]>,
        flags: u32,
        mentions_my_role: bool,
    ) -> bool {
        super::notification_levels::mentions_for_notification(&MentionInput {
            self_id,
            mention_ids,
            flags,
            mentions_my_role,
            suppress_everyone: channel
                .is_some_and(|c| self.is_suppressed(SuppressKind::Everyone, c)),
            suppress_roles: channel.is_some_and(|c| self.is_suppressed(SuppressKind::Roles, c)),
        })
    }

    /// `computeForChannel`: the actual level for a channel; a thread or forum
    /// post follows its channel's choice. `server` is `channel.server`.
    pub fn compute_for_channel(
        &self,
        channel: &ChannelRef<'_>,
        server: Option<&ServerRef<'_>>,
    ) -> Option<NotificationState> {
        effective_channel_state(
            self.channel.get(channel.id).copied(),
            channel.parent_id.and_then(|p| self.channel.get(p).copied()),
            self.compute_for_server(server),
            default_state(channel.channel_type),
        )
    }

    /// `setServer` (`None` removes the choice).
    pub fn set_server(&mut self, server_id: &str, state: Option<NotificationState>) {
        set_or_remove(&mut self.server, server_id, state);
    }

    /// `setServerMute` (`None` unmutes).
    pub fn set_server_mute(&mut self, server_id: &str, state: Option<MuteState>) {
        set_or_remove(&mut self.server_mutes, server_id, state);
    }

    /// `getServerMute`
    pub fn get_server_mute(&self, server_id: &str) -> Option<&MuteState> {
        self.server_mutes.get(server_id)
    }

    /// `setChannel` (`None` removes the choice).
    pub fn set_channel(&mut self, channel_id: &str, state: Option<NotificationState>) {
        set_or_remove(&mut self.channel, channel_id, state);
    }

    /// `setChannelMute` (`None` unmutes).
    pub fn set_channel_mute(&mut self, channel_id: &str, state: Option<MuteState>) {
        set_or_remove(&mut self.channel_mutes, channel_id, state);
    }

    /// `getChannel`
    pub fn get_channel(&self, channel_id: &str) -> Option<NotificationState> {
        self.channel.get(channel_id).copied()
    }

    /// `getChannelMute`
    pub fn get_channel_mute(&self, channel_id: &str) -> Option<&MuteState> {
        self.channel_mutes.get(channel_id)
    }

    /// `isMuted(server)`
    pub fn is_server_muted(&self, server_id: &str, now_ms: i64) -> bool {
        mute_active(self.server_mutes.get(server_id), now_ms)
    }

    /// `isMuted(channel)`: muted with its server, its parent channel (threads
    /// and forum posts), or on its own.
    pub fn is_muted_channel(&self, channel: &ChannelRef<'_>, now_ms: i64) -> bool {
        effective_channel_mute(
            channel
                .server_id
                .is_some_and(|s| self.is_server_muted(s, now_ms)),
            channel
                .parent_id
                .is_some_and(|p| self.is_channel_muted(p, now_ms)),
            self.is_channel_muted(channel.id, now_ms),
        )
    }

    /// `isChannelMuted`: whether a channel is muted (ignoring its server).
    pub fn is_channel_muted(&self, channel_id: &str, now_ms: i64) -> bool {
        mute_active(self.channel_mutes.get(channel_id), now_ms)
    }
}

/// Solid's `set(key, id, value)`: `undefined` deletes the entry.
fn set_or_remove<T>(map: &mut BTreeMap<String, T>, id: &str, value: Option<T>) {
    match value {
        Some(v) => {
            map.insert(id.to_owned(), v);
        }
        None => {
            map.remove(id);
        }
    }
}

impl StoreKind for NotificationOptions {
    const KEY: &'static str = "notifications";

    fn default_value() -> Self {
        Self::default()
    }

    /// Uses the system clock for ended mutes, as the web does; see
    /// [`NotificationOptions::clean_at`].
    fn clean(input: &Value) -> Self {
        Self::clean_at(input, now_ms())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn default_shape_matches_web() {
        assert_eq!(
            serde_json::to_value(NotificationOptions::default_value()).unwrap(),
            json!({"server": {}, "channel": {}, "server_mutes": {}, "channel_mutes": {},
                   "suppress_everyone": {}, "suppress_roles": {}})
        );
    }

    #[test]
    fn clean_migrates_legacy_muted_and_drops_junk() {
        let input = json!({
            "server": {"S1": "muted", "S2": "all", "S3": "bogus", "S4": 5},
            "channel": {"C1": "muted", "C2": "none"},
            "server_mutes": {"S5": {"until": 2000}, "S6": {"until": 500}, "S7": {}, "S8": null, "S9": {"until": "x"}},
            "channel_mutes": {"C3": {"until": null}},
            "suppress_everyone": {"S1": true, "S2": "yes"},
            "suppress_roles": null,
        });
        let c = NotificationOptions::clean_at(&input, 1000);
        assert_eq!(c.server.get("S2"), Some(&NotificationState::All));
        assert_eq!(c.server.len(), 1);
        assert_eq!(c.channel.get("C2"), Some(&NotificationState::None));
        assert_eq!(c.server_mutes.get("S1"), Some(&MuteState { until: None }));
        assert_eq!(
            c.server_mutes.get("S5"),
            Some(&MuteState { until: Some(2000) })
        );
        assert!(c.server_mutes.contains_key("S7"));
        assert!(!c.server_mutes.contains_key("S6"));
        assert!(!c.server_mutes.contains_key("S8"));
        assert!(!c.server_mutes.contains_key("S9"));
        assert!(c.channel_mutes.contains_key("C1"));
        assert!(!c.channel_mutes.contains_key("C3"));
        assert_eq!(c.suppress_everyone.len(), 1);
        assert!(c.suppress_roles.is_empty());
        // a clean value round-trips
        let again = NotificationOptions::clean_at(&serde_json::to_value(&c).unwrap(), 1000);
        assert_eq!(again, c);
    }

    #[test]
    fn channel_inherits_parent_server_and_type() {
        let mut o = NotificationOptions::default();
        let server = ServerRef {
            id: "S",
            default_notifications: Some(ServerNotificationLevel::All),
        };
        let text = ChannelRef {
            id: "C",
            channel_type: "TextChannel",
            server_id: Some("S"),
            parent_id: None,
        };
        let thread = ChannelRef {
            id: "T",
            channel_type: "TextChannel",
            server_id: Some("S"),
            parent_id: Some("C"),
        };
        let dm = ChannelRef {
            id: "D",
            channel_type: "DirectMessage",
            server_id: None,
            parent_id: None,
        };
        assert_eq!(
            o.compute_for_channel(&text, Some(&server)),
            Some(NotificationState::All)
        );
        assert_eq!(
            o.compute_for_channel(&dm, None),
            Some(NotificationState::All)
        );
        assert_eq!(o.compute_for_channel(&text, None), None);
        o.set_channel("C", Some(NotificationState::None));
        assert_eq!(
            o.compute_for_channel(&thread, Some(&server)),
            Some(NotificationState::None)
        );
        o.set_channel("C", None);
        assert!(o.channel.is_empty());
    }

    #[test]
    fn mutes_inherit_and_end() {
        let mut o = NotificationOptions::default();
        let thread = ChannelRef {
            id: "T",
            channel_type: "TextChannel",
            server_id: Some("S"),
            parent_id: Some("C"),
        };
        assert!(!o.is_muted_channel(&thread, 0));
        o.set_server_mute("S", Some(MuteState { until: Some(100) }));
        assert!(o.is_muted_channel(&thread, 50));
        assert!(!o.is_muted_channel(&thread, 150));
        o.set_channel_mute("C", Some(MuteState::default()));
        assert!(o.is_muted_channel(&thread, 150));
        assert!(!o.is_channel_muted("T", 150));
    }

    #[test]
    fn suppress_and_mentions() {
        let mut o = NotificationOptions::default();
        let c = ChannelRef {
            id: "C",
            channel_type: "TextChannel",
            server_id: Some("S"),
            parent_id: None,
        };
        o.set_suppress(SuppressKind::Everyone, "S", Some(true));
        assert!(o.is_suppressed(SuppressKind::Everyone, &c));
        assert!(!o.mentions_for_notification(Some(&c), Some("me"), None, 1 << 2, false));
        o.set_suppress(SuppressKind::Everyone, "C", Some(false));
        assert!(o.mentions_for_notification(Some(&c), Some("me"), None, 1 << 2, false));
        assert_eq!(o.get_suppress(SuppressKind::Roles, "C"), None);
    }
}
