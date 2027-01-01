//! [`AppCore`]: one signed-in session, without any drawing (core lane,
//! steps 3–5 of `native-test/inv/core-plan.md`, after Discord's Phoenix:
//! one Rust core, each platform's UI only draws).
//!
//! It owns the API client, the instance configuration, the events socket,
//! the outbox (messages on their way, with retries) and the uploads, and the
//! accounts on this device. Every result comes back as a [`CoreEvent`] on
//! one stream; the app applies it to what it shows (the desktop's GPUI
//! `AppState` bridges the stream with one task, a phone app through
//! `zrzur-ffi`). Network work runs on [`crate::runtime()`].
//!
//! The message state ([`crate::Store`]) stays with the app for now: views
//! read it every frame. Events carry what to apply to it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use parking_lot::{Mutex, RwLock};
use tokio::sync::mpsc;

use crate::accounts::{Account, Accounts};
use crate::api::{Api, ApiError};
use crate::gateway::{self, GatewayEvent, GatewayHandle, ReadyFields};
use crate::models as v0;
use crate::outbox::{self, Outcome, Pending, Status};
use crate::platform::Platform;
use crate::routes::InstanceConfig;
use crate::runtime;

/// Ends a session on the server in the background (secfix: written down
/// first and retried across restarts until the server confirms, see
/// [`crate::revoke`]).
fn end_on_server(platform: &Platform, api: Api, session_id: &str) {
    crate::revoke::end_on_server(
        platform.paths.clone(),
        platform.secure.clone(),
        api,
        session_id,
    );
}

// ------------------------------------------------------------------ events

/// Why an action failed.
#[derive(Clone, Debug)]
pub enum Failure {
    /// The API refused or could not be reached.
    Api(ApiError),
    /// The task itself failed (a panic); the text is for the log.
    Task(String),
}

/// What the core tells the app. Apply in order.
#[derive(Debug)]
pub enum CoreEvent {
    /// The instance's configuration (after [`AppCore::start`]).
    Config(Box<InstanceConfig>),
    /// The configuration could not be fetched: the session did not start.
    StartFailed(Failure),
    /// The socket: connecting, dropped, resumed, signed out, and every
    /// server event in order (apply them to the store).
    Gateway(GatewayEvent),
    /// The outbox or the uploads of `channel` changed: re-read
    /// [`AppCore::outbox`].
    Outbox { channel: String },
    /// A message we sent, as the server stored it: apply it like a socket
    /// `Message` event (the socket's copy follows and is the same).
    Sent(Box<v0::Message>),
    /// A page of messages (`newest`: the latest page, else an older one).
    /// `before`: the message an older page ends at (`None` for the newest page)
    Page {
        channel: String,
        page: v0::BulkMessageResponse,
        newest: bool,
        before: Option<String>,
    },
    /// A page request failed.
    PageFailed { channel: String, error: Failure },
    /// A user changed by one of our actions (friend request, block).
    User(Box<v0::User>),
    /// A direct message opened (or created) by [`AppCore::open_dm`].
    DmOpened(Box<v0::Channel>),
    /// A page of a server's members ([`AppCore::sync_members`], after joining it).
    Members(v0::AllMemberResponse),
    /// A member load of [`AppCore::sync_members`] ended (`ok`: every page
    /// came): [`crate::store::Store::end_member_sync`].
    MembersSynced {
        server: String,
        full: bool,
        ok: bool,
    },
    /// An action failed; show it.
    Error(Failure),
}

// ------------------------------------------------------------------- files

/// Where the bytes of a file to send come from.
#[derive(Clone, Debug)]
pub enum FileSource {
    /// A file on disk (or a content URI on a phone), read only when it is
    /// uploaded, through [`crate::platform::FileSource`].
    Path(PathBuf),
    /// Data already in memory (an image from the clipboard, a recording).
    Bytes(Arc<Vec<u8>>),
}

/// A file waiting in the composer or on its way with a message.
#[derive(Clone, Debug)]
pub struct OutgoingFile {
    pub name: String,
    pub size: u64,
    pub content_type: String,
    pub source: FileSource,
}

/// Why an upload stopped.
#[derive(Clone, Debug)]
pub enum UploadError {
    /// The file could not be read.
    Read,
    /// The instance has no file server.
    NoFileServer,
    /// The file server refused or could not be reached.
    Api(ApiError),
    Task(String),
}

/// The uploads of one pending message: its files, the ids of those up, and
/// what stopped them.
#[derive(Clone, Debug)]
pub struct UploadJob {
    pub files: Vec<OutgoingFile>,
    pub ids: Vec<String>,
    pub error: Option<UploadError>,
}

/// The biggest attachment (bytes) and the most files per message, from the
/// instance's limits (`features.limits.default`), like the web's
/// `limits().file_upload_size_limits.attachments`; 20 MB and 10 without.
pub fn attachment_limits(config: Option<&InstanceConfig>) -> (u64, usize) {
    let limits = config
        .and_then(|c| c.features.get("limits"))
        .and_then(|l| l.get("default"));
    let size = limits
        .and_then(|l| l.get("file_upload_size_limits"))
        .and_then(|f| f.get("attachments"))
        .and_then(|v| v.as_u64())
        .unwrap_or(20_000_000);
    let count = limits
        .and_then(|l| l.get("message_attachments"))
        .and_then(|v| v.as_u64())
        .unwrap_or(10) as usize;
    (size, count)
}

// ------------------------------------------------------------------ outbox

/// Messages on their way and their uploads: the state machine only (no
/// network), so it is tested on its own.
#[derive(Clone, Debug, Default)]
pub struct Outbox {
    /// Oldest first.
    pub pending: Vec<Pending>,
    /// Files uploading for a pending message, by its nonce.
    pub uploads: HashMap<String, UploadJob>,
}

/// What [`Outbox::retry`] asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Retry {
    /// Upload the files that are not up yet.
    Upload,
    /// Send it again.
    Send,
    Nothing,
}

impl Outbox {
    /// A new message: `@silent` taken off the front (web
    /// `takeSilentPrefix`). `None` when there is nothing to send.
    pub fn compose(
        channel: &str,
        content: &str,
        replies: Vec<(String, bool)>,
        has_files: bool,
    ) -> Option<Pending> {
        let content = content.trim();
        if content.is_empty() && !has_files {
            return None;
        }
        let (content, silent) = zrzur_logic::text::silent::take_silent_prefix(Some(content));
        let mut pending = Pending::new(channel, &content);
        pending.replies = replies;
        pending.silent = silent;
        Some(pending)
    }

    pub fn push(&mut self, pending: Pending) {
        self.pending.push(pending);
    }

    /// A message with files: it waits (`Sending`) until every file is up.
    pub fn push_with_files(&mut self, mut pending: Pending, files: Vec<OutgoingFile>) {
        pending.status = Status::Sending;
        self.uploads.insert(
            pending.nonce.clone(),
            UploadJob {
                files,
                ids: vec![],
                error: None,
            },
        );
        self.pending.push(pending);
    }

