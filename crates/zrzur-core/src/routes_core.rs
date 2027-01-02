//! Typed routes for requests the desktop UI used to build by hand (lane
//! core, step 9 of `native-test/inv/core-plan.md`): the path, the verb and
//! the body live here, the UI only says which request it means.

use crate::room_activity::{RoomActivities, RoomActivityInfo, RoomActivityKind};
use serde_json::{Value, json};

use crate::api::{Api, Result, seg};

/// The sign-in page's requests (`components/auth/src/flows/*`), sent
/// without a session: the token in the path or the body is the proof.
#[derive(Clone)]
pub enum AuthRequest {
    /// `POST /auth/session/login` with credentials, an MFA answer or the
    /// ticket of a verify link (`friendly_name` included by the caller).
    Login(Value),
    /// `POST /auth/account/create`
    CreateAccount {
        email: String,
        password: String,
        invite: Option<String>,
    },
    /// `POST /auth/account/reset_password`: mail a reset link
    SendPasswordReset { email: String },
    /// `POST /auth/account/reverify`: mail the verify link again
    ResendVerification { email: String },
    /// `PATCH /auth/account/reset_password`: the new password from the link
    ResetPassword { token: String, password: String },
    /// `GET /auth/account/verify/:token`: whether the link needs a password
    VerifyInfo { token: String },
    /// `POST /auth/account/verify/:token`
    Verify {
        token: String,
        password: Option<String>,
    },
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

/// By hand: only the verb and the path's shape (no tokens, passwords,
/// e-mail addresses or codes in logs)
impl std::fmt::Debug for AuthRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (method, _, _) = self.parts();
        let name = match self {
            AuthRequest::Login(_) => "Login",
            AuthRequest::CreateAccount { .. } => "CreateAccount",
            AuthRequest::SendPasswordReset { .. } => "SendPasswordReset",
            AuthRequest::ResendVerification { .. } => "ResendVerification",
            AuthRequest::ResetPassword { .. } => "ResetPassword",
            AuthRequest::VerifyInfo { .. } => "VerifyInfo",
            AuthRequest::Verify { .. } => "Verify",
            AuthRequest::RevertEmail { .. } => "RevertEmail",
            AuthRequest::ChangeRequestInfo { .. } => "ChangeRequestInfo",
            AuthRequest::AnswerChangeRequest { .. } => "AnswerChangeRequest",
            AuthRequest::ConfirmDelete { .. } => "ConfirmDelete",
            AuthRequest::InviteInfo { .. } => "InviteInfo",
        };
        write!(f, "AuthRequest::{name} ({method}, <redacted>)")
    }
}

impl AuthRequest {
    /// Verb, path and body (`None`: no body).
    pub fn parts(&self) -> (reqwest::Method, String, Option<Value>) {
        use reqwest::Method as M;
        match self {
            AuthRequest::Login(body) => (M::POST, "/auth/session/login".into(), Some(body.clone())),
            AuthRequest::CreateAccount {
                email,
                password,
                invite,
            } => {
                let mut body = json!({ "email": email, "password": password });
                if let Some(invite) = invite {
                    body["invite"] = json!(invite);
                }
                (M::POST, "/auth/account/create".into(), Some(body))
            }
            AuthRequest::SendPasswordReset { email } => (
                M::POST,
                "/auth/account/reset_password".into(),
                Some(json!({ "email": email })),
            ),
            AuthRequest::ResendVerification { email } => (
                M::POST,
                "/auth/account/reverify".into(),
                Some(json!({ "email": email })),
            ),
            AuthRequest::ResetPassword { token, password } => (
                M::PATCH,
                "/auth/account/reset_password".into(),
                Some(json!({ "password": password, "token": token })),
            ),
            AuthRequest::VerifyInfo { token } => {
                (M::GET, format!("/auth/account/verify/{}", seg(token)), None)
            }
            AuthRequest::Verify { token, password } => {
                let body = match password {
                    Some(p) => json!({ "password": p }),
                    None => json!({}),
                };
                (
                    M::POST,
                    format!("/auth/account/verify/{}", seg(token)),
                    Some(body),
                )
            }
            AuthRequest::RevertEmail { id, token } => (
                M::POST,
                format!("/auth/account/revert_email/{}/{}", seg(id), seg(token)),
                Some(json!({})),
            ),
            AuthRequest::ChangeRequestInfo { token } => (
                M::GET,
                format!("/auth/account/change-request/{}", seg(token)),
                None,
            ),
            AuthRequest::AnswerChangeRequest { token, accept } => (
                M::POST,
                format!("/auth/account/change-request/{}", seg(token)),
                Some(json!({ "accept": accept })),
            ),
            AuthRequest::ConfirmDelete { token } => (
                M::PUT,
                "/auth/account/delete".into(),
                Some(json!({ "token": token })),
            ),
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
        if server.is_empty() {
            StickerOwner::Me
        } else {
            StickerOwner::Server(server.to_owned())
        }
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
    pub async fn stickers<T: serde::de::DeserializeOwned>(
        &self,
        owner: &StickerOwner,
    ) -> Result<T> {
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
        self.put(&format!("{}/{}", owner.path(), seg(file)), body)
            .await
    }

    /// `DELETE …/stickers/:id`
    pub async fn delete_sticker(&self, owner: &StickerOwner, id: &str) -> Result<()> {
        self.delete(&format!("{}/{}", owner.path(), seg(id))).await
    }

    /// `PUT /users/@me/stickers/from/:message`: keep a message's sticker
    pub async fn save_sticker_from(&self, message: &str) -> Result<Value> {
        self.put(
            &format!("/users/@me/stickers/from/{}", seg(message)),
            &json!({}),
        )
        .await
    }

    /// `POST /channels/:id/messages` with `{ sticker }`: send a sticker
    pub async fn send_sticker(&self, channel: &str, sticker: &str) -> Result<Value> {
        self.post(
            &format!("/channels/{}/messages", seg(channel)),
            &json!({ "sticker": sticker }),
        )
        .await
    }
}

impl Api {
    /// `PUT /channels/:id/end_ring/:user`: stop ringing `user` (declining
    /// a call rings yourself off)
    pub async fn end_ring(&self, channel: &str, user: &str) -> Result<()> {
        self.send_empty(
            reqwest::Method::PUT,
            &format!("/channels/{}/end_ring/{}", seg(channel), seg(user)),
            None,
        )
        .await
    }
}

impl Api {
    /// `POST /webhooks/:id/token`: a new secret address (the old one stops)
    pub async fn renew_webhook_token(&self, id: &str) -> Result<crate::models::Webhook> {
        let bytes = self
            .send_raw(
                reqwest::Method::POST,
                &format!("/webhooks/{}/token", seg(id)),
                None,
                &Default::default(),
            )
            .await?;
        serde_json::from_slice(&bytes).map_err(|e| crate::ApiError::Decode(e.to_string()))
    }

    /// `POST /webhooks/:id/test`: the webhook posts `content` in its channel
    pub async fn test_webhook(&self, id: &str, content: &str) -> Result<Value> {
        self.post(
            &format!("/webhooks/{}/test", seg(id)),
            &json!({ "content": content }),
        )
        .await
    }

    /// `PATCH /webhooks/:id` with the settings page's fields as they are
    pub async fn edit_webhook_raw(&self, id: &str, body: &Value) -> Result<Value> {
        self.patch(&format!("/webhooks/{}", seg(id)), body).await
    }
}

/// Activities in voice rooms and chats (0067, 0072: `/channels/:id/activity`)
impl Api {
    pub async fn room_activity(&self, channel: &str) -> Result<RoomActivityInfo> {
        self.get(&format!("/channels/{}/activity", seg(channel)))
            .await
    }

    /// Start it, or join the one that runs
    pub async fn join_room_activity(
        &self,
        channel: &str,
        kind: RoomActivityKind,
    ) -> Result<RoomActivityInfo> {
        self.put(
            &format!("/channels/{}/activity/{}", seg(channel), kind.path()),
            &json!({}),
        )
        .await
    }

    pub async fn leave_room_activity(&self, channel: &str) -> Result<()> {
        self.delete(&format!("/channels/{}/activity", seg(channel)))
            .await
    }

    /// What runs in a server, by channel
    pub async fn server_activities(&self, server: &str) -> Result<RoomActivities> {
        self.get(&format!("/servers/{}/activities", seg(server)))
            .await
    }

    /// What runs in the person's private chats and groups, by channel
    pub async fn private_activities(&self) -> Result<RoomActivities> {
        self.get("/users/@me/activities").await
    }

    /// One step of "watch together" (`{ "do": "pause", "position_ms": … }`)
    pub async fn steer_watch(&self, channel: &str, step: &Value) -> Result<RoomActivityInfo> {
        self.post(&format!("/channels/{}/activity/watch", seg(channel)), step)
            .await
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
    if user == "@me" {
        user.to_owned()
    } else {
        seg(user)
    }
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
            StageAction::AddSpeaker(u) => {
                (M::PUT, format!("{base}/speakers/{}", user_seg(u)), None)
            }
            StageAction::RemoveSpeaker(u) => {
                (M::DELETE, format!("{base}/speakers/{}", user_seg(u)), None)
            }
        }
    }
}

impl Api {
    /// `GET /channels/:id/stage` (read into the caller's type)
    pub async fn stage<T: serde::de::DeserializeOwned>(&self, channel: &str) -> Result<T> {
        self.get(&format!("/channels/{}/stage", seg(channel))).await
    }

