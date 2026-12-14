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
        self.zrzur.as_deref().or(self.revolt.as_deref()).unwrap_or("?")
    }

    fn feature_url(&self, name: &str) -> Option<String> {
        let f = self.features.get(name)?;
        if f.get("enabled").and_then(Value::as_bool) == Some(false) {
            return None;
        }
        f.get("url").and_then(Value::as_str).map(|s| s.trim_end_matches('/').to_owned())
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
    Extra { mfa_ticket: Some(ticket.into()), ..Default::default() }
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
        self.send_empty(Method::POST, "/auth/session/logout", None).await
    }

    pub async fn sessions(&self) -> Result<Vec<v0::SessionInfo>> {
        self.get("/auth/session/all").await
    }

    pub async fn revoke_session(&self, id: &str) -> Result<()> {
        self.delete(&format!("/auth/session/{}", seg(id))).await
    }

    pub async fn revoke_all_sessions(&self, revoke_self: bool) -> Result<()> {
        self.delete(&format!("/auth/session/all?revoke_self={revoke_self}")).await
    }

    pub async fn rename_session(&self, id: &str, name: &str) -> Result<v0::SessionInfo> {
        self.patch(&format!("/auth/session/{}", seg(id)), &json!({ "friendly_name": name })).await
    }

    pub async fn create_account(&self, data: &v0::DataCreateAccount) -> Result<()> {
        self.send_empty(Method::POST, "/auth/account/create", Some(to_json(data)?)).await
    }

    pub async fn resend_verification(&self, data: &v0::DataResendVerification) -> Result<()> {
        self.send_empty(Method::POST, "/auth/account/reverify", Some(to_json(data)?)).await
    }

    pub async fn verify_email(&self, code: &str) -> Result<v0::ResponseVerify> {
        self.post(&format!("/auth/account/verify/{}", seg(code)), &Empty {}).await
    }

    pub async fn send_password_reset(&self, data: &v0::DataSendPasswordReset) -> Result<()> {
        self.send_empty(Method::POST, "/auth/account/reset_password", Some(to_json(data)?)).await
    }

    pub async fn password_reset(&self, data: &v0::DataPasswordReset) -> Result<()> {
        self.send_empty(Method::PATCH, "/auth/account/reset_password", Some(to_json(data)?)).await
    }

    /// Declares the year and month of birth (`YYYY-MM`); the server refuses
    /// most routes with `AgeNotDeclared` until this is done.
    pub async fn declare_age(&self, data: &v0::DataChangeAge) -> Result<()> {
        self.send_empty(Method::PATCH, "/auth/account/age", Some(to_json(data)?)).await
    }

    pub async fn account(&self) -> Result<Value> {
        self.get("/auth/account/").await
    }

    /// `PUT /auth/mfa/ticket`: proves the person for sensitive actions.
    pub async fn mfa_ticket(&self, response: &v0::MFAResponse) -> Result<v0::MFATicket> {
        self.put("/auth/mfa/ticket", response).await
    }

    pub async fn change_password(&self, data: &v0::DataChangePassword, ticket: &str) -> Result<()> {
        let extra = Extra { mfa_ticket: Some(ticket.into()), ..Default::default() };
        self.send_raw(Method::PATCH, "/auth/account/change/password", Some(to_json(data)?), &extra)
            .await
            .map(|_| ())
    }

    pub async fn change_email(&self, data: &v0::DataChangeEmail, ticket: &str) -> Result<()> {
        let extra = Extra { mfa_ticket: Some(ticket.into()), ..Default::default() };
        self.send_raw(Method::PATCH, "/auth/account/change/email", Some(to_json(data)?), &extra)
            .await
            .map(|_| ())
    }

    /// `POST /auth/account/disable`: disables the account (signs out everywhere).
    pub async fn disable_account(&self, ticket: &str) -> Result<()> {
        self.send_raw(Method::POST, "/auth/account/disable", None, &with_ticket(ticket)).await.map(|_| ())
    }

    /// `POST /auth/account/delete`: starts deletion; the server mails a
    /// confirmation link whose token goes to [`Api::confirm_account_deletion`].
    pub async fn delete_account(&self, ticket: &str) -> Result<()> {
        self.send_raw(Method::POST, "/auth/account/delete", None, &with_ticket(ticket)).await.map(|_| ())
    }

    /// `PUT /auth/account/delete` with the token from the confirmation mail.
    pub async fn confirm_account_deletion(&self, token: &str) -> Result<()> {
        let data = v0::DataAccountDeletion { token: token.into() };
        self.send_empty(Method::PUT, "/auth/account/delete", Some(to_json(&data)?)).await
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
        self.request(Method::PATCH, "/auth/mfa/recovery", None, &with_ticket(ticket)).await
    }

    /// `POST /auth/mfa/totp`: a new authenticator secret (not yet active).
    pub async fn totp_generate_secret(&self, ticket: &str) -> Result<v0::ResponseTotpSecret> {
        self.request(Method::POST, "/auth/mfa/totp", None, &with_ticket(ticket)).await
    }

    /// `PUT /auth/mfa/totp` with `{ totp_code }`: turns the secret on.
    pub async fn totp_enable(&self, code: &str) -> Result<()> {
        let data = v0::MFAResponse::Totp { totp_code: code.into() };
        self.send_empty(Method::PUT, "/auth/mfa/totp", Some(to_json(&data)?)).await
    }

    /// `DELETE /auth/mfa/totp`.
    pub async fn totp_disable(&self, ticket: &str) -> Result<()> {
        self.send_raw(Method::DELETE, "/auth/mfa/totp", None, &with_ticket(ticket)).await.map(|_| ())
    }

    pub async fn onboard_hello(&self) -> Result<Value> {
        self.get("/onboard/hello").await
    }

    pub async fn onboard_complete(&self, username: &str) -> Result<v0::User> {
        self.post("/onboard/complete", &json!({ "username": username })).await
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
        self.patch("/users/@me/username", &json!({ "username": username, "password": password })).await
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
        self.post("/users/friend", &json!({ "username": username })).await
    }

    pub async fn accept_friend(&self, user: &str) -> Result<v0::User> {
        self.put(&format!("/users/{}/friend", seg(user)), &Empty {}).await
    }

    pub async fn remove_friend(&self, user: &str) -> Result<v0::User> {
        self.request(Method::DELETE, &format!("/users/{}/friend", seg(user)), None, &Extra::default())
            .await
    }

    pub async fn block(&self, user: &str) -> Result<v0::User> {
        self.put(&format!("/users/{}/block", seg(user)), &Empty {}).await
    }

    pub async fn unblock(&self, user: &str) -> Result<v0::User> {
        self.request(Method::DELETE, &format!("/users/{}/block", seg(user)), None, &Extra::default())
            .await
    }

    /// Default avatar picture for a user without one.
    pub fn default_avatar_url(&self, user: &str) -> String {
        self.url(&format!("/users/{}/default_avatar", seg(user)))
    }

    // ---------------------------------------------------------------- sync

    pub async fn fetch_settings(&self, keys: &[&str]) -> Result<v0::UserSettings> {
        self.post("/sync/settings/fetch", &json!({ "keys": keys })).await
    }

    /// Stores synced settings; values are JSON strings, as the web stores them.
    pub async fn set_settings(&self, values: &serde_json::Map<String, Value>, timestamp: Option<i64>) -> Result<()> {
        let path = match timestamp {
            Some(t) => format!("/sync/settings/set?timestamp={t}"),
            None => "/sync/settings/set".into(),
        };
        self.send_empty(Method::POST, &path, Some(Value::Object(values.clone()))).await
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
        self.delete(&format!("/channels/{}?leave_silently={leave_silently}", seg(id))).await
    }

    pub async fn ack(&self, channel: &str, message: &str) -> Result<()> {
        self.send_empty(Method::PUT, &format!("/channels/{}/ack/{}", seg(channel), seg(message)), None)
            .await
    }

    pub async fn group_members(&self, channel: &str) -> Result<Vec<v0::User>> {
        self.get(&format!("/channels/{}/members", seg(channel))).await
    }

    pub async fn create_group(&self, data: &v0::DataCreateGroup) -> Result<v0::Channel> {
        self.post("/channels/create", data).await
    }

    pub async fn typing(&self, channel: &str) -> Result<()> {
        self.send_empty(Method::POST, &format!("/channels/{}/typing", seg(channel)), None).await
    }

    pub async fn create_invite(&self, channel: &str) -> Result<v0::Invite> {
        self.post(&format!("/channels/{}/invites", seg(channel)), &Empty {}).await
    }

    /// `PUT /channels/{c}/permissions/{role}`: a role's override in a server channel.
    pub async fn set_channel_role_permissions(
        &self,
        channel: &str,
        role: &str,
        permissions: Override,
    ) -> Result<v0::Channel> {
        let data = v0::DataSetRolePermissions { permissions };
        self.put(&format!("/channels/{}/permissions/{}", seg(channel), seg(role)), &data).await
    }

    /// `PUT /channels/{c}/permissions/default`: `Field` (allow/deny) for a
    /// server channel, `Value` for a group.
    pub async fn set_channel_default_permissions(
        &self,
        channel: &str,
        data: &v0::DataDefaultChannelPermissions,
    ) -> Result<v0::Channel> {
        self.put(&format!("/channels/{}/permissions/default", seg(channel)), data).await
    }

    /// `PUT /channels/{c}/permissions/members/{user}`: one member's override.
    pub async fn set_channel_member_permissions(
        &self,
        channel: &str,
        user: &str,
        permissions: Override,
    ) -> Result<v0::Channel> {
        let data = v0::DataSetRolePermissions { permissions };
        self.put(&format!("/channels/{}/permissions/members/{}", seg(channel), seg(user)), &data).await
    }

    /// `POST /channels/{c}/permissions/sync`: copy the category's permissions.
    pub async fn sync_channel_permissions(&self, channel: &str) -> Result<v0::Channel> {
        self.post(&format!("/channels/{}/permissions/sync", seg(channel)), &Empty {}).await
    }

    // ------------------------------------------------------------ webhooks

    pub async fn channel_webhooks(&self, channel: &str) -> Result<Vec<v0::Webhook>> {
        self.get(&format!("/channels/{}/webhooks", seg(channel))).await
    }

    pub async fn create_webhook(&self, channel: &str, data: &v0::CreateWebhookBody) -> Result<v0::Webhook> {
        self.post(&format!("/channels/{}/webhooks", seg(channel)), data).await
    }

    /// Webhooks of every channel of the server you may manage (no tokens).
    pub async fn server_webhooks(&self, server: &str) -> Result<Vec<v0::Webhook>> {
        self.get(&format!("/servers/{}/webhooks", seg(server))).await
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
    pub async fn pinned_messages(&self, channel: &str, include_users: bool) -> Result<v0::BulkMessageResponse> {
        self.post(
            &format!("/channels/{}/search", seg(channel)),
            &json!({ "pinned": true, "limit": 100, "include_users": include_users }),
        )
        .await
    }

    /// `DELETE /channels/{c}/messages/{m}/reactions`: removes every reaction.
    pub async fn clear_reactions(&self, channel: &str, id: &str) -> Result<()> {
        self.delete(&format!("/channels/{}/messages/{}/reactions", seg(channel), seg(id))).await
    }

    pub async fn messages(&self, channel: &str, opts: &v0::OptionsQueryMessages) -> Result<v0::BulkMessageResponse> {
        self.get(&format!("/channels/{}/messages{}", seg(channel), query(opts))).await
    }

    pub async fn message(&self, channel: &str, id: &str) -> Result<v0::Message> {
        self.get(&format!("/channels/{}/messages/{}", seg(channel), seg(id))).await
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
        let extra = Extra { idempotency_key: idempotency_key.map(Into::into), ..Default::default() };
        self.request(Method::POST, &format!("/channels/{}/messages", seg(channel)), Some(to_json(data)?), &extra)
            .await
    }

    pub async fn edit_message(&self, channel: &str, id: &str, data: &v0::DataEditMessage) -> Result<v0::Message> {
        self.patch(&format!("/channels/{}/messages/{}", seg(channel), seg(id)), data).await
    }

    pub async fn delete_message(&self, channel: &str, id: &str) -> Result<()> {
        self.delete(&format!("/channels/{}/messages/{}", seg(channel), seg(id))).await
    }

    pub async fn bulk_delete(&self, channel: &str, ids: &[String]) -> Result<()> {
        self.send_empty(
            Method::DELETE,
            &format!("/channels/{}/messages/bulk", seg(channel)),
            Some(json!({ "ids": ids })),
        )
        .await
    }

    pub async fn search(&self, channel: &str, data: &v0::DataMessageSearch) -> Result<v0::BulkMessageResponse> {
        self.post(&format!("/channels/{}/search", seg(channel)), data).await
    }

    pub async fn react(&self, channel: &str, id: &str, emoji: &str) -> Result<()> {
        self.send_empty(
            Method::PUT,
            &format!("/channels/{}/messages/{}/reactions/{}", seg(channel), seg(id), seg(emoji)),
            None,
        )
        .await
    }

    pub async fn unreact(&self, channel: &str, id: &str, emoji: &str) -> Result<()> {
        self.delete(&format!("/channels/{}/messages/{}/reactions/{}", seg(channel), seg(id), seg(emoji)))
            .await
    }

    pub async fn pin(&self, channel: &str, id: &str) -> Result<()> {
        self.send_empty(Method::POST, &format!("/channels/{}/messages/{}/pin", seg(channel), seg(id)), None)
            .await
    }

    pub async fn unpin(&self, channel: &str, id: &str) -> Result<()> {
        self.delete(&format!("/channels/{}/messages/{}/pin", seg(channel), seg(id))).await
    }

    // --------------------------------------------------------------- voice

    pub async fn join_call(&self, channel: &str, data: &v0::DataJoinCall) -> Result<v0::CreateVoiceUserResponse> {
        self.post(&format!("/channels/{}/join_call", seg(channel)), data).await
    }

    // ------------------------------------------------------------- servers

    pub async fn server(&self, id: &str) -> Result<v0::FetchServerResponse> {
        self.get(&format!("/servers/{}?include_channels=true", seg(id))).await
    }

    pub async fn create_server(&self, data: &v0::DataCreateServer) -> Result<v0::CreateServerLegacyResponse> {
        self.post("/servers/create", data).await
    }

    pub async fn edit_server(&self, id: &str, data: &v0::DataEditServer) -> Result<v0::Server> {
        self.patch(&format!("/servers/{}", seg(id)), data).await
    }

    pub async fn leave_server(&self, id: &str, leave_silently: bool) -> Result<()> {
        self.delete(&format!("/servers/{}?leave_silently={leave_silently}", seg(id))).await
    }

    /// Deletes a server the person owns: needs a fresh MFA ticket.
    pub async fn delete_server(&self, id: &str, ticket: &str) -> Result<()> {
        let extra = Extra { mfa_ticket: Some(ticket.into()), ..Default::default() };
        self.send_raw(Method::DELETE, &format!("/servers/{}", seg(id)), None, &extra).await.map(|_| ())
    }

    pub async fn ack_server(&self, id: &str) -> Result<()> {
        self.send_empty(Method::PUT, &format!("/servers/{}/ack", seg(id)), None).await
    }

    pub async fn create_channel(&self, server: &str, data: &v0::DataCreateServerChannel) -> Result<v0::Channel> {
        self.post(&format!("/servers/{}/channels", seg(server)), data).await
    }

    pub async fn members(&self, server: &str, exclude_offline: bool) -> Result<v0::AllMemberResponse> {
        self.get(&format!("/servers/{}/members?exclude_offline={exclude_offline}", seg(server))).await
    }

    pub async fn member(&self, server: &str, user: &str) -> Result<v0::Member> {
        self.get(&format!("/servers/{}/members/{}", seg(server), seg(user))).await
    }

    pub async fn edit_member(&self, server: &str, user: &str, data: &v0::DataMemberEdit) -> Result<v0::Member> {
        self.patch(&format!("/servers/{}/members/{}", seg(server), seg(user)), data).await
    }

    pub async fn kick(&self, server: &str, user: &str) -> Result<()> {
        self.delete(&format!("/servers/{}/members/{}", seg(server), seg(user))).await
    }

    pub async fn ban(&self, server: &str, user: &str, data: &v0::DataBanCreate) -> Result<Value> {
        self.put(&format!("/servers/{}/bans/{}", seg(server), seg(user)), data).await
    }

    pub async fn unban(&self, server: &str, user: &str) -> Result<()> {
        self.delete(&format!("/servers/{}/bans/{}", seg(server), seg(user))).await
    }

    pub async fn create_role(&self, server: &str, data: &v0::DataCreateRole) -> Result<v0::NewRoleResponse> {
        self.post(&format!("/servers/{}/roles", seg(server)), data).await
    }

    pub async fn role(&self, server: &str, role: &str) -> Result<v0::Role> {
        self.get(&format!("/servers/{}/roles/{}", seg(server), seg(role))).await
    }

    pub async fn edit_role(&self, server: &str, role: &str, data: &v0::DataEditRole) -> Result<v0::Role> {
        self.patch(&format!("/servers/{}/roles/{}", seg(server), seg(role)), data).await
    }

    pub async fn delete_role(&self, server: &str, role: &str) -> Result<()> {
        self.delete(&format!("/servers/{}/roles/{}", seg(server), seg(role))).await
    }

    /// `PATCH /servers/{s}/roles/ranks`: every role id, highest first.
    pub async fn edit_role_ranks(&self, server: &str, ranks: &[String]) -> Result<v0::Server> {
        let data = v0::DataEditRoleRanks { ranks: ranks.to_vec() };
        self.patch(&format!("/servers/{}/roles/ranks", seg(server)), &data).await
    }

    /// `PUT /servers/{s}/permissions/{role}` with `{ permissions: { a, d } }`.
    pub async fn set_role_permissions(&self, server: &str, role: &str, permissions: Override) -> Result<v0::Server> {
        let data = v0::DataSetServerRolePermission { permissions };
        self.put(&format!("/servers/{}/permissions/{}", seg(server), seg(role)), &data).await
    }

    /// `PUT /servers/{s}/permissions/default` with `{ permissions: n }`.
    pub async fn set_default_permissions(&self, server: &str, permissions: u64) -> Result<v0::Server> {
        let data = DataPermissionsValue { permissions };
        self.put(&format!("/servers/{}/permissions/default", seg(server)), &data).await
    }

    pub async fn bans(&self, server: &str) -> Result<v0::BanListResult> {
        self.get(&format!("/servers/{}/bans", seg(server))).await
    }

    /// `GET /servers/{s}/members_experimental_query`: members whose name
    /// matches (at most 32 characters); the server marks it unstable.
    pub async fn query_members(&self, server: &str, text: &str) -> Result<MemberQuery> {
        let q = query(&[("query", text), ("experimental_api", "true")]);
        self.get(&format!("/servers/{}/members_experimental_query{q}", seg(server))).await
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

    pub async fn join_invite(&self, code: &str) -> Result<v0::InviteJoinResponse> {
        self.post(&format!("/invites/{}", seg(code)), &Empty {}).await
    }

    pub async fn delete_invite(&self, code: &str) -> Result<()> {
        self.delete(&format!("/invites/{}", seg(code))).await
    }

    // -------------------------------------------------------------- emojis

    pub async fn create_emoji(&self, file_id: &str, data: &v0::DataCreateEmoji) -> Result<v0::Emoji> {
        self.put(&format!("/custom/emoji/{}", seg(file_id)), data).await
    }

    pub async fn delete_emoji(&self, id: &str) -> Result<()> {
        self.delete(&format!("/custom/emoji/{}", seg(id))).await
    }
}
