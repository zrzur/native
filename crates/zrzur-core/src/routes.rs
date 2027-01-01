//! Typed routes, one method per server operation, named and grouped after the
//! backend's route modules (`crates/delta/src/routes/*`). Request and answer
//! types are the backend's own (`zrzur_types::models`).
//!
//! Routes are added as screens need them; every one here is exercised by
//! `tests/stack.rs` against a real local server.

use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use zrzur_types::models as v0;
pub use zrzur_types::permissions::{DataPermissionsValue, Override};

use crate::api::{Api, Extra, Result, query, seg, to_json};

/// `GET /`: what this instance offers and where its services live.
///
/// Read leniently (only what the client needs is typed; the rest stays in
/// `raw`) so a newer server never breaks start-up.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct InstanceConfig {
    #[serde(default)]
    pub zrzur: Option<String>,
    #[serde(default)]
    pub revolt: Option<String>,
    #[serde(default)]
    pub ws: String,
    #[serde(default)]
    pub app: String,
    #[serde(default)]
    pub vapid: String,
    #[serde(default)]
    pub features: Value,
    #[serde(flatten)]
    pub raw: serde_json::Map<String, Value>,
}

impl InstanceConfig {
    pub fn version(&self) -> &str {
        self.zrzur
            .as_deref()
            .or(self.revolt.as_deref())
            .unwrap_or("?")
    }

    fn feature_url(&self, name: &str) -> Option<String> {
        let f = self.features.get(name)?;
        if f.get("enabled").and_then(Value::as_bool) == Some(false) {
            return None;
        }
        // (secfix) the session token goes to the file server: https only
        // (plain http only on this machine, for local development)
        f.get("url")
            .and_then(Value::as_str)
            .map(|s| s.trim_end_matches('/').to_owned())
            .filter(|u| crate::net_policy::api_url_allowed(u))
    }

    /// File server (autumn).
    pub fn files_url(&self) -> Option<String> {
        self.feature_url("autumn")
    }

    /// Media proxy (january).
    pub fn proxy_url(&self) -> Option<String> {
        self.feature_url("january")
    }

    /// A feature switch such as `e2ee`, `polls`, `teams`: true when the server
    /// lists it as enabled (either `true` or `{ "enabled": true }`).
    pub fn feature(&self, name: &str) -> bool {
        match self.features.get(name) {
            Some(Value::Bool(b)) => *b,
            Some(v) => v.get("enabled").and_then(Value::as_bool).unwrap_or(false),
            None => false,
        }
    }

    pub fn captcha_key(&self) -> Option<String> {
        let c = self.features.get("captcha")?;
        if c.get("enabled").and_then(Value::as_bool) != Some(true) {
            return None;
        }
        c.get("key").and_then(Value::as_str).map(str::to_owned)
    }

    /// A page of the web app of this server (`/login/create`), from its own
    /// `app` address. `None` when it names none the app may open.
    pub fn app_page(&self, path: &str) -> Option<String> {
        let app = self.app.trim().trim_end_matches('/');
        crate::net_policy::api_url_allowed(app).then(|| format!("{app}{path}"))
    }

    /// A page the people who run this server wrote (`features.legal_links`):
    /// `terms_of_service`, `privacy_policy`, `guidelines`, `contact`, …
    pub fn legal_link(&self, name: &str) -> Option<String> {
        let link = self
            .features
            .get("legal_links")?
            .get(name)?
            .as_str()?
            .trim();
        crate::net_policy::api_url_allowed(link).then(|| link.to_owned())
    }