    /// One stage change; the answer is the whole stage state
    pub async fn stage_action<T: serde::de::DeserializeOwned>(
        &self,
        channel: &str,
        action: &StageAction,
    ) -> Result<T> {
        let (method, path, body) = action.parts(channel);
        self.request(method, &path, body, &crate::api::Extra::default())
            .await
    }
}

impl Api {
    /// `POST /channels/:id/rooms`: your own temporary room from a room
    /// maker (one per server; asking again returns it), read into the
    /// caller's type
    pub async fn make_room_as<T: serde::de::DeserializeOwned>(&self, maker: &str) -> Result<T> {
        let path = format!("/channels/{}/rooms", seg(maker));
        self.request(
            reqwest::Method::POST,
            &path,
            None,
            &crate::api::Extra::default(),
        )
        .await
    }
}

impl Api {
    /// `GET /servers/:id/members_experimental_query` read into the
    /// caller's type (`query_members` gives the typed answer)
    pub async fn query_members_as<T: serde::de::DeserializeOwned>(
        &self,
        server: &str,
        text: &str,
    ) -> Result<T> {
        let q = crate::api::query(&[("query", text), ("experimental_api", "true")]);
        self.get(&format!(
            "/servers/{}/members_experimental_query{q}",
            seg(server)
        ))
        .await
    }
}

impl Api {
    /// `GET /servers/:id/members?limit=&after=`: one page of members (Zrzur
    /// pages them; `next` in the answer), read into the caller's type
    pub async fn members_page<T: serde::de::DeserializeOwned>(
        &self,
        server: &str,
        limit: u32,
        after: Option<&str>,
    ) -> Result<T> {
        let mut path = format!("/servers/{}/members?limit={limit}", seg(server));
        if let Some(a) = after {
            path.push_str(&format!("&after={}", seg(a)));
        }
        self.get(&path).await
    }

    /// `GET /servers/:id/members/:user` read into the caller's type
    pub async fn member_as<T: serde::de::DeserializeOwned>(
        &self,
        server: &str,
        user: &str,
    ) -> Result<T> {
        self.get(&format!("/servers/{}/members/{}", seg(server), seg(user)))
            .await
    }

    /// `GET /users/:id` read into the caller's type
    pub async fn user_as<T: serde::de::DeserializeOwned>(&self, id: &str) -> Result<T> {
        self.get(&format!("/users/{}", seg(id))).await
    }

    /// `GET /servers/:id/applications`: the apps (bots) installed there
    pub async fn server_apps<T: serde::de::DeserializeOwned>(&self, server: &str) -> Result<T> {
        self.get(&format!("/servers/{}/applications", seg(server)))
            .await
    }

    /// `GET /servers/:id/applications/:app/commands`
    pub async fn app_commands_as<T: serde::de::DeserializeOwned>(
        &self,
        server: &str,
        app: &str,
    ) -> Result<T> {
        self.get(&format!(
            "/servers/{}/applications/{}/commands",
            seg(server),
            seg(app)
        ))
        .await
    }

    /// `GET /servers/:id/applications/:app/permissions`
    pub async fn app_permissions_as<T: serde::de::DeserializeOwned>(
        &self,
        server: &str,
        app: &str,
    ) -> Result<T> {
        self.get(&format!(
            "/servers/{}/applications/{}/permissions",
            seg(server),
            seg(app)
        ))
        .await
    }

    /// `PUT …/applications/:app/permissions`, or one command's
    /// (`…/commands/:command/permissions`) when `command` is given
    pub async fn save_app_permissions(
        &self,
        server: &str,
        app: &str,
        command: Option<&str>,
        body: Value,
    ) -> Result<()> {
        let mut path = format!("/servers/{}/applications/{}", seg(server), seg(app));
        if let Some(c) = command {
            path.push_str(&format!("/commands/{}", seg(c)));
        }
        path.push_str("/permissions");
        self.send_raw(
            reqwest::Method::PUT,
            &path,
            Some(body),
            &crate::api::Extra::default(),
        )
        .await
        .map(|_| ())
    }

    /// `DELETE /servers/:id/applications/:app`: take an app out of the server
    pub async fn remove_server_app(&self, server: &str, app: &str) -> Result<()> {
        self.delete(&format!(
            "/servers/{}/applications/{}",
            seg(server),
            seg(app)
        ))
        .await
    }

    /// `DELETE /servers/:id/members/:user` with the audit log's reason
    pub async fn kick_because(
        &self,
        server: &str,
        user: &str,
        reason: Option<String>,
    ) -> Result<()> {
        let extra = crate::api::Extra {
            audit_reason: reason,
            ..Default::default()
        };
        self.send_raw(
            reqwest::Method::DELETE,
            &format!("/servers/{}/members/{}", seg(server), seg(user)),
            None,
            &extra,
        )
        .await
        .map(|_| ())
    }
}

impl Api {
    /// `PATCH /servers/:id` with fields as they are (e.g. `{ tickets }`)
    pub async fn edit_server_json(&self, id: &str, body: &Value) -> Result<Value> {
        self.patch(&format!("/servers/{}", seg(id)), body).await
    }

    /// `GET /applications/:id/oauth`
    pub async fn app_oauth(&self, app: &str) -> Result<Value> {
        self.get(&format!("/applications/{}/oauth", seg(app))).await
    }

    /// `PATCH /applications/:id/oauth`
    pub async fn edit_app_oauth(&self, app: &str, body: Value) -> Result<Value> {
        let path = format!("/applications/{}/oauth", seg(app));
        self.request(
            reqwest::Method::PATCH,
            &path,
            Some(body),
            &crate::api::Extra::default(),
        )
        .await
    }

    /// `POST /applications/:id/oauth/secret` with a fresh MFA ticket
    pub async fn reset_app_secret(&self, app: &str, ticket: String) -> Result<Value> {
        let path = format!("/applications/{}/oauth/secret", seg(app));
        let extra = crate::api::Extra {
            mfa_ticket: Some(ticket),
            ..Default::default()
        };
        self.request(reqwest::Method::POST, &path, None, &extra)
            .await
    }

    /// `PUT /bots/:id/official_server`
    pub async fn set_official_server(&self, bot: &str, body: &Value) -> Result<Value> {
        self.put(&format!("/bots/{}/official_server", seg(bot)), body)
            .await
    }

    /// `DELETE /bots/:id/official_server`
    pub async fn remove_official_server(&self, bot: &str) -> Result<()> {
        self.delete(&format!("/bots/{}/official_server", seg(bot)))
            .await
    }

    /// The slash commands offered: a bot's in a conversation (`dm`), else
    /// a server's, for one channel when given
    pub async fn commands_for(
        &self,
        dm: Option<&str>,
        server: &str,
        channel: Option<&str>,
    ) -> Result<Value> {
        self.commands_for_as(dm, server, channel).await
    }

    /// [`Api::commands_for`] read into the caller's type
    pub async fn commands_for_as<T: serde::de::DeserializeOwned>(
        &self,
        dm: Option<&str>,
        server: &str,
        channel: Option<&str>,
    ) -> Result<T> {
        let path = match (dm, channel) {
            (Some(bot), _) => format!("/bots/{}/commands", seg(bot)),
            (None, Some(c)) => format!("/servers/{}/commands?channel={}", seg(server), seg(c)),
            (None, None) => format!("/servers/{}/commands", seg(server)),
        };
        self.get(&path).await
    }

    /// `POST /interactions/`: run a slash command
    pub async fn send_interaction(&self, body: &Value) -> Result<Value> {
        self.post("/interactions/", body).await
    }

    /// `POST /interactions/autocomplete`: ask a bot for an option's values;
    /// they come back as `InteractionAutocompleteResult`.
    pub async fn interaction_autocomplete(&self, body: &Value) -> Result<Value> {
        self.post("/interactions/autocomplete", body).await
    }

    /// `PUT /channels/:id/permissions/default` with the caller's body
    /// (`{ permissions: { allow, deny } }`, or a number for a group)
    pub async fn put_channel_default_permissions(&self, channel: &str, body: &Value) -> Result<()> {
        self.put::<Value>(
            &format!("/channels/{}/permissions/default", seg(channel)),
            body,
        )
        .await
        .map(|_| ())
    }

    /// `PUT /servers/:id/categories/:category/permissions/default`, or one
    /// role's (`…/permissions/:role`) when `role` is given
    pub async fn put_category_permissions(
        &self,
        server: &str,
        category: &str,
        role: Option<&str>,
        body: &Value,
    ) -> Result<()> {
        let who = role.map(seg).unwrap_or_else(|| "default".into());
        let path = format!(
            "/servers/{}/categories/{}/permissions/{who}",
            seg(server),
            seg(category)
        );
        self.put::<Value>(&path, body).await.map(|_| ())
    }

    /// `GET /servers/:id/vanity/eligibility` (read into the caller's type)
    pub async fn vanity_eligibility_as<T: serde::de::DeserializeOwned>(
        &self,
        server: &str,
    ) -> Result<T> {
        self.get(&format!("/servers/{}/vanity/eligibility", seg(server)))
            .await
    }

    /// `PUT /servers/:id/vanity`
    pub async fn set_vanity(
        &self,
        server: &str,
        body: &Value,
    ) -> Result<crate::models::ServerVanityInvite> {
        self.put(&format!("/servers/{}/vanity", seg(server)), body)
            .await
    }

    /// `DELETE /servers/:id/vanity`
    pub async fn remove_vanity(&self, server: &str) -> Result<()> {
        self.delete(&format!("/servers/{}/vanity", seg(server)))
            .await
    }

    /// `GET /users/:id/note`: your private note on someone
    pub async fn user_note(&self, user: &str) -> Result<Value> {
        self.get(&format!("/users/{}/note", seg(user))).await
    }

    /// `PUT /users/:id/note`
    pub async fn set_user_note(&self, user: &str, note: &str) -> Result<Value> {
        self.put(
            &format!("/users/{}/note", seg(user)),
            &json!({ "note": note }),
        )
        .await
    }

    /// `PUT /support/locale`: the language support writes to you in
    pub async fn set_support_locale(&self, locale: &str) -> Result<Value> {
        self.put("/support/locale", &json!({ "locale": locale }))
            .await
    }

    /// `GET /support/notices`
    pub async fn support_notices(&self) -> Result<Value> {
        self.get("/support/notices").await
    }

    /// `POST /support/notices/:id/dismiss`
    pub async fn dismiss_support_notice(&self, id: &str) -> Result<Value> {
        self.post(&format!("/support/notices/{}/dismiss", seg(id)), &json!({}))
            .await
    }

