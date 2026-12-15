//! Typed routes for requests the desktop UI used to build by hand (lane
//! core, step 9 of `native-test/inv/core-plan.md`): the path, the verb and
//! the body live here, the UI only says which request it means.

use serde_json::{Value, json};

use crate::api::{Api, Result, seg};

/// The sign-in page's requests (`components/auth/src/flows/*`), sent
/// without a session: the token in the path or the body is the proof.
#[derive(Clone, Debug)]
pub enum AuthRequest {
    /// `POST /auth/session/login` with credentials, an MFA answer or the
    /// ticket of a verify link (`friendly_name` included by the caller).
    Login(Value),
    /// `POST /auth/account/create`
    CreateAccount { email: String, password: String, invite: Option<String> },
    /// `POST /auth/account/reset_password`: mail a reset link
    SendPasswordReset { email: String },
    /// `POST /auth/account/reverify`: mail the verify link again
    ResendVerification { email: String },
    /// `PATCH /auth/account/reset_password`: the new password from the link
    ResetPassword { token: String, password: String },
    /// `GET /auth/account/verify/:token`: whether the link needs a password
    VerifyInfo { token: String },
    /// `POST /auth/account/verify/:token`
    Verify { token: String, password: Option<String> },
    /// `POST /auth/account/revert_email/:id/:token`
    RevertEmail { id: String, token: String },
    /// `GET /auth/account/change-request/:token`
    ChangeRequestInfo { token: String },
    /// `POST /auth/account/change-request/:token`
    AnswerChangeRequest { token: String, accept: bool },
    /// `PUT /auth/account/delete`: confirm the deletion from the mail
    ConfirmDelete { token: String },
    /// `GET /invites/:code`: what an invite opens (no account needed)
    InviteInfo { code: String },
}

impl AuthRequest {
    /// Verb, path and body (`None`: no body).
    pub fn parts(&self) -> (reqwest::Method, String, Option<Value>) {
        use reqwest::Method as M;
        match self {
            AuthRequest::Login(body) => (M::POST, "/auth/session/login".into(), Some(body.clone())),
            AuthRequest::CreateAccount { email, password, invite } => {
                let mut body = json!({ "email": email, "password": password });
                if let Some(invite) = invite {
                    body["invite"] = json!(invite);
                }
                (M::POST, "/auth/account/create".into(), Some(body))
            }
            AuthRequest::SendPasswordReset { email } => {
                (M::POST, "/auth/account/reset_password".into(), Some(json!({ "email": email })))
            }
            AuthRequest::ResendVerification { email } => {
                (M::POST, "/auth/account/reverify".into(), Some(json!({ "email": email })))
            }
            AuthRequest::ResetPassword { token, password } => (
                M::PATCH,
                "/auth/account/reset_password".into(),
                Some(json!({ "password": password, "token": token })),
            ),
            AuthRequest::VerifyInfo { token } => (M::GET, format!("/auth/account/verify/{}", seg(token)), None),
            AuthRequest::Verify { token, password } => {
                let body = match password {
                    Some(p) => json!({ "password": p }),
                    None => json!({}),
                };
                (M::POST, format!("/auth/account/verify/{}", seg(token)), Some(body))
            }
            AuthRequest::RevertEmail { id, token } => {
                (M::POST, format!("/auth/account/revert_email/{}/{}", seg(id), seg(token)), Some(json!({})))
            }
            AuthRequest::ChangeRequestInfo { token } => {
                (M::GET, format!("/auth/account/change-request/{}", seg(token)), None)
            }
            AuthRequest::AnswerChangeRequest { token, accept } => (
                M::POST,
                format!("/auth/account/change-request/{}", seg(token)),
                Some(json!({ "accept": accept })),
            ),
            AuthRequest::ConfirmDelete { token } => {
                (M::PUT, "/auth/account/delete".into(), Some(json!({ "token": token })))
            }
            AuthRequest::InviteInfo { code } => (M::GET, format!("/invites/{}", seg(code)), None),
        }
    }
}

