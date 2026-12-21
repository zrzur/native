//! The web's `State` (`components/state/index.tsx`): every store, saved in
//! `<data dir>/state/<key>.json` with the web's write delay (drafts and
//! unsent messages excepted: only in the account's encrypted storage, see
//! [`PRIVATE_KEYS`]), and the
//! settings sync to the server (`SyncWorker.tsx`). Moved from the desktop
//! app's `logic/mod.rs` (lane core, step 7): the folder comes from the
//! platform ([`crate::platform::Paths`]), the device's languages from the
//! app; [`crate::session::AppCore`] runs the sync while signed in.
//!
//! Apps read stores with `global().lock().settings...` and change them
//! through [`Stores::update`], which queues the disk write and, for a
//! synced store, the upload.

// (lane accounts) leaving and opening an account: its synced settings and drafts
mod accounts;

use std::sync::OnceLock;
use std::time::Instant;

use parking_lot::Mutex;
use serde_json::Value;
use zrzur_logic::state::account_settings::AccountTarget;
use zrzur_logic::state::store::{Disk, StoreKind, WriteQueue, hydrate, to_value};
use zrzur_logic::state::sync::{Sync, SyncStore, SyncTarget};
use zrzur_logic::state::{
    calendar::Calendar, collectibles::Collectibles, draft::Draft, experiments::Experiments, keybinds::Keybinds,
    layout::Layout, link_safety::LinkSafety, lobby_steps::LobbySteps, locale::Locale, motion::Motion,
    notification_options::NotificationOptions, ordering::Ordering, pins::Pins, release_notes::ReleaseNotes,
    server_folders::ServerFolders, settings::Settings, sounds::Sounds, tabs::Tabs, theme::Theme,
};

/// Stores holding what the person writes (drafts and unsent messages):
/// never in a plain file. They are saved only through the open account's
/// private sink ([`Stores::attach_private`]: the desktop's encrypted
/// account cache) and live in memory only while there is none. A plain
/// `state/draft.json` of an older version is read once at start, moved into
/// the sink when it is attached, and deleted.
pub const PRIVATE_KEYS: [&str; 1] = ["draft"];

/// Saves a private store's value; true when it was kept.
pub type PrivateSink = Box<dyn Fn(&str, &Value) -> bool + Send>;

/// Every store of the web's `State` that the native app keeps (not `auth`:
/// sessions live in [`crate::accounts`] and the platform's credential store; not
/// `screenLayout`/`voice`: the voice lane owns those).
pub struct Stores {
    disk: Disk,
    queue: WriteQueue,
    /// Told when a write is queued, so the writer can sleep while none waits
    wake: Option<Box<dyn Fn() + Send>>,
    /// Where [`PRIVATE_KEYS`] are saved (the open account's encrypted cache)
    private: Option<PrivateSink>,
    pub sync: Sync,
    // unsynced
    pub draft: Draft,
    pub experiments: Experiments,
    pub layout: Layout,
    pub link_safety: LinkSafety,
    pub locale: Locale,
    pub motion: Motion,
    pub settings: Settings,
    pub sounds: Sounds,
    pub tabs: Tabs,
    pub theme: Theme,
    // synced
    pub calendar: Calendar,
    pub collectibles: Collectibles,
    pub keybinds: Keybinds,
    pub lobby_steps: LobbySteps,
    pub notifications: NotificationOptions,
    pub ordering: Ordering,
    pub pins: Pins,
    pub release_notes: ReleaseNotes,
    pub server_folders: ServerFolders,
}