    pub fn voice_nodes(&self) -> Vec<VoiceNode> {
        self.features
            .get("livekit")
            .and_then(|l| l.get("nodes"))
            .and_then(|n| serde_json::from_value(n.clone()).ok())
            .unwrap_or_default()
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct VoiceNode {
    pub name: String,
    #[serde(default)]
    pub lat: f64,
    #[serde(default)]
    pub lon: f64,
    pub public_url: String,
}

/// The ack body is empty; this keeps `Option<&T>` callers typed.
#[derive(Serialize)]
struct Empty {}

/// Answer of [`Api::query_members`] (the backend's type is route-local).
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct MemberQuery {
    #[serde(default)]
    pub members: Vec<v0::Member>,
    #[serde(default)]
    pub users: Vec<v0::User>,
}

/// `X-MFA-Ticket` for sensitive account routes.
fn with_ticket(ticket: &str) -> Extra {
    Extra {
        mfa_ticket: Some(ticket.into()),
        ..Default::default()
    }
}

impl Api {
    // ---------------------------------------------------------------- root

    pub async fn config(&self) -> Result<InstanceConfig> {
        self.get("/").await
    }

    // ---------------------------------------------------------------- auth

    pub async fn login(&self, data: &v0::DataLogin) -> Result<v0::ResponseLogin> {
        self.post("/auth/session/login", data).await
    }

    pub async fn logout(&self) -> Result<()> {
        self.send_empty(Method::POST, "/auth/session/logout", None)
            .await
    }

    pub async fn sessions(&self) -> Result<Vec<v0::SessionInfo>> {
        self.get("/auth/session/all").await
    }

    pub async fn revoke_session(&self, id: &str) -> Result<()> {
        self.delete(&format!("/auth/session/{}", seg(id))).await
    }

    pub async fn revoke_all_sessions(&self, revoke_self: bool) -> Result<()> {
        self.delete(&format!("/auth/session/all?revoke_self={revoke_self}"))
            .await
    }

    pub async fn rename_session(&self, id: &str, name: &str) -> Result<v0::SessionInfo> {
        self.patch(
            &format!("/auth/session/{}", seg(id)),
            &json!({ "friendly_name": name }),
        )
        .await
    }

    pub async fn create_account(&self, data: &v0::DataCreateAccount) -> Result<()> {
        self.send_empty(Method::POST, "/auth/account/create", Some(to_json(data)?))
            .await
    }

    pub async fn resend_verification(&self, data: &v0::DataResendVerification) -> Result<()> {
        self.send_empty(Method::POST, "/auth/account/reverify", Some(to_json(data)?))
            .await
    }

    pub async fn verify_email(&self, code: &str) -> Result<v0::ResponseVerify> {
        self.post(&format!("/auth/account/verify/{}", seg(code)), &Empty {})
            .await
    }

    pub async fn send_password_reset(&self, data: &v0::DataSendPasswordReset) -> Result<()> {
        self.send_empty(
            Method::POST,
            "/auth/account/reset_password",
            Some(to_json(data)?),
        )
        .await
    }

    pub async fn password_reset(&self, data: &v0::DataPasswordReset) -> Result<()> {
        self.send_empty(
            Method::PATCH,
            "/auth/account/reset_password",
            Some(to_json(data)?),
        )
        .await
    }

    /// Declares the year and month of birth (`YYYY-MM`); the server refuses
    /// most routes with `AgeNotDeclared` until this is done.
    pub async fn declare_age(&self, data: &v0::DataChangeAge) -> Result<()> {
        self.send_empty(Method::PATCH, "/auth/account/age", Some(to_json(data)?))
            .await
    }

    pub async fn account(&self) -> Result<Value> {
        self.get("/auth/account/").await
    }

    /// `PUT /auth/mfa/ticket`: proves the person for sensitive actions.
    pub async fn mfa_ticket(&self, response: &v0::MFAResponse) -> Result<v0::MFATicket> {
        self.put("/auth/mfa/ticket", response).await
    }

    pub async fn change_password(&self, data: &v0::DataChangePassword, ticket: &str) -> Result<()> {
        let extra = Extra {
            mfa_ticket: Some(ticket.into()),
            ..Default::default()
        };
        self.send_raw(
            Method::PATCH,
            "/auth/account/change/password",
            Some(to_json(data)?),
            &extra,
        )
        .await
        .map(|_| ())
    }

    pub async fn change_email(&self, data: &v0::DataChangeEmail, ticket: &str) -> Result<()> {
        let extra = Extra {
            mfa_ticket: Some(ticket.into()),
            ..Default::default()
        };
        self.send_raw(
            Method::PATCH,
            "/auth/account/change/email",
            Some(to_json(data)?),
            &extra,
        )
        .await
        .map(|_| ())
    }

    /// `POST /auth/account/disable`: disables the account (signs out everywhere).
    pub async fn disable_account(&self, ticket: &str) -> Result<()> {
        self.send_raw(
            Method::POST,
            "/auth/account/disable",
            None,
            &with_ticket(ticket),
        )
        .await
        .map(|_| ())
    }

    /// `POST /auth/account/delete`: starts deletion; the server mails a
    /// confirmation link whose token goes to [`Api::confirm_account_deletion`].
    pub async fn delete_account(&self, ticket: &str) -> Result<()> {
        self.send_raw(
            Method::POST,
            "/auth/account/delete",
            None,
            &with_ticket(ticket),
        )
        .await
        .map(|_| ())
    }

    /// `PUT /auth/account/delete` with the token from the confirmation mail.
    pub async fn confirm_account_deletion(&self, token: &str) -> Result<()> {
        let data = v0::DataAccountDeletion {
            token: token.into(),
        };
        self.send_empty(Method::PUT, "/auth/account/delete", Some(to_json(&data)?))
            .await
    }

    // ----------------------------------------------------------------- mfa

    /// `GET /auth/mfa/`: which second factors are on.
    pub async fn mfa_status(&self) -> Result<v0::MultiFactorStatus> {
        self.get("/auth/mfa/").await
    }

    /// `GET /auth/mfa/methods`: what [`Api::mfa_ticket`] accepts for this account.
    pub async fn mfa_methods(&self) -> Result<Vec<v0::MFAMethod>> {
        self.get("/auth/mfa/methods").await
    }

    /// `PATCH /auth/mfa/recovery`: new recovery codes, shown once. (The
    /// server stores them hashed; `POST /auth/mfa/recovery` always fails.)
    pub async fn generate_recovery_codes(&self, ticket: &str) -> Result<Vec<String>> {
        self.request(
            Method::PATCH,
            "/auth/mfa/recovery",
            None,
            &with_ticket(ticket),
        )
        .await
    }

    /// `POST /auth/mfa/totp`: a new authenticator secret (not yet active).
    pub async fn totp_generate_secret(&self, ticket: &str) -> Result<v0::ResponseTotpSecret> {
        self.request(Method::POST, "/auth/mfa/totp", None, &with_ticket(ticket))
            .await
    }

    /// `PUT /auth/mfa/totp` with `{ totp_code }`: turns the secret on.
    pub async fn totp_enable(&self, code: &str) -> Result<()> {
        let data = v0::MFAResponse::Totp {
            totp_code: code.into(),
        };
        self.send_empty(Method::PUT, "/auth/mfa/totp", Some(to_json(&data)?))
            .await
    }

    /// `DELETE /auth/mfa/totp`.
    pub async fn totp_disable(&self, ticket: &str) -> Result<()> {
        self.send_raw(Method::DELETE, "/auth/mfa/totp", None, &with_ticket(ticket))
            .await
            .map(|_| ())
    }

    pub async fn onboard_hello(&self) -> Result<Value> {
        self.get("/onboard/hello").await
    }

    pub async fn onboard_complete(&self, username: &str) -> Result<v0::User> {
        self.post("/onboard/complete", &json!({ "username": username }))
            .await
    }

    // --------------------------------------------------------------- users

    pub async fn me(&self) -> Result<v0::User> {
        self.get("/users/@me").await
    }

    pub async fn user(&self, id: &str) -> Result<v0::User> {
        self.get(&format!("/users/{}", seg(id))).await
    }

    pub async fn profile(&self, id: &str) -> Result<v0::UserProfile> {
        self.get(&format!("/users/{}/profile", seg(id))).await
    }

    pub async fn edit_me(&self, data: &v0::DataEditUser) -> Result<v0::User> {
        self.patch("/users/@me", data).await
    }

    /// `PATCH /users/@me/username`: needs the current password.
    pub async fn change_username(&self, username: &str, password: &str) -> Result<v0::User> {
        self.patch(
            "/users/@me/username",
            &json!({ "username": username, "password": password }),
        )
        .await
    }

    pub async fn mutual(&self, id: &str) -> Result<v0::MutualResponse> {
        self.get(&format!("/users/{}/mutual", seg(id))).await
    }

    pub async fn dms(&self) -> Result<Vec<v0::Channel>> {
        self.get("/users/dms").await
    }

    pub async fn open_dm(&self, user: &str) -> Result<v0::Channel> {
        self.get(&format!("/users/{}/dm", seg(user))).await
    }

    pub async fn send_friend_request(&self, username: &str) -> Result<v0::User> {
        self.post("/users/friend", &json!({ "username": username }))
            .await
    }

    pub async fn accept_friend(&self, user: &str) -> Result<v0::User> {
        self.put(&format!("/users/{}/friend", seg(user)), &Empty {})
            .await
    }

    pub async fn remove_friend(&self, user: &str) -> Result<v0::User> {
        self.request(
            Method::DELETE,
            &format!("/users/{}/friend", seg(user)),
            None,
            &Extra::default(),
        )
        .await
    }

    pub async fn block(&self, user: &str) -> Result<v0::User> {
        self.put(&format!("/users/{}/block", seg(user)), &Empty {})
            .await
    }

    pub async fn unblock(&self, user: &str) -> Result<v0::User> {
        self.request(
            Method::DELETE,
            &format!("/users/{}/block", seg(user)),
            None,
            &Extra::default(),
        )
        .await
    }

    /// Default avatar picture for a user without one.
    pub fn default_avatar_url(&self, user: &str) -> String {
        self.url(&format!("/users/{}/default_avatar", seg(user)))
    }

    // ---------------------------------------------------------------- sync

    pub async fn fetch_settings(&self, keys: &[&str]) -> Result<v0::UserSettings> {
        self.post("/sync/settings/fetch", &json!({ "keys": keys }))
            .await
    }

    /// Stores synced settings; values are JSON strings, as the web stores them.
    pub async fn set_settings(
        &self,
        values: &serde_json::Map<String, Value>,
        timestamp: Option<i64>,
    ) -> Result<()> {
        let path = match timestamp {
            Some(t) => format!("/sync/settings/set?timestamp={t}"),
            None => "/sync/settings/set".into(),
        };
        self.send_empty(Method::POST, &path, Some(Value::Object(values.clone())))
            .await
    }

    pub async fn unreads(&self) -> Result<Vec<v0::ChannelUnread>> {
        self.get("/sync/unreads").await
    }

    // ------------------------------------------------------------ channels

    pub async fn channel(&self, id: &str) -> Result<v0::Channel> {
        self.get(&format!("/channels/{}", seg(id))).await
    }

    pub async fn edit_channel(&self, id: &str, data: &v0::DataEditChannel) -> Result<v0::Channel> {
        self.patch(&format!("/channels/{}", seg(id)), data).await
    }

    /// Deletes a server channel, closes a DM or leaves a group.
    pub async fn delete_channel(&self, id: &str, leave_silently: bool) -> Result<()> {
        self.delete(&format!(
            "/channels/{}?leave_silently={leave_silently}",
            seg(id)
        ))
        .await
    }

    /// `POST /channels/:id/accept_request`: accepts a message request (web
    /// `Channel.acceptRequest`); the conversation joins the other ones.
    pub async fn accept_request(&self, channel: &str) -> Result<()> {
        self.send_empty(
            Method::POST,
            &format!("/channels/{}/accept_request", seg(channel)),
            None,
        )
        .await
    }

    pub async fn ack(&self, channel: &str, message: &str) -> Result<()> {
        self.send_empty(
            Method::PUT,
            &format!("/channels/{}/ack/{}", seg(channel), seg(message)),
            None,
        )
        .await
    }

    pub async fn group_members(&self, channel: &str) -> Result<Vec<v0::User>> {
        self.get(&format!("/channels/{}/members", seg(channel)))
            .await
    }

    pub async fn create_group(&self, data: &v0::DataCreateGroup) -> Result<v0::Channel> {
        self.post("/channels/create", data).await
    }

    pub async fn typing(&self, channel: &str) -> Result<()> {
        self.send_empty(
            Method::POST,
            &format!("/channels/{}/typing", seg(channel)),
            None,
        )
        .await
    }

    pub async fn create_invite(&self, channel: &str) -> Result<v0::Invite> {
        self.post(&format!("/channels/{}/invites", seg(channel)), &Empty {})
            .await
    }

    /// `PUT /channels/{c}/permissions/{role}`: a role's override in a server channel.
    pub async fn set_channel_role_permissions(
        &self,
        channel: &str,
        role: &str,
        permissions: Override,
    ) -> Result<v0::Channel> {
        let data = v0::DataSetRolePermissions { permissions };
        self.put(
            &format!("/channels/{}/permissions/{}", seg(channel), seg(role)),
            &data,
        )
        .await
    }

    /// `PUT /channels/{c}/permissions/default`: `Field` (allow/deny) for a
    /// server channel, `Value` for a group.
    pub async fn set_channel_default_permissions(
        &self,
        channel: &str,
        data: &v0::DataDefaultChannelPermissions,
    ) -> Result<v0::Channel> {
        self.put(
            &format!("/channels/{}/permissions/default", seg(channel)),
            data,
        )
        .await
    }

    /// `PUT /channels/{c}/permissions/members/{user}`: one member's override.
    pub async fn set_channel_member_permissions(
        &self,
        channel: &str,
        user: &str,
        permissions: Override,
    ) -> Result<v0::Channel> {
        let data = v0::DataSetRolePermissions { permissions };
        self.put(
            &format!(
                "/channels/{}/permissions/members/{}",
                seg(channel),
                seg(user)
            ),
            &data,
        )
        .await
    }

    /// `POST /channels/{c}/permissions/sync`: copy the category's permissions.
    pub async fn sync_channel_permissions(&self, channel: &str) -> Result<v0::Channel> {
        self.post(
            &format!("/channels/{}/permissions/sync", seg(channel)),
            &Empty {},
        )
        .await
    }

    // ------------------------------------------------------------ webhooks

    pub async fn channel_webhooks(&self, channel: &str) -> Result<Vec<v0::Webhook>> {
        self.get(&format!("/channels/{}/webhooks", seg(channel)))
            .await
    }

    pub async fn create_webhook(
        &self,
        channel: &str,
        data: &v0::CreateWebhookBody,
    ) -> Result<v0::Webhook> {
        self.post(&format!("/channels/{}/webhooks", seg(channel)), data)
            .await
    }

    /// Webhooks of every channel of the server you may manage (no tokens).
    pub async fn server_webhooks(&self, server: &str) -> Result<Vec<v0::Webhook>> {
        self.get(&format!("/servers/{}/webhooks", seg(server)))
            .await
    }

    pub async fn webhook(&self, id: &str) -> Result<v0::Webhook> {
        self.get(&format!("/webhooks/{}", seg(id))).await
    }

    pub async fn edit_webhook(&self, id: &str, data: &v0::DataEditWebhook) -> Result<v0::Webhook> {
        self.patch(&format!("/webhooks/{}", seg(id)), data).await
    }

    pub async fn delete_webhook(&self, id: &str) -> Result<()> {
        self.delete(&format!("/webhooks/{}", seg(id))).await
    }

    // ------------------------------------------------------------ messages

    /// Pinned messages of a channel: the search route with `pinned: true`
    /// (the backend has no separate list route).
    pub async fn pinned_messages(
        &self,
        channel: &str,
        include_users: bool,
    ) -> Result<v0::BulkMessageResponse> {
        self.post(
            &format!("/channels/{}/search", seg(channel)),
            &json!({ "pinned": true, "limit": 100, "include_users": include_users }),
        )
        .await
    }

    /// `DELETE /channels/{c}/messages/{m}/reactions`: removes every reaction.
    pub async fn clear_reactions(&self, channel: &str, id: &str) -> Result<()> {
        self.delete(&format!(
            "/channels/{}/messages/{}/reactions",
            seg(channel),
            seg(id)
        ))
        .await
    }

    pub async fn messages(
        &self,
        channel: &str,
        opts: &v0::OptionsQueryMessages,
    ) -> Result<v0::BulkMessageResponse> {
        self.get(&format!(
            "/channels/{}/messages{}",
            seg(channel),
            query(opts)
        ))
        .await
    }

    pub async fn message(&self, channel: &str, id: &str) -> Result<v0::Message> {
        self.get(&format!("/channels/{}/messages/{}", seg(channel), seg(id)))
            .await
    }

    /// Sends a message. `idempotency_key` makes a retried send arrive once.
    /// Sends a message. The body's `nonce` already makes a retry safe; an
    /// `idempotency_key` equal to it is refused by the server (it takes the
    /// header first, then sees the nonce as a duplicate), so the web and
    /// this client send the nonce only.
    pub async fn send_message(
        &self,
        channel: &str,
        data: &v0::DataMessageSend,
        idempotency_key: Option<&str>,
    ) -> Result<v0::Message> {
        let body = to_json(data)?;
        crate::known_encrypted::check(channel, &body)?;
        let extra = Extra {
            idempotency_key: idempotency_key.map(Into::into),
            ..Default::default()
        };
        self.request(
            Method::POST,
            &format!("/channels/{}/messages", seg(channel)),
            Some(body),
            &extra,
        )
        .await
    }

    pub async fn edit_message(
        &self,
        channel: &str,
        id: &str,
        data: &v0::DataEditMessage,
    ) -> Result<v0::Message> {
        crate::known_encrypted::check(channel, &to_json(data)?)?;
        self.patch(
            &format!("/channels/{}/messages/{}", seg(channel), seg(id)),
            data,
        )
        .await
    }

    pub async fn delete_message(&self, channel: &str, id: &str) -> Result<()> {
        self.delete(&format!("/channels/{}/messages/{}", seg(channel), seg(id)))
            .await
    }

    pub async fn bulk_delete(&self, channel: &str, ids: &[String]) -> Result<()> {
        self.send_empty(
            Method::DELETE,
            &format!("/channels/{}/messages/bulk", seg(channel)),
            Some(json!({ "ids": ids })),
        )
        .await
    }

    pub async fn search(
        &self,
        channel: &str,
        data: &v0::DataMessageSearch,
    ) -> Result<v0::BulkMessageResponse> {
        self.post(&format!("/channels/{}/search", seg(channel)), data)
            .await
    }

    pub async fn react(&self, channel: &str, id: &str, emoji: &str) -> Result<()> {
        self.send_empty(
            Method::PUT,
            &format!(
                "/channels/{}/messages/{}/reactions/{}",
                seg(channel),
                seg(id),
                seg(emoji)
            ),
            None,
        )
        .await
    }

    pub async fn unreact(&self, channel: &str, id: &str, emoji: &str) -> Result<()> {
        self.delete(&format!(
            "/channels/{}/messages/{}/reactions/{}",
            seg(channel),
            seg(id),
            seg(emoji)
        ))
        .await
    }

    pub async fn pin(&self, channel: &str, id: &str) -> Result<()> {
        self.send_empty(
            Method::POST,
            &format!("/channels/{}/messages/{}/pin", seg(channel), seg(id)),
            None,
        )
        .await
    }

    pub async fn unpin(&self, channel: &str, id: &str) -> Result<()> {
        self.delete(&format!(
            "/channels/{}/messages/{}/pin",
            seg(channel),
            seg(id)
        ))
        .await
    }

    // --------------------------------------------------------------- voice

    pub async fn join_call(
        &self,
        channel: &str,
        data: &v0::DataJoinCall,
    ) -> Result<v0::CreateVoiceUserResponse> {
        self.post(&format!("/channels/{}/join_call", seg(channel)), data)
            .await
    }

    // ------------------------------------------------------------- servers

    pub async fn server(&self, id: &str) -> Result<v0::FetchServerResponse> {
        self.get(&format!("/servers/{}?include_channels=true", seg(id)))
            .await
    }

    pub async fn create_server(
        &self,
        data: &v0::DataCreateServer,
    ) -> Result<v0::CreateServerLegacyResponse> {
        self.post("/servers/create", data).await
    }

    pub async fn edit_server(&self, id: &str, data: &v0::DataEditServer) -> Result<v0::Server> {
        self.patch(&format!("/servers/{}", seg(id)), data).await
    }

    pub async fn leave_server(&self, id: &str, leave_silently: bool) -> Result<()> {
        self.delete(&format!(
            "/servers/{}?leave_silently={leave_silently}",
            seg(id)
        ))
        .await
    }

    /// Deletes a server the person owns: needs a fresh MFA ticket.
    pub async fn delete_server(&self, id: &str, ticket: &str) -> Result<()> {
        let extra = Extra {
            mfa_ticket: Some(ticket.into()),
            ..Default::default()
        };
        self.send_raw(
            Method::DELETE,
            &format!("/servers/{}", seg(id)),
            None,
            &extra,
        )
        .await
        .map(|_| ())
    }

    pub async fn ack_server(&self, id: &str) -> Result<()> {
        self.send_empty(Method::PUT, &format!("/servers/{}/ack", seg(id)), None)
            .await
    }

    pub async fn create_channel(
        &self,
        server: &str,
        data: &v0::DataCreateServerChannel,
    ) -> Result<v0::Channel> {
        self.post(&format!("/servers/{}/channels", seg(server)), data)
            .await
    }

    pub async fn members(
        &self,
        server: &str,
        exclude_offline: bool,
    ) -> Result<v0::AllMemberResponse> {
        self.get(&format!(
            "/servers/{}/members?exclude_offline={exclude_offline}",
            seg(server)
        ))
        .await
    }

    /// `GET /servers/{s}/members?limit=&after=&exclude_offline=`: one page
    /// of members by user id; `next` is the next page's `after`.
    pub async fn members_page_of(
        &self,
        server: &str,
        limit: u32,
        after: Option<&str>,
        exclude_offline: bool,
    ) -> Result<v0::AllMemberResponse> {
        let mut path = format!("/servers/{}/members?limit={limit}", seg(server));
        if let Some(a) = after {
            path.push_str(&format!("&after={}", seg(a)));
        }
        if exclude_offline {
            path.push_str("&exclude_offline=true");
        }
        self.get(&path).await
    }

    pub async fn member(&self, server: &str, user: &str) -> Result<v0::Member> {
        self.get(&format!("/servers/{}/members/{}", seg(server), seg(user)))
            .await
    }

    pub async fn edit_member(
        &self,
        server: &str,
        user: &str,
        data: &v0::DataMemberEdit,
    ) -> Result<v0::Member> {
        self.patch(
            &format!("/servers/{}/members/{}", seg(server), seg(user)),
            data,
        )
        .await
    }

    pub async fn kick(&self, server: &str, user: &str) -> Result<()> {
        self.delete(&format!("/servers/{}/members/{}", seg(server), seg(user)))
            .await
    }

    pub async fn ban(&self, server: &str, user: &str, data: &v0::DataBanCreate) -> Result<Value> {
        self.put(
            &format!("/servers/{}/bans/{}", seg(server), seg(user)),
            data,
        )
        .await
    }

    pub async fn unban(&self, server: &str, user: &str) -> Result<()> {
        self.delete(&format!("/servers/{}/bans/{}", seg(server), seg(user)))
            .await
    }

    pub async fn create_role(
        &self,
        server: &str,
        data: &v0::DataCreateRole,
    ) -> Result<v0::NewRoleResponse> {
        self.post(&format!("/servers/{}/roles", seg(server)), data)
            .await
    }

    pub async fn role(&self, server: &str, role: &str) -> Result<v0::Role> {
        self.get(&format!("/servers/{}/roles/{}", seg(server), seg(role)))
            .await
    }

    pub async fn edit_role(
        &self,
        server: &str,
        role: &str,
        data: &v0::DataEditRole,
    ) -> Result<v0::Role> {
        self.patch(
            &format!("/servers/{}/roles/{}", seg(server), seg(role)),
            data,
        )
        .await
    }

    pub async fn delete_role(&self, server: &str, role: &str) -> Result<()> {
        self.delete(&format!("/servers/{}/roles/{}", seg(server), seg(role)))
            .await
    }

    /// `PATCH /servers/{s}/roles/ranks`: every role id, highest first.
    pub async fn edit_role_ranks(&self, server: &str, ranks: &[String]) -> Result<v0::Server> {
        let data = v0::DataEditRoleRanks {
            ranks: ranks.to_vec(),
        };
        self.patch(&format!("/servers/{}/roles/ranks", seg(server)), &data)
            .await
    }

    /// `PUT /servers/{s}/permissions/{role}` with `{ permissions: { a, d } }`.
    pub async fn set_role_permissions(
        &self,
        server: &str,
        role: &str,
        permissions: Override,
    ) -> Result<v0::Server> {
        let data = v0::DataSetServerRolePermission { permissions };
        self.put(
            &format!("/servers/{}/permissions/{}", seg(server), seg(role)),
            &data,
        )
        .await
    }

    /// `PUT /servers/{s}/permissions/default` with `{ permissions: n }`.
    pub async fn set_default_permissions(
        &self,
        server: &str,
        permissions: u64,
    ) -> Result<v0::Server> {
        let data = DataPermissionsValue { permissions };
        self.put(
            &format!("/servers/{}/permissions/default", seg(server)),
            &data,
        )
        .await
    }

    pub async fn bans(&self, server: &str) -> Result<v0::BanListResult> {
        self.get(&format!("/servers/{}/bans", seg(server))).await
    }

    /// `GET /servers/{s}/members_experimental_query`: members whose name
    /// matches (at most 32 characters); the server marks it unstable.
    pub async fn query_members(&self, server: &str, text: &str) -> Result<MemberQuery> {
        let q = query(&[("query", text), ("experimental_api", "true")]);
        self.get(&format!(
            "/servers/{}/members_experimental_query{q}",
            seg(server)
        ))
        .await
    }

    pub async fn server_invites(&self, server: &str) -> Result<Vec<v0::Invite>> {
        self.get(&format!("/servers/{}/invites", seg(server))).await
    }

    pub async fn server_emojis(&self, server: &str) -> Result<Vec<v0::Emoji>> {
        self.get(&format!("/servers/{}/emojis", seg(server))).await
    }

    // ------------------------------------------------------------- invites

    pub async fn invite(&self, code: &str) -> Result<v0::InviteResponse> {
        self.get(&format!("/invites/{}", seg(code))).await
    }

    /// `GET /invites/:code` as the server says it: the card reads more of it
    /// (who is online, keywords, the server's tag) than the typed answer has.
    pub async fn invite_seen(&self, code: &str) -> Result<Value> {
        self.get(&format!("/invites/{}", seg(code))).await
    }

    pub async fn join_invite(&self, code: &str) -> Result<v0::InviteJoinResponse> {
        self.post(&format!("/invites/{}", seg(code)), &Empty {})
            .await
    }

    pub async fn delete_invite(&self, code: &str) -> Result<()> {
        self.delete(&format!("/invites/{}", seg(code))).await
    }

    // -------------------------------------------------------------- emojis

    pub async fn create_emoji(
        &self,
        file_id: &str,
        data: &v0::DataCreateEmoji,
    ) -> Result<v0::Emoji> {
        self.put(&format!("/custom/emoji/{}", seg(file_id)), data)
            .await
    }

    pub async fn delete_emoji(&self, id: &str) -> Result<()> {
        self.delete(&format!("/custom/emoji/{}", seg(id))).await
    }

    // ------------------------------------------------------- voice state

    /// How you are shown in the voice channel you are in (your own mute
    /// and deafen), `PATCH /channels/:id/voice_state`.
    pub async fn update_voice_state(
        &self,
        channel: &str,
        data: &v0::DataUpdateOwnVoiceState,
    ) -> Result<()> {
        self.send_empty(
            Method::PATCH,
            &format!("/channels/{}/voice_state", seg(channel)),
            Some(to_json(data)?),
        )
        .await
    }
}

// ------------------------------------------------------------------------
// Home, inbox, friends' spam folder, Discover and Teams (lane `home`).
// Routes the web calls by path (`client.api.raw`, `discoverRequest`); the
// answers are read leniently as JSON, as the web reads them.

/// Builds `?a=1&b=x` from pairs, leaving out empty values (the web's
/// `discoverRequest` and teams `query`).
pub fn query_pairs(pairs: &[(&str, Option<String>)]) -> String {
    let parts: Vec<String> = pairs
        .iter()
        .filter_map(|(k, v)| {
            v.as_ref()
                .filter(|v| !v.is_empty())
                .map(|v| format!("{}={}", seg(k), seg(v)))
        })
        .collect();
    if parts.is_empty() {
        String::new()
    } else {
        format!("?{}", parts.join("&"))
    }
}

impl Api {
    /// `GET /users/@me/mentions?limit=`: the last mentions (messages, users).
    pub async fn home_mentions(&self, limit: u32) -> Result<Value> {
        self.get(&format!("/users/@me/mentions?limit={limit}"))
            .await
    }

    /// `GET /users/@me/saved`: the private saved list, a page.
    pub async fn home_saved(
        &self,
        limit: u32,
        before: Option<i64>,
        query: Option<&str>,
    ) -> Result<Value> {
        let q = query_pairs(&[
            ("limit", Some(limit.to_string())),
            ("before", before.map(|b| b.to_string())),
            ("query", query.map(str::to_owned)),
        ]);
        self.get(&format!("/users/@me/saved{q}")).await
    }

    /// `DELETE /users/@me/saved/:message`
    pub async fn home_unsave(&self, message: &str) -> Result<()> {
        self.delete(&format!("/users/@me/saved/{}", seg(message)))
            .await
    }

    /// `GET /users/@me/reminders`: reminders with their messages and users.
    pub async fn home_reminders(&self) -> Result<Value> {
        self.get("/users/@me/reminders").await
    }

    /// `DELETE /users/@me/reminders/:id`
    pub async fn home_remove_reminder(&self, id: &str) -> Result<()> {
        self.delete(&format!("/users/@me/reminders/{}", seg(id)))
            .await
    }

    /// `GET /users/@me/friend_requests/spam`: ids of the friend requests in
    /// the Spam folder.
    pub async fn home_spam_friend_requests(&self) -> Result<Value> {
        self.get("/users/@me/friend_requests/spam").await
    }

    /// `GET /users/@me/events`: the events you answered, in a span.
    pub async fn home_my_events(&self, from: &str, to: &str, limit: u32) -> Result<Value> {
        let q = query_pairs(&[
            ("answer", Some("Any".into())),
            ("from", Some(from.into())),
            ("to", Some(to.into())),
            ("limit", Some(limit.to_string())),
        ]);
        self.get(&format!("/users/@me/events{q}")).await
    }

    /// `GET /users/:id/tournaments`: a person's tournament entries.
    pub async fn home_user_tournaments(&self, user: &str) -> Result<Value> {
        self.get(&format!("/users/{}/tournaments", seg(user))).await
    }

    /// `GET /discover/servers` or `/discover/bots` with the web's filters.
    pub async fn discover_list(
        &self,
        kind: &str,
        pairs: &[(&str, Option<String>)],
    ) -> Result<Value> {
        self.get(&format!("/discover/{}{}", seg(kind), query_pairs(pairs)))
            .await
    }

    /// `GET /discover/servers/:id` or `/discover/bots/:id`
    pub async fn discover_one(&self, kind: &str, id: &str) -> Result<Value> {
        self.get(&format!("/discover/{}/{}", seg(kind), seg(id)))
            .await
    }

    /// `GET /discover/promoted` (servers) or `/discover/promoted/bots`
    pub async fn discover_promoted(&self, bots: bool) -> Result<Value> {
        self.get(if bots {
            "/discover/promoted/bots"
        } else {
            "/discover/promoted"
        })
        .await
    }

    /// `POST /discover/:kind/:id/events` `{ kind: "view" | "click" }`
    pub async fn discover_event(&self, kind: &str, id: &str, action: &str) -> Result<()> {
        self.send_empty(
            Method::POST,
            &format!("/discover/{}/{}/events", seg(kind), seg(id)),
            Some(json!({ "kind": action })),
        )
        .await
    }

    /// `POST /invites/:server`: join a discoverable server by its id (an
    /// unstored invite); `{ type: "JoinRequest" }` when it takes requests.
    pub async fn discover_join(&self, server: &str) -> Result<Value> {
        self.request(
            Method::POST,
            &format!("/invites/{}", seg(server)),
            None,
            &Extra::default(),
        )
        .await
    }

    /// `GET /bots/:id/invite`: a public bot, for adding it to a server.
    pub async fn discover_public_bot(&self, id: &str) -> Result<Value> {
        self.get(&format!("/bots/{}/invite", seg(id))).await
    }

    /// `GET /users/:id/teams`: a person's teams and roles.
    pub async fn teams_of_user(&self, user: &str) -> Result<Value> {
        self.get(&format!("/users/{}/teams", seg(user))).await
    }

    /// `GET /users/@me/team-requests`: your invites and applications.
    pub async fn teams_my_requests(&self) -> Result<Value> {
        self.get("/users/@me/team-requests").await
    }

    /// `POST /team-requests/:id/accept` (an invite to you)
    pub async fn teams_accept_invite(&self, request: &str) -> Result<()> {
        self.send_empty(
            Method::POST,
            &format!("/team-requests/{}/accept", seg(request)),
            None,
        )
        .await
    }

    /// `POST /team-requests/:id/decline`
    pub async fn teams_decline(&self, request: &str) -> Result<()> {
        self.send_empty(
            Method::POST,
            &format!("/team-requests/{}/decline", seg(request)),
            None,
        )
        .await
    }

    /// `DELETE /team-requests/:id` (withdraw an application)
    pub async fn teams_withdraw(&self, request: &str) -> Result<()> {
        self.delete(&format!("/team-requests/{}", seg(request)))
            .await
    }

    /// `GET /discover/teams`: teams recruiting players.
    pub async fn teams_discover(&self, pairs: &[(&str, Option<String>)]) -> Result<Value> {
        self.get(&format!("/discover/teams{}", query_pairs(pairs)))
            .await
    }

    /// `GET /bots/@me`: the bots you own (`{ bots, users }`).
    pub async fn discover_own_bots(&self) -> Result<Value> {
        self.get("/bots/@me").await
    }

    /// `GET /bots/:id/commands`: a bot's registered global commands.
    pub async fn discover_bot_commands(&self, bot: &str) -> Result<Value> {
        self.get(&format!("/bots/{}/commands", seg(bot))).await
    }

    /// `POST /teams`: a new team (name, tag, logo, games…).
    pub async fn team_create(&self, body: &Value) -> Result<Value> {
        self.post("/teams", body).await
    }

    /// `GET /teams/:id`
    pub async fn team_get(&self, team: &str) -> Result<Value> {
        self.get(&format!("/teams/{}", seg(team))).await
    }

    /// `PATCH /teams/:id`
    pub async fn team_edit(&self, team: &str, body: &Value) -> Result<Value> {
        self.patch(&format!("/teams/{}", seg(team)), body).await
    }

    /// `DELETE /teams/:id` `{ name }`: captain only; the name confirms it.
    pub async fn team_disband(&self, team: &str, name: &str) -> Result<()> {
        self.send_empty(
            Method::DELETE,
            &format!("/teams/{}", seg(team)),
            Some(json!({ "name": name })),
        )
        .await
    }

    /// `GET /teams/:id/perks`: level, Wings and what each level unlocks.
    pub async fn team_perks(&self, team: &str) -> Result<Value> {
        self.get(&format!("/teams/{}/perks", seg(team))).await
    }

    /// `GET /teams/:id/members`
    pub async fn team_members(&self, team: &str) -> Result<Value> {
        self.get(&format!("/teams/{}/members", seg(team))).await
    }

    /// `PATCH /teams/:id/members/:user` `{ role }`
    pub async fn team_set_role(&self, team: &str, user: &str, role: &str) -> Result<()> {
        self.send_empty(
            Method::PATCH,
            &format!("/teams/{}/members/{}", seg(team), seg(user)),
            Some(json!({ "role": role })),
        )
        .await
    }

    /// `DELETE /teams/:id/members/:user`: remove someone, or (your own id) leave.
    pub async fn team_remove_member(&self, team: &str, user: &str) -> Result<()> {
        self.send_empty(
            Method::DELETE,
            &format!("/teams/{}/members/{}", seg(team), seg(user)),
            None,
        )
        .await
    }

    /// `POST /teams/:id/captain` `{ user }`
    pub async fn team_hand_over(&self, team: &str, user: &str) -> Result<()> {
        self.send_empty(
            Method::POST,
            &format!("/teams/{}/captain", seg(team)),
            Some(json!({ "user": user })),
        )
        .await
    }

    /// `POST /teams/:id/invites` `{ user, message? }`
    pub async fn team_invite(
        &self,
        team: &str,
        user: &str,
        message: Option<&str>,
    ) -> Result<Value> {
        let mut body = json!({ "user": user });
        if let Some(m) = message.filter(|m| !m.is_empty()) {
            body["message"] = json!(m);
        }
        self.post(&format!("/teams/{}/invites", seg(team)), &body)
            .await
    }

    /// `POST /teams/:id/apply` `{ message?, answers? }`
    pub async fn team_apply(&self, team: &str, body: &Value) -> Result<Value> {
        self.post(&format!("/teams/{}/apply", seg(team)), body)
            .await
    }

    /// `GET /teams/:id/requests?status=`
    pub async fn team_requests(&self, team: &str, status: Option<&str>) -> Result<Value> {
        self.get(&format!(
            "/teams/{}/requests{}",
            seg(team),
            query_pairs(&[("status", status.map(str::to_owned))])
        ))
        .await
    }

    /// `POST /teams/:id/requests/:request/accept`
    pub async fn team_accept_request(&self, team: &str, request: &str) -> Result<()> {
        self.send_empty(
            Method::POST,
            &format!("/teams/{}/requests/{}/accept", seg(team), seg(request)),
            None,
        )
        .await
    }

    /// `POST /teams/:id/requests/:request/refuse` `{ reason? }`
    pub async fn team_refuse_request(
        &self,
        team: &str,
        request: &str,
        reason: Option<&str>,
    ) -> Result<()> {
        let body = match reason.filter(|r| !r.is_empty()) {
            Some(r) => json!({ "reason": r }),
            None => json!({}),
        };
        self.send_empty(
            Method::POST,
            &format!("/teams/{}/requests/{}/refuse", seg(team), seg(request)),
            Some(body),
        )
        .await
    }

    // ----------------------------------------------------- bots (lane dlgmsg)

    /// `POST /bots/create`: a new bot (answer: the bot, with its token).
    pub async fn create_bot(&self, name: &str) -> Result<Value> {
        self.post("/bots/create", &json!({ "name": name })).await
    }

    /// `GET /bots/:id`: an owned bot and its user.
    pub async fn fetch_bot(&self, id: &str) -> Result<Value> {
        self.get(&format!("/bots/{}", seg(id))).await
    }

    /// `PATCH /bots/:id`
    pub async fn edit_bot(&self, id: &str, data: &Value) -> Result<Value> {
        self.patch(&format!("/bots/{}", seg(id)), data).await
    }

    /// `DELETE /bots/:id` with a fresh MFA ticket.
    pub async fn delete_bot(&self, id: &str, ticket: &str) -> Result<()> {
        self.send_raw(
            Method::DELETE,
            &format!("/bots/{}", seg(id)),
            None,
            &with_ticket(ticket),
        )
        .await
        .map(|_| ())
    }

    /// `POST /bots/:id/token/reset` with a fresh MFA ticket: the bot with
    /// its new token (shown once; never log it).
    pub async fn reset_bot_token(&self, id: &str, ticket: &str) -> Result<Value> {
        self.request(
            Method::POST,
            &format!("/bots/{}/token/reset", seg(id)),
            None,
            &with_ticket(ticket),
        )
        .await
    }

    /// `GET /bots/:id/invite`: a public bot (`PublicBot`).
    pub async fn public_bot(&self, id: &str) -> Result<v0::PublicBot> {
        self.get(&format!("/bots/{}/invite", seg(id))).await
    }

    /// `POST /bots/:id/invite[?permissions=n]` with `{server}` or `{group}`.
    pub async fn invite_bot(&self, id: &str, permissions: Option<i64>, body: &Value) -> Result<()> {
        let q = permissions
            .map(|p| format!("?permissions={p}"))
            .unwrap_or_default();
        self.send_empty(
            Method::POST,
            &format!("/bots/{}/invite{q}", seg(id)),
            Some(body.clone()),
        )
        .await
    }

    /// `POST /bots/:id/interactions/secret` with a fresh MFA ticket.
    pub async fn bot_interactions_secret(&self, id: &str, ticket: &str) -> Result<Value> {
        self.request(
            Method::POST,
            &format!("/bots/{}/interactions/secret", seg(id)),
            None,
            &with_ticket(ticket),
        )
        .await
    }

    /// `PUT /bots/:id/interactions/endpoint` with a fresh MFA ticket (the
    /// server tests the address first).
    pub async fn bot_set_interactions_endpoint(
        &self,
        id: &str,
        url: &str,
        ticket: &str,
    ) -> Result<Value> {
        self.request(
            Method::PUT,
            &format!("/bots/{}/interactions/endpoint", seg(id)),
            Some(json!({ "url": url })),
            &with_ticket(ticket),
        )
        .await
    }

    /// `DELETE /bots/:id/interactions/endpoint`
    pub async fn bot_remove_interactions_endpoint(&self, id: &str) -> Result<()> {
        self.delete(&format!("/bots/{}/interactions/endpoint", seg(id)))
            .await
    }

    /// `GET /users/@me/applications[?before=id]`: your server applications,
    /// newest first.
    pub async fn my_applications(&self, before: Option<&str>) -> Result<Value> {
        let q = before
            .map(|b| format!("?before={}", seg(b)))
            .unwrap_or_default();
        self.get(&format!("/users/@me/applications{q}")).await
    }

    /// `DELETE /servers/:id/member_applications/:application` (withdraw)
    pub async fn withdraw_application(&self, server: &str, application: &str) -> Result<()> {
        self.delete(&format!(
            "/servers/{}/member_applications/{}",
            seg(server),
            seg(application)
        ))
        .await
    }

    // --------------------------------------------------------------- polls

    /// `PUT /channels/:c/messages/:m/polls/answers/:a/votes/@me`: choose an
    /// answer; the poll with its new counts and your choice comes back.
    pub async fn vote_poll(&self, channel: &str, message: &str, answer: u32) -> Result<v0::Poll> {
        let path = format!(
            "/channels/{}/messages/{}/polls/answers/{answer}/votes/@me",
            seg(channel),
            seg(message)
        );
        self.request(Method::PUT, &path, None, &Extra::default())
            .await
    }

    /// `DELETE /channels/:c/messages/:m/polls/answers/:a/votes/@me`: take
    /// back your choice of an answer.
    pub async fn unvote_poll(&self, channel: &str, message: &str, answer: u32) -> Result<v0::Poll> {
        let path = format!(
            "/channels/{}/messages/{}/polls/answers/{answer}/votes/@me",
            seg(channel),
            seg(message)
        );
        self.request(Method::DELETE, &path, None, &Extra::default())
            .await
    }

    /// `POST /channels/:c/messages/:m/polls/end`: end a poll now.
    pub async fn end_poll(&self, channel: &str, message: &str) -> Result<v0::Poll> {
        let path = format!(
            "/channels/{}/messages/{}/polls/end",
            seg(channel),
            seg(message)
        );
        self.request(Method::POST, &path, None, &Extra::default())
            .await
    }

    /// `GET /channels/:c/messages/:m/polls/answers/:a/voters`: who chose an
    /// answer, oldest vote first (`limit` 1..100, `after` the last user id).
    pub async fn poll_voters(
        &self,
        channel: &str,
        message: &str,
        answer: u32,
        limit: u32,
        after: Option<&str>,
    ) -> Result<v0::PollVoters> {
        let after = after
            .map(|a| format!("&after={}", seg(a)))
            .unwrap_or_default();
        self.get(&format!(
            "/channels/{}/messages/{}/polls/answers/{answer}/voters?limit={limit}{after}",
            seg(channel),
            seg(message)
        ))
        .await
    }
}

// ------------------------------------------------------------------------
// Server events, tickets and member applications (lane `dlgmsg`: the
// event editor, ticket and apply dialogs). Read leniently as JSON.

impl Api {
    /// `POST /servers/:id/events`: schedule an event (or save a draft).
    pub async fn create_server_event(&self, server: &str, body: &Value) -> Result<Value> {
        self.post(&format!("/servers/{}/events", seg(server)), body)
            .await
    }

    /// `GET /servers/:id/events/:event`
    pub async fn server_event(&self, server: &str, event: &str) -> Result<Value> {
        self.get(&format!("/servers/{}/events/{}", seg(server), seg(event)))
            .await
    }

    /// `PATCH /servers/:id/events/:event`: change an event (`remove` lists
    /// the fields to clear).
    pub async fn edit_server_event(
        &self,
        server: &str,
        event: &str,
        body: &Value,
    ) -> Result<Value> {
        self.patch(
            &format!("/servers/{}/events/{}", seg(server), seg(event)),
            body,
        )
        .await
    }

    /// `GET /servers/:id/events/clashes?starts_at&ends_at&channel&location&exclude`:
    /// other events at that time and place.
    pub async fn server_event_clashes(
        &self,
        server: &str,
        pairs: &[(&str, Option<String>)],
    ) -> Result<Value> {
        self.get(&format!(
            "/servers/{}/events/clashes{}",
            seg(server),
            query_pairs(pairs)
        ))
        .await
    }

    /// `POST /servers/:id/tickets` `{ kind?, subject?, fields? }`: open a
    /// ticket; the ticket channel comes back (your open one when you have one).
    pub async fn open_server_ticket(&self, server: &str, body: &Value) -> Result<Value> {
        self.post(&format!("/servers/{}/tickets", seg(server)), body)
            .await
    }

    /// `POST /servers/:id/tickets/:channel/close` `{ rating? }`
    pub async fn close_server_ticket(
        &self,
        server: &str,
        channel: &str,
        rating: Option<u8>,
    ) -> Result<()> {
        let body = match rating {
            Some(r) => json!({ "rating": r }),
            None => json!({}),
        };
        self.send_empty(
            Method::POST,
            &format!("/servers/{}/tickets/{}/close", seg(server), seg(channel)),
            Some(body),
        )
        .await
    }

    /// `GET /servers/:id` as JSON (the ticket settings the typed model may
    /// not carry yet).
    pub async fn server_json(&self, server: &str) -> Result<Value> {
        self.get(&format!("/servers/{}", seg(server))).await
    }

    /// `GET /servers/:id/member_applications/forms`: the forms one person sees.
    pub async fn member_application_forms(&self, server: &str) -> Result<Value> {
        self.get(&format!(
            "/servers/{}/member_applications/forms",
            seg(server)
        ))
        .await
    }
}

// lane dlgsrv: apps/desktop/src/ui/modals/manage.rs
impl Api {
    /// `PATCH /custom/emoji/:id` (rename; the web's `emoji.edit`).
    pub async fn edit_emoji(&self, id: &str, data: &v0::DataEditEmoji) -> Result<v0::Emoji> {
        self.patch(&format!("/custom/emoji/{}", seg(id)), data)
            .await
    }

    /// `POST /channels/:id/threads` (the web's `channel.createThread`).
    pub async fn create_thread(
        &self,
        channel: &str,
        data: &v0::DataCreateThread,
    ) -> Result<v0::Channel> {
        self.post(&format!("/channels/{}/threads", seg(channel)), data)
            .await
    }

    /// `PUT /channels/:id/recipients/:user` (the web's `group.addMember`).
    pub async fn add_group_member(&self, group: &str, user: &str) -> Result<()> {
        self.send_empty(
            Method::PUT,
            &format!("/channels/{}/recipients/{}", seg(group), seg(user)),
            None,
        )
        .await
    }
}

// lane dlgsrv: voice_dialogs.rs (temporary rooms) and promote.rs (Discover promotion)
impl Api {
    /// `PATCH /channels/:id/room` `{ locked?, hidden?, owner? }` (the web's `channel.editRoom`).
    /// Answers the room as it is now.
    pub async fn room_edit(&self, channel: &str, body: Value) -> Result<v0::Channel> {
        self.request(
            Method::PATCH,
            &format!("/channels/{}/room", seg(channel)),
            Some(body),
            &Extra::default(),
        )
        .await
    }

    /// `PUT` / `DELETE /channels/:id/room/guests/:user`: let someone in, or take it back.
    pub async fn room_guest(&self, channel: &str, user: &str, add: bool) -> Result<v0::Channel> {
        let method = if add { Method::PUT } else { Method::DELETE };
        self.request(
            method,
            &format!("/channels/{}/room/guests/{}", seg(channel), seg(user)),
            None,
            &Extra::default(),
        )
        .await
    }

    /// `PUT /channels/:id/room/removed/:user`: out of the call, kept out until let in again.
    pub async fn room_remove(&self, channel: &str, user: &str) -> Result<v0::Channel> {
        self.request(
            Method::PUT,
            &format!("/channels/{}/room/removed/{}", seg(channel), seg(user)),
            None,
            &Extra::default(),
        )
        .await
    }

    /// `PUT` / `DELETE /channels/:id/room/muted/:user`: muted in this room only.
    pub async fn room_mute(&self, channel: &str, user: &str, mute: bool) -> Result<v0::Channel> {
        let method = if mute { Method::PUT } else { Method::DELETE };
        self.request(
            method,
            &format!("/channels/{}/room/muted/{}", seg(channel), seg(user)),
            None,
            &Extra::default(),
        )
        .await
    }

    /// `GET /billing/discover/:server` or `/billing/discover/bots/:bot`: the promotion offer.
    pub async fn billing_promotion(&self, bot: bool, id: &str) -> Result<Value> {
        if bot {
            self.get(&format!("/billing/discover/bots/{}", seg(id)))
                .await
        } else {
            self.get(&format!("/billing/discover/{}", seg(id))).await
        }
    }

    /// `GET /billing/plans`
    pub async fn billing_plans(&self) -> Result<Value> {
        self.get("/billing/plans").await
    }

    /// `POST /billing/orders` `{ product, idempotency_key, provider?, start_now_consent? }`
    /// → `{ order, checkout_url? }`.
    pub async fn billing_create_order(&self, body: Value) -> Result<Value> {
        self.request(
            Method::POST,
            "/billing/orders",
            Some(body),
            &Extra::default(),
        )
        .await
    }

    /// `POST /billing/orders/:id/pay` (the built-in test provider).
    pub async fn billing_pay_order(&self, id: &str) -> Result<Value> {
        self.request(
            Method::POST,
            &format!("/billing/orders/{}/pay", seg(id)),
            None,
            &Extra::default(),
        )
        .await
    }
}

// lane dlgsrv: ui/modals/switcher.rs (InterestsModal)
impl Api {
    /// `POST /servers/:s/lobby/answers` `{ question, option }`: take the role
    /// of an interest answer; the member comes back.
    pub async fn answer_lobby_question(
        &self,
        server: &str,
        question: &str,
        option: &str,
    ) -> Result<v0::Member> {
        self.post(
            &format!("/servers/{}/lobby/answers", seg(server)),
            &json!({ "question": question, "option": option }),
        )
        .await
    }

    /// `DELETE /servers/:s/lobby/answers/:question/:option`: give the role of
    /// an interest answer back; the member comes back.
    pub async fn remove_lobby_answer(
        &self,
        server: &str,
        question: &str,
        option: &str,
    ) -> Result<v0::Member> {
        let path = format!(
            "/servers/{}/lobby/answers/{}/{}",
            seg(server),
            seg(question),
            seg(option)
        );
        self.request(Method::DELETE, &path, None, &Extra::default())
            .await
    }
}

// lane dlgsrv: ui/modals/account.rs (account dialogs, as the web SDK sends them)
impl Api {
    /// `PATCH /auth/account/change/password` without an MFA ticket (the web's
    /// `account.changePassword`).
    pub async fn change_password_plain(&self, data: &v0::DataChangePassword) -> Result<()> {
        self.send_raw(
            Method::PATCH,
            "/auth/account/change/password",
            Some(to_json(data)?),
            &Extra::default(),
        )
        .await
        .map(|_| ())
    }

    /// `PATCH /auth/account/change/email`, with the MFA ticket only when the
    /// account has an authenticator (the web's `account.changeEmail`).
    pub async fn change_email_with(
        &self,
        data: &v0::DataChangeEmail,
        ticket: Option<&str>,
    ) -> Result<()> {
        let extra = ticket.map(with_ticket).unwrap_or_default();
        self.send_raw(
            Method::PATCH,
            "/auth/account/change/email",
            Some(to_json(data)?),
            &extra,
        )
        .await
        .map(|_| ())
    }

    /// `DELETE /auth/session/:id` with an MFA ticket (the web's `session.delete`).
    pub async fn revoke_session_with_ticket(&self, id: &str, ticket: &str) -> Result<()> {
        self.send_raw(
            Method::DELETE,
            &format!("/auth/session/{}", seg(id)),
            None,
            &with_ticket(ticket),
        )
        .await
        .map(|_| ())
    }

    /// `DELETE /auth/session/all?revoke_self=…` with an MFA ticket (the web's
    /// `sessions.deleteAll`).
    pub async fn revoke_all_sessions_with_ticket(
        &self,
        ticket: &str,
        revoke_self: bool,
    ) -> Result<()> {
        let path = format!("/auth/session/all?revoke_self={revoke_self}");
        self.send_raw(Method::DELETE, &path, None, &with_ticket(ticket))
            .await
            .map(|_| ())
    }
}

// lane dlgmsg (schedule / misc dialogs): scheduled messages, policy changes
impl Api {
    /// `GET /users/@me/scheduled_messages`: `{ scheduled, max_pending, max_days_ahead }`.
    pub async fn scheduled_messages(&self) -> Result<Value> {
        self.get("/users/@me/scheduled_messages").await
    }

    /// `POST /users/@me/scheduled_messages` (`channel`, `content`, `send_at`, `silent`, `replies`).
    pub async fn schedule_message(&self, body: &Value) -> Result<Value> {
        self.post("/users/@me/scheduled_messages", body).await
    }

    /// `PATCH /users/@me/scheduled_messages/:id` (`content`, `send_at`, `silent`).
    pub async fn edit_scheduled_message(&self, id: &str, body: &Value) -> Result<Value> {
        self.patch(&format!("/users/@me/scheduled_messages/{}", seg(id)), body)
            .await
    }

    /// `DELETE /users/@me/scheduled_messages/:id`.
    pub async fn cancel_scheduled_message(&self, id: &str) -> Result<()> {
        self.delete(&format!("/users/@me/scheduled_messages/{}", seg(id)))
            .await
    }

    /// `POST /channels/:id/messages` with a free-form body (flags, replies).
    pub async fn send_message_value(&self, channel: &str, body: &Value) -> Result<Value> {
        crate::known_encrypted::check(channel, body)?;
        self.post(&format!("/channels/{}/messages", seg(channel)), body)
            .await
    }

    /// `POST /policy/acknowledge`.
    pub async fn acknowledge_policy(&self) -> Result<()> {
        self.send_empty(Method::POST, "/policy/acknowledge", None)
            .await
    }
}

// lane dlgsrv: ui/modals/server_manage.rs (ServerIdentity's MemberLinkedRoles)
impl Api {
    /// `GET /servers/:id/linked_roles`: `[{ role, service }]`.
    pub async fn server_linked_roles(&self, server: &str) -> Result<Value> {
        self.get(&format!("/servers/{}/linked_roles", seg(server)))
            .await
    }

    /// `POST /servers/:id/linked_roles/:role/claim`.
    pub async fn claim_linked_role(&self, server: &str, role: &str) -> Result<()> {
        self.send_empty(
            Method::POST,
            &format!("/servers/{}/linked_roles/{}/claim", seg(server), seg(role)),
            None,
        )
        .await
    }

    /// `DELETE /servers/:id/linked_roles/:role/claim`.
    pub async fn unclaim_linked_role(&self, server: &str, role: &str) -> Result<()> {
        self.delete(&format!(
            "/servers/{}/linked_roles/{}/claim",
            seg(server),
            seg(role)
        ))
        .await
    }
}

// ------------------------------------------- lane dlgmsg: moderation, messages

impl Api {
    /// `DELETE /servers/:id/members/:user` with the reason for the audit log
    /// (`X-Audit-Log-Reason`, the web's `server.kickUser(member, reason)`).
    pub async fn kick_with_reason(
        &self,
        server: &str,
        user: &str,
        reason: Option<&str>,
    ) -> Result<()> {
        let extra = Extra {
            audit_reason: reason.filter(|r| !r.trim().is_empty()).map(str::to_owned),
            ..Extra::default()
        };
        self.send_raw(
            Method::DELETE,
            &format!("/servers/{}/members/{}", seg(server), seg(user)),
            None,
            &extra,
        )
        .await
        .map(|_| ())
    }

    /// `PATCH /servers/:id/members/:user` with a raw body (`{ timeout }`,
    /// `{ remove: ["Timeout"] }`).
    pub async fn edit_member_value(&self, server: &str, user: &str, body: &Value) -> Result<Value> {
        self.patch(
            &format!("/servers/{}/members/{}", seg(server), seg(user)),
            body,
        )
        .await
    }

    /// `DELETE /channels/:id/recipients/:user` (the web's `group.removeMember`).
    pub async fn remove_group_member(&self, group: &str, user: &str) -> Result<()> {
        self.delete(&format!(
            "/channels/{}/recipients/{}",
            seg(group),
            seg(user)
        ))
        .await
    }

    /// `DELETE /channels/:id/messages/:msg/embeds` (`message.removeEmbeds`).
    pub async fn remove_embeds(&self, channel: &str, message: &str) -> Result<()> {
        self.delete(&format!(
            "/channels/{}/messages/{}/embeds",
            seg(channel),
            seg(message)
        ))
        .await
    }

    /// `POST /channels/:target/messages/forward` (`message.forward`), sent once
    /// per `Idempotency-Key`.
    pub async fn forward_message(
        &self,
        target: &str,
        channel: &str,
        message: &str,
        note: Option<&str>,
        key: &str,
    ) -> Result<Value> {
        let mut body = json!({ "channel": channel, "message": message });
        if let Some(n) = note.map(str::trim).filter(|n| !n.is_empty()) {
            body["note"] = json!(n);
        }
        let extra = Extra {
            idempotency_key: Some(key.to_owned()),
            ..Extra::default()
        };
        self.request(
            Method::POST,
            &format!("/channels/{}/messages/forward", seg(target)),
            Some(body),
            &extra,
        )
        .await
    }

    /// `POST /users/@me/reminders` (`createReminder`), `due_at` in ms.
    pub async fn create_reminder(&self, message: &str, due_at: i64) -> Result<Value> {
        self.post(
            "/users/@me/reminders",
            &json!({ "message": message, "due_at": due_at }),
        )
        .await
    }

    /// `PATCH /users/@me/reminders/:id` (`moveReminder`).
    pub async fn move_reminder(&self, id: &str, due_at: i64) -> Result<Value> {
        self.patch(
            &format!("/users/@me/reminders/{}", seg(id)),
            &json!({ "due_at": due_at }),
        )
        .await
    }

    /// `GET /safety/reasons/:kind`: the reasons offered for a report.
    pub async fn safety_reasons(&self, kind: &str) -> Result<Value> {
        self.get(&format!("/safety/reasons/{}", seg(kind))).await
    }

    /// `POST /safety/reports` (`safetyApi.report`).
    pub async fn safety_report(&self, body: &Value) -> Result<Value> {
        self.post("/safety/reports", body).await
    }
}

// lane dlgsrv: ui/modals/server.rs (CreateInvite)
impl Api {
    /// `POST /channels/:id/invites` with the SDK's `DataCreateInvite` body
    /// (`max_uses`, `expires` ISO time or `never_expires`).
    pub async fn create_invite_with(&self, channel: &str, body: &Value) -> Result<v0::Invite> {
        self.post(&format!("/channels/{}/invites", seg(channel)), body)
            .await
    }
}

// lane apipages: the routes the web calls that were still missing here
// (savedStore.ts, serverTags.ts, leagues.ts, billing.ts). Answers are generic
// so callers read them typed (`v0::…`) or leniently (`Value`), as the web does.
impl Api {
    /// `PUT /users/@me/saved/:message` (savedStore `saveMessage`).
    pub async fn home_save(&self, message: &str) -> Result<Value> {
        self.request(
            Method::PUT,
            &format!("/users/@me/saved/{}", seg(message)),
            None,
            &Extra::default(),
        )
        .await
    }

    // ------------------------------------------------- server tags and perks

    /// `PATCH /servers/:id` `{ tag }` (serverTags `setTag`).
    pub async fn server_set_tag<T: serde::de::DeserializeOwned>(
        &self,
        server: &str,
        tag: &Value,
    ) -> Result<T> {
        self.patch(&format!("/servers/{}", seg(server)), &json!({ "tag": tag }))
            .await
    }

    /// `PATCH /servers/:id` `{ remove: ["Tag"] }` (serverTags `removeTag`).
    pub async fn server_remove_tag<T: serde::de::DeserializeOwned>(
        &self,
        server: &str,
    ) -> Result<T> {
        self.patch(
            &format!("/servers/{}", seg(server)),
            &json!({ "remove": ["Tag"] }),
        )
        .await
    }

    /// `GET /servers/:id/perks`: level, Wings and what each level unlocks.
    pub async fn server_perks<T: serde::de::DeserializeOwned>(&self, server: &str) -> Result<T> {
        self.get(&format!("/servers/{}/perks", seg(server))).await
    }

    /// `PUT /servers/:id/perks/:perk`: turn a perk on.
    pub async fn server_perk_on(&self, server: &str, perk: &str) -> Result<Value> {
        self.request(
            Method::PUT,
            &format!("/servers/{}/perks/{}", seg(server), seg(perk)),
            None,
            &Extra::default(),
        )
        .await
    }

    /// `DELETE /servers/:id/perks/:perk`: turn a perk off.
    pub async fn server_perk_off(&self, server: &str, perk: &str) -> Result<Value> {
        self.request(
            Method::DELETE,
            &format!("/servers/{}/perks/{}", seg(server), seg(perk)),
            None,
            &Extra::default(),
        )
        .await
    }

    /// `PUT /servers/:id/perks` `{ order }`: the order of the perks.
    pub async fn server_perks_order(&self, server: &str, order: &[String]) -> Result<Value> {
        self.put(
            &format!("/servers/{}/perks", seg(server)),
            &json!({ "order": order }),
        )
        .await
    }

    /// `GET /servers/:id/profile`: the server's public profile (tag included).
    pub async fn server_profile(&self, server: &str) -> Result<Value> {
        self.get(&format!("/servers/{}/profile", seg(server))).await
    }

    /// `GET /users/@me/server_tags`: the server tags you may wear.
    pub async fn my_server_tags(&self) -> Result<Value> {
        self.get("/users/@me/server_tags").await
    }

    /// `PATCH /users/@me` `{ server_tag }` or `{ remove: ["ServerTag"] }`:
    /// wear a server's tag, or none.
    pub async fn wear_server_tag(&self, server: Option<&str>) -> Result<Value> {
        let body = match server {
            Some(id) => json!({ "server_tag": id }),
            None => json!({ "remove": ["ServerTag"] }),
        };
        self.patch("/users/@me", &body).await
    }

    // --------------------------------------------------------------- leagues

    /// `GET /leagues?game&region&state`: the seasons (leagueApi `list`).
    pub async fn leagues(
        &self,
        game: Option<&str>,
        region: Option<&str>,
        state: Option<&str>,
    ) -> Result<Value> {
        let q = query_pairs(&[
            ("game", game.map(str::to_owned)),
            ("region", region.map(str::to_owned)),
            ("state", state.map(str::to_owned)),
        ]);
        self.get(&format!("/leagues{q}")).await
    }

    /// `GET /leagues/:season?limit&offset`: one season's table.
    pub async fn league_table(&self, season: &str, limit: u32, offset: u32) -> Result<Value> {
        self.get(&format!(
            "/leagues/{}?limit={limit}&offset={offset}",
            seg(season)
        ))
        .await
    }

    /// `GET /leagues/:season/teams/:team`: a team's row and results.
    pub async fn league_team(&self, season: &str, team: &str) -> Result<Value> {
        self.get(&format!("/leagues/{}/teams/{}", seg(season), seg(team)))
            .await
    }

    /// `GET /teams/:id/leagues`: a team's league marks.
    pub async fn team_leagues(&self, team: &str) -> Result<Value> {
        self.get(&format!("/teams/{}/leagues", seg(team))).await
    }

    // ------------------------------------------------ billing (billing.ts)

    /// `GET /billing/entitlements[?server=]`: what you may do right now.
    pub async fn billing_entitlements<T: serde::de::DeserializeOwned>(
        &self,
        server: Option<&str>,
    ) -> Result<T> {
        match server {
            Some(s) => {
                self.get(&format!("/billing/entitlements?server={}", seg(s)))
                    .await
            }
            None => self.get("/billing/entitlements").await,
        }
    }

    /// `GET /billing/@me`: your Plus, Wings and orders overview.
    pub async fn billing_overview<T: serde::de::DeserializeOwned>(&self) -> Result<T> {
        self.get("/billing/@me").await
    }

    /// `GET /billing/orders`
    pub async fn billing_orders<T: serde::de::DeserializeOwned>(&self) -> Result<T> {
        self.get("/billing/orders").await
    }

    /// `GET /billing/orders/:id[?refresh=true]`
    pub async fn billing_order<T: serde::de::DeserializeOwned>(
        &self,
        id: &str,
        refresh: bool,
    ) -> Result<T> {
        let q = if refresh { "?refresh=true" } else { "" };
        self.get(&format!("/billing/orders/{}{q}", seg(id))).await
    }

    /// `DELETE /billing/orders/:id`: cancel an unpaid order.
    pub async fn billing_cancel_order(&self, id: &str) -> Result<Value> {
        self.request(
            Method::DELETE,
            &format!("/billing/orders/{}", seg(id)),
            None,
            &Extra::default(),
        )
        .await
    }

    /// `POST /billing/orders/:id/withdraw`
    pub async fn billing_withdraw_order(&self, id: &str) -> Result<Value> {
        self.request(
            Method::POST,
            &format!("/billing/orders/{}/withdraw", seg(id)),
            None,
            &Extra::default(),
        )
        .await
    }

    /// `POST /billing/portal`: the payment provider's customer portal.
    pub async fn billing_portal<T: serde::de::DeserializeOwned>(&self) -> Result<T> {
        self.request(Method::POST, "/billing/portal", None, &Extra::default())
            .await
    }

    /// `PATCH /billing/plus` `{ hide_badge?, cancel_at_period_end? }`
    pub async fn billing_edit_plus<T: serde::de::DeserializeOwned>(
        &self,
        body: &Value,
    ) -> Result<T> {
        self.patch("/billing/plus", body).await
    }

    /// `POST /billing/supercharges` `{ server? | team?, supercharge? }`: place Wings.
    pub async fn billing_supercharge<T: serde::de::DeserializeOwned>(
        &self,
        body: &Value,
    ) -> Result<T> {
        self.post("/billing/supercharges", body).await
    }

    /// `PATCH /billing/supercharges/:id` `{ cancel_at_period_end?, unplace? }`
    pub async fn billing_edit_supercharge<T: serde::de::DeserializeOwned>(
        &self,
        id: &str,
        body: &Value,
    ) -> Result<T> {
        self.patch(&format!("/billing/supercharges/{}", seg(id)), body)
            .await
    }

    /// `GET /billing/servers/:id`: a server's Wings.
    pub async fn billing_server<T: serde::de::DeserializeOwned>(&self, server: &str) -> Result<T> {
        self.get(&format!("/billing/servers/{}", seg(server))).await
    }

    /// `GET /billing/gifts`: gift links you bought.
    pub async fn billing_gifts<T: serde::de::DeserializeOwned>(&self) -> Result<T> {
        self.get("/billing/gifts").await
    }

    /// `POST /billing/gifts/lookup` `{ code }`: what a gift link gives. The
    /// code goes in the body, never in the path, so no proxy log holds it (K35).
    pub async fn billing_gift<T: serde::de::DeserializeOwned>(&self, code: &str) -> Result<T> {
        self.post(
            "/billing/gifts/lookup",
            &serde_json::json!({ "code": code }),
        )
        .await
    }

    /// `POST /billing/gifts/redeem` `{ code }` (the code in the body, K35)
    pub async fn billing_redeem_gift<T: serde::de::DeserializeOwned>(
        &self,
        code: &str,
    ) -> Result<T> {
        self.post(
            "/billing/gifts/redeem",
            &serde_json::json!({ "code": code }),
        )
        .await
    }
}

// ------------------------------------------------------------- by topic
//
// Every route is a method on [`Api`] (`api.send_message(..)`), wherever its
// code lives. The request and answer types of the route files
// (`routes_core.rs`, `routes_privacy.rs`, …) are gathered here by topic, so a
// program needs one path: `zrzur_core::routes::messages::SearchIn`. The old
// paths keep working.

/// Sign-in, sign-up, password, e-mail and session flows.
pub mod auth {
    pub use crate::routes_core::AuthRequest;
    pub use crate::routes_privacy::ProxyTicket;
}

/// The instance: configuration, voice nodes.
pub mod instance {
    pub use super::{InstanceConfig, VoiceNode};
}

/// Messages: search, pins.
pub mod messages {
    pub use crate::routes_core::SearchIn;
}

/// Servers and members: member search, permissions values.
pub mod servers {
    pub use super::{DataPermissionsValue, MemberQuery, Override};
}

/// Stickers and emoji.
pub mod media {
    pub use crate::routes_core::StickerOwner;
}

/// Voice: stage channels, voice nodes.
pub mod voice {
    pub use super::VoiceNode;
    pub use crate::routes_core::StageAction;
}

/// Server events (calendar).
pub mod events {
    pub use crate::routes_core::EventAction;
}

/// Tournaments.
pub mod tournaments {
    pub use crate::routes_core::{TournamentCall, TournamentRef};
}

/// Badges and badge applications.
pub mod badges {
    pub use crate::routes_core::BadgeStep;
}

/// Query-string helpers for routes made by hand.
pub mod util {
    pub use super::query_pairs;
    pub use crate::api::{query, seg};
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_urls_need_tls() {
        let config = |url: &str| InstanceConfig {
            features: json!({ "autumn": { "enabled": true, "url": url }, "january": { "enabled": true, "url": url } }),
            ..Default::default()
        };
        assert_eq!(
            config("https://cdn.zrzur.com/").files_url().as_deref(),
            Some("https://cdn.zrzur.com")
        );
        assert_eq!(
            config("http://127.0.0.1:14704").files_url().as_deref(),
            Some("http://127.0.0.1:14704")
        );
        assert_eq!(config("http://files.example.com").files_url(), None);
        assert_eq!(config("http://files.example.com").proxy_url(), None);
        // its own web app and the pages of the people who run it
        let own: InstanceConfig = serde_json::from_value(serde_json::json!({
            "zrzur": "27.0.0", "app": "https://chat.example.org/", "ws": "wss://chat.example.org/ws",
            "features": { "legal_links": { "terms_of_service": "https://example.org/terms", "privacy_policy": "", "guidelines": "javascript:x" } }
        }))
        .unwrap();
        assert_eq!(
            own.app_page("/login/create").as_deref(),
            Some("https://chat.example.org/login/create")
        );
        assert_eq!(
            own.legal_link("terms_of_service").as_deref(),
            Some("https://example.org/terms")
        );
        assert_eq!(
            (
                own.legal_link("privacy_policy"),
                own.legal_link("guidelines"),
                own.legal_link("contact")
            ),
            (None, None, None)
        );
        assert_eq!(
            InstanceConfig {
                app: "file:///C:/x".into(),
                ..own
            }
            .app_page("/"),
            None
        );
    }

    /// (fixV) the room panel's routes, on the wire: method, path and body as
    /// the backend's `voice_rooms.rs` takes them, and the answer (the room)
    /// read back as a channel
    #[tokio::test]
    async fn room_routes() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = std::sync::Arc::new(parking_lot::Mutex::new(Vec::<String>::new()));
        let seen2 = seen.clone();
        tokio::spawn(async move {
            let room = r#"{"channel_type":"TextChannel","_id":"C","server":"S","name":"Maher","voice":{"temporary":"ME","locked":true}}"#;
            loop {
                let Ok((mut s, _)) = listener.accept().await else {
                    return;
                };
                // the head, then as much body as it announces
                let mut got = Vec::new();
                let mut buf = vec![0u8; 8192];
                loop {
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    got.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&got).into_owned();
                    let Some((head, body)) = text.split_once("\r\n\r\n") else {
                        if n == 0 { break } else { continue }
                    };
                    let want = head
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if n == 0 || body.len() >= want {
                        break;
                    }
                }
                let text = String::from_utf8_lossy(&got).into_owned();
                let line = text
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .replace(" HTTP/1.1", "");
                let body = text.split("\r\n\r\n").nth(1).unwrap_or_default().to_owned();
                seen2
                    .lock()
                    .push(format!("{line} {body}").trim().to_owned());
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{room}",
                    room.len()
                );
                let _ = s.write_all(reply.as_bytes()).await;
            }
        });
        let api = Api::new(&format!("http://127.0.0.1:{port}")).with_token(Some("T"));
        let c = api.room_edit("C", json!({ "locked": true })).await.unwrap();
        assert!(matches!(c, v0::Channel::TextChannel { voice: Some(v), .. } if v.locked));
        api.room_edit("C", json!({ "hidden": false }))
            .await
            .unwrap();
        api.room_guest("C", "U", true).await.unwrap();
        api.room_guest("C", "U", false).await.unwrap();
        api.room_remove("C", "U").await.unwrap();
        api.room_mute("C", "U", true).await.unwrap();
        api.room_mute("C", "U", false).await.unwrap();
        assert_eq!(
            *seen.lock(),
            vec![
                r#"PATCH /channels/C/room {"locked":true}"#.to_owned(),
                r#"PATCH /channels/C/room {"hidden":false}"#.to_owned(),
                "PUT /channels/C/room/guests/U".to_owned(),
                "DELETE /channels/C/room/guests/U".to_owned(),
                "PUT /channels/C/room/removed/U".to_owned(),
                "PUT /channels/C/room/muted/U".to_owned(),
                "DELETE /channels/C/room/muted/U".to_owned(),
            ]
        );
    }
}