impl Api {
    /// Sends one of the sign-in page's requests; the answer as JSON.
    pub async fn auth_request(&self, request: &AuthRequest) -> Result<Value> {
        let (method, path, body) = request.parts();
        match (method, body) {
            (reqwest::Method::GET, _) => self.get(&path).await,
            (reqwest::Method::PUT, Some(b)) => self.put(&path, &b).await,
            (reqwest::Method::PATCH, Some(b)) => self.patch(&path, &b).await,
            (_, b) => self.post(&path, &b.unwrap_or(Value::Null)).await,
        }
    }
}

/// Where a message search looks (`panels/search.rs`)
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchIn {
    /// `POST /channels/:id/search`
    Channel(String),
    /// `POST /servers/:id/messages/search` (Zrzur: the whole server)
    Server(String),
}

impl SearchIn {
    pub fn path(&self) -> String {
        match self {
            SearchIn::Channel(c) => format!("/channels/{}/search", seg(c)),
            SearchIn::Server(s) => format!("/servers/{}/messages/search", seg(s)),
        }
    }
}

impl Api {
    /// A message search with the search panel's filters as they are
    /// (`DataMessageSearch` plus Zrzur's filters); the raw answer (messages
    /// alone, or with `users` and `members`).
    pub async fn search_in(&self, scope: &SearchIn, filters: &Value) -> Result<Value> {
        self.post(&scope.path(), filters).await
    }
}

/// Whose stickers (`stoat.js/src/solid/stickers.ts`, Zrzur's own stickers)
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StickerOwner {
    /// `/users/@me/stickers`
    Me,
    /// `/servers/:id/stickers`
    Server(String),
}

impl StickerOwner {
    /// An empty server id means your own stickers (the settings page's way)
    pub fn of_server(server: &str) -> Self {
        if server.is_empty() { StickerOwner::Me } else { StickerOwner::Server(server.to_owned()) }
    }

    pub fn path(&self) -> String {
        match self {
            StickerOwner::Me => "/users/@me/stickers".to_owned(),
            StickerOwner::Server(s) => format!("/servers/{}/stickers", seg(s)),
        }
    }
}

impl Api {
    /// `GET …/stickers` (`{ stickers, limit }`, read into the caller's type)
    pub async fn stickers<T: serde::de::DeserializeOwned>(&self, owner: &StickerOwner) -> Result<T> {
        self.get(&owner.path()).await
    }

    /// `PUT …/stickers/:file`: an uploaded picture (tag `stickers`) becomes
    /// a sticker with `body` (`name`, `emoji`, `description`)
    pub async fn create_sticker<T: serde::de::DeserializeOwned>(
        &self,
        owner: &StickerOwner,
        file: &str,
        body: &Value,
    ) -> Result<T> {
        self.put(&format!("{}/{}", owner.path(), seg(file)), body).await
    }

    /// `DELETE …/stickers/:id`
    pub async fn delete_sticker(&self, owner: &StickerOwner, id: &str) -> Result<()> {
        self.delete(&format!("{}/{}", owner.path(), seg(id))).await
    }

    /// `PUT /users/@me/stickers/from/:message`: keep a message's sticker
    pub async fn save_sticker_from(&self, message: &str) -> Result<Value> {
        self.put(&format!("/users/@me/stickers/from/{}", seg(message)), &json!({})).await
    }

    /// `POST /channels/:id/messages` with `{ sticker }`: send a sticker
    pub async fn send_sticker(&self, channel: &str, sticker: &str) -> Result<Value> {
        self.post(&format!("/channels/{}/messages", seg(channel)), &json!({ "sticker": sticker })).await
    }
}

impl Api {
    /// `PUT /channels/:id/end_ring/:user`: stop ringing `user` (declining
    /// a call rings yourself off)
    pub async fn end_ring(&self, channel: &str, user: &str) -> Result<()> {
        self.send_empty(reqwest::Method::PUT, &format!("/channels/{}/end_ring/{}", seg(channel), seg(user)), None).await
    }
}

impl Api {
    /// `POST /webhooks/:id/token`: a new secret address (the old one stops)
    pub async fn renew_webhook_token(&self, id: &str) -> Result<crate::models::Webhook> {
        let bytes =
            self.send_raw(reqwest::Method::POST, &format!("/webhooks/{}/token", seg(id)), None, &Default::default()).await?;
        serde_json::from_slice(&bytes).map_err(|e| crate::ApiError::Decode(e.to_string()))
    }

