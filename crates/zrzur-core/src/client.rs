//! [`Client`]: the one entry point for anything built on Zrzur Core (bots,
//! tools, services, other clients).
//!
//! A `Client` is a thin, friendly layer over [`AppCore`] (the session the
//! desktop and phone apps use): the same outbox, uploads, socket and state,
//! with a builder, typed errors ([`Error`]) and an event stream ([`Events`]).
//! Everything runs on the core's one tokio runtime ([`crate::runtime()`]);
//! from a plain `fn main` use [`crate::block_on`].
//!
//! ```no_run
//! use zrzur_core::prelude::*;
//!
//! fn main() -> zrzur_core::Result<()> {
//!     zrzur_core::block_on(async {
//!         let client = Client::from_env()?; // ZRZUR_API, ZRZUR_TOKEN (ZRZUR_BOT=1 for a bot)
//!         let mut events = client.connect().await?; // waits for Ready
//!         for server in client.servers() {
//!             println!("{}", server.name);
//!         }
//!         while let Some(event) = events.next().await {
//!             if let Some(message) = event.message() {
//!                 println!("{}: {}", message.author, message.content.as_deref().unwrap_or(""));
//!             }
//!         }
//!         Ok(())
//!     })
//! }
//! ```
//!
//! For anything the `Client` has no shortcut for, [`Client::api`] gives the
//! whole typed REST API ([`crate::routes`], [`crate::routes_core`]) and
//! [`Client::core`] the session itself.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use tokio::sync::mpsc;

use crate::api::{Api, ApiError};
use crate::gateway::{GatewayEvent, ReadyFields};
use crate::models as v0;
use crate::platform::Platform;
use crate::routes::InstanceConfig;
use crate::session::{AppCore, CoreEvent, Failure};
use crate::store::Store;
use crate::types::EventV1;

/// The local development stack: set `ZRZUR_API` to it (or pass it to
/// [`ClientBuilder::api`]) to test against it. Without `ZRZUR_API` a client
/// talks to Zrzur's own server (Maher, 2026-12-16: everything on the
/// official API).
pub const LOCAL_API: &str = "http://127.0.0.1:54702";

/// How long [`Client::connect`] waits for the socket's `Ready`.
pub const READY_TIMEOUT: Duration = Duration::from_secs(30);

// ------------------------------------------------------------------ errors