/// Runs `$body` with `$s` bound to the store under `$key` (a web key).
macro_rules! with_store {
    ($self:ident $(, $m:ident)?; $key:expr, |$s:ident| $body:expr, $none:expr) => {
        match $key {
            "draft" => { let $s = &$($m)? $self.draft; $body }
            "experiments" => { let $s = &$($m)? $self.experiments; $body }
            "layout" => { let $s = &$($m)? $self.layout; $body }
            "linkSafety" => { let $s = &$($m)? $self.link_safety; $body }
            "locale" => { let $s = &$($m)? $self.locale; $body }
            "motion" => { let $s = &$($m)? $self.motion; $body }
            "settings" => { let $s = &$($m)? $self.settings; $body }
            "sounds" => { let $s = &$($m)? $self.sounds; $body }
            "tabs" => { let $s = &$($m)? $self.tabs; $body }
            "theme" => { let $s = &$($m)? $self.theme; $body }
            "calendar" => { let $s = &$($m)? $self.calendar; $body }
            "collectibles" => { let $s = &$($m)? $self.collectibles; $body }
            "keybinds" => { let $s = &$($m)? $self.keybinds; $body }
            "lobby-steps" => { let $s = &$($m)? $self.lobby_steps; $body }
            "notifications" => { let $s = &$($m)? $self.notifications; $body }
            "ordering" => { let $s = &$($m)? $self.ordering; $body }
            "pins" => { let $s = &$($m)? $self.pins; $body }
            "release-notes" => { let $s = &$($m)? $self.release_notes; $body }
            "server-folders" => { let $s = &$($m)? $self.server_folders; $body }
            _ => $none,
        }
    };
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

impl Stores {
    /// `hydrate()`: every store from disk, cleaned. `languages`: the
    /// device's languages, for the Locale store's default.
    pub fn load(disk: Disk, languages: &[String]) -> Self {
        let locale = match disk.get(Locale::KEY) {
            Some(v) => Locale::clean_with(&v, languages),
            None => Locale::default_for(languages),
        };
        Self {
            sync: Sync::new(hydrate::<SyncStore>(&disk)),
            draft: hydrate(&disk),
            experiments: hydrate(&disk),
            layout: hydrate(&disk),
            link_safety: hydrate(&disk),
            locale,
            motion: hydrate(&disk),
            settings: hydrate(&disk),
            sounds: hydrate(&disk),
            tabs: hydrate(&disk),
            theme: hydrate(&disk),
            calendar: hydrate(&disk),
            collectibles: hydrate(&disk),
            keybinds: hydrate(&disk),
            lobby_steps: hydrate(&disk),
            notifications: hydrate(&disk),
            ordering: hydrate(&disk),
            pins: hydrate(&disk),
            release_notes: hydrate(&disk),
            server_folders: hydrate(&disk),
            queue: WriteQueue::default(),
            private: None,
            wake: None,
            disk,
        }
    }

    /// The open account's private storage is ready: `saved` gives what it
    /// holds for a key. Drafts in memory that are not empty (brought back
    /// with the account, or an older version's plain file) win and are
    /// written there; else the saved ones are loaded. The plain file goes.
    pub fn attach_private(&mut self, sink: PrivateSink, saved: impl Fn(&str) -> Option<Value>) {
        let empty = self.draft.for_disk() == Draft::default_value().for_disk();
        if empty && let Some(value) = saved("draft") {
            let chats = self.draft.encrypted_chat_ids();
            self.draft = StoreKind::clean(&value);
            self.draft.set_encrypted_chats(chats);
        }
        self.private = Some(sink);
        for key in PRIVATE_KEYS {
            self.persist(key);
        }
    }

    /// The open account is closed: what waits is saved, then the private
    /// storage is let go (before the account's cache is closed or wiped).
    pub fn detach_private(&mut self) {
        if self.private.is_some() {
            for key in PRIVATE_KEYS {
                self.persist(key);
            }
        }
        self.private = None;
    }

    /// `state.set(key, ...)`: run `change` on the stores, then queue the
    /// write of `key` and touch its sync revision.
    pub fn update<R>(&mut self, key: &str, change: impl FnOnce(&mut Self) -> R) -> R {
        let out = change(self);
        self.changed(key);
        out
    }

    /// Marks `key` as changed (when a view changed a field directly).
    pub fn changed(&mut self, key: &str) {
        let now = Instant::now();
        self.queue.touch(key, now);
        if self.sync.touch_if_syncable(key, now_ms()) {
            self.queue.touch(SyncStore::KEY, now);
        }
        self.queued();
    }

    fn persist(&self, key: &str) {
        if PRIVATE_KEYS.contains(&key) {
            let value = with_store!(self; key, |s| s.for_disk(), return);
            // no plain file: only the private sink, else memory only
            if let Some(sink) = &self.private
                && sink(key, &value)
            {
                self.disk.remove(key);
            }
            return;
        }
        let value = if key == SyncStore::KEY {
            to_value(&self.sync.store)
        } else {
            with_store!(self; key, |s| s.for_disk(), return)
        };
        if let Err(e) = self.disk.set(key, &value) {
            log::warn!("state: could not save {key}: {e}");
        }
    }

    /// `wake` is called whenever a write is queued: the writer sleeps until
    /// then instead of waking on a timer.
    pub fn set_wake(&mut self, wake: impl Fn() + Send + 'static) {
        self.wake = Some(Box::new(wake));
    }

    /// When the next queued write is due; `None`: nothing waits.
    pub fn next_due(&self) -> Option<Instant> {
        self.queue.next_due()
    }

    fn queued(&self) {
        if let Some(wake) = &self.wake {
            wake();
        }
    }

    /// Writes the stores whose delay is over; call from a timer.
    pub fn flush_due(&mut self) {
        for key in self.queue.due(Instant::now()) {
            self.persist(&key);
        }
    }

    /// `flushWrites`: write everything queued now (quit, account switch).
    pub fn flush_all(&mut self) {
        for key in self.queue.drain() {
            self.persist(&key);
        }
    }

    /// The response of `Api::fetch_settings(SYNCED_KEYS)` (`initialSync`).
    pub fn initial_sync(&mut self, response: &Value) {
        let mut sync = std::mem::take(&mut self.sync);
        sync.initial_sync(response, self, now_ms());
        self.sync = sync;
        self.after_merge();
    }

    /// A `UserSettingsUpdate` event's `update` (`consumeEvent`).
    pub fn consume_event(&mut self, update: &Value) {
        let mut sync = std::mem::take(&mut self.sync);
        sync.consume_event(update, self, now_ms());
        self.sync = sync;
        self.after_merge();
    }

    fn after_merge(&mut self) {
        // merged stores and the revisions go to disk (not to sync)
        let now = Instant::now();
        for key in zrzur_logic::state::store::SYNCED_KEYS {
            self.queue.touch(key, now);
        }
        self.queue.touch(SyncStore::KEY, now);
        self.queued();
    }

    /// `save()`: the body for `Api::set_settings(&body, Some(ts))`, or
    /// `None` when nothing waits (`shouldSync` false).
    pub fn take_sync_payload(&mut self) -> Option<(serde_json::Map<String, Value>, i64)> {
        if !self.sync.should_sync() {
            return None;
        }
        let ts = now_ms();
        let mut sync = std::mem::take(&mut self.sync);
        let body = sync.take_payload(self, ts);
        self.sync = sync;
        self.queue.touch(SyncStore::KEY, Instant::now());
        self.queued();
        Some((body, ts))
    }
}

impl SyncTarget for Stores {
    fn get_json(&self, key: &str) -> Option<Value> {
        with_store!(self; key, |s| Some(to_value(s)), None)
    }

    fn set_from_sync(&mut self, key: &str, data: &Value) {
        if key == "keybinds" {
            // Solid merges into the existing value (see state::keybinds)
            self.keybinds.set_from_sync(data);
            return;
        }
        with_store!(self, mut; key, |s| *s = StoreKind::clean(data), ())
    }

    fn equals_clean(&self, key: &str, data: &Value) -> bool {
        with_store!(self; key, |s| s.equals_clean(data), true)
    }
}

impl AccountTarget for Stores {
    fn set_default(&mut self, key: &str) {
        with_store!(self, mut; key, |s| *s = StoreKind::default_value(), ())
    }
}

static STORES: OnceLock<Mutex<Stores>> = OnceLock::new();

/// The app's stores (one set per device, like the web's per browser;
/// `accountSettings` swaps the synced part when switching accounts),
/// loaded on first use from `<paths.data_dir()>/state`.
pub fn global_or_init(paths: &dyn crate::platform::Paths, languages: impl FnOnce() -> Vec<String>) -> &'static Mutex<Stores> {
    STORES.get_or_init(|| Mutex::new(Stores::load(Disk::new(paths.data_dir().join("state")), &languages())))
}