    /// `POST /webhooks/:id/test`: the webhook posts `content` in its channel
    pub async fn test_webhook(&self, id: &str, content: &str) -> Result<Value> {
        self.post(&format!("/webhooks/{}/test", seg(id)), &json!({ "content": content })).await
    }

    /// `PATCH /webhooks/:id` with the settings page's fields as they are
    pub async fn edit_webhook_raw(&self, id: &str, body: &Value) -> Result<Value> {
        self.patch(&format!("/webhooks/{}", seg(id)), body).await
    }
}

/// One change to a stage (Zrzur's stage channels, `/channels/:id/stage`);
/// `user` is a user id or `@me`
#[derive(Clone, Debug, PartialEq)]
pub enum StageAction {
    /// `PATCH …/stage` with `{ topic }` (`{}` clears it)
    SetTopic(Value),
    /// `DELETE …/stage`: everyone leaves the stage
    Close,
    /// `PUT …/stage/hand`
    RaiseHand,
    /// `DELETE …/stage/hands/:user`
    LowerHand(String),
    /// `PUT …/stage/speakers/:user`: give the floor (or take it)
    AddSpeaker(String),
    /// `DELETE …/stage/speakers/:user`: back to listeners
    RemoveSpeaker(String),
}

fn user_seg(user: &str) -> String {
    if user == "@me" { user.to_owned() } else { seg(user) }
}

impl StageAction {
    pub fn parts(&self, channel: &str) -> (reqwest::Method, String, Option<Value>) {
        use reqwest::Method as M;
        let base = format!("/channels/{}/stage", seg(channel));
        match self {
            StageAction::SetTopic(body) => (M::PATCH, base, Some(body.clone())),
            StageAction::Close => (M::DELETE, base, None),
            StageAction::RaiseHand => (M::PUT, format!("{base}/hand"), None),
            StageAction::LowerHand(u) => (M::DELETE, format!("{base}/hands/{}", user_seg(u)), None),
            StageAction::AddSpeaker(u) => (M::PUT, format!("{base}/speakers/{}", user_seg(u)), None),
            StageAction::RemoveSpeaker(u) => (M::DELETE, format!("{base}/speakers/{}", user_seg(u)), None),
        }
    }
}

impl Api {
    /// `GET /channels/:id/stage` (read into the caller's type)
    pub async fn stage<T: serde::de::DeserializeOwned>(&self, channel: &str) -> Result<T> {
        self.get(&format!("/channels/{}/stage", seg(channel))).await
    }

    /// One stage change; the answer is the whole stage state
    pub async fn stage_action<T: serde::de::DeserializeOwned>(&self, channel: &str, action: &StageAction) -> Result<T> {
        let (method, path, body) = action.parts(channel);
        self.request(method, &path, body, &crate::api::Extra::default()).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_paths_are_the_webs() {
        let (m, p, b) = AuthRequest::Verify { token: "a/b".into(), password: None }.parts();
        assert_eq!((m, p.as_str()), (reqwest::Method::POST, "/auth/account/verify/a%2Fb"));
        assert_eq!(b, Some(json!({})));
        let (m, _, b) = AuthRequest::ResetPassword { token: "t".into(), password: "p".into() }.parts();
        assert_eq!(m, reqwest::Method::PATCH);
        assert_eq!(b.unwrap()["token"], "t");
        let (_, _, b) = AuthRequest::CreateAccount { email: "e".into(), password: "p".into(), invite: None }.parts();
        assert!(b.unwrap().get("invite").is_none());
        let (m, p, _) = AuthRequest::InviteInfo { code: "abc".into() }.parts();
        assert_eq!((m, p.as_str()), (reqwest::Method::GET, "/invites/abc"));
        assert_eq!(SearchIn::Server("s".into()).path(), "/servers/s/messages/search");
        assert_eq!(StickerOwner::of_server("").path(), "/users/@me/stickers");
        assert_eq!(StickerOwner::of_server("x").path(), "/servers/x/stickers");
        let (m, p, _) = StageAction::LowerHand("@me".into()).parts("c");
        assert_eq!((m, p.as_str()), (reqwest::Method::DELETE, "/channels/c/stage/hands/@me"));
    }
}