    /// `GET /channels/:id/messages?limit=1`: the newest message (the
    /// answer as sent: a list, or `{ messages, users }`)
    pub async fn latest_message_json(&self, channel: &str) -> Result<Value> {
        self.get(&format!("/channels/{}/messages?limit=1", seg(channel)))
            .await
    }

    /// `GET /servers/:id/members?limit=…&newest=true`: who joined last
    pub async fn newest_members_json(&self, server: &str, limit: u32) -> Result<Value> {
        self.get(&format!(
            "/servers/{}/members?limit={limit}&newest=true",
            seg(server)
        ))
        .await
    }

    /// `GET /servers/:id/members` as sent
    pub async fn members_json(&self, server: &str) -> Result<Value> {
        self.get(&format!("/servers/{}/members", seg(server))).await
    }

    /// `GET /servers/:id/soundboard` (read into the caller's type)
    pub async fn soundboard_as<T: serde::de::DeserializeOwned>(&self, server: &str) -> Result<T> {
        self.get(&format!("/servers/{}/soundboard", seg(server)))
            .await
    }

    /// `POST /channels/:id/soundboard/:sound`: play a sound in the call
    pub async fn play_sound(&self, channel: &str, sound: &str) -> Result<()> {
        let path = format!("/channels/{}/soundboard/{}", seg(channel), seg(sound));
        self.send_empty(reqwest::Method::POST, &path, None).await
    }

    /// `POST /channels/:id/call_reactions/:emoji`: an emoji shown to the call
    /// for a moment
    pub async fn react_in_call(&self, channel: &str, emoji: &str) -> Result<()> {
        let path = format!("/channels/{}/call_reactions/{}", seg(channel), seg(emoji));
        self.send_empty(reqwest::Method::POST, &path, None).await
    }

    /// `PUT /channels/:id/voice_status`: the room's status line; empty clears it
    pub async fn set_voice_status(&self, channel: &str, status: &str) -> Result<()> {
        let path = format!("/channels/{}/voice_status", seg(channel));
        self.send_empty(
            reqwest::Method::PUT,
            &path,
            Some(serde_json::json!({ "status": status })),
        )
        .await
    }

    /// `PATCH /channels/:id` with the caller's body (the answer as sent)
    pub async fn edit_channel_json(&self, channel: &str, body: &Value) -> Result<Value> {
        self.patch(&format!("/channels/{}", seg(channel)), body)
            .await
    }

    /// `PUT /servers/:id/linked_roles/:role` (`{ service }`), or `DELETE`
    /// when `service` is empty: the connection a role is linked to
    pub async fn set_linked_role(&self, server: &str, role: &str, service: &str) -> Result<()> {
        let path = format!("/servers/{}/linked_roles/{}", seg(server), seg(role));
        if service.is_empty() {
            self.delete(&path).await
        } else {
            self.put::<Value>(&path, &json!({ "service": service }))
                .await
                .map(|_| ())
        }
    }

    /// `PATCH /servers/:id` `{ owner }` with a fresh MFA ticket: hand the
    /// server to someone else
    pub async fn transfer_server(&self, server: &str, user: &str, ticket: &str) -> Result<()> {
        let extra = crate::api::Extra {
            mfa_ticket: Some(ticket.to_owned()),
            ..Default::default()
        };
        let path = format!("/servers/{}", seg(server));
        self.send_raw(
            reqwest::Method::PATCH,
            &path,
            Some(json!({ "owner": user })),
            &extra,
        )
        .await
        .map(|_| ())
    }

    /// `POST /safety/standing/:id/appeal`
    pub async fn appeal_standing(&self, id: &str, statement: &str) -> Result<Value> {
        self.post(
            &format!("/safety/standing/{}/appeal", seg(id)),
            &json!({ "statement": statement }),
        )
        .await
    }

    /// `POST /safety/reports/:id/info`: more about a report you made
    pub async fn report_add_info(&self, id: &str, text: &str) -> Result<Value> {
        self.post(
            &format!("/safety/reports/{}/info", seg(id)),
            &json!({ "text": text }),
        )
        .await
    }

    /// `POST /servers/:id/rules/accept`: agree to the server's rules
    pub async fn accept_server_rules<T: serde::de::DeserializeOwned>(
        &self,
        server: &str,
    ) -> Result<T> {
        self.post(
            &format!("/servers/{}/rules/accept", seg(server)),
            &json!({}),
        )
        .await
    }

    /// [`Api::open_server_ticket`] read into the caller's type
    pub async fn open_server_ticket_as<T: serde::de::DeserializeOwned>(
        &self,
        server: &str,
        body: &Value,
    ) -> Result<T> {
        self.post(&format!("/servers/{}/tickets", seg(server)), body)
            .await
    }

    /// `PUT /users/:id/ignore` (or `DELETE` to stop): the answer is the new
    /// ignored list
    pub async fn set_ignored(&self, user: &str, ignore: bool) -> Result<Value> {
        let path = format!("/users/{}/ignore", seg(user));
        if ignore {
            self.put(&path, &json!({})).await
        } else {
            self.request(
                reqwest::Method::DELETE,
                &path,
                None,
                &crate::api::Extra::default(),
            )
            .await
        }
    }

    /// `GET /users/@me/ignored`
    pub async fn ignored_users(&self) -> Result<Value> {
        self.get("/users/@me/ignored").await
    }

    /// `DELETE /servers/:id/tickets/:channel`: delete a ticket's channel
    pub async fn delete_server_ticket(&self, server: &str, channel: &str) -> Result<()> {
        self.delete(&format!(
            "/servers/{}/tickets/{}",
            seg(server),
            seg(channel)
        ))
        .await
    }

    /// `GET /users/:id/profile` as sent
    pub async fn profile_json(&self, user: &str) -> Result<Value> {
        self.get(&format!("/users/{}/profile", seg(user))).await
    }

    /// `GET /channels/:id/messages?limit=…&include_users=true` as sent
    pub async fn recent_messages_json(&self, channel: &str, limit: u32) -> Result<Value> {
        self.get(&format!(
            "/channels/{}/messages?limit={limit}&include_users=true",
            seg(channel)
        ))
        .await
    }

    /// `GET /servers/:id/member_applications?status=Pending&limit=1`: how
    /// many wait (`pending`)
    pub async fn pending_member_applications(&self, server: &str) -> Result<Value> {
        self.get(&format!(
            "/servers/{}/member_applications?status=Pending&limit=1",
            seg(server)
        ))
        .await
    }

    /// `GET /servers/:id/member_applications/:application`
    pub async fn member_application(&self, server: &str, application: &str) -> Result<Value> {
        self.get(&format!(
            "/servers/{}/member_applications/{}",
            seg(server),
            seg(application)
        ))
        .await
    }

    /// `GET /servers/:id/member_applications` with the set filters
    pub async fn member_applications_page(
        &self,
        server: &str,
        status: Option<&str>,
        form: Option<&str>,
        after: Option<&str>,
    ) -> Result<Value> {
        let set: Vec<(&str, &str)> = [("status", status), ("form", form), ("after", after)]
            .into_iter()
            .filter_map(|(k, v)| v.filter(|v| !v.is_empty()).map(|v| (k, v)))
            .collect();
        let q = crate::api::query(&set);
        self.get(&format!("/servers/{}/member_applications{q}", seg(server)))
            .await
    }

    /// `POST /servers/:id/member_applications/:application/:action`
    /// (`accept`, `refuse`, …)
    pub async fn member_application_action(
        &self,
        server: &str,
        application: &str,
        action: &str,
        body: &Value,
    ) -> Result<Value> {
        self.post(
            &format!(
                "/servers/{}/member_applications/{}/{}",
                seg(server),
                seg(application),
                seg(action)
            ),
            body,
        )
        .await
    }

    /// `GET /users/@me/events?from&to&limit`: your events in a range
    pub async fn my_events_between(&self, from: &str, to: &str, limit: u32) -> Result<Value> {
        self.get(&format!(
            "/users/@me/events?from={}&to={}&limit={limit}",
            seg(from),
            seg(to)
        ))
        .await
    }

    /// `GET /applications/:id/commands`: an app's global commands
    pub async fn app_global_commands(&self, app: &str) -> Result<Value> {
        self.get(&format!("/applications/{}/commands", seg(app)))
            .await
    }

    /// `PUT /applications/:id/commands` with the whole list
    pub async fn set_app_global_commands(&self, app: &str, list: Value) -> Result<Value> {
        let path = format!("/applications/{}/commands", seg(app));
        self.request(
            reqwest::Method::PUT,
            &path,
            Some(list),
            &crate::api::Extra::default(),
        )
        .await
    }

    /// `DELETE /applications/:id/commands/:command`
    pub async fn delete_app_global_command(&self, app: &str, command: &str) -> Result<()> {
        self.delete(&format!(
            "/applications/{}/commands/{}",
            seg(app),
            seg(command)
        ))
        .await
    }

    /// `/bots/:id/discover`: read (`GET`), list or change (`PUT`/`PATCH`) or
    /// withdraw (`DELETE`) a bot's Discover listing
    pub async fn bot_discover(
        &self,
        bot: &str,
        method: reqwest::Method,
        body: Option<Value>,
    ) -> Result<Value> {
        let path = format!("/bots/{}/discover", seg(bot));
        self.request(method, &path, body, &crate::api::Extra::default())
            .await
    }

    /// `PATCH /users/:id` (your own bot's user) as sent
    pub async fn edit_user_json(&self, user: &str, body: &Value) -> Result<Value> {
        self.patch(&format!("/users/{}", seg(user)), body).await
    }

    /// `/bots/:id/verification`: read (`GET`), ask (`POST`), change
    /// (`PATCH`) or withdraw (`DELETE`) a bot's verification request
    pub async fn bot_verification(
        &self,
        bot: &str,
        method: reqwest::Method,
        body: Option<Value>,
    ) -> Result<Value> {
        let path = format!("/bots/{}/verification", seg(bot));
        self.request(method, &path, body, &crate::api::Extra::default())
            .await
    }