/// Everything a [`Client`] call can fail with.
#[derive(Debug)]
pub enum Error {
    /// The REST API refused or could not be reached.
    Api(ApiError),
    /// No token: [`ClientBuilder::token`] was not called, or the session ended.
    NotSignedIn,
    /// An environment variable [`Client::from_env`] needs is missing.
    MissingEnv(&'static str),
    /// [`Client::events`] or [`Client::connect`] was already called: the
    /// stream has one reader.
    EventsTaken,
    /// The server ended the session (token revoked, signed out elsewhere).
    LoggedOut,
    /// The session could not start (the instance configuration failed).
    StartFailed(Failure),
    /// A background task of the core failed.
    Task(String),
    /// Waited too long (for `Ready`).
    Timeout,
    /// A local file could not be read.
    Io(std::io::Error),
    /// The instance has no file server, so nothing can be uploaded.
    NoFileServer,
    /// The message was empty.
    Empty,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Api(e) => write!(f, "{e}"),
            Error::NotSignedIn => write!(f, "not signed in (no token)"),
            Error::MissingEnv(name) => write!(f, "environment variable {name} is not set"),
            Error::EventsTaken => write!(f, "the event stream was already taken"),
            Error::LoggedOut => write!(f, "the server ended the session"),
            Error::StartFailed(e) => write!(f, "the session could not start: {e:?}"),
            Error::Task(e) => write!(f, "task failed: {e}"),
            Error::Timeout => write!(f, "timed out"),
            Error::Io(e) => write!(f, "{e}"),
            Error::NoFileServer => write!(f, "the instance has no file server"),
            Error::Empty => write!(f, "empty message"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Api(e) => Some(e),
            Error::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<ApiError> for Error {
    fn from(e: ApiError) -> Self {
        Error::Api(e)
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

impl From<Failure> for Error {
    fn from(e: Failure) -> Self {
        match e {
            Failure::Api(e) => Error::Api(e),
            Failure::Task(t) => Error::Task(t),
        }
    }
}

/// `Result` with the [`Client`]'s [`Error`].
pub type Result<T, E = Error> = std::result::Result<T, E>;

// ------------------------------------------------------------------- token

/// A user's session token or a bot's token. `Debug` never shows the secret.
#[derive(Clone, PartialEq, Eq)]
pub enum Token {
    /// A person's session token (`X-Session-Token`).
    User(String),
    /// A bot's token from the developer portal (`X-Bot-Token`).
    Bot(String),
}

impl Token {
    /// The token from the environment: `ZRZUR_TOKEN` (a user's), or a bot's
    /// when `ZRZUR_BOT` is `1`/`true`. `ZRZUR_BOT_TOKEN` alone also gives a
    /// bot's.
    pub fn from_env() -> Result<Self> {
        let flag = |name: &str| {
            std::env::var(name)
                .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                .unwrap_or(false)
        };
        if let Ok(t) = std::env::var("ZRZUR_TOKEN")
            && !t.trim().is_empty()
        {
            let t = t.trim().to_owned();
            return Ok(if flag("ZRZUR_BOT") {
                Token::Bot(t)
            } else {
                Token::User(t)
            });
        }
        if let Ok(t) = std::env::var("ZRZUR_BOT_TOKEN")
            && !t.trim().is_empty()
        {
            return Ok(Token::Bot(t.trim().to_owned()));
        }
        Err(Error::MissingEnv("ZRZUR_TOKEN"))
    }

    /// The secret itself.
    pub fn secret(&self) -> &str {
        match self {
            Token::User(t) | Token::Bot(t) => t,
        }
    }

    /// True for a bot's token.
    pub fn is_bot(&self) -> bool {
        matches!(self, Token::Bot(_))
    }
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.is_bot() {
            "Token::Bot(***)"
        } else {
            "Token::User(***)"
        })
    }
}

// ----------------------------------------------------------------- builder

/// Builds a [`Client`]: `Client::builder().api(url).token(token).build()`.
#[derive(Default)]
pub struct ClientBuilder {
    api: Option<String>,
    token: Option<Token>,
    platform: Option<Platform>,
    data_dir: Option<PathBuf>,
    no_state: bool,
    user_agent: Option<String>,
    ready: Option<ReadyFields>,
    intents: Option<u64>,
}

impl std::fmt::Debug for ClientBuilder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClientBuilder")
            .field("api", &self.api)
            .field("token", &self.token)
            .field("platform", &self.platform.is_some())
            .field("data_dir", &self.data_dir)
            .field("no_state", &self.no_state)
            .field("user_agent", &self.user_agent)
            .field("ready", &self.ready)
            .field("intents", &self.intents)
            .finish()
    }
}

impl ClientBuilder {
    /// The API address (`https://api.zrzur.com` by default, or [`LOCAL_API`]).
    pub fn api(mut self, url: impl Into<String>) -> Self {
        self.api = Some(url.into());
        self
    }

    /// The token to sign in with.
    pub fn token(mut self, token: Token) -> Self {
        self.token = Some(token);
        self
    }

    /// Shortcut for `.token(Token::User(..))`.
    pub fn user_token(self, token: impl Into<String>) -> Self {
        self.token(Token::User(token.into()))
    }

    /// Shortcut for `.token(Token::Bot(..))`.
    pub fn bot_token(self, token: impl Into<String>) -> Self {
        self.token(Token::Bot(token.into()))
    }

    /// The platform services (paths, secret store, notifications, idle,
    /// file reading). Default: [`Platform::plain`] in [`Self::data_dir`].
    pub fn platform(mut self, platform: Platform) -> Self {
        self.platform = Some(platform);
        self
    }

    /// Where the default platform keeps its files (saved accounts, the
    /// cached instance config). Default: `<temp>/zrzur-core`.
    pub fn data_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.data_dir = Some(dir.into());
        self
    }

    /// Do not keep the state ([`Store`]): for an app that applies the events
    /// to a state of its own (as the desktop app does). Default: kept.
    pub fn without_state(mut self) -> Self {
        self.no_state = true;
        self
    }

