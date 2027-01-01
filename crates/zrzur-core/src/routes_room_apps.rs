//! Routes of the activities of bots (proposal 0067).

use reqwest::Method;
use serde_json::{Value, json};
use zrzur_types::room_app::{
    DataCreateRoomAppLink, DataRoomApp, DataRoomAppAuthorize, DataStartRoomApp, RoomAppAdSeen,
    RoomAppAllowed, RoomAppAuthenticated, RoomAppAuthorized, RoomAppCard, RoomAppFriends,
    RoomAppLink, RoomAppLinkCard, RoomAppList, RoomAppOwned, RoomAppProof, RoomAppShelf,
    RoomAppStarted, ServerRoomApps,
};

use zrzur_types::models::ServerCommands;
use zrzur_types::room_app;

use crate::api::{Api, ApiError, Extra, Result, seg};

/// Which part `FailedValidation` is about (`target`, `prefix`, …)
pub fn what_failed(e: &ApiError) -> Option<String> {
    let v = match e {
        ApiError::Server { error, .. } => serde_json::to_value(&error.error_type).ok()?,
        ApiError::Status { body, .. } => serde_json::from_str::<Value>(body).ok()?,
        _ => return None,
    };
    (v.get("type")?.as_str()? == "FailedValidation")
        .then(|| v.get("error")?.as_str().map(str::to_owned))?
}