    /// `PUT` (claim) or `DELETE` (let go) `/servers/:id/tickets/:channel/claim`
    pub async fn claim_ticket(&self, server: &str, channel: &str, claim: bool) -> Result<Value> {
        let path = format!("/servers/{}/tickets/{}/claim", seg(server), seg(channel));
        let method = if claim {
            reqwest::Method::PUT
        } else {
            reqwest::Method::DELETE
        };
        self.request(method, &path, None, &crate::api::Extra::default())
            .await
    }

    /// `POST /servers/:id/tickets/:channel/reopen`
    pub async fn reopen_ticket(&self, server: &str, channel: &str) -> Result<Value> {
        let path = format!("/servers/{}/tickets/{}/reopen", seg(server), seg(channel));
        self.request(
            reqwest::Method::POST,
            &path,
            None,
            &crate::api::Extra::default(),
        )
        .await
    }

    /// `POST /servers/:id/tickets/:channel/remind`
    pub async fn remind_ticket(&self, server: &str, channel: &str) -> Result<Value> {
        let path = format!("/servers/{}/tickets/{}/remind", seg(server), seg(channel));
        self.request(
            reqwest::Method::POST,
            &path,
            None,
            &crate::api::Extra::default(),
        )
        .await
    }

    /// `GET /channels/:id/messages?limit=…&include_users=true[&before=…]` as sent
    pub async fn messages_page_json(
        &self,
        channel: &str,
        limit: u32,
        before: Option<&str>,
    ) -> Result<Value> {
        let mut path = format!(
            "/channels/{}/messages?limit={limit}&include_users=true",
            seg(channel)
        );
        if let Some(b) = before {
            path.push_str(&format!("&before={}", seg(b)));
        }
        self.get(&path).await
    }

    /// `GET /users/@me/connections`: your linked accounts
    pub async fn connections(&self) -> Result<Value> {
        self.get("/users/@me/connections").await
    }

    /// `POST /users/@me/connections/:service/start` (`{ origin }`): the
    /// service's sign-in page (`url`)
    pub async fn start_connection(&self, service: &str, origin: &str) -> Result<Value> {
        self.post(
            &format!("/users/@me/connections/{}/start", seg(service)),
            &json!({ "origin": origin }),
        )
        .await
    }

    /// The same, started by the desktop app (K46): `origin` is the web
    /// app's, and the server marks the state so the web's return page hands
    /// the answer on to `zrzur://app/connections/<service>/return`
    /// (Steam, Twitch and Battle.net take only web addresses).
    pub async fn start_connection_from_desktop(
        &self,
        service: &str,
        origin: &str,
    ) -> Result<Value> {
        self.post(
            &format!("/users/@me/connections/{}/start", seg(service)),
            &json!({ "origin": origin, "desktop": true }),
        )
        .await
    }

    /// `POST /users/@me/connections/bluesky/start|finish` (`{ handle }`)
    pub async fn bluesky_connection(&self, finish: bool, handle: &str) -> Result<Value> {
        let step = if finish { "finish" } else { "start" };
        self.post(
            &format!("/users/@me/connections/bluesky/{step}"),
            &json!({ "handle": handle }),
        )
        .await
    }

    /// `PATCH /users/@me/connections/:service` (shown, consent, lists…)
    pub async fn edit_connection(&self, service: &str, body: &Value) -> Result<Value> {
        self.patch(&format!("/users/@me/connections/{}", seg(service)), body)
            .await
    }

    /// `POST /users/@me/connections/:service/refresh`
    pub async fn refresh_connection(&self, service: &str) -> Result<Value> {
        let path = format!("/users/@me/connections/{}/refresh", seg(service));
        self.request(
            reqwest::Method::POST,
            &path,
            None,
            &crate::api::Extra::default(),
        )
        .await
    }

    /// `DELETE /users/@me/connections/:service`
    pub async fn remove_connection(&self, service: &str) -> Result<()> {
        self.delete(&format!("/users/@me/connections/{}", seg(service)))
            .await
    }

    /// `GET /users/@me/change-requests`: changes others asked for on your
    /// account
    pub async fn change_requests(&self) -> Result<Value> {
        self.get("/users/@me/change-requests").await
    }

    /// `POST /users/@me/change-requests/:id` (`{ accept }`)
    pub async fn answer_change_request(&self, id: &str, accept: bool) -> Result<Value> {
        self.post(
            &format!("/users/@me/change-requests/{}", seg(id)),
            &json!({ "accept": accept }),
        )
        .await
    }

    /// `PATCH /auth/account/age` as sent (month of birth, maybe a password)
    pub async fn set_account_age(&self, body: &Value) -> Result<Value> {
        self.patch("/auth/account/age", body).await
    }

    /// `GET /badges/applications/@me`: your badge applications
    pub async fn my_badge_applications(&self) -> Result<Value> {
        self.get("/badges/applications/@me").await
    }

    /// `GET /badges/programs/targets`: what you may apply for
    pub async fn badge_program_targets(&self) -> Result<Value> {
        self.get("/badges/programs/targets").await
    }

    /// `GET /badges/programs/:program/eligibility?target=…[&exception=true]`
    pub async fn badge_eligibility(
        &self,
        program: &str,
        target: &str,
        exception: bool,
    ) -> Result<Value> {
        let more = if exception { "&exception=true" } else { "" };
        self.get(&format!(
            "/badges/programs/{}/eligibility?target={}{more}",
            seg(program),
            seg(target)
        ))
        .await
    }

    /// `POST /badges/applications`: a new draft
    pub async fn create_badge_application(&self, body: &Value) -> Result<Value> {
        self.post("/badges/applications", body).await
    }

    /// `PATCH /badges/applications/:id`
    pub async fn edit_badge_application(&self, id: &str, body: &Value) -> Result<Value> {
        self.patch(&format!("/badges/applications/{}", seg(id)), body)
            .await
    }

    /// `POST /badges/applications/:id/:step` with no fields (`submit`,
    /// `withdraw`, `ownership/verify`)
    pub async fn badge_application_step(&self, id: &str, step: BadgeStep) -> Result<Value> {
        let step = match step {
            BadgeStep::Submit => "submit",
            BadgeStep::Withdraw => "withdraw",
            BadgeStep::VerifyOwnership => "ownership/verify",
        };
        self.post(
            &format!("/badges/applications/{}/{step}", seg(id)),
            &Value::Null,
        )
        .await
    }

    /// `POST /badges/applications/:id/ownership` (`{ method, domain }`): the
    /// proof code
    pub async fn badge_ownership_code(
        &self,
        id: &str,
        method: &str,
        domain: &str,
    ) -> Result<Value> {
        self.post(
            &format!("/badges/applications/{}/ownership", seg(id)),
            &json!({ "method": method, "domain": domain }),
        )
        .await
    }

    /// `POST /badges/applications/:id/appeal` (`{ text }`)
    pub async fn appeal_badge_application(&self, id: &str, text: &str) -> Result<Value> {
        self.post(
            &format!("/badges/applications/{}/appeal", seg(id)),
            &json!({ "text": text }),
        )
        .await
    }

    /// `GET /safety/standing`: your account standing
    pub async fn safety_standing(&self) -> Result<Value> {
        self.get("/safety/standing").await
    }

    /// `GET /safety/reports`: the reports you sent
    pub async fn my_reports(&self) -> Result<Value> {
        self.get("/safety/reports").await
    }

    /// `POST /oauth2/authorize` as sent (an app asks for your account)
    pub async fn oauth_authorize(&self, body: &Value) -> Result<Value> {
        self.post("/oauth2/authorize", body).await
    }

    /// `GET /channels/:id/threads[?archived=true][&limit=]`, read into the
    /// caller's type
    pub async fn threads_as<T: serde::de::DeserializeOwned>(
        &self,
        channel: &str,
        archived: bool,
        limit: Option<u32>,
    ) -> Result<T> {
        let mut q = vec![];
        if archived {
            q.push("archived=true".to_owned());
        }
        if let Some(l) = limit {
            q.push(format!("limit={l}"));
        }
        let q = if q.is_empty() {
            String::new()
        } else {
            format!("?{}", q.join("&"))
        };
        self.get(&format!("/channels/{}/threads{q}", seg(channel)))
            .await
    }

    /// `GET /channels/:id/posts?…`: a page of a forum's posts with their first
    /// messages, read into the caller's type. A server before 27.1 has no
    /// such route (404)
    pub async fn forum_posts_as<T: serde::de::DeserializeOwned>(
        &self,
        channel: &str,
        query: &[(&str, String)],
    ) -> Result<T> {
        let q: Vec<String> = query
            .iter()
            .map(|(key, value)| format!("{key}={}", seg(value)))
            .collect();
        let q = if q.is_empty() {
            String::new()
        } else {
            format!("?{}", q.join("&"))
        };
        self.get(&format!("/channels/{}/posts{q}", seg(channel)))
            .await
    }

    /// `POST /channels/:id/threads` as sent, read into the caller's type
    pub async fn create_thread_as<T: serde::de::DeserializeOwned>(
        &self,
        channel: &str,
        body: &Value,
    ) -> Result<T> {
        self.post(&format!("/channels/{}/threads", seg(channel)), body)
            .await
    }

    /// `PATCH /channels/:id/thread`: name, archived, locked, tags or
    /// `auto_archive_minutes`
    pub async fn edit_thread_as<T: serde::de::DeserializeOwned>(
        &self,
        thread: &str,
        body: &Value,
    ) -> Result<T> {
        self.patch(&format!("/channels/{}/thread", seg(thread)), body)
            .await
    }

    /// `PUT /channels/:id/thread/members/:user`: lets somebody into a private
    /// thread
    pub async fn add_thread_member(&self, thread: &str, user: &str) -> Result<()> {
        let path = format!("/channels/{}/thread/members/{}", seg(thread), seg(user));
        self.send_empty(reqwest::Method::PUT, &path, None).await
    }

    /// `DELETE /channels/:id/thread/members/:user`: takes somebody out of a
    /// private thread; yourself to leave it
    pub async fn remove_thread_member(&self, thread: &str, user: &str) -> Result<()> {
        self.delete(&format!(
            "/channels/{}/thread/members/{}",
            seg(thread),
            seg(user)
        ))
        .await
    }