    /// The `User-Agent` sent with every request, e.g. `"my-bot/1.0"`.
    /// Default: `ZrzurCore/<version> (bot)` or `(client)`.
    pub fn user_agent(mut self, user_agent: impl Into<String>) -> Self {
        self.user_agent = Some(user_agent.into());
        self
    }

    /// Which parts of `Ready` the socket asks for. Default
    /// [`ReadyFields::app`] (users, servers, channels, members, emojis,
    /// voice states, unreads, policy changes);
    /// [`ReadyFields::server_default`] or [`ReadyFields::only`] for less.
    pub fn ready_fields(mut self, fields: ReadyFields) -> Self {
        self.ready = Some(fields);
        self
    }

    /// A bot's gateway intents ([`crate::gateway::Intents`] bits), e.g.
    /// `Intents::DEFAULT | Intents::MESSAGE_CONTENT` to read message text.
    /// Privileged ones must be switched on for the bot by its owner first.
    pub fn intents(mut self, intents: u64) -> Self {
        self.intents = Some(intents);
        self
    }

    /// A builder filled from the environment: `ZRZUR_API` (default
    /// [`crate::accounts::DEFAULT_API`], Zrzur's own server), the token of [`Token::from_env`], and `ZRZUR_INTENTS`
    /// (a number) when set. Add more and [`Self::build`].
    pub fn from_env() -> Result<Self> {
        let api =
            std::env::var("ZRZUR_API").unwrap_or_else(|_| crate::accounts::DEFAULT_API.to_owned());
        let mut b = ClientBuilder::default().api(api).token(Token::from_env()?);
        if let Some(i) = std::env::var("ZRZUR_INTENTS")
            .ok()
            .and_then(|v| v.trim().parse().ok())
        {
            b = b.intents(i);
        }
        Ok(b)
    }

    /// Makes the client. Nothing goes over the network yet; call
    /// [`Client::connect`] for the socket, or use [`Client::api`] at once.
    pub fn build(self) -> Result<Client> {
        let api_base = self
            .api
            .unwrap_or_else(|| crate::accounts::DEFAULT_API.to_owned());
        let platform = self.platform.unwrap_or_else(|| {
            Platform::plain(
                self.data_dir
                    .unwrap_or_else(|| std::env::temp_dir().join("zrzur-core")),
            )
        });
        // the TLS provider reqwest and the socket use (once per process; a
        // second call is a no-op, also when the app installed it already)
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let (core, events) = if self.no_state {
            AppCore::new(platform)
        } else {
            AppCore::new_with_store(platform)
        };
        if self.ready.is_some() || self.intents.is_some() {
            let mut ready = self.ready.unwrap_or_else(ReadyFields::app);
            if let Some(i) = self.intents {
                ready = ready.with_intents(i);
            }
            core.set_ready_fields(ready);
        }
        let is_bot = self.token.as_ref().is_some_and(Token::is_bot);
        let agent = self.user_agent.unwrap_or_else(|| {
            format!(
                "ZrzurCore/{} ({})",
                env!("CARGO_PKG_VERSION"),
                if is_bot { "bot" } else { "client" }
            )
        });
        match &self.token {
            Some(token) => {
                let api = {
                    let _guard = crate::runtime::runtime().enter();
                    Api::with_user_agent(&api_base, &agent)
                };
                let api = match token {
                    Token::User(t) => api.with_token(Some(t)),
                    Token::Bot(t) => api.with_bot_token(t),
                };
                core.set_session_api(&api_base, api);
            }
            None => core.set_base(&api_base),
        }
        Ok(Client {
            core,
            events: Arc::new(Mutex::new(Some(events))),
            api_base,
        })
    }
}

// ------------------------------------------------------------------ client

/// One signed-in session (a person or a bot). Cheap to clone: clones share
/// the session.
#[derive(Clone)]
pub struct Client {
    core: AppCore,
    events: Arc<Mutex<Option<mpsc::UnboundedReceiver<CoreEvent>>>>,
    api_base: String,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("api", &self.api_base)
            .field("signed_in", &self.core.api().is_some())
            .finish()
    }
}

impl Client {
    /// Starts a [`ClientBuilder`].
    pub fn builder() -> ClientBuilder {
        ClientBuilder::default()
    }

    /// A client from the environment: `ZRZUR_API` (default Zrzur's own server)
    /// and the token of [`Token::from_env`]. The token is never printed.
    pub fn from_env() -> Result<Self> {
        ClientBuilder::from_env()?.build()
    }