    /// The messages to send now, marked `Sending`.
    pub fn take_unsent(&mut self) -> Vec<Pending> {
        self.pending
            .iter_mut()
            .filter(|p| p.status == Status::Unsent)
            .map(|p| {
                p.status = Status::Sending;
                p.clone()
            })
            .collect()
    }

    /// The answer to a send. True when it must be tried again (`Wait`).
    pub fn settle(&mut self, nonce: &str, outcome: Outcome) -> bool {
        match outcome {
            Outcome::Sent => {
                self.pending.retain(|p| p.nonce != nonce);
                false
            }
            Outcome::Wait => match self.pending.iter_mut().find(|p| p.nonce == nonce) {
                Some(p) => {
                    p.status = Status::Unsent;
                    p.failures += 1;
                    true
                }
                None => false,
            },
            Outcome::Failed(error) => {
                if let Some(p) = self.pending.iter_mut().find(|p| p.nonce == nonce) {
                    p.status = Status::Failed { error };
                }
                false
            }
        }
    }

    /// "Retry" on a failed message: its uploads again if they stopped,
    /// else the send, with the failures count reset.
    pub fn retry(&mut self, nonce: &str) -> Retry {
        if let Some(job) = self.uploads.get_mut(nonce).filter(|j| j.error.is_some()) {
            job.error = None;
            if let Some(p) = self.pending.iter_mut().find(|p| p.nonce == nonce) {
                p.status = Status::Sending;
            }
            return Retry::Upload;
        }
        match self.pending.iter_mut().find(|p| p.nonce == nonce) {
            Some(p) => {
                p.status = Status::Unsent;
                p.failures = 0;
                Retry::Send
            }
            None => Retry::Nothing,
        }
    }

    pub fn discard(&mut self, nonce: &str) {
        self.pending.retain(|p| p.nonce != nonce);
        self.uploads.remove(nonce);
    }

    pub fn channel_of(&self, nonce: &str) -> Option<String> {
        self.pending
            .iter()
            .find(|p| p.nonce == nonce)
            .map(|p| p.channel.clone())
    }

    /// The files of a pending message not up yet (none when discarded).
    pub fn upload_todo(&self, nonce: &str) -> Vec<OutgoingFile> {
        self.uploads
            .get(nonce)
            .map(|j| j.files[j.ids.len()..].to_vec())
            .unwrap_or_default()
    }

    /// One file is up. False when the message was discarded meanwhile.
    pub fn upload_done(&mut self, nonce: &str, id: String) -> bool {
        match self.uploads.get_mut(nonce) {
            Some(job) => {
                job.ids.push(id);
                true
            }
            None => false,
        }
    }

    pub fn upload_failed(&mut self, nonce: &str, error: UploadError) {
        if let Some(job) = self.uploads.get_mut(nonce) {
            job.error = Some(error);
        }
    }

    /// Every file is up: the message takes their ids and goes out like any
    /// other. False when it was discarded meanwhile.
    pub fn uploads_complete(&mut self, nonce: &str) -> bool {
        let Some(job) = self.uploads.remove(nonce) else {
            return false;
        };
        match self.pending.iter_mut().find(|p| p.nonce == nonce) {
            Some(p) => {
                p.attachments = job.ids;
                p.status = Status::Unsent;
                true
            }
            None => false,
        }
    }

    pub fn clear(&mut self) {
        self.pending.clear();
        self.uploads.clear();
    }
}

// ----------------------------------------------------------------- AppCore

/// Friend and block actions (the web's user context menu).
#[derive(Clone, Copy, Debug)]
pub enum Relation {
    Request,
    Accept,
    Remove,
    Block,
    Unblock,
}

struct Inner {
    platform: Platform,
    events: mpsc::UnboundedSender<CoreEvent>,
    /// A new session (start, stop) makes results of the old one stale.
    generation: AtomicU64,
    api: RwLock<Option<Api>>,
    config: RwLock<Option<InstanceConfig>>,
    socket: Mutex<Option<GatewayHandle>>,
    online: AtomicBool,
    outbox: Mutex<Outbox>,
    accounts: Mutex<Accounts>,
    /// The API address of the session (set before any token, for
    /// [`AppCore::fetch_config`]).
    base: RwLock<String>,
    /// A new socket (connect, disconnect) ends the old socket's loop.
    socket_generation: AtomicU64,
    /// The state, when the core keeps it ([`AppCore::new_with_store`]: the
    /// phone apps); the desktop keeps its own in the UI.
    store: Option<Arc<Mutex<crate::Store>>>,
    /// [`AppCore::send_and_wait`] callers, by nonce.
    waiters: Mutex<HashMap<String, tokio::sync::oneshot::Sender<Result<v0::Message, Failure>>>>,
    /// The parts of `Ready` the socket asks for ([`AppCore::set_ready_fields`]).
    ready: RwLock<ReadyFields>,
    /// (lane e2ee) What every message passes through on its way out
    /// ([`AppCore::set_codec`]): end-to-end encryption.
    codec: RwLock<Option<Arc<dyn crate::codec::MessageCodec>>>,
}

/// One session's core; cheap to clone (all clones are the same session).
#[derive(Clone)]
pub struct AppCore {
    inner: Arc<Inner>,
}

/// Messages per page, as the web.
pub const PAGE: usize = 50;

/// Members a page when the member list loads (the web's `Server.MEMBER_PAGE`).
pub const MEMBER_PAGE: u32 = 1000;
/// Pages a member list load takes at most (`Server.MAX_SYNC_PAGES`).
pub const MAX_MEMBER_PAGES: usize = 10;

impl AppCore {
    /// A core with no session yet, and the stream of its events (one
    /// reader: the app's bridge).
    pub fn new(platform: Platform) -> (Self, mpsc::UnboundedReceiver<CoreEvent>) {
        Self::build(platform, None)
    }

    /// A core that also keeps the state ([`crate::Store`]): every event is
    /// applied to it before it is sent (the phone apps read it through
    /// `zrzur-ffi`).
    pub fn new_with_store(platform: Platform) -> (Self, mpsc::UnboundedReceiver<CoreEvent>) {
        Self::build(platform, Some(Arc::new(Mutex::new(crate::Store::new()))))
    }

    /// The state the core keeps, if it keeps one.
    pub fn store(&self) -> Option<Arc<Mutex<crate::Store>>> {
        self.inner.store.clone()
    }

    fn build(
        platform: Platform,
        store: Option<Arc<Mutex<crate::Store>>>,
    ) -> (Self, mpsc::UnboundedReceiver<CoreEvent>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let accounts = Accounts::load_from(platform.paths.as_ref());
        // (secfix) sign-outs the server has not confirmed yet: tried again now
        crate::revoke::retry_all(platform.paths.clone(), platform.secure.clone());
        let core = Self {
            inner: Arc::new(Inner {
                platform,
                events: tx,
                generation: AtomicU64::new(0),
                api: RwLock::new(None),
                config: RwLock::new(None),
                socket: Mutex::new(None),
                online: AtomicBool::new(false),
                outbox: Mutex::new(Outbox::default()),
                accounts: Mutex::new(accounts),
                base: RwLock::new(String::new()),
                socket_generation: AtomicU64::new(0),
                store,
                waiters: Mutex::new(HashMap::new()),
                ready: RwLock::new(ReadyFields::app()),
                codec: RwLock::new(None),
            }),
        };
        (core, rx)
    }

