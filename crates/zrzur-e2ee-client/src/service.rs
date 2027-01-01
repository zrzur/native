//! End-to-end encryption of direct messages and private groups (0023): the
//! web client's `components/client/e2ee/E2ee.ts`, step for step.
//!
//! One [`E2ee`] per signed-in account. It holds the keys ([`Keys`], the
//! web's Worker), follows every chat's MLS group through the server's
//! delivery service, and is the core's message codec: messages sent in an
//! encrypted chat leave as ciphertext, encrypted messages are read here.
//!
//! Where the keys are: in this process's memory only. The server keeps the
//! bundle key wrapped (by the 12 recovery words or a passkey) and every
//! locked blob. Locking, signing out, or 30 minutes without use drops them.
//! To stay unlocked across a restart (the web's reload of a tab), one more
//! wrap of the bundle key under a random secret is kept for 12 hours in the
//! OS credential store, deleted on lock and sign-out.
//!
//! Nothing here logs text, keys or ciphertext: only what kind of step failed.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use serde_json::{Value, json};
use zeroize::Zeroizing;
use zrzur_core::api::{Api, ApiError};
use zrzur_core::platform::{IdleSource, SecureStore};
use zrzur_core::runtime;
use zrzur_types::EventV1;

use crate::keys::{KeyError, Keys, Read};
use crate::wire::{self, ArchiveEntry, ClaimedPackage, WelcomeOut, Wire, Wrap, from_b64, to_b64};

/// Where encryption stands on this device (the web's `E2eeStatus`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// The server has encryption off
    Unavailable,
    /// Checking
    Loading,
    /// This account has not switched it on
    Off,
    /// Switched on, keys not unlocked on this device
    Locked,
    /// Being unlocked
    Unlocking,
    /// Unlocked: encrypted chats work here
    Unlocked,
}

/// What the app hears from encryption
#[derive(Debug)]
pub enum Event {
    Status(Status),
    /// A message was read (`Some`) or cannot be read on this device (`None`)
    Text {
        channel: String,
        message: String,
        text: Option<String>,
    },
    /// This chat is known to be encrypted (its bar, the call lock)
    Encrypted(String),
    /// Look again for encrypted messages without text (after an unlock,
    /// or after joining `Some(chat)`)
    Rescan(Option<String>),
    /// Locked: forget every decrypted text
    Locked,
    /// A call in `channel` moves to the key of `epoch` (0029)
    CallKey {
        channel: String,
        epoch: u64,
        key: Zeroizing<Vec<u8>>,
    },
}

/// An encrypted message to read
#[derive(Clone, Debug)]
pub struct Sealed {
    pub channel: String,
    pub id: String,
    pub author: String,
    pub epoch: u64,
    pub device: String,
    pub data: String,
}

/// What this device made of a message
#[derive(Clone, Debug, PartialEq)]
pub enum Decoded {
    Pending,
    Text(String),
    Failed,
}

/// A chat as the app knows it: a DM or a group and who is in it
#[derive(Clone, Debug, Default)]
pub struct Chat {
    /// `DirectMessage` or `Group` (anything else is never encrypted)
    pub private: bool,
    pub recipients: Vec<String>,
}

/// Why an encryption step failed (the web's `E2eeSendError` and friends)
#[derive(Debug, Clone)]
pub enum Failure {
    /// Locked here (sending into an encrypted chat)
    Locked,
    /// The chat's group could not be joined or changed
    NotReady,
    /// Files cannot be sent encrypted yet (phase 3)
    Files,
    /// The words do not open the bundle key
    Words,
    Keys(KeyError),
    Api(ApiError),
}

impl Failure {
    /// The server error type the outbox and the error texts know
    pub fn kind(&self) -> String {
        match self {
            Failure::Files => "FileTypeNotAllowed".into(),
            Failure::Api(e) => e.kind().unwrap_or_else(|| "E2eeRequired".into()),
            _ => "E2eeRequired".into(),
        }
    }
}

impl From<KeyError> for Failure {
    fn from(e: KeyError) -> Self {
        Failure::Keys(e)
    }
}

impl From<ApiError> for Failure {
    fn from(e: ApiError) -> Self {
        Failure::Api(e)
    }
}

type Res<T> = Result<T, Failure>;

/// KeyPackages kept waiting on the server for this device
const KEY_PACKAGES: u64 = 20;
/// How long an unlocked device waits without use before it locks
pub const IDLE_LOCK: Duration = Duration::from_secs(30 * 60);
/// How often a chat's members are compared with the people in it
const SYNC_EVERY: Duration = Duration::from_secs(30);
/// How long a restart stays unlocked after the unlock it came from
pub const RESUME_FOR: Duration = Duration::from_secs(12 * 60 * 60);
/// Plaintext format inside the ciphertext
const FORMAT: u64 = 1;
/// Marks the local wrap; never a real passkey's credential id (the web's `RESUME_ID`)
const RESUME_ID: &[u8] = b"zrzur-tab-resume";

/// The keys and the device's saved-state version: one step at a time
struct Held {
    keys: Keys,
    version: u64,
}

struct Setup {
    words: Zeroizing<String>,
    recovery_wrap: Vec<u8>,
    keys: Keys,
}

type Emit = Arc<dyn Fn(Event) + Send + Sync>;

struct Inner {
    wire: Wire,
    account: String,
    /// The session id: the device id of a device made before random ids
    session: String,
    available: bool,
    emit: Emit,
    secure: Option<Arc<dyn SecureStore>>,
    idle: Option<Arc<dyn IdleSource>>,
    status: Mutex<Status>,
    /// The web's Worker and its queue: every MLS step holds this
    held: tokio::sync::Mutex<Option<Held>>,
    /// This device's id once opened (others see it)
    device: Mutex<String>,
    /// A lock makes every step started before it stale
    generation: AtomicU64,
    outgoing: Mutex<HashMap<String, String>>,
    texts: Mutex<HashMap<String, (String, Decoded)>>,
    pending: Mutex<Vec<Sealed>>,
    decode_scheduled: AtomicBool,
    encryptable: Mutex<HashMap<String, (Instant, bool)>>,
    encrypted: Mutex<HashSet<String>>,
    last_sync: Mutex<HashMap<String, Instant>>,
    chats: Mutex<HashMap<String, Chat>>,
    archive_queue: Mutex<Vec<(String, String)>>,
    archive_scheduled: AtomicBool,
    save_scheduled: AtomicBool,
    call_watch: Mutex<HashMap<String, u64>>,
    setup: Mutex<Option<Setup>>,
    last_use: Mutex<Instant>,
    resumed: AtomicBool,
}

/// One account's encryption; cheap to clone.
#[derive(Clone)]
pub struct E2ee {
    inner: Arc<Inner>,
}

/// A new device id: `D` and 26 Crockford base32 characters (the web's `newDeviceId`)
pub fn new_device_id() -> String {
    const ALPHABET: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let mut random = [0u8; 26];
    getrandom::fill(&mut random).expect("system randomness");
    let mut out = String::from("D");
    out.extend(random.iter().map(|b| ALPHABET[(b & 31) as usize] as char));
    out
}

/// The 12 groups of 5 digits both people compare (the web's `safetyCode`)
pub fn safety_digits(code: &[u8]) -> Option<String> {
    if code.len() < 30 {
        return None;
    }
    let mut digits = Vec::new();
    let mut i = 0.0f64;
    while i + 2.0 < 30.0 {
        let at = i.floor() as usize;
        let value =
            ((code[at] as u32) << 16 | (code[at + 1] as u32) << 8 | code[at + 2] as u32) % 100_000;
        digits.push(format!("{value:05}"));
        i += 2.5;
    }
    digits.truncate(12);
    Some(digits.join(" "))
}