    /// `POST /channels/:id/followers`: what is published in the announcement
    /// channel `origin` arrives in `channel` from now on
    pub async fn follow_channel(&self, origin: &str, channel: &str) -> Result<Value> {
        self.post(
            &format!("/channels/{}/followers", seg(origin)),
            &json!({ "channel": channel }),
        )
        .await
    }

    /// `GET /channels/:id/follows`: the announcement channels it follows
    pub async fn channel_follows(&self, channel: &str) -> Result<Vec<Value>> {
        self.get(&format!("/channels/{}/follows", seg(channel)))
            .await
    }

    /// `DELETE /channels/:id/follows/:follow`
    pub async fn unfollow_channel(&self, channel: &str, follow: &str) -> Result<()> {
        self.delete(&format!(
            "/channels/{}/follows/{}",
            seg(channel),
            seg(follow)
        ))
        .await
    }

    /// `POST /channels/:id/messages/:message/publish`: to every channel that
    /// follows this one
    pub async fn publish_message(&self, channel: &str, message: &str) -> Result<()> {
        let path = format!(
            "/channels/{}/messages/{}/publish",
            seg(channel),
            seg(message)
        );
        self.send_empty(reqwest::Method::POST, &path, None).await
    }

    /// `PATCH /servers/:id` as sent, read into the caller's type
    pub async fn edit_server_as<T: serde::de::DeserializeOwned>(
        &self,
        server: &str,
        body: &Value,
    ) -> Result<T> {
        self.patch(&format!("/servers/{}", seg(server)), body).await
    }

    /// `GET /channels/:id/stream_preview/:user`: the last still of a screen
    /// share (`image` base64, `content_type`)
    pub async fn stream_preview(&self, channel: &str, user: &str) -> Result<Value> {
        self.get(&format!(
            "/channels/{}/stream_preview/{}",
            seg(channel),
            seg(user)
        ))
        .await
    }

    /// `PUT /channels/:id/stream_preview` (`{ image }`): your share's still
    pub async fn put_stream_preview(&self, channel: &str, image: &str) -> Result<Value> {
        self.put(
            &format!("/channels/{}/stream_preview", seg(channel)),
            &json!({ "image": image }),
        )
        .await
    }

    /// `GET /discover/tournaments/:id/calendar.ics`: the calendar file
    pub async fn public_tournament_calendar(&self, id: &str) -> Result<Vec<u8>> {
        let path = format!("/discover/tournaments/{}/calendar.ics", seg(id));
        self.send_raw(
            reqwest::Method::GET,
            &path,
            None,
            &crate::api::Extra::default(),
        )
        .await
    }

    /// `GET /community/:kind?limit&sort=popular[&query][&favourites][&offset]`:
    /// one page of community designs
    pub async fn community_list(
        &self,
        kind: &str,
        query: &str,
        favourites: bool,
        offset: usize,
        limit: usize,
    ) -> Result<Value> {
        let mut q = vec![format!("limit={limit}"), "sort=popular".to_owned()];
        let query = query.trim();
        if !query.is_empty() {
            q.push(format!("query={}", seg(query)));
        }
        if favourites {
            q.push("favourites=true".into());
        }
        if offset > 0 {
            q.push(format!("offset={offset}"));
        }
        self.get(&format!("/community/{}?{}", seg(kind), q.join("&")))
            .await
    }

    /// `GET /community/sets`: designs of one name that dress a profile together
    pub async fn community_sets(
        &self,
        query: &str,
        tone: Option<&str>,
        offset: usize,
        limit: usize,
    ) -> Result<Value> {
        let mut q = vec![format!("limit={limit}"), "sort=popular".to_owned()];
        let query = query.trim();
        if !query.is_empty() {
            q.push(format!("query={}", seg(query)));
        }
        if let Some(tone) = tone {
            q.push(format!("tone={}", seg(tone)));
        }
        if offset > 0 {
            q.push(format!("offset={offset}"));
        }
        self.get(&format!("/community/sets?{}", q.join("&"))).await
    }

    /// `GET /community/creators/:user/designs`: what someone made
    pub async fn creator_designs(&self, user: &str) -> Result<Value> {
        self.get(&format!("/community/creators/{}/designs", seg(user)))
            .await
    }

    /// `GET /community/items/:id`
    pub async fn community_item(&self, id: &str) -> Result<Value> {
        self.get(&format!("/community/items/{}", seg(id))).await
    }

    /// `PUT` (on) or `DELETE` (off) `/community/items/:id/favourite`
    pub async fn favourite_community_item(&self, id: &str, on: bool) -> Result<()> {
        let path = format!("/community/items/{}/favourite", seg(id));
        if on {
            self.request::<Value>(
                reqwest::Method::PUT,
                &path,
                None,
                &crate::api::Extra::default(),
            )
            .await
            .map(|_| ())
        } else {
            self.delete(&path).await
        }
    }

    /// `POST /community/items/:id/erase` (`{ reason, version }`)
    pub async fn erase_community_item(&self, id: &str, body: Value) -> Result<()> {
        let path = format!("/community/items/{}/erase", seg(id));
        self.request::<Value>(
            reqwest::Method::POST,
            &path,
            Some(body),
            &crate::api::Extra::default(),
        )
        .await
        .map(|_| ())
    }

    /// `POST /community/:kind`: publish a design
    pub async fn publish_community_item(&self, kind: &str, body: Value) -> Result<Value> {
        let path = format!("/community/{}", seg(kind));
        self.request(
            reqwest::Method::POST,
            &path,
            Some(body),
            &crate::api::Extra::default(),
        )
        .await
    }

    /// `POST /community/items/:id/archive`
    pub async fn archive_community_item(&self, id: &str) -> Result<Value> {
        let path = format!("/community/items/{}/archive", seg(id));
        self.request(
            reqwest::Method::POST,
            &path,
            None,
            &crate::api::Extra::default(),
        )
        .await
    }

    /// `DELETE /community/items/:id`
    pub async fn delete_community_item(&self, id: &str) -> Result<()> {
        self.delete(&format!("/community/items/{}", seg(id))).await
    }

    /// `PATCH /users/@me` as sent
    pub async fn edit_me_json(&self, body: Value) -> Result<Value> {
        self.request(
            reqwest::Method::PATCH,
            "/users/@me",
            Some(body),
            &crate::api::Extra::default(),
        )
        .await
    }

    /// `POST /game-invites/requests/:user`: ask to join someone's game
    pub async fn ask_game_invite(&self, user: &str) -> Result<Value> {
        self.post(&format!("/game-invites/requests/{}", seg(user)), &json!({}))
            .await
    }

    /// `POST /game-invites/requests/:id/accept`
    pub async fn accept_game_invite_request(&self, id: &str) -> Result<Value> {
        self.post(
            &format!("/game-invites/requests/{}/accept", seg(id)),
            &json!({}),
        )
        .await
    }

    /// `POST /game-invites/:id/join`
    pub async fn join_game_invite(&self, id: &str) -> Result<Value> {
        self.post(&format!("/game-invites/{}/join", seg(id)), &json!({}))
            .await
    }

    /// `POST /servers/:id/member_applications/forms/:form/apply` (`{ answers }`)
    pub async fn apply_member_form(&self, server: &str, form: &str, body: &Value) -> Result<Value> {
        self.post(
            &format!(
                "/servers/{}/member_applications/forms/{}/apply",
                seg(server),
                seg(form)
            ),
            body,
        )
        .await
    }

    /// `DELETE …/reactions/:emoji?remove_all=true`: everyone's reaction
    pub async fn remove_reaction_all(
        &self,
        channel: &str,
        message: &str,
        emoji: &str,
    ) -> Result<Value> {
        let path = format!(
            "/channels/{}/messages/{}/reactions/{}?remove_all=true",
            seg(channel),
            seg(message),
            seg(emoji)
        );
        self.request(
            reqwest::Method::DELETE,
            &path,
            None,
            &crate::api::Extra::default(),
        )
        .await
    }

    /// `PATCH /servers/:id/categories/:category` (title, description)
    pub async fn edit_category(&self, server: &str, category: &str, body: &Value) -> Result<Value> {
        self.patch(
            &format!("/servers/{}/categories/{}", seg(server), seg(category)),
            body,
        )
        .await
    }

    /// `PUT /channels/:id/permissions/:role` as sent
    pub async fn put_channel_permissions_json(
        &self,
        channel: &str,
        role: &str,
        body: &Value,
    ) -> Result<Value> {
        self.put(
            &format!("/channels/{}/permissions/{}", seg(channel), seg(role)),
            body,
        )
        .await
    }

    /// `GET /servers/:id/audit_logs?limit[&before][&user][&type…]`
    pub async fn audit_logs(
        &self,
        server: &str,
        limit: usize,
        before: Option<&str>,
        user: Option<&str>,
        types: &[&str],
    ) -> Result<Value> {
        let mut q = format!("limit={limit}");
        if let Some(b) = before {
            q.push_str(&format!("&before={}", seg(b)));
        }
        if let Some(u) = user {
            q.push_str(&format!("&user={}", seg(u)));
        }
        for ty in types {
            q.push_str(&format!("&type={}", seg(ty)));
        }
        self.get(&format!("/servers/{}/audit_logs?{q}", seg(server)))
            .await
    }

    /// `GET /servers/:id/insights?days&utc_offset` (minutes)
    pub async fn server_insights(&self, server: &str, days: u32, utc_offset: i32) -> Result<Value> {
        self.get(&format!(
            "/servers/{}/insights?days={days}&utc_offset={utc_offset}",
            seg(server)
        ))
        .await
    }

    /// `GET /servers/:id/tournaments`
    pub async fn server_tournaments(&self, server: &str) -> Result<Value> {
        self.get(&format!("/servers/{}/tournaments", seg(server)))
            .await
    }