    pub fn platform(&self) -> &Platform {
        &self.inner.platform
    }

    /// (lane e2ee) Messages leave through `codec` (the web's
    /// `client.messageCodec`); `None` sends them as they are.
    pub fn set_codec(&self, codec: Option<Arc<dyn crate::codec::MessageCodec>>) {
        *self.inner.codec.write() = codec;
    }

    fn codec(&self) -> Option<Arc<dyn crate::codec::MessageCodec>> {
        self.inner.codec.read().clone()
    }

    fn generation(&self) -> u64 {
        self.inner.generation.load(Ordering::SeqCst)
    }

    /// Sends `event` if the session `generation` is still the current one.
    fn emit(&self, generation: u64, event: CoreEvent) {
        if self.generation() == generation {
            self.apply_to_store(&event);
            let _ = self.inner.events.send(event);
        }
    }

    /// The core's own state follows the event (when it keeps one).
    fn apply_to_store(&self, event: &CoreEvent) {
        let Some(store) = &self.inner.store else {
            return;
        };
        let mut store = store.lock();
        match event {
            CoreEvent::Gateway(GatewayEvent::Event(e)) => {
                store.apply((**e).clone());
            }
            CoreEvent::Sent(m) => {
                store.apply(crate::types::EventV1::Message((**m).clone()));
            }
            CoreEvent::Page {
                channel, before, ..
            } if !store.joins(channel, before.as_deref()) => {}
            CoreEvent::Page {
                channel,
                page,
                newest,
                ..
            } => {
                let (messages, users, members) = match page.clone() {
                    v0::BulkMessageResponse::JustMessages(m) => (m, vec![], vec![]),
                    v0::BulkMessageResponse::MessagesAndUsers {
                        messages,
                        users,
                        members,
                    } => (messages, users, members.unwrap_or_default()),
                };
                store.apply_page(channel, messages, users, members, PAGE, *newest);
            }
            CoreEvent::User(u) => store.upsert_user((**u).clone()),
            CoreEvent::DmOpened(c) => {
                store.channels.insert(c.id().to_owned(), (**c).clone());
            }
            CoreEvent::Members(page) => store.apply_members(page.clone()),
            CoreEvent::MembersSynced { server, full, ok } => {
                store.end_member_sync(server, *full, *ok)
            }
            _ => {}
        }
    }

    pub fn api(&self) -> Option<Api> {
        self.inner.api.read().clone()
    }

    pub fn config(&self) -> Option<InstanceConfig> {
        self.inner.config.read().clone()
    }

    /// Whether the socket is connected (Ready or resumed).
    pub fn online(&self) -> bool {
        self.inner.online.load(Ordering::SeqCst)
    }

    // ------------------------------------------------------------ accounts

    /// The accounts on this device (a copy).
    pub fn accounts(&self) -> Accounts {
        self.inner.accounts.lock().clone()
    }

    /// The saved token of an account (by [`Account::key`]), from the
    /// credential store.
    pub fn token_for(&self, key: &str) -> Option<String> {
        self.inner.platform.secure.get(key)
    }

    /// After a sign-in: the token into the credential store, the account
    /// into the list (as the current one), the list saved. An older session
    /// of the same account on this device (same server, same user) is ended
    /// on the server first; an account of another server is never touched.
    /// Returns the accounts dropped (past the limit, or an older entry of
    /// this account kept under another name), logged out here; the caller
    /// wipes what it keeps of them locally (by [`Account::key`]).
    pub fn remember(&self, api_base: &str, session: &v0::Session) -> Vec<Account> {
        let key = crate::accounts::account_key(api_base, &session.user_id);
        let origin = crate::accounts::origin_of(api_base);
        let (previous, legacy) = {
            let accounts = self.inner.accounts.lock();
            let previous = accounts.get(&key).cloned();
            // an entry saved before accounts were keyed by server: the same
            // user on the same server, under the bare user id
            let legacy = accounts
                .list
                .iter()
                .find(|a| {
                    a.key.is_empty()
                        && a.user_id == session.user_id
                        && a.key() != key
                        && crate::accounts::origin_of(&a.api) == origin
                })
                .cloned();
            (previous, legacy)
        };
        if let Some(previous) = previous
            && previous.session_id != session.id
            && previous.session_id != "dev"
            && let Some(old_token) = self.token_for(&key)
            && old_token != session.token
        {
            end_on_server(
                &self.inner.platform,
                Api::new(&previous.api).with_token(Some(&old_token)),
                &previous.session_id,
            );
        }
        if let Err(e) = self.inner.platform.secure.set(&key, &session.token) {
            log::error!("could not store the session in the credential store: {e}");
        }
        let mut accounts = self.inner.accounts.lock();
        let mut dropped = Vec::new();
        if let Some(old) = legacy {
            accounts.list.retain(|a| a.key() != old.key());
            dropped.push(old);
        }
        // (lane accounts) `session.name` is the device's name, not the
        // person's: the list learns how the account looks once it is open
        // ([`Self::describe_account`])
        dropped.extend(accounts.upsert(Account {
            api: api_base.to_owned(),
            user_id: session.user_id.clone(),
            key: if key == session.user_id {
                String::new()
            } else {
                key
            },
            session_id: session.id.clone(),
            name: String::new(),
            username: String::new(),
            avatar: None,
        }));
        accounts.save_to(self.inner.platform.paths.as_ref());
        drop(accounts);
        // past the limit: the one not opened longest is logged out here
        for old in &dropped {
            if old.session_id != "dev"
                && old.session_id != session.id
                && let Some(token) = self.token_for(old.key())
                && token != session.token
            {
                end_on_server(
                    &self.inner.platform,
                    Api::new(&old.api).with_token(Some(&token)),
                    &old.session_id,
                );
            }
            let _ = self.inner.platform.secure.delete(old.key());
        }
        dropped
    }

    /// (lane accounts) Remembers how the open account looks in the account
    /// list (the web's `describeActive`); saved only when it changed.
    pub fn describe_account(&self, key: &str, name: &str, username: &str, avatar: Option<&str>) {
        let mut accounts = self.inner.accounts.lock();
        if accounts.describe(key, name, username, avatar) {
            accounts.save_to(self.inner.platform.paths.as_ref());
        }
    }

    /// Makes another saved account (by [`Account::key`]) the current one
    /// (does not start it).
    pub fn select_account(&self, key: &str) -> Option<Account> {
        let mut accounts = self.inner.accounts.lock();
        let account = accounts.get(key).cloned()?;
        accounts.current = Some(account.key().to_owned());
        accounts.save_to(self.inner.platform.paths.as_ref());
        Some(account)
    }