/// The claimed KeyPackages that may join this chat's group, with their
/// bytes: only those whose MLS identity (read from the KeyPackage itself,
/// not from what the server says about it) is the claimed `user:device` of
/// one of the chat's `people`. Anything else is skipped with a warning.
fn accepted_packages<'a>(
    claimed: &'a [ClaimedPackage],
    people: &[String],
) -> Vec<(&'a ClaimedPackage, Vec<u8>)> {
    let mut out = Vec::new();
    for kp in claimed {
        let Some(data) = from_b64(&kp.data) else {
            continue;
        };
        let Some(identity) = crate::keys::key_package_identity(&data) else {
            log::warn!("e2ee: skipped a claimed key package that could not be read");
            continue;
        };
        let (account, device) = identity.split_once(':').unwrap_or((identity.as_str(), ""));
        if !people.iter().any(|p| p == account) {
            log::warn!("e2ee: skipped a claimed key package whose account is not in the chat");
            continue;
        }
        if account != kp.user || device != kp.device {
            log::warn!("e2ee: skipped a claimed key package for another device than listed");
            continue;
        }
        out.push((kp, data));
    }
    out
}

/// The accounts with a resume entry on this device (the credential store
/// cannot list its entries), so a start can sweep them (security M2)
const RESUME_INDEX: &str = "zrzur-e2ee-resume-index";