    /// `/servers/:id/discover`: read (`GET`), list or change (`PUT`/`PATCH`)
    /// or withdraw (`DELETE`) the server's Discover listing
    pub async fn server_discover(
        &self,
        server: &str,
        method: reqwest::Method,
        body: Option<Value>,
    ) -> Result<Value> {
        let path = format!("/servers/{}/discover", seg(server));
        self.request(method, &path, body, &crate::api::Extra::default())
            .await
    }

    /// `GET /servers/:id/on_join`
    pub async fn server_on_join(&self, server: &str) -> Result<Value> {
        self.get(&format!("/servers/{}/on_join", seg(server))).await
    }

    /// `PUT /servers/:id/on_join`
    pub async fn set_server_on_join(&self, server: &str, body: &Value) -> Result<Value> {
        self.put(&format!("/servers/{}/on_join", seg(server)), body)
            .await
    }

    /// `GET /servers/:id/join_requests`
    pub async fn join_requests(&self, server: &str) -> Result<Value> {
        self.get(&format!("/servers/{}/join_requests", seg(server)))
            .await
    }

    /// `POST /servers/:id/join_requests/:user/approve|reject`
    pub async fn answer_join_request(
        &self,
        server: &str,
        user: &str,
        approve: bool,
    ) -> Result<Value> {
        let step = if approve { "approve" } else { "reject" };
        let path = format!(
            "/servers/{}/join_requests/{}/{step}",
            seg(server),
            seg(user)
        );
        self.request(
            reqwest::Method::POST,
            &path,
            None,
            &crate::api::Extra::default(),
        )
        .await
    }

    /// `POST /servers/:id/member_applications/forms`: a new form
    pub async fn create_member_form(&self, server: &str, body: &Value) -> Result<Value> {
        self.post(
            &format!("/servers/{}/member_applications/forms", seg(server)),
            body,
        )
        .await
    }

    /// `PATCH /servers/:id/member_applications/forms/:form`
    pub async fn edit_member_form(&self, server: &str, form: &str, body: &Value) -> Result<Value> {
        self.patch(
            &format!(
                "/servers/{}/member_applications/forms/{}",
                seg(server),
                seg(form)
            ),
            body,
        )
        .await
    }

    /// `DELETE /servers/:id/member_applications/forms/:form`
    pub async fn delete_member_form(&self, server: &str, form: &str) -> Result<()> {
        self.delete(&format!(
            "/servers/{}/member_applications/forms/{}",
            seg(server),
            seg(form)
        ))
        .await
    }

    /// `POST /servers/:id/member_applications/forms/:form/panel`: post the
    /// form's panel in a channel
    pub async fn member_form_panel(&self, server: &str, form: &str, body: &Value) -> Result<Value> {
        self.post(
            &format!(
                "/servers/{}/member_applications/forms/{}/panel",
                seg(server),
                seg(form)
            ),
            body,
        )
        .await
    }

    /// `PUT /servers/:id/soundboard/:file` (`{ name, duration_ms, emoji? }`)
    pub async fn add_server_sound<T: serde::de::DeserializeOwned>(
        &self,
        server: &str,
        file: &str,
        body: &Value,
    ) -> Result<T> {
        self.put(
            &format!("/servers/{}/soundboard/{}", seg(server), seg(file)),
            body,
        )
        .await
    }

    /// `DELETE /servers/:id/soundboard/:sound`
    pub async fn delete_server_sound(&self, server: &str, sound: &str) -> Result<()> {
        self.delete(&format!(
            "/servers/{}/soundboard/{}",
            seg(server),
            seg(sound)
        ))
        .await
    }

    /// `GET /users/:id` as sent
    pub async fn user_json(&self, user: &str) -> Result<Value> {
        self.get(&format!("/users/{}", seg(user))).await
    }

    /// `GET /community/permissions`
    pub async fn community_permissions(&self) -> Result<Value> {
        self.get("/community/permissions").await
    }

    /// `GET /users/@me` as sent
    pub async fn me_json(&self) -> Result<Value> {
        self.get("/users/@me").await
    }

    /// `PUT /servers/:id/safety/pause` (pause invites or direct messages)
    pub async fn pause_server(&self, server: &str, body: &Value) -> Result<Value> {
        self.put(&format!("/servers/{}/safety/pause", seg(server)), body)
            .await
    }

    /// `GET /servers/:id/automod`
    pub async fn server_automod(&self, server: &str) -> Result<Value> {
        self.get(&format!("/servers/{}/automod", seg(server))).await
    }

    /// `PUT /servers/:id/automod` with the whole rule list
    pub async fn save_server_automod(&self, server: &str, rules: &Value) -> Result<Value> {
        self.put(
            &format!("/servers/{}/automod", seg(server)),
            &json!({ "rules": rules }),
        )
        .await
    }

    /// `GET /invites/event/:code`: an event shared by link
    pub async fn event_invite(&self, code: &str) -> Result<Value> {
        self.get(&format!("/invites/event/{}", seg(code))).await
    }

    /// `POST /invites/event/:code`: answer an event invitation
    pub async fn use_event_invite(&self, code: &str) -> Result<Value> {
        let path = format!("/invites/event/{}", seg(code));
        self.request(
            reqwest::Method::POST,
            &path,
            None,
            &crate::api::Extra::default(),
        )
        .await
    }

    /// `GET /channels/:id/messages/:message` as raw JSON
    pub async fn message_json(&self, channel: &str, message: &str) -> Result<Value> {
        self.get(&format!(
            "/channels/{}/messages/{}",
            seg(channel),
            seg(message)
        ))
        .await
    }

    /// `POST /servers/:id/tickets/rooms`: make the tickets' category/rooms
    pub async fn create_ticket_rooms(&self, server: &str, body: &Value) -> Result<Value> {
        self.post(&format!("/servers/{}/tickets/rooms", seg(server)), body)
            .await
    }

    /// `POST /servers/:id/tickets/panels` (new) or `PATCH …/panels/:panel`
    pub async fn save_ticket_panel(
        &self,
        server: &str,
        panel: Option<&str>,
        body: &Value,
    ) -> Result<Value> {
        let base = format!("/servers/{}/tickets/panels", seg(server));
        match panel {
            None => self.post(&base, body).await,
            Some(id) => self.patch(&format!("{base}/{}", seg(id)), body).await,
        }
    }

    /// `DELETE /servers/:id/tickets/panels/:panel`
    pub async fn delete_ticket_panel(&self, server: &str, panel: &str) -> Result<()> {
        self.delete(&format!(
            "/servers/{}/tickets/panels/{}",
            seg(server),
            seg(panel)
        ))
        .await
    }
}

impl Api {
    /// `GET /servers/:id/events[?drafts=true]`: coming events (or drafts)
    pub async fn server_events(&self, server: &str, drafts: bool) -> Result<Value> {
        let q = if drafts { "?drafts=true" } else { "" };
        self.get(&format!("/servers/{}/events{q}", seg(server)))
            .await
    }

    /// `GET /servers/:id/events?from&to`: events in a span (ISO times)
    pub async fn server_events_between(&self, server: &str, from: &str, to: &str) -> Result<Value> {
        self.get(&format!(
            "/servers/{}/events?from={}&to={}",
            seg(server),
            seg(from),
            seg(to)
        ))
        .await
    }

    /// `GET /users/@me/events?limit=`: your coming events
    pub async fn my_upcoming_events(&self, limit: u32) -> Result<Value> {
        self.get(&format!("/users/@me/events?limit={limit}")).await
    }
}

impl Api {
    /// `GET /billing/plans` read into the caller's type
    pub async fn billing_plans_as<T: serde::de::DeserializeOwned>(&self) -> Result<T> {
        self.get("/billing/plans").await
    }

    /// `POST /billing/orders` read into the caller's type (`{ order, checkout_url }`)
    pub async fn billing_create_order_as<T: serde::de::DeserializeOwned>(
        &self,
        body: &Value,
    ) -> Result<T> {
        self.post("/billing/orders", body).await
    }

    /// `POST /billing/orders/:id/pay` (the test provider) with `{}`
    pub async fn billing_pay_order_as<T: serde::de::DeserializeOwned>(
        &self,
        id: &str,
    ) -> Result<T> {
        self.post(&format!("/billing/orders/{}/pay", seg(id)), &json!({}))
            .await
    }