    /// Drops an account (and its token); the current one stays current
    /// unless it is the one dropped (`keep_current` false picks the next).
    pub fn forget_account(&self, key: &str, keep_current: bool) {
        let mut accounts = self.inner.accounts.lock();
        let current = accounts.current.clone();
        accounts.remove_with(key, self.inner.platform.secure.as_ref());
        if keep_current && current.as_deref() != Some(key) {
            accounts.current = current;
        }
        accounts.save_to(self.inner.platform.paths.as_ref());
    }

    /// Logs out of a saved account that is not open (the web's
    /// `logoutSavedAccount`), then forgets it.
    pub fn log_out_saved(&self, key: &str) {
        let account = self.inner.accounts.lock().get(key).cloned();
        if let (Some(account), Some(token)) = (account, self.token_for(key)) {
            end_on_server(
                &self.inner.platform,
                Api::new(&account.api).with_token(Some(&token)),
                &account.session_id,
            );
        }
        self.forget_account(key, true);
    }

    /// (secfix) Tries the sign-outs the server has not confirmed yet again
    /// (the app calls this when the network is back; the socket's return
    /// does it too).
    pub fn retry_sign_outs(&self) {
        crate::revoke::retry_all(
            self.inner.platform.paths.clone(),
            self.inner.platform.secure.clone(),
        );
    }

    // ------------------------------------------------------------- session

    /// Starts a session with a token: the configuration, then the socket.
    /// Events of any earlier session stop here.
    pub fn start(&self, api_base: &str, token: &str) {
        self.set_session(api_base, token);
        self.connect();
    }

    /// The API address before any session ([`Self::fetch_config`]).
    pub fn set_base(&self, api_base: &str) {
        *self.inner.base.write() = api_base.to_owned();
    }

    /// Signs in for REST calls with a token, without the socket yet (a new
    /// session: results of an older one are dropped).
    pub fn set_session(&self, api_base: &str, token: &str) {
        self.stop_socket();
        self.inner.generation.fetch_add(1, Ordering::SeqCst);
        let _guard = runtime::runtime().enter();
        *self.inner.api.write() = Some(Api::new(api_base).with_token(Some(token)));
        self.set_base(api_base);
    }

    /// [`Self::set_session`] for a bot: the token goes out as `X-Bot-Token`.
    /// [`Self::connect`] then opens the socket as the bot.
    pub fn set_bot_session(&self, api_base: &str, token: &str) {
        let api = {
            let _guard = runtime::runtime().enter();
            Api::new(api_base).with_bot_token(token)
        };
        self.set_session_api(api_base, api);
    }

    /// [`Self::set_session`] with an [`Api`] made by the caller (a bot's,
    /// one with its own HTTP settings). A new session: results of an older
    /// one are dropped.
    pub fn set_session_api(&self, api_base: &str, api: Api) {
        self.stop_socket();
        self.inner.generation.fetch_add(1, Ordering::SeqCst);
        *self.inner.api.write() = Some(api);
        self.set_base(api_base);
    }

    /// The instance's configuration (asked once, then kept).
    pub async fn fetch_config(&self) -> Result<InstanceConfig, ApiError> {
        if let Some(c) = self.config() {
            return Ok(c);
        }
        let base = self.inner.base.read().clone();
        let config = Api::new(&base).config().await?;
        *self.inner.config.write() = Some(config.clone());
        Ok(config)
    }

    /// Which parts of `Ready` the next [`Self::connect`] asks for. Default
    /// [`ReadyFields::app`] (what the apps show); a bot may take
    /// [`ReadyFields::server_default`] or [`ReadyFields::only`].
    pub fn set_ready_fields(&self, fields: ReadyFields) {
        *self.inner.ready.write() = fields;
    }

    /// Closes the events socket (the session stays signed in for REST).
    pub fn disconnect(&self) {
        self.stop_socket();
    }

    /// Opens the events socket of the session: the configuration, then the
    /// socket, its events on the stream. A socket open before is closed.
    pub fn connect(&self) {
        self.stop_socket();
        let Some(token) = self.api().and_then(|a| a.token().map(str::to_owned)) else {
            return;
        };
        let api_base = self.inner.base.read().clone();
        let generation = self.generation();
        let socket_generation = self.inner.socket_generation.load(Ordering::SeqCst);
        let _guard = runtime::runtime().enter();
        let base = Api::new(&api_base);
        let core = self.clone();
        let cached = config_cache::load(&api_base);
        let cache_key = api_base.clone();
        let ready = self.inner.ready.read().clone();
        runtime::spawn(async move {
            // the last answer opens the socket at once (one round trip less);
            // a fresh one is asked beside and saved for next time
            let config = match cached {
                Some(c) => {
                    let (core, base) = (core.clone(), base.clone());
                    runtime::spawn(async move {
                        if let Ok(fresh) = base.config().await {
                            config_cache::save(&cache_key, &fresh);
                            if core.generation() == generation {
                                *core.inner.config.write() = Some(fresh.clone());
                                core.emit(generation, CoreEvent::Config(Box::new(fresh)));
                            }
                        }
                    });
                    c
                }
                None => match base.config().await {
                    Ok(c) => {
                        config_cache::save(&cache_key, &c);
                        c
                    }
                    Err(e) => {
                        core.emit(generation, CoreEvent::StartFailed(Failure::Api(e)));
                        return;
                    }
                },
            };
            if core.generation() != generation
                || core.inner.socket_generation.load(Ordering::SeqCst) != socket_generation
            {
                return;
            }
            *core.inner.config.write() = Some(config.clone());
            let ws = config.ws.clone();
            core.emit(generation, CoreEvent::Config(Box::new(config)));
            // the token goes over this socket: wss only (ws on this machine)
            if !crate::net_policy::ws_url_allowed(&ws) {
                log::warn!("events socket: the server's address is not wss; not opened");
                core.emit(
                    generation,
                    CoreEvent::StartFailed(Failure::Api(ApiError::Network(
                        "insecure events address".into(),
                    ))),
                );
                return;
            }
            let (handle, mut events) = gateway::spawn(&ws, &token, ready);
            *core.inner.socket.lock() = Some(handle);
            let mut synced = false;
            while let Some(event) = events.recv().await {
                if core.generation() != generation
                    || core.inner.socket_generation.load(Ordering::SeqCst) != socket_generation
                {
                    break;
                }
                let (flush, end) = match &event {
                    GatewayEvent::Connecting(_) | GatewayEvent::Disconnected { .. } => {
                        core.inner.online.store(false, Ordering::SeqCst);
                        (false, false)
                    }
                    GatewayEvent::Resumed => {
                        core.inner.online.store(true, Ordering::SeqCst);
                        core.retry_sign_outs();
                        (true, false)
                    }
                    GatewayEvent::Event(e)
                        if matches!(e.as_ref(), crate::types::EventV1::Ready { .. }) =>
                    {
                        core.inner.online.store(true, Ordering::SeqCst);
                        // synced settings: fetch on the session's first Ready, then
                        // send what changes here (the web's SyncWorker)
                        if !synced {
                            synced = true;
                            core.run_settings_sync(generation);
                        }
                        // (secfix) back online: unconfirmed sign-outs again
                        core.retry_sign_outs();
                        (true, false)
                    }
                    // settings changed on another device (SyncWorker, REMOTE->LOCAL)
                    GatewayEvent::Event(e)
                        if matches!(
                            e.as_ref(),
                            crate::types::EventV1::UserSettingsUpdate { .. }
                        ) =>
                    {
                        if let (
                            crate::types::EventV1::UserSettingsUpdate { update, .. },
                            Some(stores),
                        ) = (e.as_ref(), crate::stores::global())
                        {
                            if let Ok(v) = serde_json::to_value(update) {
                                stores.lock().consume_event(&v);
                            }
                        }
                        (false, false)
                    }
                    GatewayEvent::LoggedOut => (false, true),
                    GatewayEvent::Event(_) => (false, false),
                };
                core.emit(generation, CoreEvent::Gateway(event));
                if flush {
                    core.flush_outbox();
                }
                if end {
                    break;
                }
            }
        });
    }