    /// The session underneath (outbox, uploads, accounts, socket control).
    pub fn core(&self) -> &AppCore {
        &self.core
    }

    /// The typed REST API of this session: every route of
    /// [`crate::routes`] and [`crate::routes_core`].
    pub fn api(&self) -> Result<Api> {
        self.core.api().ok_or(Error::NotSignedIn)
    }

    /// The API address.
    pub fn api_base(&self) -> &str {
        &self.api_base
    }

    /// The state built from `Ready` and every event since (servers,
    /// channels, users, members, messages seen). `None` with
    /// [`ClientBuilder::without_state`].
    pub fn store(&self) -> Option<Arc<Mutex<Store>>> {
        self.core.store()
    }

    /// Reads the state under its lock: `client.with_store(|s| s.servers.len())`.
    /// An empty state when the client keeps none.
    pub fn with_store<T>(&self, read: impl FnOnce(&Store) -> T) -> T {
        match self.core.store() {
            Some(store) => read(&store.lock()),
            None => read(&Store::new()),
        }
    }

    /// The instance's configuration (asked once, then kept).
    pub async fn config(&self) -> Result<InstanceConfig> {
        Ok(self.core.fetch_config().await?)
    }

    /// Who this token belongs to.
    pub async fn me(&self) -> Result<v0::User> {
        Ok(self.api()?.me().await?)
    }

    // --------------------------------------------------------------- events

    /// Takes the event stream and opens the socket, without waiting. The
    /// stream has one reader: a second call gives [`Error::EventsTaken`].
    pub fn events(&self) -> Result<Events> {
        if self.core.api().is_none() {
            return Err(Error::NotSignedIn);
        }
        let rx = self.events.lock().take().ok_or(Error::EventsTaken)?;
        self.core.connect();
        Ok(Events { rx })
    }

    /// Opens the socket and waits for `Ready` (at most [`READY_TIMEOUT`]):
    /// the state then holds the servers, channels and users. Returns the
    /// stream for what comes next.
    pub async fn connect(&self) -> Result<Events> {
        let mut events = self.events()?;
        let wait = async {
            while let Some(event) = events.next().await {
                match event {
                    CoreEvent::Gateway(GatewayEvent::Event(e))
                        if matches!(*e, EventV1::Ready { .. }) =>
                    {
                        return Ok(());
                    }
                    CoreEvent::Gateway(GatewayEvent::LoggedOut) => return Err(Error::LoggedOut),
                    CoreEvent::StartFailed(f) => return Err(Error::StartFailed(f)),
                    _ => {}
                }
            }
            Err(Error::Task("event stream closed".into()))
        };
        match tokio::time::timeout(READY_TIMEOUT, wait).await {
            Ok(Ok(())) => Ok(events),
            Ok(Err(e)) => Err(e),
            Err(_) => Err(Error::Timeout),
        }
    }

    /// Closes the socket (REST keeps working).
    pub fn disconnect(&self) {
        self.core.disconnect();
    }

    // ---------------------------------------------------------------- state

    /// The servers, in the person's order (from the state).
    pub fn servers(&self) -> Vec<v0::Server> {
        self.with_store(|s| s.ordered_servers().into_iter().cloned().collect())
    }

    /// The channels of a server, in the server's order (from the state).
    pub fn channels_of(&self, server: &str) -> Vec<v0::Channel> {
        self.with_store(|s| {
            let Some(srv) = s.servers.get(server) else {
                return vec![];
            };
            srv.channels
                .iter()
                .filter_map(|id| s.channels.get(id).cloned())
                .collect()
        })
    }

    /// Direct messages and groups (from the state).
    pub fn conversations(&self) -> Vec<v0::Channel> {
        self.with_store(|s| s.conversations().into_iter().cloned().collect())
    }

    /// The name to show for a user (nickname in `server` when given).
    pub fn display_name(&self, user: &str, server: Option<&str>) -> String {
        self.with_store(|s| s.display_name(user, server))
    }

    /// This session's user id, once `Ready` arrived.
    pub fn my_id(&self) -> Option<String> {
        self.with_store(|s| s.me.clone())
    }

    // ------------------------------------------------------------- messages