impl Api {
    /// `GET /bots/:bot/room_app`: `None` when the bot has none
    pub async fn bot_room_app(&self, bot: &str) -> Result<Option<RoomAppOwned>> {
        match self.get(&format!("/bots/{}/room_app", seg(bot))).await {
            Ok(v) => Ok(Some(v)),
            Err(e) if e.status() == Some(404) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// `PUT /bots/:bot/room_app`: the whole activity
    pub async fn save_bot_room_app(&self, bot: &str, data: &DataRoomApp) -> Result<RoomAppOwned> {
        self.put(&format!("/bots/{}/room_app", seg(bot)), data)
            .await
    }

    pub async fn delete_bot_room_app(&self, bot: &str) -> Result<()> {
        self.delete(&format!("/bots/{}/room_app", seg(bot))).await
    }

    /// Looks for the proof at a host now
    pub async fn prove_room_app_host(
        &self,
        bot: &str,
        host: &str,
        method: RoomAppProof,
    ) -> Result<RoomAppOwned> {
        self.post(
            &format!("/bots/{}/room_app/verify_host", seg(bot)),
            &json!({ "host": host, "method": method }),
        )
        .await
    }

    /// Sends it to the review
    pub async fn submit_bot_room_app(&self, bot: &str) -> Result<RoomAppOwned> {
        self.request(
            Method::POST,
            &format!("/bots/{}/room_app/submit", seg(bot)),
            None,
            &Extra::default(),
        )
        .await
    }

    /// Pauses it for everybody, or lets it go on as before
    pub async fn pause_bot_room_app(&self, bot: &str, paused: bool) -> Result<RoomAppOwned> {
        self.post(
            &format!("/bots/{}/room_app/pause", seg(bot)),
            &json!({ "paused": paused }),
        )
        .await
    }

    /// `GET /bots/:bot/room_app_links`: those of its owner
    pub async fn room_app_links(&self, bot: &str) -> Result<Vec<RoomAppLink>> {
        self.get(&format!("/bots/{}/room_app_links", seg(bot)))
            .await
    }

    /// `POST /bots/:bot/room_app_links`
    pub async fn create_room_app_link(
        &self,
        bot: &str,
        data: &DataCreateRoomAppLink,
    ) -> Result<RoomAppLink> {
        self.post(&format!("/bots/{}/room_app_links", seg(bot)), data)
            .await
    }

    /// `DELETE /bots/:bot/room_app_links/:link`
    pub async fn delete_room_app_link(&self, bot: &str, link: &str) -> Result<()> {
        self.delete(&format!("/bots/{}/room_app_links/{}", seg(bot), seg(link)))
            .await
    }

    /// `GET /room_apps/shelf`: everything the shelf shows in this channel
    pub async fn room_shelf(&self, channel: &str, lang: &str) -> Result<RoomAppShelf> {
        self.get(&format!(
            "/room_apps/shelf?channel={}&platform=desktop&lang={}",
            seg(channel),
            seg(lang)
        ))
        .await
    }

    /// `GET /room_apps/:app`: the card behind a link
    pub async fn room_app_card(&self, app: &str) -> Result<RoomAppCard> {
        self.get(&format!("/room_apps/{}", seg(app))).await
    }

    /// `GET /room_apps/:app/links/:link`: the words and the picture of a link
    pub async fn room_app_link(&self, app: &str, link: &str) -> Result<RoomAppLinkCard> {
        self.get(&format!("/room_apps/{}/links/{}", seg(app), seg(link)))
            .await
    }

    /// `POST /room_apps/ads/:ad/seen`: a number of the day goes up by one
    pub async fn room_app_ad_seen(&self, ad: &str, what: RoomAppAdSeen) -> Result<()> {
        self.request(
            Method::POST,
            &format!("/room_apps/ads/{}/seen", seg(ad)),
            Some(json!({ "what": what })),
            &Extra::default(),
        )
        .await
    }

    /// `GET /channels/:room/room_apps`: what may be started in a voice room
    pub async fn room_apps(&self, room: &str) -> Result<RoomAppList> {
        self.get(&format!("/channels/{}/room_apps", seg(room)))
            .await
    }

    /// Start an activity in the room you are in, or join the one that runs
    pub async fn start_room_app(
        &self,
        room: &str,
        app: &str,
        data: &DataStartRoomApp,
    ) -> Result<RoomAppStarted> {
        self.post(
            &format!("/channels/{}/room_apps/{}", seg(room), seg(app)),
            data,
        )
        .await
    }

    /// The open activity asks who the person is; a code is for its server
    pub async fn authorize_room_app(
        &self,
        room: &str,
        app: &str,
        data: &DataRoomAppAuthorize,
    ) -> Result<RoomAppAuthorized> {
        self.post(
            &format!("/channels/{}/room_apps/{}/authorize", seg(room), seg(app)),
            data,
        )
        .await
    }

    /// Whom the access token stands for that the page got from its server
    pub async fn authenticate_room_app(
        &self,
        room: &str,
        app: &str,
        session: &str,
        token: &str,
    ) -> Result<RoomAppAuthenticated> {
        self.post(
            &format!(
                "/channels/{}/room_apps/{}/authenticate",
                seg(room),
                seg(app)
            ),
            &json!({ "session": session, "access_token": token }),
        )
        .await
    }

    /// The friends who play it too; only with `friends.read`, 5 times a minute
    pub async fn room_app_friends(
        &self,
        room: &str,
        app: &str,
        session: &str,
    ) -> Result<RoomAppFriends> {
        self.get(&format!(
            "/channels/{}/room_apps/{}/friends?session={}",
            seg(room),
            seg(app),
            seg(session)
        ))
        .await
    }

    /// The activities this person opened before
    pub async fn allowed_room_apps(&self) -> Result<Vec<RoomAppAllowed>> {
        self.get("/users/@me/room_apps").await
    }

    /// Takes back what an activity may know; it closes where it is open
    pub async fn take_back_room_app(&self, app: &str) -> Result<()> {
        self.delete(&format!("/users/@me/room_apps/{}", seg(app)))
            .await
    }

    /// [`Api::commands_for`] with the commands that open an activity (read
    /// it with [`read_commands`]). Without the flag the server leaves them
    /// out, for apps that would not know their type.
    pub async fn commands_with_entries(
        &self,
        dm: Option<&str>,
        server: &str,
        channel: Option<&str>,
    ) -> Result<Value> {
        let path = match (dm, channel) {
            (Some(bot), _) => format!("/bots/{}/commands?room_apps=true", seg(bot)),
            (None, Some(c)) => format!(
                "/servers/{}/commands?channel={}&room_apps=true",
                seg(server),
                seg(c)
            ),
            (None, None) => format!("/servers/{}/commands?room_apps=true", seg(server)),
        };
        self.get(&path).await
    }

    /// `PATCH /servers/:id/room_apps` (Manage Server)
    pub async fn set_server_room_apps(
        &self,
        server: &str,
        enabled: Option<bool>,
        blocked: Option<&[String]>,
    ) -> Result<ServerRoomApps> {
        let mut body = json!({});
        if let Some(on) = enabled {
            body["enabled"] = json!(on);
        }
        if let Some(b) = blocked {
            body["blocked"] = json!(b);
        }
        let apps: ServerRoomApps = self
            .patch(&format!("/servers/{}/room_apps", seg(server)), &body)
            .await?;
        zrzur_types::room_app::set_server(server, apps.clone());
        Ok(apps)
    }
}

/// A list of commands: a server's (`{ applications, commands }`) or a bot's
/// own (an array). One entry this version cannot read (a type of a newer
/// server) is left out; the others stay.
pub fn read_commands(v: Value) -> ServerCommands {
    fn each<T: serde::de::DeserializeOwned>(list: Option<Value>) -> Vec<T> {
        let list = match list {
            Some(Value::Array(a)) => a,
            _ => vec![],
        };
        list.into_iter()
            .filter_map(|x| serde_json::from_value(x).ok())
            .collect()
    }
    let (applications, mut commands) = match v {
        Value::Object(mut o) => (o.remove("applications"), o.remove("commands")),
        list => (None, Some(list)),
    };
    for c in commands
        .iter_mut()
        .filter_map(Value::as_array_mut)
        .flatten()
    {
        if c["type"] == "EntryPoint" {
            if let Some(id) = c["_id"].as_str() {
                room_app::note_entry(id);
            }
            c["type"] = json!("ChatInput");
        }
    }
    ServerCommands {
        applications: each(applications),
        commands: each(commands),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_command_does_not_break_the_list() {
        let c = |id: &str, kind: &str| json!({ "_id": id, "application_id": "B", "type": kind, "name": "play", "description": "", "version": "1" });
        let all = json!([c("rc1", "ChatInput"), c("rc2", "EntryPoint"), c("rc3", "SomethingNewer"), { "odd": true }, c("rc4", "User")]);
        let ids = |l: &ServerCommands| l.commands.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
        let own = read_commands(all.clone());
        assert_eq!(ids(&own), ["rc1", "rc2", "rc4"]);
        assert!(room_app::is_entry("rc2") && !room_app::is_entry("rc1"));
        let server = read_commands(
            json!({ "applications": [{ "_id": "B", "username": "b" }, 5], "commands": all }),
        );
        assert_eq!((ids(&server).len(), server.applications.len()), (3, 1));
    }

    #[test]
    fn the_part_that_is_wrong() {
        let e = |body: &str| ApiError::Status {
            status: 400,
            body: body.into(),
        };
        assert_eq!(
            what_failed(&e(r#"{"type":"FailedValidation","error":"target"}"#)).as_deref(),
            Some("target")
        );
        assert_eq!(what_failed(&e(r#"{"type":"NotFriends"}"#)), None);
    }
}
