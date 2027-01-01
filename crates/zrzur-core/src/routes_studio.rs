//! (lane studio) Creator Studio routes the typed [`crate::routes`] and
//! `routes_core` do not have yet (`communityApi.ts`: `mine`, `edit`,
//! `submit`, `restore`, `standing`, `download`, `setPublicName`).
//! `community_item`, `publish_community_item`, `archive_community_item`,
//! `delete_community_item` and `community_permissions` live in
//! `routes_core.rs`.

use serde_json::{Value, json};

use crate::api::{Api, Extra, Result, seg};

impl Api {
    /// `GET /community/mine`: the signed-in creator's designs, every state.
    pub async fn community_mine(&self) -> Result<Value> {
        self.get("/community/mine").await
    }

    /// `PATCH /community/items/:id` (`{ name?, file?, description?, tags?,
    /// submit?, rights? }`): save a draft or a new version.
    pub async fn edit_community_item(&self, id: &str, body: Value) -> Result<Value> {
        self.patch(&format!("/community/items/{}", seg(id)), &body)
            .await
    }

    /// `POST /community/items/:id/submit`: publish what is saved.
    pub async fn submit_community_item(&self, id: &str) -> Result<Value> {
        let path = format!("/community/items/{}/submit", seg(id));
        self.request(reqwest::Method::POST, &path, None, &Extra::default())
            .await
    }

    /// `POST /community/items/:id/restore`: take a withdrawn design back as a draft.
    pub async fn restore_community_item(&self, id: &str) -> Result<Value> {
        let path = format!("/community/items/{}/restore", seg(id));
        self.request(reqwest::Method::POST, &path, None, &Extra::default())
            .await
    }

    /// `GET /community/creators/@me/standing`: why a creator is suspended,
    /// and whether they can appeal.
    pub async fn creator_standing(&self) -> Result<Value> {
        self.get("/community/creators/@me/standing").await
    }

    /// `GET /community/items/:id/download`: `{ url, filename }` of the
    /// creator's own copy (the file itself is fetched with the session).
    pub async fn community_download(&self, id: &str) -> Result<Value> {
        self.get(&format!("/community/items/{}/download", seg(id)))
            .await
    }

    /// `PUT /community/creators/@me/public-name` (`{ show_public_name }`).
    pub async fn set_creator_public_name(&self, show: bool) -> Result<()> {
        self.send_empty(
            reqwest::Method::PUT,
            "/community/creators/@me/public-name",
            Some(json!({ "show_public_name": show })),
        )
        .await
    }

    /// A file the media server hands only to its creator and reviewers
    /// (`fetchPrivateImage`): an absolute URL, asked for with the session.
    pub async fn private_file(&self, url: &str) -> Result<Vec<u8>> {
        let mut req = self.http().get(url);
        if let Some(token) = self.token() {
            req = req.header("X-Session-Token", token);
        }
        let res = req
            .send()
            .await
            .map_err(|e| crate::ApiError::Network(e.to_string()))?;
        let status = res.status();
        if !status.is_success() {
            return Err(crate::ApiError::Network(format!("{status}")));
        }
        Ok(res
            .bytes()
            .await
            .map_err(|e| crate::ApiError::Network(e.to_string()))?
            .to_vec())
    }
}
