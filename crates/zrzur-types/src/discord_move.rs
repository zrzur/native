//! (lane dmove) "Move your server from Discord" (proposal 0047): the wire
//! types of the backend's `discord_move` routes and the `DiscordMoveUpdate`
//! event, as `revolt-models` v0 has them on `feat/discord-move` (not in the
//! pinned models yet). The layout (`structure`) and its `report` stay JSON:
//! they are the template import's, which the client sends back unchanged.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Where a move stands
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum DiscordMoveState {
    #[default]
    AwaitingBot,
    Queued,
    Reading,
    PreviewReady,
    Building,
    Announcing,
    Done,
    Failed,
    Cancelled,
}

impl DiscordMoveState {
    /// Open: not `done`, `failed` or `cancelled` (one open move per owner)
    pub fn open(self) -> bool {
        !matches!(self, Self::Done | Self::Failed | Self::Cancelled)
    }
}

/// How the person stands in the Discord server
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DiscordGuildRole {
    Owner,
    Admin,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct DiscordMoveProgress {
    pub done: u32,
    pub total: u32,
}

/// Why a move stopped
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct DiscordMoveError {
    /// `discord_unavailable`, `discord_forbidden`, `bot_removed`,
    /// `rate_limited`, `server_limit`, `server_creation_limit`,
    /// `build_failed`, `expired`, `internal`
    pub code: String,
    pub resumable: bool,
    /// (v1.2) with `server_creation_limit`: when a new server may be made
    /// again, in ms since 1970
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<i64>,
}

/// One thing in a preview group
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct DiscordMoveItem {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default)]
    pub held_back: bool,
    /// (v1.3) roles: can moderate at the source; not carried over unless switched on
    #[serde(default)]
    pub moderation: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts_at: Option<String>,
    /// emoji: animated (the contract's `animated`; the backend sends `kind`)
    #[serde(default)]
    pub animated: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct DiscordMoveGroup {
    #[serde(default)]
    pub count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fits: Option<u32>,
    #[serde(default)]
    pub items: Vec<DiscordMoveItem>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct DiscordMoveLook {
    #[serde(default)]
    pub icon: bool,
    #[serde(default)]
    pub banner: bool,
    #[serde(default)]
    pub description: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct DiscordMoveWelcome {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules_channel: Option<String>,
    #[serde(default)]
    pub welcome_screen: bool,
    #[serde(default)]
    pub onboarding_questions: u32,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct DiscordMoveSafety {
    #[serde(default)]
    pub automod_rules: u32,
    #[serde(default)]
    pub read: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct DiscordMoveGroups {
    #[serde(default)]
    pub channels: DiscordMoveGroup,
    #[serde(default)]
    pub roles: DiscordMoveGroup,
    #[serde(default)]
    pub emoji: DiscordMoveGroup,
    #[serde(default)]
    pub stickers: DiscordMoveGroup,
    #[serde(default)]
    pub look: DiscordMoveLook,
    #[serde(default)]
    pub welcome: DiscordMoveWelcome,
    #[serde(default)]
    pub safety: DiscordMoveSafety,
    #[serde(default)]
    pub events: DiscordMoveGroup,
}

/// What the move would build
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct DiscordMovePreview {
    pub name: String,
    /// `DataServerStructure` (sent back in the build request)
    #[serde(default)]
    pub structure: Value,
    /// `ImportReport`
    #[serde(default)]
    pub report: Value,
    #[serde(default)]
    pub groups: DiscordMoveGroups,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct DiscordMoveSkipped {
    pub kind: String,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub reason: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct DiscordMoveResult {
    pub server: String,
    #[serde(default)]
    pub emoji: u32,
    #[serde(default)]
    pub stickers: u32,
    #[serde(default)]
    pub events: u32,
    #[serde(default)]
    pub automod_rules: u32,
    #[serde(default)]
    pub skipped: Vec<DiscordMoveSkipped>,
}

/// A move as its owner sees it (also the `DiscordMoveUpdate` payload)
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct DiscordMove {
    #[serde(rename = "_id")]
    pub id: String,
    pub guild_id: String,
    pub guild_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guild_icon_url: Option<String>,
    pub role: DiscordGuildRole,
    #[serde(default)]
    pub manage_server: bool,
    pub state: DiscordMoveState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    #[serde(default)]
    pub progress: DiscordMoveProgress,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<DiscordMoveError>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    #[serde(default)]
    pub bot_in_guild: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<Box<DiscordMovePreview>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<DiscordMoveResult>,
}

/// `discord_user` of a link
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct DiscordUser {
    pub id: String,
    pub name: String,
}

/// A Discord server the person owns or runs
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct DiscordGuild {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub icon_url: Option<String>,
    pub role: DiscordGuildRole,
}

/// `POST /servers/import/discord/link/finish`
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct DiscordMoveLink {
    pub discord_user: DiscordUser,
    #[serde(default)]
    pub guilds: Vec<DiscordGuild>,
    /// servers left out (not owner or administrator)
    #[serde(default)]
    pub hidden: u32,
}

/// `POST /servers/import/discord/moves`
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct DiscordMoveCreated {
    #[serde(rename = "move")]
    pub discord_move: DiscordMove,
    pub bot_url: String,
}

/// Groups the owner keeps (`groups` of the build request)
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiscordMoveChoice {
    pub look: bool,
    pub emoji: bool,
    pub stickers: bool,
    pub welcome: bool,
    pub safety: bool,
    pub events: bool,
}

impl Default for DiscordMoveChoice {
    fn default() -> Self {
        Self {
            look: true,
            emoji: true,
            stickers: true,
            welcome: true,
            safety: true,
            events: true,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct DiscordMoveSkip {
    pub emoji: Vec<String>,
    pub stickers: Vec<String>,
    pub events: Vec<String>,
}

/// `POST /servers/import/discord/moves/<id>/build`
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct DataDiscordMoveBuild {
    pub name: String,
    pub structure: Value,
    pub groups: DiscordMoveChoice,
    pub skip: DiscordMoveSkip,
    pub carry_over: bool,
    pub no_carry: Vec<String>,
    /// (v1.3) moderation role keys carried over all the same (off by default)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub carry: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub into: Option<String>,
}

/// A Discord channel the bot may post the announcement in
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct DiscordAnnounceChannel {
    pub id: String,
    pub name: String,
    /// `text` or `announcement`
    pub kind: String,
    #[serde(default)]
    pub category: Option<String>,
}

/// One role of a moved server and whether it carries over
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct DiscordCarryRole {
    pub role: String,
    pub name: String,
    pub carry: bool,
    #[serde(default)]
    pub held_back: bool,
    /// (v1.3) can moderate at the source: off unless the owner switched it on
    #[serde(default)]
    pub moderation: bool,
}

/// `GET /servers/<id>/discord_roles`
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct DiscordRolesSettings {
    pub moved: bool,
    pub verified_owner: bool,
    pub guild_name: String,
    pub carry_over: bool,
    /// (v1.3) when carry-over ends (ISO 8601)
    #[serde(default)]
    pub carry_until: Option<String>,
    /// (v1.3) carry-over is on and its end has not come yet
    #[serde(default)]
    pub carry_open: bool,
    #[serde(default)]
    pub roles: Vec<DiscordCarryRole>,
}

/// `PATCH /servers/<id>/discord_roles`
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct DataDiscordRolesEdit {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub carry_over: Option<bool>,
    /// (v1.3) carry-over ends this many days from now (0 ends it now, at most 90)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub carry_days: Option<u32>,
    pub roles: HashMap<String, bool>,
}

/// (v1.2) `Server.moved_from`
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct ServerMovedFrom {
    pub service: String,
    #[serde(default)]
    pub verified_owner: bool,
}

/// (v1.2) A role a member brings from Discord (`GET /users/@me/discord_roles`)
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct DiscordMemberRole {
    pub id: String,
    pub name: String,
    /// the member has it now
    #[serde(default)]
    pub given: bool,
}

/// (v1.2) One moved server, for the signed-in member
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct DiscordMemberServer {
    pub server: String,
    pub server_name: String,
    #[serde(default)]
    pub guild_name: String,
    #[serde(default)]
    pub carry_over: bool,
    /// (v1.3) when carry-over ends (ISO 8601)
    #[serde(default)]
    pub carry_until: Option<String>,
    /// already a member here (`false`: the roles come on joining)
    #[serde(default)]
    pub member: bool,
    #[serde(default)]
    pub roles: Vec<DiscordMemberRole>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_move_and_its_event() {
        let m: DiscordMove = serde_json::from_value(serde_json::json!({
            "_id": "01J", "guild_id": "1", "guild_name": "My server", "role": "owner",
            "manage_server": false, "state": "preview_ready", "phase": "emoji",
            "progress": { "done": 12, "total": 80 }, "error": null, "server": null,
            "created_at": "2026-12-15T19:00:00Z", "updated_at": "2026-12-15T19:01:00Z",
            "bot_in_guild": true,
            "preview": { "name": "My server", "structure": {}, "report": {},
              "groups": { "roles": { "count": 1, "items": [ { "id": "r1", "name": "Mods", "held_back": true } ] },
                          "emoji": { "count": 120, "fits": 100, "items": [] } },
              "warnings": ["emoji_over_limit"] },
            "result": null
        }))
        .unwrap();
        assert_eq!(m.state, DiscordMoveState::PreviewReady);
        let p = m.preview.unwrap();
        assert!(p.groups.roles.items[0].held_back);
        assert_eq!(p.groups.emoji.fits, Some(100));
        let e: crate::EventV1 = serde_json::from_value(serde_json::json!({
            "type": "DiscordMoveUpdate",
            "move": { "_id": "01J", "guild_id": "1", "guild_name": "x", "role": "admin", "state": "building" }
        }))
        .unwrap();
        assert!(matches!(e, crate::EventV1::DiscordMoveUpdate { .. }));
    }
}
