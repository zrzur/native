//! (lane setx) Routes the settings pages of lane "setx" need that
//! `routes.rs` does not have yet. Answers stay `serde_json::Value`, read
//! leniently like the web's `withoutNull` (a newer server never breaks a
//! page). Paths are the web's (`oauthApi`, `badgesApi`, `betaApi`,
//! `bugsApi`, `UserCollection.fetchPrivacy`, `safety/api.ts`).

use serde_json::{Value, json};

use crate::api::{Api, Result, seg};

impl Api {
    /// `GET /oauth2/authorized`: the apps you let use your account.
    pub async fn oauth_authorized(&self) -> Result<Value> {
        self.get("/oauth2/authorized").await
    }

    /// `DELETE /oauth2/authorized/:application`: end an app's access.
    pub async fn oauth_revoke(&self, application: &str) -> Result<()> {
        self.delete(&format!("/oauth2/authorized/{}", seg(application)))
            .await
    }

    /// `GET /users/@me/privacy`
    pub async fn privacy_get(&self) -> Result<Value> {
        self.get("/users/@me/privacy").await
    }

    /// `PATCH /users/@me/privacy`: fields left out stay the same.
    pub async fn privacy_edit(&self, change: Value) -> Result<Value> {
        self.patch("/users/@me/privacy", &change).await
    }

    /// `GET /badges/@me`: your badges, programs and bug progress.
    pub async fn badges_mine(&self) -> Result<Value> {
        self.get("/badges/@me").await
    }

    /// `PATCH /badges/@me/:badge`: show or hide a badge on your profile.
    pub async fn badge_set_hidden(&self, badge: &str, hidden: bool) -> Result<Value> {
        self.patch(
            &format!("/badges/@me/{}", seg(badge)),
            &json!({ "hidden": hidden }),
        )
        .await
    }

    /// `POST /beta/@me/{request|accept|leave}`
    pub async fn beta_action(&self, action: &str) -> Result<Value> {
        self.post(&format!("/beta/@me/{}", seg(action)), &json!({}))
            .await
    }

    /// `POST /bugs/`: a bug, security or feedback report.
    pub async fn bug_report(&self, report: Value) -> Result<Value> {
        self.post("/bugs/", &report).await
    }

    /// `GET /bugs/@me`: the reports you sent.
    pub async fn bugs_mine(&self) -> Result<Value> {
        self.get("/bugs/@me").await
    }

    /// `GET /safety/reports/@me` and friends: any GET the safety pages make.
    pub async fn setx_get(&self, path: &str) -> Result<Value> {
        self.get(path).await
    }

    /// A POST the setx pages make (`/safety/...`, `/servers/:id/assistant`).
    pub async fn setx_post(&self, path: &str, body: Value) -> Result<Value> {
        self.post(path, &body).await
    }

    /// A PATCH the setx pages make.
    pub async fn setx_patch(&self, path: &str, body: Value) -> Result<Value> {
        self.patch(path, &body).await
    }

    /// A PUT the setx pages make.
    pub async fn setx_put(&self, path: &str, body: Value) -> Result<Value> {
        self.put(path, &body).await
    }

    /// A DELETE the setx pages make.
    pub async fn setx_delete(&self, path: &str) -> Result<()> {
        self.delete(path).await
    }
}
