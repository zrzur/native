//! Routes of the activities of bots (proposal 0067).

use reqwest::Method;
use serde_json::{Value, json};
use zrzur_types::room_app::{DataRoomApp, DataStartRoomApp, RoomAppList, RoomAppOwned, RoomAppProof, RoomAppStarted, ServerRoomApps};

use crate::api::{Api, ApiError, Extra, Result, seg};

/// Which part `FailedValidation` is about (`target`, `prefix`, …)
pub fn what_failed(e: &ApiError) -> Option<String> {
    let v = match e {
        ApiError::Server { error, .. } => serde_json::to_value(&error.error_type).ok()?,
        ApiError::Status { body, .. } => serde_json::from_str::<Value>(body).ok()?,
        _ => return None,
    };
    (v.get("type")?.as_str()? == "FailedValidation").then(|| v.get("error")?.as_str().map(str::to_owned))?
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
        self.put(&format!("/bots/{}/room_app", seg(bot)), data).await
    }

    pub async fn delete_bot_room_app(&self, bot: &str) -> Result<()> {
        self.delete(&format!("/bots/{}/room_app", seg(bot))).await
    }

    /// Looks for the proof at a host now
    pub async fn prove_room_app_host(&self, bot: &str, host: &str, method: RoomAppProof) -> Result<RoomAppOwned> {
        self.post(&format!("/bots/{}/room_app/verify_host", seg(bot)), &json!({ "host": host, "method": method })).await
    }

    /// Sends it to the review
    pub async fn submit_bot_room_app(&self, bot: &str) -> Result<RoomAppOwned> {
        self.request(Method::POST, &format!("/bots/{}/room_app/submit", seg(bot)), None, &Extra::default()).await
    }

    /// Pauses it for everybody, or lets it go on as before
    pub async fn pause_bot_room_app(&self, bot: &str, paused: bool) -> Result<RoomAppOwned> {
        self.post(&format!("/bots/{}/room_app/pause", seg(bot)), &json!({ "paused": paused })).await
    }

    /// `GET /channels/:room/room_apps`: what may be started in a voice room
    pub async fn room_apps(&self, room: &str) -> Result<RoomAppList> {
        self.get(&format!("/channels/{}/room_apps", seg(room))).await
    }

    /// Start an activity in the room you are in, or join the one that runs
    pub async fn start_room_app(&self, room: &str, app: &str, data: &DataStartRoomApp) -> Result<RoomAppStarted> {
        self.post(&format!("/channels/{}/room_apps/{}", seg(room), seg(app)), data).await
    }

    /// `PATCH /servers/:id/room_apps` (Manage Server)
    pub async fn set_server_room_apps(&self, server: &str, enabled: Option<bool>, blocked: Option<&[String]>) -> Result<ServerRoomApps> {
        let mut body = json!({});
        if let Some(on) = enabled {
            body["enabled"] = json!(on);
        }
        if let Some(b) = blocked {
            body["blocked"] = json!(b);
        }
        let apps: ServerRoomApps = self.patch(&format!("/servers/{}/room_apps", seg(server)), &body).await?;
        zrzur_types::room_app::set_server(server, apps.clone());
        Ok(apps)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_part_that_is_wrong() {
        let e = |body: &str| ApiError::Status { status: 400, body: body.into() };
        assert_eq!(what_failed(&e(r#"{"type":"FailedValidation","error":"target"}"#)).as_deref(), Some("target"));
        assert_eq!(what_failed(&e(r#"{"type":"NotFriends"}"#)), None);
    }
}