    /// `DELETE /billing/orders/:id` read into the caller's type
    pub async fn billing_cancel_order_as<T: serde::de::DeserializeOwned>(
        &self,
        id: &str,
    ) -> Result<T> {
        self.request(
            reqwest::Method::DELETE,
            &format!("/billing/orders/{}", seg(id)),
            None,
            &Default::default(),
        )
        .await
    }
}

/// One change on a server event's side panel (`/servers/:id/events/:event/…`)
#[derive(Clone, Debug, PartialEq)]
pub enum EventAction {
    /// `PUT …/link` (the public link's settings)
    SetLink(Value),
    /// `DELETE …/link`
    RemoveLink,
    /// `POST …/invitations` (`expires_in`, `max_uses`…)
    CreateInvitation(Value),
    /// `DELETE …/invitations/:code`
    RemoveInvitation(String),
    /// `POST …/attendees/:user/seat` (`over_capacity` when full)
    Seat { user: String, over_capacity: bool },
    /// `DELETE …/attendees/:user`
    Unseat(String),
    /// `PUT …/rsvp` (`{ answer }`)
    Answer(String),
    /// `DELETE …/rsvp` (take your answer back)
    Unanswer,
    /// `PUT …/notices` (`{ muted }`: your reminders for it)
    Notices { muted: bool },
    /// `POST …/publish` (a draft goes out)
    Publish,
    /// `POST …/start`
    Start,
    /// `POST …/end`
    End,
    /// `POST …/copy` (a new draft with the same details)
    Copy,
    /// `POST …/cancel[?series=true]`
    Cancel { series: bool },
    /// `DELETE …[?series=true]`
    Delete { series: bool },
}

impl EventAction {
    pub fn parts(&self, server: &str, event: &str) -> (reqwest::Method, String, Option<Value>) {
        use reqwest::Method as M;
        let base = format!("/servers/{}/events/{}", seg(server), seg(event));
        match self {
            EventAction::SetLink(b) => (M::PUT, format!("{base}/link"), Some(b.clone())),
            EventAction::RemoveLink => (M::DELETE, format!("{base}/link"), None),
            EventAction::CreateInvitation(b) => {
                (M::POST, format!("{base}/invitations"), Some(b.clone()))
            }
            EventAction::RemoveInvitation(c) => {
                (M::DELETE, format!("{base}/invitations/{}", seg(c)), None)
            }
            EventAction::Seat {
                user,
                over_capacity,
            } => (
                M::POST,
                format!("{base}/attendees/{}/seat", seg(user)),
                Some(if *over_capacity {
                    json!({ "over_capacity": true })
                } else {
                    json!({})
                }),
            ),
            EventAction::Unseat(u) => (M::DELETE, format!("{base}/attendees/{}", seg(u)), None),
            EventAction::Answer(a) => {
                (M::PUT, format!("{base}/rsvp"), Some(json!({ "answer": a })))
            }
            EventAction::Unanswer => (M::DELETE, format!("{base}/rsvp"), None),
            EventAction::Notices { muted } => (
                M::PUT,
                format!("{base}/notices"),
                Some(json!({ "muted": muted })),
            ),
            EventAction::Publish => (M::POST, format!("{base}/publish"), Some(json!({}))),
            EventAction::Start => (M::POST, format!("{base}/start"), Some(json!({}))),
            EventAction::End => (M::POST, format!("{base}/end"), Some(json!({}))),
            EventAction::Copy => (M::POST, format!("{base}/copy"), Some(json!({}))),
            EventAction::Cancel { series } => (
                M::POST,
                format!("{base}/cancel{}", if *series { "?series=true" } else { "" }),
                Some(json!({})),
            ),
            EventAction::Delete { series } => (
                M::DELETE,
                format!("{base}{}", if *series { "?series=true" } else { "" }),
                None,
            ),
        }
    }
}

/// One tournament on a server (`/servers/:server/tournaments/:id`)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TournamentRef {
    pub server: String,
    pub id: String,
}

impl TournamentRef {
    pub fn new(server: &str, id: &str) -> Self {
        TournamentRef {
            server: server.to_owned(),
            id: id.to_owned(),
        }
    }

    fn path(&self) -> String {
        format!(
            "/servers/{}/tournaments/{}",
            seg(&self.server),
            seg(&self.id)
        )
    }
}

/// One call of the tournament pages (`client/tournaments`); `Api::tournament`
/// sends it
#[derive(Clone, Debug, PartialEq)]
pub enum TournamentCall {
    /// `GET /servers/:id/tournaments?status&before&limit`
    List {
        server: String,
        status: Option<String>,
        before: Option<String>,
        limit: Option<usize>,
    },
    /// `POST /servers/:id/tournaments`
    Create { server: String, body: Value },
    /// `GET …/:t` (the tournament and your view of it)
    Get(TournamentRef),
    /// `PATCH …/:t`
    Edit(TournamentRef, Value),
    /// `GET …/:t/matches`
    Matches(TournamentRef),
    /// `GET …/:t/mvp`
    Mvp(TournamentRef),
    /// `POST …/:t/mvp` (`{ user }`: your vote)
    VoteMvp(TournamentRef, String),
    /// `GET …/:t/participants?status&after&limit`
    Participants {
        t: TournamentRef,
        status: Option<String>,
        after: Option<String>,
        limit: usize,
    },
    /// `GET …/:t/log?before&limit`
    Log {
        t: TournamentRef,
        before: Option<String>,
        limit: usize,
    },
    /// `POST …/:t/register` (`{ answers, accept_rules }`…)
    Register(TournamentRef, Value),
    /// `DELETE …/:t/register`
    Withdraw(TournamentRef),
    /// `POST …/:t/checkin`
    CheckIn(TournamentRef),
    /// `POST …/:t/teams/:team/accept` (`{ accept_rules }`)
    AcceptInvite {
        t: TournamentRef,
        team: String,
        rules: bool,
    },
    /// `DELETE …/:t/teams/:team/invites/:user`
    DropInvite {
        t: TournamentRef,
        team: String,
        user: String,
    },
    /// `DELETE …/:t/teams/:team/substitutes/:user`
    DropSubstitute {
        t: TournamentRef,
        team: String,
        user: String,
    },
    /// `POST …/:t/teams/:team/invite` (`{ user }`)
    Invite {
        t: TournamentRef,
        team: String,
        user: String,
    },
    /// `POST …/:t/teams/:team/substitutes` (`{ user }`)
    AddSubstitute {
        t: TournamentRef,
        team: String,
        user: String,
    },
    /// `POST …/:t/teams/:team/leave`
    LeaveTeam { t: TournamentRef, team: String },
    /// `POST …/:t/teams/:team/swap` (`{ out, in }`)
    Swap {
        t: TournamentRef,
        team: String,
        body: Value,
    },
    /// `PUT …/:t/referees` (`{ referees }`)
    Referees(TournamentRef, Value),
    /// `POST …/:t/state` (`{ to }`: open, checkin, start, finish, cancel)
    Step(TournamentRef, String),
    /// `POST …/:t/clone` (`{ starts_at }`: run it again)
    RunAgain(TournamentRef, String),
    /// `POST …/:t/participants/:entry/approve`
    Approve(TournamentRef, String),
    /// `POST …/:t/participants/:entry/reject`
    Reject(TournamentRef, String),
    /// `POST …/:t/participants/:entry/disqualify` (`{ reason }`)
    Disqualify {
        t: TournamentRef,
        entry: String,
        reason: String,
    },
    /// `POST …/:t/matches/:m/ready`
    Ready(TournamentRef, String),
    /// `POST …/:t/matches/:m/report` (scores)
    Report {
        t: TournamentRef,
        m: String,
        body: Value,
    },
    /// `POST …/:t/matches/:m/resolve` (a referee's result)
    Resolve {
        t: TournamentRef,
        m: String,
        body: Value,
    },
    /// `POST …/:t/matches/:m/stream` (`{ url }`, null to take it off)
    Stream {
        t: TournamentRef,
        m: String,
        url: Option<String>,
    },
    /// `POST …/:t/matches/:m/veto` (`{ map }`)
    Veto {
        t: TournamentRef,
        m: String,
        map: String,
    },
    /// `POST …/:t/matches/:m/schedule` (`{ at }`: a proposed time)
    Schedule {
        t: TournamentRef,
        m: String,
        at: String,
    },
    /// `POST …/:t/commentary/open`
    OpenCommentary(TournamentRef),
    /// `PUT …/:t/seeds` (`{ order }`: entry ids, first seed first)
    Seeds(TournamentRef, Vec<String>),
    /// `POST …/:t/commentary/match` (`{ match }`: point the commentary room at a match)
    CommentaryMatch(TournamentRef, String),
    /// `GET /users/:id/tournaments?after` (the profile's tournaments)
    Profile { user: String, after: Option<String> },
    /// `GET /discover/tournaments?game&region&status&after`
    Discover {
        game: Option<String>,
        region: Option<String>,
        status: Option<String>,
        after: Option<String>,
    },
    /// `GET /discover/tournaments/summary`
    DiscoverSummary,
    /// `GET /discover/tournaments/:id`: the public page
    Public(String),
    /// `GET /games/search?q&limit` (the game picker of the form)
    Games { query: String, limit: usize },
}

