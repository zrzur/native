//! The Zrzur core for other languages (phone apps first), through Mozilla
//! UniFFI: one Rust core under every app, as Discord does.
//!
//! - [`ZrzurClient`]: the REST API (`zrzur-core`), the state built from the
//!   events socket, and the socket itself, whose events reach the app through
//!   the [`EventListener`] it implements (Kotlin / Swift / Python).
//! - Free functions: pure rules from `zrzur-logic`, `zrzur-markdown` and
//!   `zrzur-i18n` (notification decision, permission bits, plain text of a
//!   message, translations in the seven languages).
//!
//! Async functions run on the core's one tokio runtime (`zrzur_core::runtime()`);
//! the foreign side awaits them as Kotlin `suspend` functions or Swift
//! `async` functions. Records carry the main fields typed plus `json`, the
//! whole server object, so an app is never blocked on a field not mapped yet.
//!
//! Generated bindings: `bindings/` (see `scripts/gen-bindings.ps1`).

use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;

use parking_lot::{Mutex, RwLock};
use serde_json::Value;

use tokio::sync::mpsc;
use zrzur_core::gateway::GatewayEvent;
use zrzur_core::platform::Platform;
use zrzur_core::session::{AppCore, CoreEvent, Failure};
use zrzur_core::{Api, ApiError, InstanceConfig, Store};
use zrzur_logic::client::notifications_controller as notify;

uniffi::setup_scaffolding!();

// ------------------------------------------------------------------ runtime

/// The core's one tokio runtime (`zrzur_core::runtime()`, shared with the
/// desktop app): two worker threads, started on first use. Every async
/// export runs its work here, so the foreign side's executor (Kotlin
/// coroutines, Swift tasks) never needs a tokio reactor.
fn runtime() -> &'static tokio::runtime::Runtime {
    zrzur_core::runtime()
}

/// Runs a future on the crate's runtime and awaits it from any executor.
async fn on_runtime<F, T>(fut: F) -> std::result::Result<T, ZrzurError>
where
    F: Future<Output = std::result::Result<T, ZrzurError>> + Send + 'static,
    T: Send + 'static,
{
    match runtime().spawn(fut).await {
        Ok(r) => r,
        Err(e) => Err(ZrzurError::Internal {
            message: format!("task failed: {e}"),
        }),
    }
}

// ------------------------------------------------------------------- errors

/// Everything a call can fail with.
#[derive(Debug, uniffi::Error)]
pub enum ZrzurError {
    /// The server refused with one of its error types (`kind`, e.g.
    /// `InvalidSession`, `MissingPermission`, `NotFound`).
    Server { status: u16, kind: String },
    /// The server answered with an error body that could not be read.
    Http { status: u16, body: String },
    /// No answer: offline, DNS, TLS, timeout.
    Network { message: String },
    /// The answer did not have the expected shape.
    Decode { message: String },
    /// The call needs a session token ([`ZrzurClient::set_session_token`]).
    NotSignedIn,
    /// An argument was not valid (unknown language, permission name, …).
    InvalidArgument { message: String },
    /// A bug or a crashed task inside the core.
    Internal { message: String },
}

impl std::fmt::Display for ZrzurError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ZrzurError::Server { status, kind } => write!(f, "{kind} ({status})"),
            ZrzurError::Http { status, body } => write!(f, "HTTP {status}: {body}"),
            ZrzurError::Network { message } => write!(f, "network: {message}"),
            ZrzurError::Decode { message } => write!(f, "unexpected answer: {message}"),
            ZrzurError::NotSignedIn => write!(f, "not signed in"),
            ZrzurError::InvalidArgument { message } => write!(f, "invalid argument: {message}"),
            ZrzurError::Internal { message } => write!(f, "internal: {message}"),
        }
    }
}

impl std::error::Error for ZrzurError {}

impl From<ApiError> for ZrzurError {
    fn from(e: ApiError) -> Self {
        match &e {
            ApiError::Server { status, .. } => ZrzurError::Server {
                status: *status,
                kind: e.kind().unwrap_or_else(|| "error".into()),
            },
            ApiError::Status { status, body } => ZrzurError::Http {
                status: *status,
                body: body.clone(),
            },
            ApiError::Network(m) => ZrzurError::Network { message: m.clone() },
            ApiError::Decode(m) => ZrzurError::Decode { message: m.clone() },
        }
    }
}

