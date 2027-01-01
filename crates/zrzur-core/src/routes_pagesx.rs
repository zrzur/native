//! (lane pagesx) Routes the web calls through `raw()` that the typed
//! [`crate::routes`] does not have yet: finishing a linked account after the
//! service's own sign-in page (`connectionsApi.finish`,
//! `serviceConnectionsApi.finish`).

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::api::{Api, Result, seg};

impl Api {
    /// `POST /users/@me/connections/steam/finish` with the state and every
    /// `openid.*` field Steam sent back.
    pub async fn steam_connection_finish(
        &self,
        state: &str,
        params: &BTreeMap<String, String>,
    ) -> Result<Value> {
        self.post(
            "/users/@me/connections/steam/finish",
            &json!({ "state": state, "params": params }),
        )
        .await
    }

    /// `POST /users/@me/connections/<service>/finish` (Twitch, GitHub,
    /// Battle.net, Spotify, Xbox, PlayStation).
    pub async fn service_connection_finish(
        &self,
        service: &str,
        state: &str,
        code: &str,
    ) -> Result<Value> {
        self.post(
            &format!("/users/@me/connections/{}/finish", seg(service)),
            &json!({ "state": state, "code": code }),
        )
        .await
    }

    /// `POST /servers/import/preview`: read a server template (a link or
    /// code, or the template's own text) into a layout and a report
    /// (`readPreview`, "Copy a server setup").
    pub async fn import_preview(&self, source: &Value) -> Result<Value> {
        self.post("/servers/import/preview", source).await
    }

    /// `POST /servers/import`: build a server from a read layout
    /// (`buildServer`): `{ name, icon?, structure, into? }`.
    pub async fn import_server(
        &self,
        body: &Value,
    ) -> Result<crate::models::CreateServerLegacyResponse> {
        self.post("/servers/import", body).await
    }
}