    /// `SyncWorker`: the synced stores fetched, what waits sent, then what
    /// changes here sent every 5 s until the session ends. Only when the app
    /// loaded the stores (`stores::global_or_init`).
    fn run_settings_sync(&self, generation: u64) {
        let (Some(stores), Some(api)) = (crate::stores::global(), self.api()) else {
            return;
        };
        let core = self.clone();
        runtime::spawn(async move {
            crate::stores::initial_sync(stores, &api).await;
            crate::stores::sync_out(stores, &api).await;
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                if core.generation() != generation {
                    break;
                }
                crate::stores::sync_out(stores, &api).await;
            }
        });
    }

    fn stop_socket(&self) {
        self.inner.socket_generation.fetch_add(1, Ordering::SeqCst);
        if let Some(s) = self.inner.socket.lock().take() {
            s.stop();
        }
        self.inner.online.store(false, Ordering::SeqCst);
    }

    /// Ends the session here (socket stopped, outbox emptied); results still
    /// on their way are dropped. Does not log out on the server.
    pub fn stop(&self) {
        self.inner.generation.fetch_add(1, Ordering::SeqCst);
        self.stop_socket();
        *self.inner.api.write() = None;
        *self.inner.config.write() = None;
        // callers of send_and_wait get "session ended"
        self.inner.waiters.lock().clear();
        if let Some(store) = &self.inner.store {
            *store.lock() = crate::Store::new();
        }
        self.inner.outbox.lock().clear();
    }

    /// Logs out on the server (in the background, retried while offline),
    /// then [`Self::stop`].
    pub fn sign_out(&self) {
        if let Some(api) = self.api() {
            let session_id = self
                .inner
                .accounts
                .lock()
                .current()
                .map(|a| a.session_id.clone())
                .unwrap_or_default();
            end_on_server(&self.inner.platform, api, &session_id);
        }
        self.stop();
    }

    // -------------------------------------------------------------- socket

    pub fn socket_send(&self, message: crate::types::ClientMessage) {
        if let Some(s) = self.inner.socket.lock().as_ref() {
            s.send(message);
        }
    }

    /// Still in the activity of this chat
    pub fn activity_here(&self, channel: &str, session: &str) {
        if let Some(s) = self.inner.socket.lock().as_ref() {
            s.activity_here(channel, session);
        }
    }

    pub fn begin_typing(&self, channel: &str) {
        if let Some(s) = self.inner.socket.lock().as_ref() {
            s.begin_typing(channel);
        }
    }

    pub fn end_typing(&self, channel: &str) {
        if let Some(s) = self.inner.socket.lock().as_ref() {
            s.end_typing(channel);
        }
    }

    pub fn subscribe(&self, server: &str) {
        if let Some(s) = self.inner.socket.lock().as_ref() {
            s.subscribe(server);
        }
    }

    // -------------------------------------------------------------- outbox

    /// A copy of the outbox (messages on their way, uploads).
    pub fn outbox(&self) -> Outbox {
        self.inner.outbox.lock().clone()
    }

    /// The biggest attachment and the most files per message.
    pub fn attachment_limits(&self) -> (u64, usize) {
        attachment_limits(self.inner.config.read().as_ref())
    }

    /// Queues a message and sends it (the web's outbox). False when there
    /// was nothing to send.
    pub fn send(&self, channel: &str, content: &str, replies: Vec<(String, bool)>) -> bool {
        let Some(pending) = Outbox::compose(channel, content, replies, false) else {
            return false;
        };
        self.inner.outbox.lock().push(pending);
        self.end_typing(channel);
        self.flush_outbox();
        let _ = self.inner.events.send(CoreEvent::Outbox {
            channel: channel.to_owned(),
        });
        true
    }

    /// Sends a text message through the outbox and waits for the server's
    /// answer (the phone apps' `send_message`). On an error the message stays
    /// in the outbox when it can still go out (offline), and is retried.
    pub async fn send_and_wait(
        &self,
        channel: &str,
        content: &str,
    ) -> Result<v0::Message, Failure> {
        if self.api().is_none() {
            return Err(Failure::Task("not signed in".into()));
        }
        let Some(pending) = Outbox::compose(channel, content, vec![], false) else {
            return Err(Failure::Task("empty message".into()));
        };
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.inner.waiters.lock().insert(pending.nonce.clone(), tx);
        self.inner.outbox.lock().push(pending);
        self.end_typing(channel);
        self.flush_outbox();
        let _ = self.inner.events.send(CoreEvent::Outbox {
            channel: channel.to_owned(),
        });
        rx.await
            .unwrap_or_else(|_| Err(Failure::Task("session ended".into())))
    }

    /// [`Self::send_and_wait`] with the typed [`crate::Error`]:
    /// `NotSignedIn`, `Empty`, `Api(..)` instead of a [`Failure`] string.
    pub async fn send_text(&self, channel: &str, content: &str) -> crate::Result<v0::Message> {
        if self.api().is_none() {
            return Err(crate::Error::NotSignedIn);
        }
        if Outbox::compose(channel, content, vec![], false).is_none() {
            return Err(crate::Error::Empty);
        }
        self.send_and_wait(channel, content)
            .await
            .map_err(crate::Error::from)
    }

    /// Queues a message with files: they upload one after the other
    /// (`POST {files}/attachments`), then the message goes out through the
    /// outbox with their ids.
    pub fn send_with_files(
        &self,
        channel: &str,
        content: &str,
        replies: Vec<(String, bool)>,
        files: Vec<OutgoingFile>,
    ) {
        if files.is_empty() {
            self.send(channel, content, replies);
            return;
        }
        let Some(pending) = Outbox::compose(channel, content, replies, true) else {
            return;
        };
        let nonce = pending.nonce.clone();
        self.inner.outbox.lock().push_with_files(pending, files);
        self.end_typing(channel);
        self.run_upload(nonce);
        let _ = self.inner.events.send(CoreEvent::Outbox {
            channel: channel.to_owned(),
        });
    }

    pub fn retry(&self, nonce: &str) {
        let (what, channel) = {
            let mut outbox = self.inner.outbox.lock();
            (outbox.retry(nonce), outbox.channel_of(nonce))
        };
        match what {
            Retry::Upload => self.run_upload(nonce.to_owned()),
            Retry::Send => self.flush_outbox(),
            Retry::Nothing => {}
        }
        if let Some(channel) = channel {
            let _ = self.inner.events.send(CoreEvent::Outbox { channel });
        }
    }

    pub fn discard(&self, nonce: &str) {
        let channel = {
            let mut outbox = self.inner.outbox.lock();
            let channel = outbox.channel_of(nonce);
            outbox.discard(nonce);
            channel
        };
        if let Some(channel) = channel {
            let _ = self.inner.events.send(CoreEvent::Outbox { channel });
        }
    }

    /// Sends every unsent message (after a delay for those that failed).
    pub fn flush_outbox(&self) {
        let Some(api) = self.api() else { return };
        let generation = self.generation();
        let todo = self.inner.outbox.lock().take_unsent();
        for pending in todo {
            let (core, api) = (self.clone(), api.clone());
            runtime::spawn(async move {
                if pending.failures > 0 {
                    tokio::time::sleep(outbox::retry_delay(pending.failures)).await;
                }
                // (lane e2ee) through the codec: encrypted in an encrypted chat
                let codec = core.codec();
                let encoded = match &codec {
                    Some(codec) => codec.encode(pending.channel.clone(), pending.body()).await,
                    // (security M1) no codec (the server says encryption is
                    // off, or none was made): never readable text into a
                    // chat known to be encrypted
                    None if crate::known_encrypted::has(&pending.channel) => {
                        Err(crate::known_encrypted::REQUIRED.to_owned())
                    }
                    None => Ok(pending.body()),
                };
                let sent = match encoded {
                    Ok(json) => match serde_json::from_value::<v0::DataMessageSend>(json) {
                        Ok(body) => api.send_message(&pending.channel, &body, None).await,
                        Err(e) => {
                            log::error!("bad message body: {e}");
                            return;
                        }
                    },
                    Err(kind) => Err(crate::codec::error_of_kind(&kind)),
                };
                let outcome = match sent {
                    Ok(message) => {
                        if let Some(codec) = &codec {
                            codec.sent(&message);
                        }
                        if let Some(w) = core.inner.waiters.lock().remove(&pending.nonce) {
                            let _ = w.send(Ok(message.clone()));
                        }
                        core.emit(generation, CoreEvent::Sent(Box::new(message)));
                        Outcome::Sent
                    }
                    Err(e) => {
                        log::warn!("send failed: {e:?}");
                        // a waiting caller hears of it now; the message stays
                        // queued (retried while offline) unless refused
                        if let Some(w) = core.inner.waiters.lock().remove(&pending.nonce) {
                            let _ = w.send(Err(Failure::Api(e.clone())));
                        }
                        outbox::outcome_of_error(&e)
                    }
                };
                if core.generation() != generation {
                    return;
                }
                if let Outcome::Failed(error) = &outcome {
                    log::warn!("message refused by the server: {error}");
                }
                let again = core.inner.outbox.lock().settle(&pending.nonce, outcome);
                if again && core.online() {
                    core.flush_outbox();
                }
                core.emit(
                    generation,
                    CoreEvent::Outbox {
                        channel: pending.channel.clone(),
                    },
                );
            });
        }
    }

    /// Uploads the files of a pending message that are not up yet, then
    /// sends it.
    fn run_upload(&self, nonce: String) {
        let generation = self.generation();
        let channel = self
            .inner
            .outbox
            .lock()
            .channel_of(&nonce)
            .unwrap_or_default();
        let (Some(api), Some(base)) = (self.api(), self.config().and_then(|c| c.files_url()))
        else {
            self.inner
                .outbox
                .lock()
                .upload_failed(&nonce, UploadError::NoFileServer);
            return;
        };
        let todo = self.inner.outbox.lock().upload_todo(&nonce);
        let core = self.clone();
        runtime::spawn(async move {
            for file in todo {
                // discarded while uploading: stop
                if core.generation() != generation
                    || !core.inner.outbox.lock().uploads.contains_key(&nonce)
                {
                    return;
                }
                let bytes = match &file.source {
                    FileSource::Path(p) => match core.inner.platform.files.read(p) {
                        Ok(b) => Arc::new(b),
                        Err(_) => {
                            core.inner
                                .outbox
                                .lock()
                                .upload_failed(&nonce, UploadError::Read);
                            core.emit(generation, CoreEvent::Outbox { channel });
                            return;
                        }
                    },
                    FileSource::Bytes(b) => b.clone(),
                };
                match api
                    .upload(&base, "attachments", &file.name, &bytes, &file.content_type)
                    .await
                {
                    Ok(id) => {
                        if !core.inner.outbox.lock().upload_done(&nonce, id) {
                            return;
                        }
                        core.emit(
                            generation,
                            CoreEvent::Outbox {
                                channel: channel.clone(),
                            },
                        );
                    }
                    Err(e) => {
                        log::warn!("upload failed: {e:?}");
                        core.inner
                            .outbox
                            .lock()
                            .upload_failed(&nonce, UploadError::Api(e));
                        core.emit(generation, CoreEvent::Outbox { channel });
                        return;
                    }
                }
            }
            if core.generation() != generation {
                return;
            }
            // every file is up: the message goes out like any other
            if core.inner.outbox.lock().uploads_complete(&nonce) {
                core.flush_outbox();
            }
            core.emit(generation, CoreEvent::Outbox { channel });
        });
    }

    // ------------------------------------------------------------ messages

    /// Fetches a page of messages (`before`: older than that id; `None`:
    /// the newest page).
    pub fn fetch_page(&self, channel: &str, before: Option<String>) {
        let Some(api) = self.api() else { return };
        let generation = self.generation();
        let (core, channel) = (self.clone(), channel.to_owned());
        runtime::spawn(async move {
            let newest = before.is_none();
            let until = before.clone();
            let opts: v0::OptionsQueryMessages = match serde_json::from_value(serde_json::json!({
                "limit": PAGE, "before": before, "include_users": true
            })) {
                Ok(o) => o,
                Err(e) => {
                    log::error!("message page options: {e}");
                    return;
                }
            };
            let event = match api.messages(&channel, &opts).await {
                Ok(page) => CoreEvent::Page {
                    channel,
                    page,
                    newest,
                    before: until,
                },
                Err(e) => CoreEvent::PageFailed {
                    channel,
                    error: Failure::Api(e),
                },
            };
            core.emit(generation, event);
        });
    }

    /// Runs `call` with the session's API; an error becomes
    /// [`CoreEvent::Error`], a value goes through `then`.
    fn act<T, F, Fut>(&self, call: F, then: impl FnOnce(T) -> Option<CoreEvent> + Send + 'static)
    where
        F: FnOnce(Api) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = Result<T, ApiError>> + Send + 'static,
        T: Send + 'static,
    {
        let Some(api) = self.api() else { return };
        let generation = self.generation();
        let core = self.clone();
        runtime::spawn(async move {
            match call(api).await {
                Ok(v) => {
                    if let Some(event) = then(v) {
                        core.emit(generation, event);
                    }
                }
                Err(e) => core.emit(generation, CoreEvent::Error(Failure::Api(e))),
            }
        });
    }

    /// Marks a channel read up to `message` on the server (quietly).
    pub fn ack(&self, channel: &str, message: &str) {
        let Some(api) = self.api() else { return };
        let (c, m) = (channel.to_owned(), message.to_owned());
        runtime::spawn(async move {
            let _ = api.ack(&c, &m).await;
        });
    }

    /// Marks every channel of a server read on the server (quietly).
    pub fn ack_server(&self, server: &str) {
        let Some(api) = self.api() else { return };
        let s = server.to_owned();
        runtime::spawn(async move {
            let _ = api.ack_server(&s).await;
        });
    }

    /// Adds (`add`) or removes our reaction.
    pub fn react(&self, channel: &str, message: &str, emoji: &str, add: bool) {
        let (c, m, e) = (channel.to_owned(), message.to_owned(), emoji.to_owned());
        self.act(
            move |api| async move {
                if add {
                    api.react(&c, &m, &e).await
                } else {
                    api.unreact(&c, &m, &e).await
                }
            },
            |_| None,
        );
    }

    pub fn delete_message(&self, channel: &str, message: &str) {
        let (c, m) = (channel.to_owned(), message.to_owned());
        self.act(
            move |api| async move { api.delete_message(&c, &m).await },
            |_| None,
        );
    }

    pub fn edit_message(&self, channel: &str, message: &str, content: &str) {
        let (c, m) = (channel.to_owned(), message.to_owned());
        // (lane e2ee) an encrypted message is edited encrypted
        let codec = self.codec();
        let text = content.to_owned();
        self.act(
            move |api| async move {
                let json = match codec {
                    Some(codec) => codec
                        .encode_edit(c.clone(), m.clone(), text)
                        .await
                        .map_err(|k| crate::codec::error_of_kind(&k))?,
                    None if crate::known_encrypted::has(&c) => {
                        return Err(crate::codec::error_of_kind(
                            crate::known_encrypted::REQUIRED,
                        ));
                    }
                    None => serde_json::json!({ "content": text }),
                };
                let body = serde_json::from_value::<v0::DataEditMessage>(json)
                    .map_err(|e| ApiError::Decode(e.to_string()))?;
                api.edit_message(&c, &m, &body).await
            },
            |_| None,
        );
    }

    pub fn relation(&self, action: Relation, user: &str) {
        let u = user.to_owned();
        self.act(
            move |api| async move {
                match action {
                    Relation::Request => api.send_friend_request(&u).await,
                    Relation::Accept => api.accept_friend(&u).await,
                    Relation::Remove => api.remove_friend(&u).await,
                    Relation::Block => api.block(&u).await,
                    Relation::Unblock => api.unblock(&u).await,
                }
            },
            |user| Some(CoreEvent::User(Box::new(user))),
        );
    }

    /// Opens (or creates) the direct message with someone.
    pub fn open_dm(&self, user: &str) {
        let u = user.to_owned();
        self.act(
            move |api| async move { api.open_dm(&u).await },
            |c| Some(CoreEvent::DmOpened(Box::new(c))),
        );
    }

    /// The members of a server (our own membership after joining it).
    pub fn fetch_members(&self, server: &str) {
        self.sync_members(server, false);
    }

    /// Loads a server's member list a page at a time (the web's
    /// `Server.syncMembers`): [`MEMBER_PAGE`] members a page, at most
    /// [`MAX_MEMBER_PAGES`] pages; `exclude_offline` (a large server) only
    /// the online ones. Each page comes as [`CoreEvent::Members`], then
    /// [`CoreEvent::MembersSynced`]. Call it after
    /// [`crate::store::Store::begin_member_sync`] said so.
    pub fn sync_members(&self, server: &str, exclude_offline: bool) {
        let full = !exclude_offline;
        let generation = self.generation();
        let (core, s) = (self.clone(), server.to_owned());
        let Some(api) = self.api() else {
            core.emit(
                generation,
                CoreEvent::MembersSynced {
                    server: s,
                    full,
                    ok: false,
                },
            );
            return;
        };
        runtime::spawn(async move {
            let mut after: Option<String> = None;
            let mut ok = true;
            for _ in 0..MAX_MEMBER_PAGES {
                match api
                    .members_page_of(&s, MEMBER_PAGE, after.as_deref(), exclude_offline)
                    .await
                {
                    Ok(mut page) => {
                        after = page.next.take();
                        core.emit(generation, CoreEvent::Members(page));
                        if after.is_none() {
                            break;
                        }
                    }
                    Err(e) => {
                        log::warn!("member list of {s}: {e}");
                        ok = false;
                        break;
                    }
                }
            }
            core.emit(
                generation,
                CoreEvent::MembersSynced {
                    server: s,
                    full,
                    ok,
                },
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> OutgoingFile {
        OutgoingFile {
            name: name.into(),
            size: 3,
            content_type: "text/plain".into(),
            source: FileSource::Bytes(Arc::new(vec![1, 2, 3])),
        }
    }

    #[test]
    fn compose_takes_silent_and_skips_empty() {
        assert!(Outbox::compose("C", "   ", vec![], false).is_none());
        assert!(Outbox::compose("C", "", vec![], true).is_some());
        let p = Outbox::compose("C", "@silent hi", vec![("M".into(), false)], false).unwrap();
        assert!(p.silent);
        assert_eq!(p.content, "hi");
        assert_eq!(p.replies.len(), 1);
        assert_eq!(p.status, Status::Unsent);
    }

    #[test]
    fn outbox_retry_cycle() {
        let mut o = Outbox::default();
        let p = Outbox::compose("C", "hi", vec![], false).unwrap();
        let nonce = p.nonce.clone();
        o.push(p);
        let sent = o.take_unsent();
        assert_eq!(sent.len(), 1);
        assert_eq!(o.pending[0].status, Status::Sending);
        // nothing twice while on its way
        assert!(o.take_unsent().is_empty());
        // offline: back to unsent, one failure more, to be tried again
        assert!(o.settle(&nonce, Outcome::Wait));
        assert_eq!(o.pending[0].status, Status::Unsent);
        assert_eq!(o.pending[0].failures, 1);
        assert_eq!(
            outbox::retry_delay(o.pending[0].failures),
            std::time::Duration::from_secs(2)
        );
        o.take_unsent();
        assert!(o.settle(&nonce, Outcome::Wait));
        assert_eq!(o.pending[0].failures, 2);
        assert_eq!(
            outbox::retry_delay(o.pending[0].failures),
            std::time::Duration::from_secs(4)
        );
        // refused: stays, failed
        o.take_unsent();
        assert!(!o.settle(&nonce, Outcome::Failed("TooLong".into())));
        assert_eq!(
            o.pending[0].status,
            Status::Failed {
                error: "TooLong".into()
            }
        );
        // "Retry": unsent again, failures reset
        assert_eq!(o.retry(&nonce), Retry::Send);
        assert_eq!(o.pending[0].failures, 0);
        assert_eq!(o.take_unsent().len(), 1);
        // sent: gone
        assert!(!o.settle(&nonce, Outcome::Sent));
        assert!(o.pending.is_empty());
        // an answer for a message no longer here changes nothing
        assert!(!o.settle(&nonce, Outcome::Wait));
        assert_eq!(o.retry(&nonce), Retry::Nothing);
    }

    #[test]
    fn uploads_then_send() {
        let mut o = Outbox::default();
        let p = Outbox::compose("C", "files", vec![], true).unwrap();
        let nonce = p.nonce.clone();
        o.push_with_files(p, vec![file("a"), file("b")]);
        // waits for the files
        assert!(o.take_unsent().is_empty());
        assert_eq!(o.upload_todo(&nonce).len(), 2);
        assert!(o.upload_done(&nonce, "A".into()));
        assert_eq!(o.upload_todo(&nonce).len(), 1);
        o.upload_failed(&nonce, UploadError::Read);
        // retry goes back to the upload of what is left
        assert_eq!(o.retry(&nonce), Retry::Upload);
        assert!(o.uploads[&nonce].error.is_none());
        assert_eq!(
            o.upload_todo(&nonce)
                .iter()
                .map(|f| f.name.as_str())
                .collect::<Vec<_>>(),
            ["b"]
        );
        assert!(o.upload_done(&nonce, "B".into()));
        assert!(o.uploads_complete(&nonce));
        assert!(o.uploads.is_empty());
        let sent = o.take_unsent();
        assert_eq!(sent[0].attachments, ["A", "B"]);
        assert_eq!(sent[0].body()["attachments"][1], "B");
    }

    #[test]
    fn discarded_while_uploading() {
        let mut o = Outbox::default();
        let p = Outbox::compose("C", "x", vec![], true).unwrap();
        let nonce = p.nonce.clone();
        o.push_with_files(p, vec![file("a")]);
        o.discard(&nonce);
        assert!(!o.upload_done(&nonce, "A".into()));
        assert!(!o.uploads_complete(&nonce));
        assert!(o.pending.is_empty());
    }

    #[test]
    fn upload_limits_from_config() {
        assert_eq!(attachment_limits(None), (20_000_000, 10));
        let config: InstanceConfig = serde_json::from_value(serde_json::json!({
            "ws": "ws://x",
            "features": { "limits": { "default": {
                "file_upload_size_limits": { "attachments": 5_000_000u64 },
                "message_attachments": 4
            } } }
        }))
        .unwrap();
        assert_eq!(attachment_limits(Some(&config)), (5_000_000, 4));
        let partial: InstanceConfig = serde_json::from_value(
            serde_json::json!({ "ws": "ws://x", "features": { "limits": { "default": {} } } }),
        )
        .unwrap();
        assert_eq!(attachment_limits(Some(&partial)), (20_000_000, 10));
    }

    #[test]
    fn accounts_through_the_core() {
        let dir = std::env::temp_dir().join(format!("zrzur-core-session-{}", std::process::id()));
        let (core, _rx) = AppCore::new(Platform::plain(dir.clone()));
        let session: v0::Session = serde_json::from_value(serde_json::json!({
            "_id": "S1", "user_id": "U1", "token": "T1", "name": "desk", "last_seen": "2026-12-15T00:00:00Z"
        }))
        .unwrap();
        core.remember("http://api", &session);
        let key = crate::accounts::account_key("http://api", "U1");
        assert_eq!(core.token_for(&key).as_deref(), Some("T1"));
        assert_eq!(
            core.accounts().current().map(|a| a.api.as_str()),
            Some("http://api")
        );
        // a second core on the same folder sees the list (not the token: memory store)
        let (again, _rx2) = AppCore::new(Platform::plain(dir.clone()));
        assert_eq!(again.accounts().list.len(), 1);
        core.forget_account(&key, true);
        assert!(core.accounts().list.is_empty());
        assert!(core.token_for(&key).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn another_server_never_reaches_an_account() {
        let dir =
            std::env::temp_dir().join(format!("zrzur-core-session-origin-{}", std::process::id()));
        let (core, _rx) = AppCore::new(Platform::plain(dir.clone()));
        let session = |id: &str, token: &str| -> v0::Session {
            serde_json::from_value(serde_json::json!({
                "_id": id, "user_id": "U1", "token": token, "name": "desk", "last_seen": "2026-12-15T00:00:00Z"
            }))
            .unwrap()
        };
        core.remember(crate::accounts::DEFAULT_API, &session("S1", "REAL"));
        // a server answering with the same user id gets an account of its own
        let dropped = core.remember("https://evil.example", &session("S2", "EVIL"));
        assert!(dropped.is_empty());
        assert_eq!(core.token_for("U1").as_deref(), Some("REAL"));
        let evil = crate::accounts::account_key("https://evil.example", "U1");
        assert_eq!(core.token_for(&evil).as_deref(), Some("EVIL"));
        assert_eq!(core.accounts().list.len(), 2);
        assert_eq!(
            core.accounts().current().map(|a| a.key().to_owned()),
            Some(evil.clone())
        );
        // nothing of the real account was ended: no sign-out waits for it
        assert!(crate::revoke::pending(core.platform().paths.as_ref()).is_empty());
        core.forget_account(&evil, false);
        assert_eq!(core.accounts().current.as_deref(), Some("U1"));
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The instance config (`GET /`) as last answered, per API address, in the
/// folder the app sets with [`config_cache::set_dir`] (none set: no cache).
pub mod config_cache {
    use std::path::PathBuf;
    use std::sync::OnceLock;

    use crate::InstanceConfig;

    static DIR: OnceLock<PathBuf> = OnceLock::new();

    pub fn set_dir(dir: PathBuf) {
        let _ = DIR.set(dir);
    }

    fn file(api: &str) -> Option<PathBuf> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        api.trim_end_matches('/').hash(&mut h);
        Some(
            DIR.get()?
                .join(format!("instance-{:016x}.json", h.finish())),
        )
    }

    pub fn load(api: &str) -> Option<InstanceConfig> {
        serde_json::from_str(&std::fs::read_to_string(file(api)?).ok()?).ok()
    }

    pub fn save(api: &str, config: &InstanceConfig) {
        if let (Some(f), Ok(text)) = (file(api), serde_json::to_string(config)) {
            let _ = std::fs::write(f, text);
        }
    }
}