impl TournamentCall {
    pub fn parts(&self) -> (reqwest::Method, String, Option<Value>) {
        use crate::routes::query_pairs as q;
        use reqwest::Method as M;
        let n = |v: usize| Some(v.to_string());
        match self {
            TournamentCall::List {
                server,
                status,
                before,
                limit,
            } => (
                M::GET,
                format!(
                    "/servers/{}/tournaments{}",
                    seg(server),
                    q(&[
                        ("status", status.clone()),
                        ("before", before.clone()),
                        ("limit", limit.map(|l| l.to_string()))
                    ])
                ),
                None,
            ),
            TournamentCall::Create { server, body } => (
                M::POST,
                format!("/servers/{}/tournaments", seg(server)),
                Some(body.clone()),
            ),
            TournamentCall::Get(t) => (M::GET, t.path(), None),
            TournamentCall::Edit(t, b) => (M::PATCH, t.path(), Some(b.clone())),
            TournamentCall::Matches(t) => (M::GET, format!("{}/matches", t.path()), None),
            TournamentCall::Mvp(t) => (M::GET, format!("{}/mvp", t.path()), None),
            TournamentCall::VoteMvp(t, user) => (
                M::POST,
                format!("{}/mvp", t.path()),
                Some(json!({ "user": user })),
            ),
            TournamentCall::Participants {
                t,
                status,
                after,
                limit,
            } => (
                M::GET,
                format!(
                    "{}/participants{}",
                    t.path(),
                    q(&[
                        ("status", status.clone()),
                        ("after", after.clone()),
                        ("limit", n(*limit))
                    ])
                ),
                None,
            ),
            TournamentCall::Log { t, before, limit } => (
                M::GET,
                format!(
                    "{}/log{}",
                    t.path(),
                    q(&[("before", before.clone()), ("limit", n(*limit))])
                ),
                None,
            ),
            TournamentCall::Register(t, b) => {
                (M::POST, format!("{}/register", t.path()), Some(b.clone()))
            }
            TournamentCall::Withdraw(t) => (M::DELETE, format!("{}/register", t.path()), None),
            TournamentCall::CheckIn(t) => (M::POST, format!("{}/checkin", t.path()), None),
            TournamentCall::AcceptInvite { t, team, rules } => (
                M::POST,
                format!("{}/teams/{}/accept", t.path(), seg(team)),
                Some(json!({ "accept_rules": rules })),
            ),
            TournamentCall::DropInvite { t, team, user } => (
                M::DELETE,
                format!("{}/teams/{}/invites/{}", t.path(), seg(team), seg(user)),
                None,
            ),
            TournamentCall::DropSubstitute { t, team, user } => (
                M::DELETE,
                format!("{}/teams/{}/substitutes/{}", t.path(), seg(team), seg(user)),
                None,
            ),
            TournamentCall::Invite { t, team, user } => (
                M::POST,
                format!("{}/teams/{}/invite", t.path(), seg(team)),
                Some(json!({ "user": user })),
            ),
            TournamentCall::AddSubstitute { t, team, user } => (
                M::POST,
                format!("{}/teams/{}/substitutes", t.path(), seg(team)),
                Some(json!({ "user": user })),
            ),
            TournamentCall::LeaveTeam { t, team } => (
                M::POST,
                format!("{}/teams/{}/leave", t.path(), seg(team)),
                None,
            ),
            TournamentCall::Swap { t, team, body } => (
                M::POST,
                format!("{}/teams/{}/swap", t.path(), seg(team)),
                Some(body.clone()),
            ),
            TournamentCall::Referees(t, referees) => (
                M::PUT,
                format!("{}/referees", t.path()),
                Some(json!({ "referees": referees })),
            ),
            TournamentCall::Step(t, to) => (
                M::POST,
                format!("{}/state", t.path()),
                Some(json!({ "to": to })),
            ),
            TournamentCall::RunAgain(t, at) => (
                M::POST,
                format!("{}/clone", t.path()),
                Some(json!({ "starts_at": at })),
            ),
            TournamentCall::Approve(t, e) => (
                M::POST,
                format!("{}/participants/{}/approve", t.path(), seg(e)),
                None,
            ),
            TournamentCall::Reject(t, e) => (
                M::POST,
                format!("{}/participants/{}/reject", t.path(), seg(e)),
                Some(json!({})),
            ),
            TournamentCall::Disqualify { t, entry, reason } => (
                M::POST,
                format!("{}/participants/{}/disqualify", t.path(), seg(entry)),
                Some(json!({ "reason": reason })),
            ),
            TournamentCall::Ready(t, m) => (
                M::POST,
                format!("{}/matches/{}/ready", t.path(), seg(m)),
                None,
            ),
            TournamentCall::Report { t, m, body } => (
                M::POST,
                format!("{}/matches/{}/report", t.path(), seg(m)),
                Some(body.clone()),
            ),
            TournamentCall::Resolve { t, m, body } => (
                M::POST,
                format!("{}/matches/{}/resolve", t.path(), seg(m)),
                Some(body.clone()),
            ),
            TournamentCall::Stream { t, m, url } => (
                M::POST,
                format!("{}/matches/{}/stream", t.path(), seg(m)),
                Some(json!({ "url": url })),
            ),
            TournamentCall::Veto { t, m, map } => (
                M::POST,
                format!("{}/matches/{}/veto", t.path(), seg(m)),
                Some(json!({ "map": map })),
            ),
            TournamentCall::Schedule { t, m, at } => (
                M::POST,
                format!("{}/matches/{}/schedule", t.path(), seg(m)),
                Some(json!({ "at": at })),
            ),
            TournamentCall::OpenCommentary(t) => {
                (M::POST, format!("{}/commentary/open", t.path()), None)
            }
            TournamentCall::Seeds(t, order) => (
                M::PUT,
                format!("{}/seeds", t.path()),
                Some(json!({ "order": order })),
            ),
            TournamentCall::CommentaryMatch(t, m) => (
                M::POST,
                format!("{}/commentary/match", t.path()),
                Some(json!({ "match": m })),
            ),
            TournamentCall::Profile { user, after } => (
                M::GET,
                format!(
                    "/users/{}/tournaments{}",
                    seg(user),
                    q(&[("after", after.clone())])
                ),
                None,
            ),
            TournamentCall::Discover {
                game,
                region,
                status,
                after,
            } => (
                M::GET,
                format!(
                    "/discover/tournaments{}",
                    q(&[
                        ("game", game.clone()),
                        ("region", region.clone()),
                        ("status", status.clone()),
                        ("after", after.clone())
                    ])
                ),
                None,
            ),
            TournamentCall::DiscoverSummary => {
                (M::GET, "/discover/tournaments/summary".to_owned(), None)
            }
            TournamentCall::Public(id) => {
                (M::GET, format!("/discover/tournaments/{}", seg(id)), None)
            }
            TournamentCall::Games { query, limit } => (
                M::GET,
                format!(
                    "/games/search{}",
                    q(&[("q", Some(query.clone())), ("limit", n(*limit))])
                ),
                None,
            ),
        }
    }
}

impl Api {
    /// One tournament call; the answer as JSON
    pub async fn tournament(&self, call: &TournamentCall) -> Result<Value> {
        let (method, path, body) = call.parts();
        self.request(method, &path, body, &crate::api::Extra::default())
            .await
    }

    /// `GET /servers/:id/tournaments/:t/calendar.ics`: the calendar file
    pub async fn tournament_calendar(&self, t: &TournamentRef) -> Result<Vec<u8>> {
        let path = format!("{}/calendar.ics", t.path());
        self.send_raw(
            reqwest::Method::GET,
            &path,
            None,
            &crate::api::Extra::default(),
        )
        .await
    }
}

/// A badge application step with no fields
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeStep {
    Submit,
    Withdraw,
    VerifyOwnership,
}

impl Api {
    /// One event change; the answer (often the whole event) as JSON
    pub async fn event_action(
        &self,
        server: &str,
        event: &str,
        action: &EventAction,
    ) -> Result<Value> {
        let (method, path, body) = action.parts(server, event);
        self.request(method, &path, body, &Default::default()).await
    }

    /// `GET …/attendees?answer=&limit=25[&after=]` (an audit reason when a
    /// moderator reads it)
    pub async fn event_attendees(
        &self,
        server: &str,
        event: &str,
        answer: &str,
        after: Option<&str>,
        reason: Option<String>,
    ) -> Result<Value> {
        let mut path = format!(
            "/servers/{}/events/{}/attendees?answer={answer}&limit=25",
            seg(server),
            seg(event)
        );
        if let Some(a) = after {
            path.push_str(&format!("&after={}", seg(a)));
        }
        let extra = crate::api::Extra {
            audit_reason: reason,
            ..Default::default()
        };
        self.request(reqwest::Method::GET, &path, None, &extra)
            .await
    }

    /// `GET /servers/:id/events/:event/stats`
    pub async fn event_stats(&self, server: &str, event: &str) -> Result<Value> {
        self.get(&format!(
            "/servers/{}/events/{}/stats",
            seg(server),
            seg(event)
        ))
        .await
    }

    /// `GET /servers/:id/events/:event/invitations`
    pub async fn event_invitations(&self, server: &str, event: &str) -> Result<Value> {
        self.get(&format!(
            "/servers/{}/events/{}/invitations",
            seg(server),
            seg(event)
        ))
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_paths_are_the_webs() {
        let (m, p, b) = AuthRequest::Verify {
            token: "a/b".into(),
            password: None,
        }
        .parts();
        assert_eq!(
            (m, p.as_str()),
            (reqwest::Method::POST, "/auth/account/verify/a%2Fb")
        );
        assert_eq!(b, Some(json!({})));
        let (m, _, b) = AuthRequest::ResetPassword {
            token: "t".into(),
            password: "p".into(),
        }
        .parts();
        assert_eq!(m, reqwest::Method::PATCH);
        assert_eq!(b.unwrap()["token"], "t");
        let (_, _, b) = AuthRequest::CreateAccount {
            email: "e".into(),
            password: "p".into(),
            invite: None,
        }
        .parts();
        assert!(b.unwrap().get("invite").is_none());
        let (m, p, _) = AuthRequest::InviteInfo { code: "abc".into() }.parts();
        assert_eq!((m, p.as_str()), (reqwest::Method::GET, "/invites/abc"));
        assert_eq!(
            SearchIn::Server("s".into()).path(),
            "/servers/s/messages/search"
        );
        assert_eq!(StickerOwner::of_server("").path(), "/users/@me/stickers");
        assert_eq!(StickerOwner::of_server("x").path(), "/servers/x/stickers");
        let t = TournamentRef::new("s", "t");
        let (m, p, b) = TournamentCall::Stream {
            t: t.clone(),
            m: "m".into(),
            url: None,
        }
        .parts();
        assert_eq!(
            (m, p.as_str(), b),
            (
                reqwest::Method::POST,
                "/servers/s/tournaments/t/matches/m/stream",
                Some(json!({ "url": null }))
            )
        );
        let (_, p, _) = TournamentCall::List {
            server: "s".into(),
            status: Some("Running".into()),
            before: None,
            limit: Some(50),
        }
        .parts();
        assert_eq!(p, "/servers/s/tournaments?status=Running&limit=50");
        let (_, p, _) = TournamentCall::Participants {
            t,
            status: None,
            after: Some("a b".into()),
            limit: 100,
        }
        .parts();
        assert_eq!(
            p,
            "/servers/s/tournaments/t/participants?after=a%20b&limit=100"
        );
        let t = TournamentRef::new("s", "t");
        let (m, p, b) = TournamentCall::Seeds(t.clone(), vec!["e1".into(), "e2".into()]).parts();
        assert_eq!(
            (m, p.as_str(), b),
            (
                reqwest::Method::PUT,
                "/servers/s/tournaments/t/seeds",
                Some(json!({ "order": ["e1", "e2"] }))
            )
        );
        let (m, p, b) = TournamentCall::CommentaryMatch(t, "m".into()).parts();
        assert_eq!(
            (m, p.as_str(), b),
            (
                reqwest::Method::POST,
                "/servers/s/tournaments/t/commentary/match",
                Some(json!({ "match": "m" }))
            )
        );
        let (m, p, _) = TournamentCall::Profile {
            user: "u".into(),
            after: None,
        }
        .parts();
        assert_eq!(
            (m, p.as_str()),
            (reqwest::Method::GET, "/users/u/tournaments")
        );
        let (m, p, _) = StageAction::LowerHand("@me".into()).parts("c");
        assert_eq!(
            (m, p.as_str()),
            (reqwest::Method::DELETE, "/channels/c/stage/hands/@me")
        );
    }
}