    /// The newest `limit` messages of a channel (at most 100), oldest first.
    /// Their authors are added to the state.
    pub async fn messages(&self, channel: &str, limit: u32) -> Result<Vec<v0::Message>> {
        let opts: v0::OptionsQueryMessages = serde_json::from_value(
            serde_json::json!({ "limit": limit.clamp(1, 100), "include_users": true }),
        )
        .map_err(|e| Error::Task(e.to_string()))?;
        let mut list = match self.api()?.messages(channel, &opts).await? {
            v0::BulkMessageResponse::JustMessages(m) => m,
            v0::BulkMessageResponse::MessagesAndUsers {
                messages, users, ..
            } => {
                // the authors join the state, so display_name knows them
                if let Some(store) = self.core.store() {
                    let mut store = store.lock();
                    for user in users {
                        store.upsert_user(user);
                    }
                }
                messages
            }
        };
        list.reverse();
        Ok(list)
    }

    /// Sends a text message through the outbox (nonce, `@silent`, retried
    /// while offline) and returns it as the server stored it.
    pub async fn send(&self, channel: &str, content: &str) -> Result<v0::Message> {
        self.core.send_text(channel, content).await
    }

    /// Replies to a message (mentioning its author when `mention`).
    pub async fn reply(
        &self,
        to: &v0::Message,
        content: &str,
        mention: bool,
    ) -> Result<v0::Message> {
        if content.trim().is_empty() {
            return Err(Error::Empty);
        }
        let data = v0::DataMessageSend {
            nonce: Some(crate::outbox::new_nonce()),
            content: Some(content.to_owned()),
            replies: Some(vec![v0::ReplyIntent {
                id: to.id.clone(),
                mention,
                fail_if_not_exists: None,
            }]),
            ..Default::default()
        };
        Ok(self.api()?.send_message(&to.channel, &data, None).await?)
    }

    /// Uploads a file to the file server and returns its id (for
    /// `attachments`, or as an avatar, icon … with another `tag`).
    pub async fn upload(
        &self,
        tag: &str,
        name: &str,
        bytes: &[u8],
        content_type: &str,
    ) -> Result<String> {
        let files = self
            .config()
            .await?
            .files_url()
            .ok_or(Error::NoFileServer)?;
        Ok(self
            .api()?
            .upload(&files, tag, name, bytes, content_type)
            .await?)
    }

    /// Sends a file from disk (with optional text) and returns the message.
    pub async fn send_file(
        &self,
        channel: &str,
        path: &Path,
        content: &str,
    ) -> Result<v0::Message> {
        let bytes = self.core.platform().files.read(path)?;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_owned();
        let id = self
            .upload("attachments", &name, &bytes, content_type_of(&name))
            .await?;
        let data = v0::DataMessageSend {
            nonce: Some(crate::outbox::new_nonce()),
            content: (!content.is_empty()).then(|| content.to_owned()),
            attachments: Some(vec![id]),
            ..Default::default()
        };
        Ok(self.api()?.send_message(channel, &data, None).await?)
    }

    /// Adds (or removes) a reaction.
    pub fn react(&self, channel: &str, message: &str, emoji: &str, add: bool) {
        self.core.react(channel, message, emoji, add);
    }

    /// Shows "typing…" in a channel (until a message is sent or
    /// [`AppCore::end_typing`]).
    pub fn typing(&self, channel: &str) {
        self.core.begin_typing(channel);
    }

    /// Ends the session here; the token stays valid on the server.
    pub fn stop(&self) {
        self.core.stop();
    }
}

/// A content type from a file name (the common ones; else
/// `application/octet-stream`).
pub fn content_type_of(name: &str) -> &'static str {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        "txt" | "md" | "log" => "text/plain",
        "json" => "application/json",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

// ------------------------------------------------------------------ events

/// What a [`Client`] receives, in order: the socket's server events, the
/// outbox, pages, errors. Same type the desktop app bridges.
pub type Event = CoreEvent;

/// The event stream of a [`Client`]. Read it with `events.next().await`,
/// or as a `futures::Stream`.
#[derive(Debug)]
pub struct Events {
    rx: mpsc::UnboundedReceiver<CoreEvent>,
}