fn resume_index(store: &dyn SecureStore) -> Vec<String> {
    store
        .get(RESUME_INDEX)
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn resume_index_edit(store: &dyn SecureStore, account: &str, add: bool) {
    let mut list = resume_index(store);
    let had = list.iter().any(|a| a == account);
    if add == had {
        return;
    }
    if add {
        list.push(account.to_owned());
    } else {
        list.retain(|a| a != account);
    }
    let _ = if list.is_empty() {
        store.delete(RESUME_INDEX)
    } else {
        store.set(RESUME_INDEX, &json!(list).to_string())
    };
}

/// (security M2) At start: drop the staying-unlocked entries of accounts
/// no longer on this device (removed, or signed out before the app could
/// lock) and those past [`RESUME_FOR`]. `live`: the accounts on this device,
/// as `zrzur_core::accounts::account_key` names them.
pub fn sweep_resume(store: &dyn SecureStore, live: &[String]) {
    let now = now_ms();
    for account in resume_index(store) {
        let key = format!("zrzur-e2ee-resume:{account}");
        let fresh = store
            .get(&key)
            .and_then(|raw| serde_json::from_str::<Value>(&Zeroizing::new(raw)).ok())
            .and_then(|v| v.get("t").and_then(Value::as_u64))
            .is_some_and(|t| {
                now.saturating_sub(t) <= RESUME_FOR.as_millis() as u64 && t <= now + 60_000
            });
        if !fresh || !live.iter().any(|a| *a == account) {
            let _ = store.delete(&key);
            resume_index_edit(store, &account, false);
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl E2ee {
    /// `available`: the server's `features.e2ee`. `emit` is called from the
    /// core runtime.
    pub fn new(
        api: Api,
        account: &str,
        session: &str,
        available: bool,
        emit: impl Fn(Event) + Send + Sync + 'static,
        secure: Option<Arc<dyn SecureStore>>,
        idle: Option<Arc<dyn IdleSource>>,
    ) -> Self {
        let e2ee = E2ee {
            inner: Arc::new(Inner {
                wire: Wire { api },
                account: account.to_owned(),
                session: session.to_owned(),
                available,
                emit: Arc::new(emit),
                secure,
                idle,
                status: Mutex::new(Status::Loading),
                held: tokio::sync::Mutex::new(None),
                device: Mutex::new(String::new()),
                generation: AtomicU64::new(0),
                outgoing: Mutex::default(),
                texts: Mutex::default(),
                pending: Mutex::default(),
                decode_scheduled: AtomicBool::new(false),
                encryptable: Mutex::default(),
                encrypted: Mutex::default(),
                last_sync: Mutex::default(),
                chats: Mutex::default(),
                archive_queue: Mutex::default(),
                archive_scheduled: AtomicBool::new(false),
                save_scheduled: AtomicBool::new(false),
                call_watch: Mutex::default(),
                setup: Mutex::default(),
                last_use: Mutex::new(Instant::now()),
                resumed: AtomicBool::new(false),
            }),
        };
        e2ee.start_idle_watch();
        e2ee
    }

    // ------------------------------------------------------------- state

    pub fn status(&self) -> Status {
        *self.inner.status.lock()
    }

    fn set_status(&self, status: Status) {
        let changed = {
            let mut s = self.inner.status.lock();
            let changed = *s != status;
            *s = status;
            changed
        };
        if changed {
            (self.inner.emit)(Event::Status(status));
        }
    }

    fn emit(&self, event: Event) {
        (self.inner.emit)(event);
    }

    fn device(&self) -> String {
        let d = self.inner.device.lock().clone();
        if d.is_empty() {
            self.inner.session.clone()
        } else {
            d
        }
    }

    fn me(&self) -> String {
        format!("{}:{}", self.inner.account, self.device())
    }

    /// The account this encryption belongs to
    pub fn account(&self) -> &str {
        &self.inner.account
    }

    /// Whether a chat is known here to be encrypted
    pub fn is_encrypted(&self, channel: &str) -> bool {
        self.inner.encrypted.lock().contains(channel)
    }

    fn mark_encrypted(&self, channel: &str) {
        if self.inner.encrypted.lock().insert(channel.to_owned()) {
            self.emit(Event::Encrypted(channel.to_owned()));
        }
    }

    /// What this device made of a message, if anything yet
    pub fn decoded(&self, message: &str) -> Option<Decoded> {
        self.inner.texts.lock().get(message).map(|(_, d)| d.clone())
    }

    /// An encrypted message was edited: its new ciphertext is read again
    pub fn forget(&self, message: &str) {
        self.inner.texts.lock().remove(message);
    }

    /// The app tells who is in a chat (Ready, a chat opened, someone joined or left)
    pub fn set_chat(&self, channel: &str, chat: Chat) {
        self.inner.chats.lock().insert(channel.to_owned(), chat);
    }

    /// Someone used the app: the idle lock starts again
    pub fn touch(&self) {
        *self.inner.last_use.lock() = Instant::now();
    }

    fn start_idle_watch(&self) {
        let weak = Arc::downgrade(&self.inner);
        runtime::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(60)).await;
                let Some(inner) = weak.upgrade() else { return };
                let e2ee = E2ee { inner };
                if e2ee.status() != Status::Unlocked {
                    continue;
                }
                // an encrypted call is use: it needs the keys for every new epoch
                if !e2ee.inner.call_watch.lock().is_empty() {
                    e2ee.touch();
                    continue;
                }
                // use = a key or the pointer anywhere on this computer (the
                // OS's idle time), or an encryption step here; whichever is newer
                let app = e2ee.inner.last_use.lock().elapsed();
                let idle = match e2ee.inner.idle.as_ref().and_then(|i| i.idle_for()) {
                    Some(os) => os.min(app),
                    None => app,
                };
                if idle >= IDLE_LOCK {
                    e2ee.lock();
                }
            }
        });
    }

    /// Find out whether this account switched encryption on (each Ready)
    pub async fn refresh(&self) {
        if self.status() == Status::Unlocked {
            return;
        }
        if !self.inner.available {
            return self.set_status(Status::Unavailable);
        }
        // a restart of an app that was unlocked: open at once from the
        // local wrap, without waiting for the bundle check
        if self.has_resume() && self.resume().await {
            return;
        }
        match self.inner.wire.bundle().await {
            Ok(Some(_)) => self.set_status(Status::Locked),
            Ok(None) => self.set_status(Status::Off),
            Err(_) => self.set_status(Status::Locked),
        }
    }

    // ------------------------------------------------------------ set up

    /// Switching encryption on, step 1: new keys and the 12 words to show
    /// once. Nothing reaches the server before [`E2ee::finish_setup`].
    pub fn begin_setup(&self) -> Res<Zeroizing<String>> {
        let mut keys = Keys::new(&self.inner.account);
        let (words, recovery_wrap) = keys.create()?;
        *self.inner.setup.lock() = Some(Setup {
            words: words.clone(),
            recovery_wrap,
            keys,
        });
        Ok(words)
    }

    /// The words of the setup in progress (to check some of them)
    pub fn setup_words(&self) -> Vec<String> {
        self.inner
            .setup
            .lock()
            .as_ref()
            .map(|s| s.words.split(' ').map(str::to_owned).collect())
            .unwrap_or_default()
    }

    pub fn setup_in_progress(&self) -> bool {
        self.inner.setup.lock().is_some()
    }

    /// Give up a setup in progress
    pub fn cancel_setup(&self) {
        *self.inner.setup.lock() = None;
    }

    /// Switching encryption on, last step: the words were written down.
    /// `ticket`: the person confirmed who they are. `start_over`: the words
    /// and passkeys were lost; new keys replace the old ones and this
    /// session goes on as a new device.
    pub async fn finish_setup(&self, ticket: &str, start_over: bool) -> Res<()> {
        let Some(setup) = self.inner.setup.lock().take() else {
            return Err(Failure::NotReady);
        };
        let wraps = vec![Wrap {
            kind: "recovery".into(),
            credential_id: None,
            data: to_b64(&setup.recovery_wrap),
        }];
        if let Err(e) = self.inner.wire.save_bundle(&wraps, ticket).await {
            // keep the setup: the person may try the confirmation again
            *self.inner.setup.lock() = Some(setup);
            return Err(e.into());
        }
        let mut held = self.inner.held.lock().await;
        if start_over {
            self.inner.wire.drop_device().await?;
        }
        let mut h = Held {
            keys: setup.keys,
            version: 0,
        };
        self.new_device(&mut h).await?;
        *held = Some(h);
        drop(held);
        self.after_unlock().await;
        Ok(())
    }

    /// New recovery words (the old ones stop working); `ticket` confirms who it is
    pub async fn renew_words(&self, ticket: &str) -> Res<Zeroizing<String>> {
        let (words, wrap) = {
            let held = self.inner.held.lock().await;
            let h = held.as_ref().ok_or(Failure::Locked)?;
            h.keys.new_recovery_wrap()?
        };
        let bundle = self.inner.wire.bundle().await?.unwrap_or_default();
        let mut wraps: Vec<Wrap> = bundle.into_iter().filter(|w| w.kind == "passkey").collect();
        wraps.push(Wrap {
            kind: "recovery".into(),
            credential_id: None,
            data: to_b64(&wrap),
        });
        self.inner.wire.save_bundle(&wraps, ticket).await?;
        Ok(words)
    }

    /// Passkeys that unlock, by credential id
    pub async fn passkeys(&self) -> Res<Vec<String>> {
        let bundle = self.inner.wire.bundle().await?.unwrap_or_default();
        Ok(bundle
            .into_iter()
            .filter(|w| w.kind == "passkey")
            .filter_map(|w| w.credential_id)
            .collect())
    }

    /// Remove a passkey's wrap (it no longer unlocks)
    pub async fn remove_passkey(&self, credential_id: &str, ticket: &str) -> Res<()> {
        let bundle = self.inner.wire.bundle().await?.unwrap_or_default();
        let wraps: Vec<Wrap> = bundle
            .into_iter()
            .filter(|w| w.credential_id.as_deref() != Some(credential_id))
            .collect();
        self.inner.wire.save_bundle(&wraps, ticket).await?;
        Ok(())
    }

    /// Whether words are 12 valid recovery words (typo check)
    pub fn words_valid(words: &str) -> bool {
        Keys::words_valid(words)
    }

    // ------------------------------------------------------------ unlock

    /// Unlock with the 12 recovery words. `Ok(false)`: not 12 valid words,
    /// or no recovery wrap; `Err(Failure::Words)`: they do not open it.
    pub async fn unlock_with_words(&self, words: &str) -> Res<bool> {
        if !Keys::words_valid(words) {
            return Ok(false);
        }
        let words = Zeroizing::new(words.to_owned());
        let account = self.inner.account.clone();
        let wire = self.inner.wire.clone();
        self.unlock(move || async move {
            let bundle = wire.bundle().await?.unwrap_or_default();
            let Some(wrap) = bundle
                .iter()
                .find(|w| w.kind == "recovery")
                .and_then(|w| from_b64(&w.data))
            else {
                return Ok(None);
            };
            let mut keys = Keys::new(&account);
            match keys.unlock_words(&words, &wrap) {
                Ok(()) => Ok(Some(keys)),
                Err(KeyError::Refused | KeyError::BadWords) => Err(Failure::Words),
                Err(e) => Err(e.into()),
            }
        })
        .await
    }

    /// Unlock with a passkey's PRF output (`credential_id` base64url)
    pub async fn unlock_with_passkey(
        &self,
        credential_id: &[u8],
        prf: Zeroizing<Vec<u8>>,
    ) -> Res<bool> {
        let id = wire::to_b64url(credential_id);
        let account = self.inner.account.clone();
        let wire = self.inner.wire.clone();
        let credential = credential_id.to_vec();
        self.unlock(move || async move {
            let bundle = wire.bundle().await?.unwrap_or_default();
            let Some(wrap) = bundle
                .iter()
                .find(|w| w.credential_id.as_deref() == Some(id.as_str()))
                .and_then(|w| from_b64(&w.data))
            else {
                return Ok(None);
            };
            let mut keys = Keys::new(&account);
            keys.unlock_passkey(&credential, &prf, &wrap)
                .map_err(|_| Failure::Words)?;
            Ok(Some(keys))
        })
        .await
    }

    async fn unlock<F, Fut>(&self, open: F) -> Res<bool>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Res<Option<Keys>>>,
    {
        if self.status() == Status::Unlocked {
            return Ok(true);
        }
        let before = self.status();
        self.set_status(Status::Unlocking);
        let generation = self.inner.generation.load(Ordering::SeqCst);
        let result = async {
            let Some(keys) = open().await? else {
                return Ok(false);
            };
            let saved = self.inner.wire.state().await?;
            let mut h = Held { keys, version: 0 };
            let mut opened = false;
            if let Some(state) = saved.state.as_deref().and_then(from_b64) {
                let device = saved
                    .device
                    .clone()
                    .unwrap_or_else(|| self.inner.session.clone());
                match h.keys.open_device(&state, &device) {
                    Ok(()) => {
                        h.version = saved.version;
                        *self.inner.device.lock() = device;
                        opened = true;
                    }
                    Err(_) => {
                        // locked with keys from before a start-over: this
                        // session becomes a new device and joins its chats again
                        self.inner.wire.drop_device().await?;
                    }
                }
            }
            if !opened {
                self.new_device(&mut h).await?;
            }
            if self.inner.generation.load(Ordering::SeqCst) != generation {
                return Ok(false);
            }
            *self.inner.held.lock().await = Some(h);
            Ok(true)
        }
        .await;
        match result {
            Ok(true) => {
                self.after_unlock().await;
                Ok(true)
            }
            Ok(false) => {
                self.set_status(if before == Status::Unlocking {
                    Status::Locked
                } else {
                    before
                });
                Ok(false)
            }
            Err(e) => {
                self.set_status(Status::Locked);
                Err(e)
            }
        }
    }

    /// This session becomes a device, under a random id (others never see the session id)
    async fn new_device(&self, h: &mut Held) -> Res<()> {
        let device = new_device_id();
        h.keys.new_device(&device)?;
        *self.inner.device.lock() = device;
        h.version = 0;
        self.save_state(h).await
    }

    async fn after_unlock(&self) {
        self.set_status(Status::Unlocked);
        self.keep_for_restart().await;
        self.touch();
        // what loaded while locked is read now, before the slower upkeep
        self.emit(Event::Rescan(None));
        {
            let mut held = self.inner.held.lock().await;
            if let Some(h) = held.as_mut() {
                if let Err(e) = self.accept_welcomes(h).await {
                    log::warn!("e2ee: welcomes after unlock failed: {}", e.kind());
                }
                if let Err(e) = self.top_up(h).await {
                    log::warn!("e2ee: key packages after unlock failed: {}", e.kind());
                }
            }
        }
        // and what a new chat's welcome opened
        self.emit(Event::Rescan(None));
    }

    /// Lock: the keys are dropped. Decrypted text leaves the app; it comes
    /// back after the next unlock.
    pub fn lock(&self) {
        // a lock (by hand, idle or sign-out) also ends staying unlocked on restart
        self.clear_resume();
        self.inner.generation.fetch_add(1, Ordering::SeqCst);
        let me = self.clone();
        let was = self.status();
        // the archive waiting goes out with the keys still at hand, then they go
        runtime::spawn(async move {
            let mut held = me.inner.held.lock().await;
            if let Some(h) = held.as_ref() {
                me.flush_archive_with(&h.keys).await;
            }
            *held = None;
        });
        self.inner.outgoing.lock().clear();
        self.inner.texts.lock().clear();
        self.inner.pending.lock().clear();
        self.inner.last_sync.lock().clear();
        self.inner.call_watch.lock().clear();
        self.inner.device.lock().clear();
        if was == Status::Unlocked || was == Status::Unlocking {
            self.emit(Event::Locked);
        }
        self.set_status(if self.inner.available {
            Status::Locked
        } else {
            Status::Unavailable
        });
    }

    /// Signing out: lock and forget
    pub fn dispose(&self) {
        self.lock();
        self.inner.encryptable.lock().clear();
        self.inner.encrypted.lock().clear();
        self.set_status(Status::Unavailable);
    }

    // ----------------------------------------------- staying unlocked (restart)

    fn resume_key(&self) -> String {
        format!("zrzur-e2ee-resume:{}", self.resume_account())
    }

    /// The account with its server: two servers may use the same user id
    fn resume_account(&self) -> String {
        zrzur_core::accounts::account_key(self.inner.wire.api.base(), &self.inner.account)
    }

    fn has_resume(&self) -> bool {
        self.inner
            .secure
            .as_ref()
            .is_some_and(|s| s.get(&self.resume_key()).is_some())
    }

    fn clear_resume(&self) {
        if let Some(s) = &self.inner.secure {
            let _ = s.delete(&self.resume_key());
            resume_index_edit(s.as_ref(), &self.resume_account(), false);
        }
    }

    /// After an unlock: a local wrap, so a restart within 12 hours stays unlocked
    async fn keep_for_restart(&self) {
        if self.inner.resumed.load(Ordering::SeqCst) {
            return;
        }
        let Some(store) = self.inner.secure.clone() else {
            return;
        };
        let mut secret = Zeroizing::new([0u8; 32]);
        if getrandom::fill(secret.as_mut()).is_err() {
            return;
        }
        let wrap = {
            let held = self.inner.held.lock().await;
            match held
                .as_ref()
                .map(|h| h.keys.wrap_passkey(RESUME_ID, secret.as_ref()))
            {
                Some(Ok(w)) => w,
                _ => return,
            }
        };
        let value = Zeroizing::new(
            json!({ "t": now_ms(), "s": to_b64(secret.as_ref()), "w": to_b64(&wrap) }).to_string(),
        );
        if store.set(&self.resume_key(), &value).is_err() {
            log::warn!("e2ee: could not keep the unlock for a restart");
        } else {
            resume_index_edit(store.as_ref(), &self.resume_account(), true);
        }
    }

    async fn resume(&self) -> bool {
        let Some(store) = self.inner.secure.clone() else {
            return false;
        };
        let Some(raw) = store.get(&self.resume_key()).map(Zeroizing::new) else {
            return false;
        };
        let parsed: Option<(u64, Zeroizing<Vec<u8>>, Vec<u8>)> =
            serde_json::from_str::<Value>(&raw).ok().and_then(|v| {
                let t = v.get("t")?.as_u64()?;
                let s = Zeroizing::new(from_b64(v.get("s")?.as_str()?)?);
                let w = from_b64(v.get("w")?.as_str()?)?;
                Some((t, s, w))
            });
        let now = now_ms();
        let Some((t, secret, wrap)) = parsed.filter(|(t, _, _)| {
            now.saturating_sub(*t) <= RESUME_FOR.as_millis() as u64 && *t <= now + 60_000
        }) else {
            self.clear_resume();
            return false;
        };
        let _ = t;
        self.inner.resumed.store(true, Ordering::SeqCst);
        let account = self.inner.account.clone();
        let ok = self
            .unlock(move || async move {
                let mut keys = Keys::new(&account);
                keys.unlock_passkey(RESUME_ID, &secret, &wrap)
                    .map_err(|_| Failure::Words)?;
                Ok(Some(keys))
            })
            .await;
        self.inner.resumed.store(false, Ordering::SeqCst);
        match ok {
            Ok(true) => true,
            _ => {
                // the wrap no longer opens (new keys): ask as usual
                self.clear_resume();
                if self.status() == Status::Unlocking {
                    self.set_status(Status::Locked);
                }
                false
            }
        }
    }

    // -------------------------------------------------------- the device

    /// Save the device's locked state; version 0 makes the session a device
    async fn save_state(&self, h: &mut Held) -> Res<()> {
        let locked = h.keys.lock_device()?;
        let device = (h.version == 0).then(|| h.keys.device_id().to_owned());
        let saved = self
            .inner
            .wire
            .save_state(&locked, h.version, device.as_deref())
            .await?;
        h.version = saved.version;
        Ok(())
    }

    /// Save soon (after reading: nothing is lost if it waits a moment)
    fn save_soon(&self) {
        if self.inner.save_scheduled.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = self.clone();
        runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(2)).await;
            me.inner.save_scheduled.store(false, Ordering::SeqCst);
            let mut held = me.inner.held.lock().await;
            if let Some(h) = held.as_mut() {
                let _ = me.save_state(h).await;
            }
        });
    }

    async fn top_up(&self, h: &mut Held) -> Res<()> {
        let fresh = h.keys.key_packages(1)?;
        // a KeyPackage's private key must be saved before anyone can claim it
        self.save_state(h).await?;
        let answer = self.inner.wire.upload_key_packages(&fresh).await?;
        if answer.last_resort != Some(true) {
            // kept by the server for when every other one is taken
            let last = h.keys.last_resort_key_package()?;
            self.save_state(h).await?;
            self.inner.wire.upload_last_resort(&last).await?;
        }
        if answer.count >= KEY_PACKAGES {
            return Ok(());
        }
        let more = h
            .keys
            .key_packages((KEY_PACKAGES - answer.count) as usize)?;
        self.save_state(h).await?;
        self.inner.wire.upload_key_packages(&more).await?;
        Ok(())
    }

    /// Join every chat a Welcome waits for
    async fn accept_welcomes(&self, h: &mut Held) -> Res<()> {
        let welcomes = self.inner.wire.welcomes().await?;
        if welcomes.is_empty() {
            return Ok(());
        }
        for welcome in &welcomes {
            let Some(data) = from_b64(&welcome.data) else {
                continue;
            };
            // not for this device's KeyPackages any more: it joins from outside
            match h.keys.join(&welcome.channel, &data) {
                Ok(group) => self.mark_encrypted(&group),
                Err(e) => log::info!("e2ee: an invitation was not taken: {e}"),
            }
        }
        self.save_state(h).await?;
        for welcome in &welcomes {
            let _ = self.inner.wire.delete_welcome(&welcome.id).await;
        }
        self.top_up(h).await
    }

    /// Apply the commits this device missed; join again if it fell behind
    async fn catch_up(&self, h: &mut Held, channel: &str) -> Res<()> {
        if !h.keys.has_group(channel) {
            return Ok(());
        }
        let local = h.keys.epoch(channel)?;
        let answer = self.inner.wire.commits(channel, local).await?;
        if answer.epoch == local {
            return Ok(());
        }
        let device = self.device();
        let applied: Res<bool> = async {
            let mut at = local;
            for commit in &answer.commits {
                if commit.epoch < at {
                    continue;
                }
                if commit.epoch > at || commit.device == device {
                    return Err(Failure::NotReady);
                }
                let data = from_b64(&commit.data).ok_or(Failure::NotReady)?;
                if let Read::Removed = h.keys.read(channel, &data)? {
                    return Ok(true);
                }
                at += 1;
            }
            if at != answer.epoch {
                return Err(Failure::NotReady);
            }
            Ok(false)
        }
        .await;
        match applied {
            Ok(_) => self.save_state(h).await,
            Err(_) => {
                // commits pruned, or one this device made but never saved: rejoin
                h.keys.forget(channel)?;
                self.join_from_outside(h, channel).await.map(|_| ())
            }
        }
    }

    /// Join a chat by itself from its GroupInfo (a new session of this person)
    async fn join_from_outside(&self, h: &mut Held, channel: &str) -> Res<bool> {
        for _ in 0..3 {
            let info = self.inner.wire.group_info(channel).await?;
            let Some(group_info) = info.group_info.as_deref().and_then(from_b64) else {
                return Ok(false);
            };
            let (_, change) = h.keys.join_external(channel, &group_info)?;
            if let Err(e) = self
                .inner
                .wire
                .commit(
                    channel,
                    info.epoch,
                    &change.commit,
                    vec![],
                    change.group_info.as_deref(),
                )
                .await
            {
                let _ = h.keys.discard(channel);
                if wire::is_conflict(&e) {
                    continue;
                }
                return Err(e.into());
            }
            h.keys.confirm(channel)?;
            self.save_state(h).await?;
            self.mark_encrypted(channel);
            // a leaf of this session from before (its keys lost) goes at the next sync
            self.inner.last_sync.lock().remove(channel);
            return Ok(true);
        }
        Ok(false)
    }

    /// Who is in a chat: from the app, else from the server
    async fn chat(&self, channel: &str) -> Option<Chat> {
        if let Some(chat) = self.inner.chats.lock().get(channel).cloned() {
            return Some(chat);
        }
        let value = self.inner.wire.chat(channel).await.ok()?;
        let kind = value
            .get("channel_type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let chat = Chat {
            private: matches!(kind, "DirectMessage" | "Group"),
            recipients: value
                .get("recipients")
                .and_then(Value::as_array)
                .map(|r| {
                    r.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
        };
        self.inner
            .chats
            .lock()
            .insert(channel.to_owned(), chat.clone());
        Some(chat)
    }

    /// Make sure this device can send encrypted in this chat. `false`: it
    /// cannot be encrypted (someone in it has not switched encryption on,
    /// and no group exists yet)
    async fn prepare(&self, h: &mut Held, id: &str, people: &[String]) -> Res<bool> {
        if h.keys.has_group(id) {
            self.catch_up(h, id).await?;
        }
        if !h.keys.has_group(id) {
            self.accept_welcomes(h).await?;
        }
        if !h.keys.has_group(id) {
            let info = self.inner.wire.group_info(id).await?;
            if info.epoch > 0 {
                self.mark_encrypted(id);
                if !self.welcomed_since(h, id).await? && !self.join_from_outside(h, id).await? {
                    return Err(Failure::NotReady);
                }
            } else {
                // a new group only when everyone in the chat can read it
                let dry = self.inner.wire.claim(people, None, true).await?;
                let ready: HashSet<&str> = dry.devices.iter().map(|d| d.user.as_str()).collect();
                if people.iter().any(|p| !ready.contains(p.as_str())) {
                    return Ok(false);
                }
                h.keys.create_group(id)?;
                self.inner.last_sync.lock().remove(id);
            }
        }
        self.sync_members(h, id, people, false).await?;
        Ok(true)
    }

    /// Make the group's members the chat's people's devices: add new
    /// sessions, remove signed-out ones and people who left
    async fn sync_members(
        &self,
        h: &mut Held,
        id: &str,
        people: &[String],
        force: bool,
    ) -> Res<()> {
        if !force
            && self
                .inner
                .last_sync
                .lock()
                .get(id)
                .is_some_and(|t| t.elapsed() < SYNC_EVERY)
        {
            return Ok(());
        }
        for _ in 0..4 {
            let members = h.keys.members(id)?;
            let me = self.me();
            let have: Vec<String> = members
                .iter()
                .map(|m| m.split(':').nth(1).unwrap_or_default().to_owned())
                .collect();
            let claim = self.inner.wire.claim(people, Some(&have), false).await?;
            let current: HashSet<String> = claim
                .devices
                .iter()
                .map(|d| format!("{}:{}", d.user, d.device))
                .collect();
            let mut remove: Vec<String> = members
                .iter()
                .filter(|m| {
                    **m != me
                        && (!current.contains(*m)
                            || !people
                                .iter()
                                .any(|p| p == m.split(':').next().unwrap_or_default()))
                })
                .cloned()
                .collect();
            // this session twice: the other leaf is from before a start-over
            if members.iter().filter(|m| **m == me).count() > 1 {
                remove.push(me.clone());
            }
            let epoch = h.keys.epoch(id)?;
            if claim.key_packages.is_empty() && remove.is_empty() {
                if epoch == 0 {
                    return Ok(()); // alone in a new group: nothing to send yet
                }
                self.inner
                    .last_sync
                    .lock()
                    .insert(id.to_owned(), Instant::now());
                return Ok(());
            }
            let accepted = accepted_packages(&claim.key_packages, people);
            if accepted.is_empty() && remove.is_empty() {
                if epoch > 0 {
                    self.inner
                        .last_sync
                        .lock()
                        .insert(id.to_owned(), Instant::now());
                }
                return Ok(());
            }
            let packages: Vec<Vec<u8>> = accepted.iter().map(|(_, data)| data.clone()).collect();
            let change = h.keys.change(id, &packages, &remove)?;
            let welcomes = match &change.welcome {
                Some(w) => {
                    let data = to_b64(w);
                    accepted
                        .iter()
                        .map(|(kp, _)| WelcomeOut {
                            device: kp.device.clone(),
                            data: data.clone(),
                        })
                        .collect()
                }
                None => vec![],
            };
            if let Err(e) = self
                .inner
                .wire
                .commit(
                    id,
                    epoch,
                    &change.commit,
                    welcomes,
                    change.group_info.as_deref(),
                )
                .await
            {
                let _ = h.keys.discard(id);
                if !wire::is_conflict(&e) {
                    return Err(e.into());
                }
                // someone else moved the group first: catch up and try again
                if h.keys.has_group(id) {
                    self.catch_up(h, id).await?;
                } else {
                    self.accept_welcomes(h).await?;
                    if !h.keys.has_group(id) && !self.join_from_outside(h, id).await? {
                        return Err(Failure::NotReady);
                    }
                }
                continue;
            }
            h.keys.confirm(id)?;
            self.save_state(h).await?;
            self.mark_encrypted(id);
            self.inner
                .last_sync
                .lock()
                .insert(id.to_owned(), Instant::now());
            return Ok(());
        }
        Err(Failure::NotReady)
    }

    /// The group moved on between looking for Welcomes and reading its
    /// epoch: this device may have been welcomed meanwhile
    async fn welcomed_since(&self, h: &mut Held, channel: &str) -> Res<bool> {
        self.accept_welcomes(h).await?;
        Ok(h.keys.has_group(channel))
    }

    // ------------------------------------------------------------- codec

    /// A message to send: `Ok(None)` sends it as it is
    pub async fn encode(&self, channel: &str, body: &Value) -> Res<Option<Value>> {
        let Some(chat) = self.chat(channel).await.filter(|c| c.private) else {
            return Ok(None);
        };
        if self.status() != Status::Unlocked {
            // locked here: never readable text where the chat is encrypted
            if !matches!(self.status(), Status::Off | Status::Unavailable)
                && self.chat_encryptable(channel).await
            {
                return Err(Failure::Locked);
            }
            return Ok(None);
        }
        self.touch();
        let text = body
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let has_files = body
            .get("attachments")
            .and_then(Value::as_array)
            .is_some_and(|a| !a.is_empty());
        let result = {
            let mut held = self.inner.held.lock().await;
            let h = held.as_mut().ok_or(Failure::Locked)?;
            if !self.prepare(h, channel, &chat.recipients).await? {
                None
            } else {
                if has_files {
                    return Err(Failure::Files);
                }
                let plain = Zeroizing::new(json!({ "v": FORMAT, "c": text }).to_string());
                let ciphertext = h.keys.encrypt(channel, &plain)?;
                let epoch = h.keys.epoch(channel)?;
                // saved before it leaves: a restart never reuses a message key
                self.save_state(h).await?;
                Some((to_b64(&ciphertext), epoch))
            }
        };
        self.check_call_keys().await;
        let Some((data, epoch)) = result else {
            return Ok(None);
        };
        self.inner.outgoing.lock().insert(data.clone(), text);
        let mut out = body.clone();
        if let Some(map) = out.as_object_mut() {
            map.remove("content");
            map.insert(
                "e2ee".into(),
                json!({ "epoch": epoch, "device": self.device(), "data": data }),
            );
        }
        Ok(Some(out))
    }

    /// An edit: the `DataEditMessage` body (encrypted in an encrypted chat)
    pub async fn encode_edit(&self, channel: &str, content: &str) -> Res<Value> {
        let private = self.chat(channel).await.is_some_and(|c| c.private);
        if !private || !self.is_encrypted(channel) {
            return Ok(json!({ "content": content }));
        }
        if self.status() != Status::Unlocked {
            return Err(Failure::Locked);
        }
        let chat = self.chat(channel).await.unwrap_or_default();
        let (data, epoch) = {
            let mut held = self.inner.held.lock().await;
            let h = held.as_mut().ok_or(Failure::Locked)?;
            if !self.prepare(h, channel, &chat.recipients).await? {
                return Err(Failure::NotReady);
            }
            let plain = Zeroizing::new(json!({ "v": FORMAT, "c": content }).to_string());
            let ciphertext = h.keys.encrypt(channel, &plain)?;
            let epoch = h.keys.epoch(channel)?;
            self.save_state(h).await?;
            (to_b64(&ciphertext), epoch)
        };
        self.inner
            .outgoing
            .lock()
            .insert(data.clone(), content.to_owned());
        Ok(json!({ "e2ee": { "epoch": epoch, "device": self.device(), "data": data } }))
    }

    /// The server stored a message this device sent
    pub fn sent(&self, channel: &str, message: &str, data: &str) {
        self.mark_encrypted(channel);
        let text = self.inner.outgoing.lock().get(data).cloned();
        if let Some(text) = text {
            self.inner.texts.lock().insert(
                message.to_owned(),
                (channel.to_owned(), Decoded::Text(text.clone())),
            );
            self.emit(Event::Text {
                channel: channel.to_owned(),
                message: message.to_owned(),
                text: Some(text.clone()),
            });
            self.archive(message, &text);
        }
    }

    /// Encrypted messages without text: read them (in a moment, in a batch)
    pub fn decode(&self, messages: Vec<Sealed>) {
        let mut queued = false;
        for sealed in messages {
            self.mark_encrypted(&sealed.channel);
            // already read here, or being read
            if let Some((_, d)) = self.inner.texts.lock().get(&sealed.id).cloned() {
                if let Decoded::Text(text) = d {
                    self.emit(Event::Text {
                        channel: sealed.channel.clone(),
                        message: sealed.id.clone(),
                        text: Some(text),
                    });
                }
                continue;
            }
            let known = self.inner.outgoing.lock().get(&sealed.data).cloned();
            if let Some(text) = known {
                self.inner.texts.lock().insert(
                    sealed.id.clone(),
                    (sealed.channel.clone(), Decoded::Text(text.clone())),
                );
                self.emit(Event::Text {
                    channel: sealed.channel,
                    message: sealed.id,
                    text: Some(text),
                });
                continue;
            }
            if self.status() != Status::Unlocked {
                continue;
            }
            self.inner.texts.lock().insert(
                sealed.id.clone(),
                (sealed.channel.clone(), Decoded::Pending),
            );
            self.inner.pending.lock().push(sealed);
            queued = true;
        }
        if queued && !self.inner.decode_scheduled.swap(true, Ordering::SeqCst) {
            let me = self.clone();
            runtime::spawn(async move {
                tokio::time::sleep(Duration::from_millis(30)).await;
                me.inner.decode_scheduled.store(false, Ordering::SeqCst);
                me.decode_waiting().await;
            });
        }
    }

    fn settle(&self, sealed: &Sealed, text: Option<String>) {
        let decoded = match &text {
            Some(t) => Decoded::Text(t.clone()),
            None => Decoded::Failed,
        };
        self.inner
            .texts
            .lock()
            .insert(sealed.id.clone(), (sealed.channel.clone(), decoded));
        self.emit(Event::Text {
            channel: sealed.channel.clone(),
            message: sealed.id.clone(),
            text,
        });
    }

    async fn decode_waiting(&self) {
        let batch: Vec<Sealed> = std::mem::take(&mut *self.inner.pending.lock());
        if batch.is_empty() {
            return;
        }
        let generation = self.inner.generation.load(Ordering::SeqCst);
        // 1. the archive: messages this person already read (or sent)
        let mut rest = Vec::new();
        for chunk in batch.chunks(100) {
            let ids: Vec<String> = chunk.iter().map(|m| m.id.clone()).collect();
            let entries = self
                .inner
                .wire
                .archive_fetch(&ids)
                .await
                .unwrap_or_default();
            let found: HashMap<String, String> =
                entries.into_iter().map(|e| (e.message, e.data)).collect();
            let held = self.inner.held.lock().await;
            let Some(h) = held.as_ref() else { return };
            for sealed in chunk {
                let opened = found
                    .get(&sealed.id)
                    .and_then(|d| from_b64(d))
                    .and_then(|d| h.keys.archive_open(&sealed.id, &d).ok());
                match opened {
                    Some(text) => self.settle(sealed, Some(text.to_string())),
                    None => rest.push(sealed.clone()),
                }
            }
        }
        // 2. the group, oldest first
        rest.sort_by(|a, b| a.id.cmp(&b.id));
        let read_any = !rest.is_empty();
        for sealed in rest {
            if self.inner.generation.load(Ordering::SeqCst) != generation {
                return;
            }
            let text = {
                let mut held = self.inner.held.lock().await;
                let Some(h) = held.as_mut() else { return };
                self.decrypt_one(h, &sealed).await.unwrap_or(None)
            };
            if let Some(t) = &text {
                self.archive(&sealed.id, t);
            }
            self.settle(&sealed, text);
        }
        if read_any {
            self.save_soon();
        }
        self.check_call_keys().await;
    }

    async fn decrypt_one(&self, h: &mut Held, sealed: &Sealed) -> Res<Option<String>> {
        let group = &sealed.channel;
        if sealed.device == self.device() {
            // this device's own message, not in the archive: MLS does not
            // decrypt its own messages
            return Ok(None);
        }
        if !h.keys.has_group(group) {
            self.accept_welcomes(h).await?;
        }
        if !h.keys.has_group(group) {
            // not in this chat's group yet: join now, so the messages after
            // this one can be read
            let _ = self.join_from_outside(h, group).await;
            return Ok(None);
        }
        if sealed.epoch > h.keys.epoch(group)? {
            self.catch_up(h, group).await?;
        }
        let Some(data) = from_b64(&sealed.data) else {
            return Ok(None);
        };
        let Read::Text { sender, text } = h.keys.read(group, &data)? else {
            return Ok(None);
        };
        // the signature says which device wrote it: it must be the author's
        if sender.split(':').next() != Some(sealed.author.as_str()) {
            return Ok(None);
        }
        let body: Option<Value> = serde_json::from_str(&text).ok();
        Ok(body.and_then(|b| b.get("c").and_then(Value::as_str).map(str::to_owned)))
    }

    /// Try again the unreadable messages of a chat this device just joined
    fn retry_channel(&self, channel: &str) {
        self.inner
            .texts
            .lock()
            .retain(|_, (c, d)| !(c == channel && *d == Decoded::Failed));
        self.emit(Event::Rescan(Some(channel.to_owned())));
    }

    fn archive(&self, message: &str, text: &str) {
        self.inner
            .archive_queue
            .lock()
            .push((message.to_owned(), text.to_owned()));
        if self.inner.archive_scheduled.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = self.clone();
        runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(1)).await;
            me.inner.archive_scheduled.store(false, Ordering::SeqCst);
            let held = me.inner.held.lock().await;
            if let Some(h) = held.as_ref() {
                me.flush_archive_with(&h.keys).await;
            }
        });
    }

    async fn flush_archive_with(&self, keys: &Keys) {
        let waiting: Vec<(String, String)> = std::mem::take(&mut *self.inner.archive_queue.lock());
        for chunk in waiting.chunks(100) {
            let entries: Vec<ArchiveEntry> = chunk
                .iter()
                .filter_map(|(m, t)| {
                    keys.archive_lock(m, t).ok().map(|d| ArchiveEntry {
                        message: m.clone(),
                        data: to_b64(&d),
                    })
                })
                .collect();
            let _ = self.inner.wire.archive_put(&entries).await;
        }
    }

    /// A number both people of a chat compare to see nobody is in between
    pub async fn safety_code(&self, channel: &str) -> Option<String> {
        let held = self.inner.held.lock().await;
        let h = held.as_ref()?;
        if !h.keys.has_group(channel) {
            return None;
        }
        safety_digits(&h.keys.safety_code(channel).ok()?)
    }

    /// Whether a chat is encrypted, or would be once someone unlocked
    /// sends: its group exists, or everyone in it switched encryption on
    pub async fn chat_encryptable(&self, channel: &str) -> bool {
        if self.is_encrypted(channel) {
            return true;
        }
        if let Some((at, yes)) = self.inner.encryptable.lock().get(channel).copied()
            && at.elapsed() < Duration::from_secs(60)
        {
            return yes;
        }
        let yes = async {
            let info = self.inner.wire.group_info(channel).await.ok()?;
            if info.epoch > 0 {
                return Some(true);
            }
            let people = self.chat(channel).await?.recipients;
            let dry = self.inner.wire.claim(&people, None, true).await.ok()?;
            let ready: HashSet<&str> = dry.devices.iter().map(|d| d.user.as_str()).collect();
            Some(people.iter().all(|p| ready.contains(p.as_str())))
        }
        .await
        .unwrap_or(false);
        self.inner
            .encryptable
            .lock()
            .insert(channel.to_owned(), (Instant::now(), yes));
        if yes {
            self.mark_encrypted(channel);
        }
        yes
    }

    /// A chat is open. Locked: check it, so its bar can say it is
    /// encrypted. Unlocked: be in its group already, so what others write
    /// next can be read
    pub fn check_chat(&self, channel: &str) {
        let me = self.clone();
        let channel = channel.to_owned();
        runtime::spawn(async move {
            if me.chat(&channel).await.is_none_or(|c| !c.private) {
                return;
            }
            match me.status() {
                Status::Locked => {
                    me.chat_encryptable(&channel).await;
                }
                Status::Unlocked => {
                    let mut held = me.inner.held.lock().await;
                    if let Some(h) = held.as_mut() {
                        let _ = me.join_if_encrypted(h, &channel).await;
                    }
                }
                _ => {}
            }
        });
    }

    async fn join_if_encrypted(&self, h: &mut Held, channel: &str) -> Res<()> {
        if h.keys.has_group(channel) {
            return self.catch_up(h, channel).await;
        }
        self.accept_welcomes(h).await?;
        if h.keys.has_group(channel) {
            return Ok(());
        }
        let info = self.inner.wire.group_info(channel).await?;
        if info.epoch > 0 && !self.welcomed_since(h, channel).await? {
            self.join_from_outside(h, channel).await?;
        }
        Ok(())
    }

    // ------------------------------------------------------------ events

    /// Every server event (after the app applied it)
    pub fn on_event(&self, event: &EventV1) {
        match event {
            EventV1::E2eeWelcome { channel, device } => {
                if *device != self.device() || self.status() != Status::Unlocked {
                    return;
                }
                let (me, channel) = (self.clone(), channel.clone());
                runtime::spawn(async move {
                    {
                        let mut held = me.inner.held.lock().await;
                        if let Some(h) = held.as_mut() {
                            let _ = me.accept_welcomes(h).await;
                        }
                    }
                    me.retry_channel(&channel);
                    me.check_call_keys().await;
                });
            }
            EventV1::E2eeCommit {
                channel, device, ..
            } => {
                self.mark_encrypted(channel);
                if *device == self.device() || self.status() != Status::Unlocked {
                    return;
                }
                let (me, channel) = (self.clone(), channel.clone());
                runtime::spawn(async move {
                    {
                        let mut held = me.inner.held.lock().await;
                        if let Some(h) = held.as_mut() {
                            let _ = me.catch_up(h, &channel).await;
                        }
                    }
                    me.check_call_keys().await;
                });
            }
            EventV1::ChannelGroupJoin { id, user } | EventV1::ChannelGroupLeave { id, user } => {
                {
                    let mut chats = self.inner.chats.lock();
                    if let Some(chat) = chats.get_mut(id) {
                        let joined = matches!(event, EventV1::ChannelGroupJoin { .. });
                        chat.recipients.retain(|r| r != user);
                        if joined {
                            chat.recipients.push(user.clone());
                        }
                    }
                }
                self.inner.last_sync.lock().remove(id);
                // in a call here: the group follows the chat now, so the call key changes with it
                if self.inner.call_watch.lock().contains_key(id)
                    && self.status() == Status::Unlocked
                {
                    let (me, id) = (self.clone(), id.clone());
                    runtime::spawn(async move {
                        let people = me.chat(&id).await.map(|c| c.recipients).unwrap_or_default();
                        {
                            let mut held = me.inner.held.lock().await;
                            if let Some(h) = held.as_mut() {
                                let _ = me.sync_members(h, &id, &people, true).await;
                            }
                        }
                        me.check_call_keys().await;
                    });
                }
            }
            _ => {}
        }
    }

    // ------------------------------------------------------- calls (0029)

    /// The key of an encrypted call in this chat at its current epoch;
    /// joins the chat's group or catches up first
    pub async fn call_key(&self, channel: &str) -> Res<(Zeroizing<Vec<u8>>, u64)> {
        if self.status() != Status::Unlocked {
            return Err(Failure::Locked);
        }
        let mut held = self.inner.held.lock().await;
        let h = held.as_mut().ok_or(Failure::Locked)?;
        self.join_if_encrypted(h, channel).await?;
        if !h.keys.has_group(channel) {
            return Err(Failure::NotReady);
        }
        Ok(h.keys.call_key(channel)?)
    }

    /// Hear of each new epoch of the chat ([`Event::CallKey`]) from `epoch` on
    pub fn watch_call_key(&self, channel: &str, epoch: u64) {
        let mut watch = self.inner.call_watch.lock();
        let at = watch.entry(channel.to_owned()).or_insert(epoch);
        *at = (*at).max(epoch);
    }

    pub fn unwatch_call_key(&self, channel: &str) {
        self.inner.call_watch.lock().remove(channel);
    }

    async fn check_call_keys(&self) {
        let watched: Vec<(String, u64)> = self
            .inner
            .call_watch
            .lock()
            .iter()
            .map(|(c, e)| (c.clone(), *e))
            .collect();
        if watched.is_empty() {
            return;
        }
        let held = self.inner.held.lock().await;
        let Some(h) = held.as_ref() else { return };
        for (channel, at) in watched {
            if !h.keys.has_group(&channel) {
                continue;
            }
            let Ok((key, epoch)) = h.keys.call_key(&channel) else {
                continue;
            };
            if epoch <= at {
                continue;
            }
            if let Some(e) = self.inner.call_watch.lock().get_mut(&channel) {
                *e = epoch;
            }
            self.emit(Event::CallKey {
                channel,
                epoch,
                key,
            });
        }
    }

    /// A call starts here: renew this device's keys in the chat (an empty
    /// commit), so the call uses a key no earlier call used
    pub async fn renew_for_call(&self, channel: &str) -> Res<()> {
        let result = self.renew(channel).await;
        // our own commit: the call here moves to its key now
        self.check_call_keys().await;
        result
    }

    async fn renew(&self, channel: &str) -> Res<()> {
        if self.status() != Status::Unlocked {
            return Err(Failure::Locked);
        }
        let mut held = self.inner.held.lock().await;
        let h = held.as_mut().ok_or(Failure::Locked)?;
        for _ in 0..4 {
            self.catch_up(h, channel).await?;
            if !h.keys.has_group(channel) {
                return Err(Failure::NotReady);
            }
            let epoch = h.keys.epoch(channel)?;
            let change = h.keys.refresh(channel)?;
            if let Err(e) = self
                .inner
                .wire
                .commit(
                    channel,
                    epoch,
                    &change.commit,
                    vec![],
                    change.group_info.as_deref(),
                )
                .await
            {
                let _ = h.keys.discard(channel);
                if wire::is_conflict(&e) {
                    continue;
                }
                return Err(e.into());
            }
            h.keys.confirm(channel)?;
            self.save_state(h).await?;
            return Ok(());
        }
        Err(Failure::NotReady)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claimed(identity: &str, user: &str, device: &str) -> ClaimedPackage {
        let package = mls::Device::new(identity.as_bytes())
            .unwrap()
            .key_package()
            .unwrap();
        ClaimedPackage {
            user: user.to_owned(),
            device: device.to_owned(),
            data: to_b64(&package),
        }
    }

    #[derive(Default)]
    struct Mem(parking_lot::Mutex<std::collections::HashMap<String, String>>);
    impl SecureStore for Mem {
        fn set(&self, key: &str, secret: &str) -> Result<(), String> {
            self.0.lock().insert(key.to_owned(), secret.to_owned());
            Ok(())
        }
        fn get(&self, key: &str) -> Option<String> {
            self.0.lock().get(key).cloned()
        }
        fn delete(&self, key: &str) -> Result<(), String> {
            self.0.lock().remove(key);
            Ok(())
        }
    }

    #[test]
    fn sweep_drops_gone_accounts_and_old_entries() {
        let store = Mem::default();
        let entry = |t: u64| json!({ "t": t, "s": "", "w": "" }).to_string();
        let now = now_ms();
        for (account, t) in [
            ("kept", now),
            ("removed", now),
            ("old", now - RESUME_FOR.as_millis() as u64 - 1000),
        ] {
            store
                .set(&format!("zrzur-e2ee-resume:{account}"), &entry(t))
                .unwrap();
            resume_index_edit(&store, account, true);
        }
        sweep_resume(&store, &["kept".to_owned(), "old".to_owned()]);
        assert!(store.get("zrzur-e2ee-resume:kept").is_some());
        assert!(store.get("zrzur-e2ee-resume:removed").is_none());
        assert!(store.get("zrzur-e2ee-resume:old").is_none());
        assert_eq!(resume_index(&store), vec!["kept".to_owned()]);
    }

    #[test]
    fn key_package_identity_reads_the_credential() {
        let kp = claimed("alice:D1", "alice", "D1");
        let data = from_b64(&kp.data).unwrap();
        assert_eq!(
            crate::keys::key_package_identity(&data).as_deref(),
            Some("alice:D1")
        );
        assert_eq!(
            crate::keys::key_package_identity(b"not a key package"),
            None
        );
        let mut changed = data.clone();
        let last = changed.len() - 1;
        changed[last] ^= 1;
        assert_eq!(crate::keys::key_package_identity(&changed), None);
    }

    #[test]
    fn only_key_packages_of_the_chats_people_are_accepted() {
        let people = vec!["alice".to_owned(), "bob".to_owned()];
        let claim = vec![
            claimed("alice:D1", "alice", "D1"),
            claimed("bob:D2", "bob", "D2"),
            // an account outside the chat
            claimed("mallory:D3", "mallory", "D3"),
            // listed as bob's, but the KeyPackage is someone else's
            claimed("mallory:D4", "bob", "D4"),
            // bob's KeyPackage listed under another device
            claimed("bob:D5", "bob", "D6"),
            ClaimedPackage {
                user: "bob".into(),
                device: "D7".into(),
                data: to_b64(b"garbage"),
            },
        ];
        let accepted = accepted_packages(&claim, &people);
        let devices: Vec<&str> = accepted.iter().map(|(kp, _)| kp.device.as_str()).collect();
        assert_eq!(devices, vec!["D1", "D2"]);
        assert_eq!(accepted_packages(&claim, &["mallory".to_owned()]).len(), 1);
        assert!(accepted_packages(&claim, &[]).is_empty());
    }
}