type Result<T> = std::result::Result<T, ZrzurError>;

// ------------------------------------------------------------------ records

/// `GET /`: what the instance offers. No account needed.
#[derive(Debug, Clone, uniffi::Record)]
pub struct InstanceInfo {
    /// Server version (`zrzur` or, on older servers, `revolt`)
    pub version: String,
    /// The events socket address
    pub ws_url: String,
    /// The web app address
    pub app_url: String,
    /// Files server (autumn), if any
    pub files_url: Option<String>,
    /// `features` as JSON
    pub features_json: String,
    /// The whole answer as JSON
    pub json: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct UserInfo {
    pub id: String,
    pub username: String,
    pub discriminator: String,
    pub display_name: Option<String>,
    /// Avatar file id (`<files_url>/avatars/<id>`)
    pub avatar_id: Option<String>,
    /// `None`, `User` (you), `Friend`, `Outgoing`, `Incoming`, `Blocked`, `BlockedOther`
    pub relationship: String,
    pub online: bool,
    pub bot: bool,
    pub json: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ServerInfo {
    pub id: String,
    pub name: String,
    pub owner_id: String,
    pub description: Option<String>,
    pub channel_ids: Vec<String>,
    pub icon_id: Option<String>,
    pub json: String,
}

/// The kind of a channel (`channel_type`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ChannelKind {
    SavedMessages,
    DirectMessage,
    Group,
    TextChannel,
    VoiceChannel,
    /// A kind this build does not know yet
    Other {
        name: String,
    },
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ChannelInfo {
    pub id: String,
    pub kind: ChannelKind,
    /// None for DMs and saved notes
    pub name: Option<String>,
    pub server_id: Option<String>,
    pub description: Option<String>,
    pub last_message_id: Option<String>,
    /// DM and group members
    pub recipient_ids: Vec<String>,
    pub json: String,
}

/// One group of a server's channel list, in the web's order.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ChannelSection {
    /// None for the first, untitled group
    pub category_id: Option<String>,
    pub title: Option<String>,
    pub channel_ids: Vec<String>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct MessageInfo {
    pub id: String,
    pub channel_id: String,
    pub author_id: String,
    pub content: Option<String>,
    pub nonce: Option<String>,
    /// ISO 8601 time of the last edit
    pub edited: Option<String>,
    pub attachment_count: u32,
    pub json: String,
}

/// What the events socket and the state tell the app, in order.
#[derive(Debug, Clone, uniffi::Enum)]
pub enum ClientEvent {
    /// Connecting (attempt from 0)
    Connecting {
        attempt: u32,
    },
    /// Signed in on the socket; the state ([`ZrzurClient::servers`], …) is filled
    Ready {
        servers: u32,
        channels: u32,
        users: u32,
    },
    /// Resumed after a drop; missed events were replayed before this
    Resumed,
    /// Dropped; reconnects by itself after `retry_in_ms`
    Disconnected {
        reason: String,
        retry_in_ms: u64,
    },
    /// The session ended (signed out elsewhere, token revoked); the socket stopped
    LoggedOut,
    MessageCreated {
        message: MessageInfo,
    },
    MessageUpdated {
        channel_id: String,
        message_id: String,
        json: String,
    },
    MessageDeleted {
        channel_id: String,
        message_id: String,
    },
    Typing {
        channel_id: String,
        user_id: String,
        started: bool,
    },
    /// Every other server event, by its `type`, as JSON
    Other {
        kind: String,
        json: String,
    },
}

/// Implemented by the app (Kotlin interface, Swift protocol). Called on a
/// core thread, one event at a time: hop to the main thread before
/// touching the UI, and return quickly.
#[uniffi::export(with_foreign)]
pub trait EventListener: Send + Sync {
    fn on_event(&self, event: ClientEvent);
}

// ------------------------------------------------------------- conversions

fn s(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn file_id(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(|f| f.get("_id"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn strings(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn to_value(x: &impl serde::Serialize) -> Value {
    serde_json::to_value(x).unwrap_or(Value::Null)
}

fn user_of(v: &Value) -> UserInfo {
    UserInfo {
        id: s(v, "_id").unwrap_or_default(),
        username: s(v, "username").unwrap_or_default(),
        discriminator: s(v, "discriminator").unwrap_or_default(),
        display_name: s(v, "display_name"),
        avatar_id: file_id(v, "avatar"),
        relationship: s(v, "relationship").unwrap_or_else(|| "None".into()),
        online: v.get("online").and_then(Value::as_bool).unwrap_or(false),
        bot: v.get("bot").is_some_and(|b| !b.is_null()),
        json: v.to_string(),
    }
}

fn server_of(v: &Value) -> ServerInfo {
    ServerInfo {
        id: s(v, "_id").unwrap_or_default(),
        name: s(v, "name").unwrap_or_default(),
        owner_id: s(v, "owner").unwrap_or_default(),
        description: s(v, "description"),
        channel_ids: strings(v, "channels"),
        icon_id: file_id(v, "icon"),
        json: v.to_string(),
    }
}

fn channel_of(v: &Value) -> ChannelInfo {
    let kind = match v.get("channel_type").and_then(Value::as_str).unwrap_or("") {
        "SavedMessages" => ChannelKind::SavedMessages,
        "DirectMessage" => ChannelKind::DirectMessage,
        "Group" => ChannelKind::Group,
        "TextChannel" => ChannelKind::TextChannel,
        "VoiceChannel" => ChannelKind::VoiceChannel,
        other => ChannelKind::Other {
            name: other.to_owned(),
        },
    };
    ChannelInfo {
        id: s(v, "_id").unwrap_or_default(),
        kind,
        name: s(v, "name"),
        server_id: s(v, "server"),
        description: s(v, "description"),
        last_message_id: s(v, "last_message_id"),
        recipient_ids: strings(v, "recipients"),
        json: v.to_string(),
    }
}

fn message_of(v: &Value) -> MessageInfo {
    MessageInfo {
        id: s(v, "_id").unwrap_or_default(),
        channel_id: s(v, "channel").unwrap_or_default(),
        author_id: s(v, "author").unwrap_or_default(),
        content: s(v, "content"),
        nonce: s(v, "nonce"),
        edited: s(v, "edited"),
        attachment_count: v
            .get("attachments")
            .and_then(Value::as_array)
            .map_or(0, |a| a.len() as u32),
        json: v.to_string(),
    }
}

fn messages_of(page: &zrzur_types::models::BulkMessageResponse) -> Vec<MessageInfo> {
    let v = to_value(page);
    let list = match &v {
        Value::Array(a) => a.clone(),
        Value::Object(o) => o
            .get("messages")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    list.iter().map(message_of).collect()
}

/// One socket event as the app sees it (`v` is the event serialised).
fn client_event_of(v: &Value, store: &Store) -> ClientEvent {
    let kind = s(v, "type").unwrap_or_default();
    match kind.as_str() {
        "Ready" => ClientEvent::Ready {
            servers: store.servers.len() as u32,
            channels: store.channels.len() as u32,
            users: store.users.len() as u32,
        },
        "Message" => ClientEvent::MessageCreated {
            message: message_of(v),
        },
        "MessageUpdate" => ClientEvent::MessageUpdated {
            channel_id: s(v, "channel").unwrap_or_default(),
            message_id: s(v, "id").unwrap_or_default(),
            json: v.to_string(),
        },
        "MessageDelete" => ClientEvent::MessageDeleted {
            channel_id: s(v, "channel").unwrap_or_default(),
            message_id: s(v, "id").unwrap_or_default(),
        },
        "ChannelStartTyping" | "ChannelStopTyping" => ClientEvent::Typing {
            channel_id: s(v, "id").unwrap_or_default(),
            user_id: s(v, "user").unwrap_or_default(),
            started: kind == "ChannelStartTyping",
        },
        _ => ClientEvent::Other {
            kind,
            json: v.to_string(),
        },
    }
}

// ------------------------------------------------------------------- client

/// One account on one Zrzur instance: REST calls, the live state and the
/// events socket. Create one per account; it is thread-safe.
///
/// A thin UniFFI shell over `zrzur_core::session::AppCore` (lane core,
/// step 8): the core owns the token, the state, the socket and the outbox;
/// each method forwards to it and converts the result to a record.
#[derive(uniffi::Object)]
pub struct ZrzurClient {
    core: AppCore,
    base_url: String,
    /// The core's event stream, until [`ZrzurClient::connect_events`] starts
    /// forwarding it.
    events: Mutex<Option<mpsc::UnboundedReceiver<CoreEvent>>>,
    /// Who gets the events (the last `connect_events` call's listener).
    listener: Arc<RwLock<Option<Arc<dyn EventListener>>>>,
}

impl ZrzurClient {
    fn store(&self) -> Arc<Mutex<Store>> {
        self.core
            .store()
            .expect("zrzur-ffi: the core keeps the state")
    }

    fn signed_in_api(&self) -> Result<Api> {
        self.core
            .api()
            .filter(|a| a.token().is_some())
            .ok_or(ZrzurError::NotSignedIn)
    }

    async fn config(&self) -> Result<InstanceConfig> {
        let core = self.core.clone();
        on_runtime(async move { core.fetch_config().await.map_err(Into::into) }).await
    }
}

fn error_of(f: Failure) -> ZrzurError {
    match f {
        Failure::Api(e) => e.into(),
        Failure::Task(message) if message == "not signed in" => ZrzurError::NotSignedIn,
        Failure::Task(message) => ZrzurError::Internal { message },
    }
}

/// One core event as the app sees it (`None`: nothing to tell).
fn client_event_of_core(event: CoreEvent, store: &Mutex<Store>) -> Option<ClientEvent> {
    Some(match event {
        CoreEvent::Gateway(GatewayEvent::Connecting(attempt)) => {
            ClientEvent::Connecting { attempt }
        }
        CoreEvent::Gateway(GatewayEvent::Resumed) => ClientEvent::Resumed,
        CoreEvent::Gateway(GatewayEvent::Disconnected { reason, retry_in }) => {
            ClientEvent::Disconnected {
                reason,
                retry_in_ms: retry_in.as_millis() as u64,
            }
        }
        CoreEvent::Gateway(GatewayEvent::LoggedOut) => ClientEvent::LoggedOut,
        // already applied to the state by the core
        CoreEvent::Gateway(GatewayEvent::Event(e)) => {
            client_event_of(&to_value(&*e), &store.lock())
        }
        CoreEvent::StartFailed(f) | CoreEvent::Error(f) => ClientEvent::Other {
            kind: "Error".into(),
            json: serde_json::json!({ "error": error_of(f).to_string() }).to_string(),
        },
        CoreEvent::Outbox { channel } => ClientEvent::Other {
            kind: "Outbox".into(),
            json: serde_json::json!({ "channel": channel }).to_string(),
        },
        // the socket's own copy follows (MessageCreated); pages, users and
        // members are in the state already
        _ => return None,
    })
}

#[uniffi::export]
impl ZrzurClient {
    /// A client for the API at `base_url` (e.g. `https://zrzur.com/api`,
    /// `http://127.0.0.1:54702`).
    #[uniffi::constructor]
    pub fn new(base_url: String) -> Arc<Self> {
        // reqwest's client is built inside the runtime's context
        let _guard = runtime().enter();
        // the phone app keeps its accounts and tokens itself (Keystore,
        // Keychain): the core's own files go to a temporary folder for now
        let platform = Platform::plain(std::env::temp_dir().join("zrzur-ffi"));
        let (core, events) = AppCore::new_with_store(platform);
        core.set_base(&base_url);
        Arc::new(Self {
            core,
            base_url,
            events: Mutex::new(Some(events)),
            listener: Arc::new(RwLock::new(None)),
        })
    }

    pub fn base_url(&self) -> String {
        self.base_url.clone()
    }

    /// Signs in with a session token the app already has (from its own
    /// sign-in screen, the system keychain or the account store). The token
    /// is kept in memory only; the core never writes it anywhere.
    pub fn set_session_token(&self, token: String) {
        self.core.set_session(&self.base_url, &token);
    }

    /// Forgets the token here and closes the socket (does not end the
    /// session on the server).
    pub fn clear_session(&self) {
        self.core.stop();
        self.core.set_base(&self.base_url);
    }

    pub fn is_signed_in(&self) -> bool {
        self.core.api().is_some_and(|a| a.token().is_some())
    }

    /// `GET /`: the instance's version and addresses. No account needed.
    pub async fn instance_info(&self) -> Result<InstanceInfo> {
        let c = self.config().await?;
        let raw = to_value(&c);
        Ok(InstanceInfo {
            version: c.version().to_owned(),
            ws_url: c.ws.clone(),
            app_url: c.app.clone(),
            files_url: c.files_url(),
            features_json: c.features.to_string(),
            json: raw.to_string(),
        })
    }

    /// `GET /users/@me`
    pub async fn fetch_me(&self) -> Result<UserInfo> {
        let api = self.signed_in_api()?;
        let me = on_runtime(async move { api.me().await.map_err(ZrzurError::from) }).await?;
        Ok(user_of(&to_value(&me)))
    }

    /// `GET /users/{id}`
    pub async fn fetch_user(&self, user_id: String) -> Result<UserInfo> {
        let api = self.signed_in_api()?;
        let u =
            on_runtime(async move { api.user(&user_id).await.map_err(ZrzurError::from) }).await?;
        Ok(user_of(&to_value(&u)))
    }

    /// `GET /servers/{id}`
    pub async fn fetch_server(&self, server_id: String) -> Result<ServerInfo> {
        let api = self.signed_in_api()?;
        let r = on_runtime(async move { api.server(&server_id).await.map_err(ZrzurError::from) })
            .await?;
        let v = to_value(&r);
        // `FetchServerResponse` is the server, or `{ server, channels }`
        Ok(server_of(v.get("server").unwrap_or(&v)))
    }

    /// `GET /channels/{id}`
    pub async fn fetch_channel(&self, channel_id: String) -> Result<ChannelInfo> {
        let api = self.signed_in_api()?;
        let c = on_runtime(async move { api.channel(&channel_id).await.map_err(ZrzurError::from) })
            .await?;
        Ok(channel_of(&to_value(&c)))
    }

    /// `GET /users/dms`: DMs and groups
    pub async fn fetch_dms(&self) -> Result<Vec<ChannelInfo>> {
        let api = self.signed_in_api()?;
        let list = on_runtime(async move { api.dms().await.map_err(ZrzurError::from) }).await?;
        Ok(list.iter().map(|c| channel_of(&to_value(c))).collect())
    }

    /// Servers you are in, in your order (from the socket's Ready; empty
    /// before [`ClientEvent::Ready`]).
    pub fn servers(&self) -> Vec<ServerInfo> {
        let store = self.store();
        let store = store.lock();
        store
            .ordered_servers()
            .into_iter()
            .map(|s| server_of(&to_value(s)))
            .collect()
    }

    /// A server's channels in sidebar order (from the state).
    pub fn channels(&self, server_id: String) -> Vec<ChannelInfo> {
        let store = self.store();
        let store = store.lock();
        let Some(server) = store.servers.get(&server_id) else {
            return Vec::new();
        };
        store
            .server_layout(server)
            .into_iter()
            .flat_map(|(_, ids)| ids)
            .filter_map(|id| store.channels.get(&id))
            .map(|c| channel_of(&to_value(c)))
            .collect()
    }

    /// A server's channel list grouped by category, as the web sidebar.
    pub fn channel_sections(&self, server_id: String) -> Vec<ChannelSection> {
        let store = self.store();
        let store = store.lock();
        let Some(server) = store.servers.get(&server_id) else {
            return Vec::new();
        };
        store
            .server_layout(server)
            .into_iter()
            .map(|(cat, ids)| ChannelSection {
                category_id: cat.as_ref().map(|c| c.0.clone()),
                title: cat.map(|c| c.1),
                channel_ids: ids,
            })
            .collect()
    }

    /// DMs and groups, newest activity first (from the state).
    pub fn conversations(&self) -> Vec<ChannelInfo> {
        let store = self.store();
        let store = store.lock();
        store
            .conversations()
            .into_iter()
            .map(|c| channel_of(&to_value(c)))
            .collect()
    }

    /// A user from the state, if known.
    pub fn cached_user(&self, user_id: String) -> Option<UserInfo> {
        self.store()
            .lock()
            .user(&user_id)
            .map(|u| user_of(&to_value(u)))
    }

    /// The name to show for a person (server nickname, display name, username).
    pub fn display_name(&self, user_id: String, server_id: Option<String>) -> String {
        self.store()
            .lock()
            .display_name(&user_id, server_id.as_deref())
    }

    /// `GET /channels/{id}/messages`: newest first, at most `limit` (1–100),
    /// older than `before` if given.
    pub async fn fetch_messages(
        &self,
        channel_id: String,
        limit: u32,
        before: Option<String>,
    ) -> Result<Vec<MessageInfo>> {
        let api = self.signed_in_api()?;
        if !(1..=100).contains(&limit) {
            return Err(ZrzurError::InvalidArgument {
                message: "limit must be 1–100".into(),
            });
        }
        let opts = zrzur_types::models::OptionsQueryMessages {
            limit: Some(limit as i64),
            before,
            after: None,
            sort: None,
            nearby: None,
            include_users: None,
        };
        let page = on_runtime(async move {
            api.messages(&channel_id, &opts)
                .await
                .map_err(ZrzurError::from)
        })
        .await?;
        Ok(messages_of(&page))
    }

    /// Sends a text message through the core's outbox (nonce, `@silent`,
    /// retried while offline) and returns it as the server stored it. On an
    /// error the message stays queued if it can still go out; an `Outbox`
    /// event tells when the queue changes.
    pub async fn send_message(&self, channel_id: String, content: String) -> Result<MessageInfo> {
        self.signed_in_api()?;
        let core = self.core.clone();
        let m = on_runtime(async move {
            core.send_and_wait(&channel_id, &content)
                .await
                .map_err(error_of)
        })
        .await?;
        Ok(message_of(&to_value(&m)))
    }

    /// Opens the events socket (reconnects and resumes by itself) and
    /// delivers every event to `listener`, after applying it to the state.
    /// Calling it again replaces the previous socket and listener.
    pub async fn connect_events(&self, listener: Arc<dyn EventListener>) -> Result<()> {
        self.signed_in_api()?;
        let ws = self.config().await?.ws;
        if ws.is_empty() {
            return Err(ZrzurError::Decode {
                message: "instance has no events socket (ws)".into(),
            });
        }
        *self.listener.write() = Some(listener);
        // the first call starts forwarding the core's stream (for the client's life)
        if let Some(mut events) = self.events.lock().take() {
            let (target, store) = (self.listener.clone(), self.store());
            runtime().spawn(async move {
                while let Some(event) = events.recv().await {
                    let Some(out) = client_event_of_core(event, &store) else {
                        continue;
                    };
                    let Some(l) = target.read().clone() else {
                        continue;
                    };
                    // a panic in foreign code must not end the event task
                    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| l.on_event(out)))
                        .is_err()
                    {
                        log::error!("zrzur-ffi: event listener panicked");
                    }
                }
            });
        }
        self.core.connect();
        Ok(())
    }

    /// Closes the events socket.
    pub fn disconnect_events(&self) {
        self.core.disconnect();
    }

    /// Tells others you are typing (or stopped).
    pub fn set_typing(&self, channel_id: String, typing: bool) {
        if typing {
            self.core.begin_typing(&channel_id)
        } else {
            self.core.end_typing(&channel_id)
        }
    }

    /// Your permission bits in a channel, from the state (the server's own
    /// calculation, `revolt-permissions`).
    pub fn channel_permissions(&self, channel_id: String) -> u64 {
        zrzur_core::permissions::channel_permissions(&self.store().lock(), &channel_id)
    }

    /// Your permission bits server-wide.
    pub fn server_permissions(&self, server_id: String) -> u64 {
        zrzur_core::permissions::server_permissions(&self.store().lock(), &server_id)
    }

    /// Whether you may do `permission` (e.g. `"SendMessage"`) in a channel.
    pub fn can(&self, channel_id: String, permission: String) -> Result<bool> {
        let p = parse_permission(&permission)?;
        Ok(zrzur_core::permissions::can(
            &self.store().lock(),
            &channel_id,
            p,
        ))
    }
}

// ---------------------------------------------------------------- pure calls

/// The library's version and the user agent it sends.
#[uniffi::export]
pub fn core_version() -> String {
    format!(
        "zrzur-ffi {} ({})",
        env!("CARGO_PKG_VERSION"),
        zrzur_core::api::USER_AGENT.as_str()
    )
}

fn parse_permission(name: &str) -> Result<zrzur_core::permissions::Permission> {
    serde_json::from_value(Value::String(name.to_owned())).map_err(|_| {
        ZrzurError::InvalidArgument {
            message: format!("unknown permission {name:?}"),
        }
    })
}

/// The bit of a channel permission by its server name (`"SendMessage"` → 4194304).
#[uniffi::export]
pub fn permission_value(permission: String) -> Result<u64> {
    Ok(parse_permission(&permission)? as u64)
}

/// Whether permission bits hold `permission` (all of its bits).
#[uniffi::export]
pub fn has_permission(permissions: u64, permission: String) -> Result<bool> {
    Ok(zrzur_core::permissions::has(
        permissions,
        parse_permission(&permission)?,
    ))
}

/// A message's Markdown as plain text (notifications, previews, search):
/// formatting dropped, spoilers hidden, unknown mentions kept as tokens.
#[uniffi::export]
pub fn markdown_to_plain_text(content: String) -> String {
    zrzur_markdown::parse(&content).plain_text()
}

/// A language Zrzur ships.
#[derive(Debug, Clone, uniffi::Record)]
pub struct LocaleInfo {
    /// `en`, `ar`, `de`, `fr`, `es`, `ru`, `zh-Hans`
    pub code: String,
    pub native_name: String,
    pub rtl: bool,
}

/// The seven languages, in the web's order.
#[uniffi::export]
pub fn available_locales() -> Vec<LocaleInfo> {
    zrzur_i18n::available()
        .iter()
        .map(|l| LocaleInfo {
            code: l.code().into(),
            native_name: l.native_name().into(),
            rtl: l.is_rtl(),
        })
        .collect()
}

fn locale_of(tag: &str) -> Result<zrzur_i18n::Locale> {
    zrzur_i18n::Locale::from_tag(tag).ok_or_else(|| ZrzurError::InvalidArgument {
        message: format!("unknown language {tag:?}"),
    })
}

/// The web app's translation of `msgid` (with an optional `msgctxt`) in a
/// language (`ar`, `de-AT`, `zh_CN`, …). Untranslated keys come back as is.
#[uniffi::export]
pub fn translate(locale: String, msgid: String, context: Option<String>) -> Result<String> {
    let i = zrzur_i18n::I18n::get(locale_of(&locale)?);
    Ok(match context {
        Some(ctx) => i.t_ctx(&ctx, &msgid).into_owned(),
        None => i.t(&msgid).into_owned(),
    })
}

/// [`translate`] with ICU arguments (`{0}`, `{name}`, plurals). An argument
/// that reads as a whole number is passed as a number, so plurals work.
#[uniffi::export]
pub fn translate_with(
    locale: String,
    msgid: String,
    context: Option<String>,
    args: HashMap<String, String>,
) -> Result<String> {
    let i = zrzur_i18n::I18n::get(locale_of(&locale)?);
    let args: Vec<(&str, zrzur_i18n::Arg<'_>)> = args
        .iter()
        .map(|(k, v)| {
            let arg = match v.parse::<i64>() {
                Ok(n) => zrzur_i18n::Arg::Int(n),
                Err(_) => zrzur_i18n::Arg::from(v.as_str()),
            };
            (k.as_str(), arg)
        })
        .collect();
    Ok(match context {
        Some(ctx) => i.t_ctx_args(&ctx, &msgid, &args),
        None => i.t_args(&msgid, &args),
    })
}

// ------------------------------------------------------------ notifications

/// A channel's notification level after the person's choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum NotifyLevel {
    All,
    Mention,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Presence {
    Online,
    Idle,
    Focus,
    Busy,
    Invisible,
}

/// The kind of channel a message arrived in, for notifications.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum NotifyChannelKind {
    SavedMessages,
    DirectMessage,
    Group,
    TextChannel,
}

/// Facts about a new message, as the web's NotificationsWorker checks them.
#[derive(Debug, Clone, uniffi::Record)]
pub struct NotificationFacts {
    pub self_id: Option<String>,
    pub author_id: Option<String>,
    pub channel_id: String,
    /// The channel open on screen
    pub viewing_channel_id: Option<String>,
    /// The app is in front and focused
    pub focused: bool,
    /// The app is visible
    pub visible: bool,
    pub author_blocked: bool,
    pub author_ignored: bool,
    /// None = the channel is not loaded yet
    pub channel_kind: Option<NotifyChannelKind>,
    pub channel_muted: bool,
    /// A message request not yet accepted
    pub pending_request: bool,
    /// The message mentions you (directly, a role you hold, @everyone/@online)
    pub mentioned: bool,
    pub level: NotifyLevel,
    pub presence: Presence,
}

/// Why a message stays quiet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum QuietReason {
    OwnOrReading,
    Blocked,
    Ignored,
    UnknownChannel,
    Muted,
    PendingRequest,
    LevelNone,
    NotMentioned,
    Busy,
    Focus,
    SavedMessages,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum NotificationDecision {
    /// Show a notification (and play the sound), permission allowing
    Notify,
    Quiet {
        reason: QuietReason,
    },
}

/// Whether a new message notifies (the web's rules, `zrzur-logic`).
#[uniffi::export]
pub fn notification_decision(facts: NotificationFacts) -> NotificationDecision {
    let f = notify::MessageFacts {
        self_id: facts.self_id.as_deref(),
        author_id: facts.author_id.as_deref(),
        channel_id: &facts.channel_id,
        viewing_channel_id: facts.viewing_channel_id.as_deref(),
        focused: facts.focused,
        visible: facts.visible,
        author_blocked: facts.author_blocked,
        author_ignored: facts.author_ignored,
        channel: facts.channel_kind.map(|k| match k {
            NotifyChannelKind::SavedMessages => notify::ChannelKind::SavedMessages,
            NotifyChannelKind::DirectMessage => notify::ChannelKind::DirectMessage,
            NotifyChannelKind::Group => notify::ChannelKind::Group,
            NotifyChannelKind::TextChannel => notify::ChannelKind::TextChannel,
        }),
        channel_muted: facts.channel_muted,
        pending_request: facts.pending_request,
        mentioned: facts.mentioned,
        level: match facts.level {
            NotifyLevel::All => notify::NotifyLevel::All,
            NotifyLevel::Mention => notify::NotifyLevel::Mention,
            NotifyLevel::None => notify::NotifyLevel::None,
        },
        presence: match facts.presence {
            Presence::Online => notify::Presence::Online,
            Presence::Idle => notify::Presence::Idle,
            Presence::Focus => notify::Presence::Focus,
            Presence::Busy => notify::Presence::Busy,
            Presence::Invisible => notify::Presence::Invisible,
        },
    };
    match notify::should_notify(&f) {
        Ok(()) => NotificationDecision::Notify,
        Err(q) => NotificationDecision::Quiet {
            reason: match q {
                notify::Quiet::OwnOrReading => QuietReason::OwnOrReading,
                notify::Quiet::Blocked => QuietReason::Blocked,
                notify::Quiet::Ignored => QuietReason::Ignored,
                notify::Quiet::UnknownChannel => QuietReason::UnknownChannel,
                notify::Quiet::Muted => QuietReason::Muted,
                notify::Quiet::PendingRequest => QuietReason::PendingRequest,
                notify::Quiet::LevelNone => QuietReason::LevelNone,
                notify::Quiet::NotMentioned => QuietReason::NotMentioned,
                notify::Quiet::Busy => QuietReason::Busy,
                notify::Quiet::Focus => QuietReason::Focus,
                notify::Quiet::SavedMessages => QuietReason::SavedMessages,
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_names() {
        assert_eq!(permission_value("SendMessage".into()).unwrap(), 1 << 22);
        assert!(has_permission(u64::MAX, "ManageServer".into()).unwrap());
        assert!(!has_permission(0, "ViewChannel".into()).unwrap());
        assert!(matches!(
            permission_value("Nope".into()),
            Err(ZrzurError::InvalidArgument { .. })
        ));
    }

    #[test]
    fn plain_text() {
        assert_eq!(markdown_to_plain_text("**hi** _there_".into()), "hi there");
    }

    #[test]
    fn locales() {
        assert_eq!(available_locales().len(), 7);
        assert!(translate("xx".into(), "Save".into(), None).is_err());
        assert!(
            !translate("ar".into(), "Save".into(), None)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn notify_rules() {
        let mut f = NotificationFacts {
            self_id: Some("me".into()),
            author_id: Some("you".into()),
            channel_id: "c".into(),
            viewing_channel_id: None,
            focused: false,
            visible: false,
            author_blocked: false,
            author_ignored: false,
            channel_kind: Some(NotifyChannelKind::TextChannel),
            channel_muted: false,
            pending_request: false,
            mentioned: false,
            level: NotifyLevel::All,
            presence: Presence::Online,
        };
        assert_eq!(
            notification_decision(f.clone()),
            NotificationDecision::Notify
        );
        f.presence = Presence::Busy;
        assert_eq!(
            notification_decision(f.clone()),
            NotificationDecision::Quiet {
                reason: QuietReason::Busy
            }
        );
        f.presence = Presence::Online;
        f.level = NotifyLevel::Mention;
        assert_eq!(
            notification_decision(f),
            NotificationDecision::Quiet {
                reason: QuietReason::NotMentioned
            }
        );
    }
}