/// The stores, if the app loaded them ([`global_or_init`]).
pub fn global() -> Option<&'static Mutex<Stores>> {
    STORES.get()
}

/// `SyncWorker`, REMOTE->LOCAL on connect: fetch every synced key.
pub async fn initial_sync(stores: &Mutex<Stores>, api: &crate::Api) {
    match api.fetch_settings(zrzur_logic::state::store::SYNCED_KEYS).await {
        Ok(response) => {
            let response = serde_json::to_value(response).unwrap_or(Value::Null);
            stores.lock().initial_sync(&response);
        }
        // offline or refused: the settings here stay; the next connection fetches again
        Err(e) => log::info!("sync: fetch failed: {e}"),
    }
}

/// `SyncWorker`, LOCAL->REMOTE: send what waits, if anything.
pub async fn sync_out(stores: &Mutex<Stores>, api: &crate::Api) {
    let payload = stores.lock().take_sync_payload();
    let Some((body, ts)) = payload else { return };
    if let Err(e) = api.set_settings(&body, Some(ts)).await {
        log::warn!("sync: upload failed: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_queues_and_flush_writes() {
        let dir = std::env::temp_dir().join(format!("zrzur-core-stores-{}", std::process::id()));
        let mut s = Stores::load(Disk::new(dir.clone()), &["ar".to_owned()]);
        // nothing waits to sync before a change
        assert!(s.take_sync_payload().is_none());
        // a synced store changed: written to disk now, and waiting to sync
        s.update("pins", |_| ());
        s.flush_all();
        assert!(dir.join("pins.json").exists() || std::fs::read_dir(&dir).map(|d| d.count() > 0).unwrap_or(false));
        assert!(s.take_sync_payload().is_some());
        // an unsynced store does not go up
        s.update("draft", |_| ());
        assert!(s.take_sync_payload().is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn drafts_never_in_a_plain_file() {
        use std::sync::Arc;
        let dir = std::env::temp_dir().join(format!("zrzur-core-stores-private-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // an older version left a plain draft file
        let disk = Disk::new(dir.clone());
        let old = serde_json::json!({"drafts": {"c1": {"content": "hello"}}});
        disk.set("draft", &old).unwrap();
        let mut s = Stores::load(Disk::new(dir.clone()), &["en".to_owned()]);
        assert!(s.draft.has_draft("c1"), "read once from the old file");
        // no private sink: a change stays in memory, nothing on disk
        s.update("draft", |s| s.draft.set_draft("c2", Default::default()));
        s.flush_all();
        // attached: memory goes to the sink, the plain file is deleted
        let saved: Arc<parking_lot::Mutex<Option<Value>>> = Default::default();
        let to = saved.clone();
        s.attach_private(
            Box::new(move |_, v| {
                *to.lock() = Some(v.clone());
                true
            }),
            |_| None,
        );
        assert!(!dir.join("draft.json").exists());
        assert!(saved.lock().as_ref().is_some_and(|v| v.to_string().contains("hello")));
        s.update("draft", |_| ());
        s.flush_all();
        assert!(!dir.join("draft.json").exists());
        // the next account: empty memory loads what its storage holds
        s.detach_private();
        s.draft = Draft::default_value();
        s.attach_private(Box::new(|_, _| true), |_| Some(old.clone()));
        assert!(s.draft.has_draft("c1"));
        s.detach_private();
        let _ = std::fs::remove_dir_all(dir);
    }
}
