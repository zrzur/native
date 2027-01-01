//! (lane dmove) "Move your server from Discord" (proposal 0047, API
//! contract v1.1): the owner links Discord, picks a server, adds the
//! read-only bot, sees the preview, builds, then posts the announcement.
//! Role carry-over for members goes through the connections routes
//! (`start_connection("discord", …)`, `service_connection_finish`).

use serde_json::json;

use crate::api::{Api, Result, seg};
use crate::types::discord_move::{
    DataDiscordMoveBuild, DataDiscordRolesEdit, DiscordAnnounceChannel, DiscordMemberServer,
    DiscordMove, DiscordMoveCreated, DiscordMoveLink, DiscordRolesSettings, ServerMovedFrom,
};

/// The desktop's return origin: Discord sends people back to
/// `zrzur://app/discord-move/return` (and `/bot-return`), which the app
/// catches as a `zrzur://` link, like the other connections.
pub const DISCORD_MOVE_ORIGIN: &str = "zrzur://app";

#[derive(serde::Deserialize)]
struct Url {
    url: String,
}

impl Api {
    /// `POST /servers/import/discord/link/start`: Discord's sign-in address
    pub async fn discord_move_link_start(&self, origin: &str) -> Result<String> {
        let r: Url = self
            .post(
                "/servers/import/discord/link/start",
                &json!({ "origin": origin }),
            )
            .await?;
        Ok(r.url)
    }

    /// `POST /servers/import/discord/link/finish`: the servers the person
    /// owns or runs
    pub async fn discord_move_link_finish(
        &self,
        code: &str,
        state: &str,
    ) -> Result<DiscordMoveLink> {
        self.post(
            "/servers/import/discord/link/finish",
            &json!({ "code": code, "state": state }),
        )
        .await
    }

    /// `GET /servers/import/discord/moves`: the person's moves, newest first
    pub async fn discord_moves(&self) -> Result<Vec<DiscordMove>> {
        self.get("/servers/import/discord/moves").await
    }

    /// `POST /servers/import/discord/moves`: start a move; add the bot next
    pub async fn discord_move_create(
        &self,
        guild_id: &str,
        origin: &str,
        manage_server: bool,
    ) -> Result<DiscordMoveCreated> {
        self.post(
            "/servers/import/discord/moves",
            &json!({ "guild_id": guild_id, "origin": origin, "manage_server": manage_server }),
        )
        .await
    }

    /// `GET /servers/import/discord/moves/<id>`
    pub async fn discord_move(&self, id: &str) -> Result<DiscordMove> {
        self.get(&format!("/servers/import/discord/moves/{}", seg(id)))
            .await
    }

    /// `POST /servers/import/discord/moves/<id>/bot`: the bot was added
    pub async fn discord_move_bot(
        &self,
        id: &str,
        code: &str,
        state: &str,
        guild_id: &str,
    ) -> Result<DiscordMove> {
        self.post(
            &format!("/servers/import/discord/moves/{}/bot", seg(id)),
            &json!({ "code": code, "state": state, "guild_id": guild_id }),
        )
        .await
    }

    /// `POST /servers/import/discord/moves/<id>/build`
    pub async fn discord_move_build(
        &self,
        id: &str,
        body: &DataDiscordMoveBuild,
    ) -> Result<DiscordMove> {
        self.post(
            &format!("/servers/import/discord/moves/{}/build", seg(id)),
            body,
        )
        .await
    }

    /// `GET /servers/import/discord/moves/<id>/channels`: where the bot may post
    pub async fn discord_move_channels(&self, id: &str) -> Result<Vec<DiscordAnnounceChannel>> {
        self.get(&format!(
            "/servers/import/discord/moves/{}/channels",
            seg(id)
        ))
        .await
    }

    /// `POST /servers/import/discord/moves/<id>/announce`
    pub async fn discord_move_announce(
        &self,
        id: &str,
        channel_id: &str,
        text: &str,
    ) -> Result<DiscordMove> {
        self.post(
            &format!("/servers/import/discord/moves/{}/announce", seg(id)),
            &json!({ "channel_id": channel_id, "text": text }),
        )
        .await
    }

    /// `POST /servers/import/discord/moves/<id>/<action>` for `finish`
    /// ("I'll post it myself"), `cancel` and `resume`
    async fn discord_move_action(&self, id: &str, action: &str) -> Result<DiscordMove> {
        self.post(
            &format!("/servers/import/discord/moves/{}/{action}", seg(id)),
            &json!({}),
        )
        .await
    }

    pub async fn discord_move_finish(&self, id: &str) -> Result<DiscordMove> {
        self.discord_move_action(id, "finish").await
    }

    pub async fn discord_move_cancel(&self, id: &str) -> Result<DiscordMove> {
        self.discord_move_action(id, "cancel").await
    }

    pub async fn discord_move_resume(&self, id: &str) -> Result<DiscordMove> {
        self.discord_move_action(id, "resume").await
    }

    /// `GET /servers/<id>/discord_roles` (owner only)
    pub async fn discord_roles(&self, server: &str) -> Result<DiscordRolesSettings> {
        self.get(&format!("/servers/{}/discord_roles", seg(server)))
            .await
    }

    /// `PATCH /servers/<id>/discord_roles`
    pub async fn edit_discord_roles(
        &self,
        server: &str,
        edit: &DataDiscordRolesEdit,
    ) -> Result<DiscordRolesSettings> {
        self.patch(&format!("/servers/{}/discord_roles", seg(server)), edit)
            .await
    }

    /// (v1.2) `GET /users/@me/discord_roles`: the moved servers the member
    /// is in on Discord, with the roles they bring (`[]` when not linked)
    pub async fn my_discord_roles(&self) -> Result<Vec<DiscordMemberServer>> {
        self.get("/users/@me/discord_roles").await
    }

    /// (v1.2) `Server.moved_from` (`GET /servers/<id>`): the vendored
    /// `Server` model has no such field yet, so it is read on its own
    pub async fn server_moved_from(&self, server: &str) -> Result<Option<ServerMovedFrom>> {
        let v: serde_json::Value = self.get(&format!("/servers/{}", seg(server))).await?;
        Ok(v.get("moved_from")
            .cloned()
            .and_then(|m| serde_json::from_value(m).ok()))
    }
}