impl Events {
    /// The next event; `None` when the client is gone.
    pub async fn next(&mut self) -> Option<Event> {
        self.rx.recv().await
    }

    /// The next server event (`EventV1`), skipping the rest.
    pub async fn next_server_event(&mut self) -> Option<EventV1> {
        loop {
            if let CoreEvent::Gateway(GatewayEvent::Event(e)) = self.next().await? {
                return Some(*e);
            }
        }
    }

    /// The next new message (from anyone, ours included).
    pub async fn next_message(&mut self) -> Option<v0::Message> {
        loop {
            if let EventV1::Message(m) = self.next_server_event().await? {
                return Some(m);
            }
        }
    }

    /// An event waiting now, without waiting (for a UI's frame loop).
    pub fn try_next(&mut self) -> Option<Event> {
        self.rx.try_recv().ok()
    }
}

impl futures_util::Stream for Events {
    type Item = Event;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Event>> {
        self.rx.poll_recv(cx)
    }
}

impl CoreEvent {
    /// The server event inside, if this is one.
    pub fn server_event(&self) -> Option<&EventV1> {
        match self {
            CoreEvent::Gateway(GatewayEvent::Event(e)) => Some(e),
            _ => None,
        }
    }

    /// The new message inside (a socket `Message` event, or one we sent).
    pub fn message(&self) -> Option<&v0::Message> {
        match self {
            CoreEvent::Gateway(GatewayEvent::Event(e)) => match e.as_ref() {
                EventV1::Message(m) => Some(m),
                _ => None,
            },
            CoreEvent::Sent(m) => Some(m),
            _ => None,
        }
    }

    /// True for the socket's `Ready` (the state is filled).
    pub fn is_ready(&self) -> bool {
        matches!(self.server_event(), Some(EventV1::Ready { .. }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_debug_hides_the_secret() {
        let t = Token::Bot("very-secret".into());
        assert_eq!(format!("{t:?}"), "Token::Bot(***)");
        assert!(!format!("{:?}", Token::User("abc".into())).contains("abc"));
    }

    #[test]
    fn builder_without_token_is_not_signed_in() {
        let dir = std::env::temp_dir().join("zrzur-core-client-test");
        let client = Client::builder()
            .api(LOCAL_API)
            .data_dir(&dir)
            .build()
            .unwrap();
        assert!(matches!(client.api(), Err(Error::NotSignedIn)));
        assert!(matches!(client.events(), Err(Error::NotSignedIn)));
        assert!(client.servers().is_empty());
        assert_eq!(client.api_base(), LOCAL_API);
    }

    #[test]
    fn bot_token_goes_to_a_bot_api() {
        let dir = std::env::temp_dir().join("zrzur-core-client-test");
        let client = Client::builder()
            .api(LOCAL_API)
            .data_dir(&dir)
            .bot_token("x")
            .build()
            .unwrap();
        let api = client.api().unwrap();
        assert!(api.is_bot());
        assert_eq!(api.token(), Some("x"));
        let agent = Client::builder()
            .api(LOCAL_API)
            .data_dir(&dir)
            .bot_token("x")
            .user_agent("my-bot/1")
            .build()
            .unwrap();
        assert!(agent.api().unwrap().is_bot());
        let user = Client::builder()
            .api(LOCAL_API)
            .data_dir(&dir)
            .user_token("y")
            .build()
            .unwrap();
        assert!(!user.api().unwrap().is_bot());
    }

    #[test]
    fn events_have_one_reader() {
        let dir = std::env::temp_dir().join("zrzur-core-client-test");
        let client = Client::builder()
            .api("http://127.0.0.1:9")
            .data_dir(&dir)
            .user_token("t")
            .build()
            .unwrap();
        let _first = client.events().unwrap();
        assert!(matches!(client.events(), Err(Error::EventsTaken)));
        client.stop();
    }

    #[test]
    fn content_types() {
        assert_eq!(content_type_of("a.PNG"), "image/png");
        assert_eq!(content_type_of("notes"), "application/octet-stream");
    }

    #[test]
    fn failure_maps_to_typed_errors() {
        assert!(matches!(
            Error::from(Failure::Task("x".into())),
            Error::Task(_)
        ));
        assert!(matches!(
            Error::from(Failure::Api(ApiError::Network("x".into()))),
            Error::Api(_)
        ));
    }
}
