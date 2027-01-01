//! The desktop client's local storage: what one account keeps on this device
//! so the app opens at once on the last screen and can be read offline.
//!
//! Native twin of the web's `components/client/offline` vault and the
//! mobile app's `startSnapshot` / `messageCache`:
//!
//! - **Snapshot**: the last Ready (users, servers, channels, members, emojis,
//!   unreads, settings), drawn before the live connection is up. Voice states
//!   are never kept: a start from the cache must not show anyone in a call.
//! - **Messages**: the newest [`Options::messages_per_channel`] messages of the
//!   [`Options::channels_kept`] channels saved most recently.
//! - **Drafts** per channel (text and replies) and the **outbox** (opaque
//!   JSON), so nothing typed is lost to a restart.
//! - **Values**: small client-only settings (window place, last route,
//!   collapsed categories).
//!
//! One SQLite file per account (WAL) in a folder the caller chooses.
//! **No session token, password or key is ever written here**: those live in
//! the OS credential store. [`Cache::wipe`] removes the account's files on
//! sign-out. Values are encrypted at rest with [`XChaCha`], see [`cipher`].
//!
//! The API is synchronous. A [`Cache`] is `Send` but not `Sync`: own it on one
//! background thread and send it work. Every write method is one transaction.
//!
//! Values are stored as JSON, exactly the wire format of `zrzur_types::models`.
//! Not MessagePack: the models lean on `skip_serializing_if`, untagged enums
//! and `iso8601_timestamp` (whose serde form depends on whether the format is
//! human-readable); `rmp-serde` breaks on skipped fields in its compact form and would
//! be a second, untested encoding of every model. JSON is the one the server
//! and the types' own tests already use, so a model that reads from the wire
//! reads from the cache; it is also readable with the `sqlite3` tool when
//! debugging. The size cost is small next to SQLite's page overhead.

pub mod cipher;
mod error;

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use zrzur_types::EventV1;
use zrzur_types::models::{
    Channel, ChannelUnread, Emoji, Member, Message, ReplyIntent, Server, User, UserSettings,
};

pub use cipher::{Cipher, KEY_LEN, Plain, XChaCha};
pub use error::{Error, Result};
pub use zeroize::Zeroizing;

/// Shape of the tables. A file with another version is emptied on open.
pub const SCHEMA_VERSION: i64 = 1;

/// Shape of the stored snapshot. Bump when [`Snapshot`] changes meaning; an
/// older snapshot then loads as `None` (the app starts online as on a first
/// run) and is replaced by the next save.
pub const SNAPSHOT_VERSION: i64 = 1;

/// How much is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// Newest messages kept per channel (default 100)
    pub messages_per_channel: usize,
    /// Channels whose messages are kept; the least recently saved go first
    /// (default 200)
    pub channels_kept: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            messages_per_channel: 100,
            channels_kept: 200,
        }
    }
}

/// The parts of a Ready that are kept for the next start.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    pub users: Vec<User>,
    pub servers: Vec<Server>,
    pub channels: Vec<Channel>,
    pub members: Vec<Member>,
    pub emojis: Vec<Emoji>,
    pub unreads: Vec<ChannelUnread>,
    pub settings: UserSettings,
}

impl Snapshot {
    /// The kept parts of a `Ready` event; `None` for any other event.
    pub fn from_ready(event: &EventV1) -> Option<Self> {
        match event {
            EventV1::Ready {
                users,
                servers,
                channels,
                members,
                emojis,
                user_settings,
                channel_unreads,
                ..
            } => Some(Self {
                users: users.clone().unwrap_or_default(),
                servers: servers.clone().unwrap_or_default(),
                channels: channels.clone().unwrap_or_default(),
                members: members.clone().unwrap_or_default(),
                emojis: emojis.clone().unwrap_or_default(),
                unreads: channel_unreads.clone().unwrap_or_default(),
                settings: user_settings.clone().unwrap_or_default(),
            }),
            _ => None,
        }
    }

    /// A `Ready` event to feed the same state code as a live one. Nobody is
    /// in a voice room, there is no session id and no policy notice.
    pub fn into_ready(self) -> EventV1 {
        EventV1::Ready {
            users: Some(self.users),
            servers: Some(self.servers),
            channels: Some(self.channels),
            members: Some(self.members),
            emojis: Some(self.emojis),
            voice_states: Some(Vec::new()),
            user_settings: Some(self.settings),
            channel_unreads: Some(self.unreads),
            policy_changes: None,
            session_id: None,
        }
    }
}

/// A snapshot as it was loaded, with when it was saved.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedSnapshot {
    pub snapshot: Snapshot,
    pub saved_at: SystemTime,
}

/// What is being typed in a channel.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct Draft {
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replies: Vec<ReplyIntent>,
}

impl Draft {
    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.replies.is_empty()
    }
}

/// A message waiting to be sent. `id` is the caller's own (the nonce, say);
/// `payload` is whatever the caller needs to send it again.
#[derive(Debug, Clone, PartialEq)]
pub struct OutboxEntry {
    pub id: String,
    pub channel: String,
    pub payload: serde_json::Value,
}

/// One account's cache. See the crate docs.
pub struct Cache {
    conn: Connection,
    path: PathBuf,
    cipher: Box<dyn Cipher>,
    options: Options,
}

impl std::fmt::Debug for Cache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cache")
            .field("path", &self.path)
            .field("cipher", &self.cipher.id())
            .field("options", &self.options)
            .finish()
    }
}

const SNAPSHOT_PARTS: [&str; 7] = [
    "users", "servers", "channels", "members", "emojis", "unreads", "settings",
];

const TABLES: &str = "
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS snapshot (part TEXT PRIMARY KEY NOT NULL, data BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS messages (
    channel TEXT NOT NULL,
    id TEXT NOT NULL,
    data BLOB NOT NULL,
    PRIMARY KEY (channel, id)
);
CREATE TABLE IF NOT EXISTS message_channels (channel TEXT PRIMARY KEY NOT NULL, touched INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS drafts (channel TEXT PRIMARY KEY NOT NULL, data BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS outbox (
    seq INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    channel TEXT NOT NULL,
    data BLOB NOT NULL
);
CREATE TABLE IF NOT EXISTS kv (key TEXT PRIMARY KEY NOT NULL, data BLOB NOT NULL);
";

/// The database file of an account in `dir`.
pub fn database_path(dir: &Path, account_id: &str) -> Result<PathBuf> {
    let ok = !account_id.is_empty()
        && account_id.len() <= 64
        && account_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if !ok {
        return Err(Error::BadAccountId);
    }
    Ok(dir.join(format!("cache-{account_id}.sqlite3")))
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn remove_files(path: &Path) -> Result<()> {
    let base = path.as_os_str().to_owned();
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let mut name = base.clone();
        name.push(suffix);
        match std::fs::remove_file(PathBuf::from(name)) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

fn is_damaged(e: &Error) -> bool {
    matches!(
        e,
        Error::Sqlite(s) if matches!(
            s.sqlite_error_code(),
            Some(rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase)
        )
    )
}

fn connect(path: &Path, cipher_id: &str) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    let mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
    if !mode.eq_ignore_ascii_case("wal") {
        log::warn!("cache: journal mode is {mode}, not WAL");
    }
    // NORMAL is safe with WAL (a power cut may lose the last commits, never
    // corrupt); FAST secure_delete zeroes freed content where it costs no I/O,
    // so deleted messages do not linger in the file.
    conn.execute_batch("PRAGMA synchronous = NORMAL; PRAGMA secure_delete = FAST;")?;

    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let stored_cipher: Option<String> = if version == SCHEMA_VERSION {
        conn.query_row("SELECT value FROM meta WHERE key = 'cipher'", [], |r| {
            r.get(0)
        })
        .optional()?
    } else {
        None
    };
    if version != SCHEMA_VERSION || stored_cipher.as_deref() != Some(cipher_id) {
        if version != 0 {
            log::info!("cache: schema {version} / cipher {stored_cipher:?} differ, starting empty");
        }
        let tx = conn.unchecked_transaction()?;
        let tables: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
            )?;
            stmt.query_map([], |r| r.get(0))?
                .collect::<Result<_, _>>()?
        };
        for table in tables {
            tx.execute_batch(&format!("DROP TABLE \"{}\";", table.replace('"', "\"\"")))?;
        }
        tx.execute_batch(TABLES)?;
        tx.execute(
            "INSERT INTO meta (key, value) VALUES ('cipher', ?1)",
            [cipher_id],
        )?;
        tx.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION};"))?;
        tx.commit()?;
    }
    Ok(conn)
}

impl Cache {
    /// Opens (or creates) the cache of `account_id` in `dir`, with the
    /// default [`Options`] and no encryption.
    pub fn open(dir: &Path, account_id: &str) -> Result<Self> {
        Self::open_with(dir, account_id, Options::default(), Box::new(Plain))
    }

    /// Opens (or creates) the cache of `account_id` in `dir`. A damaged file,
    /// a file of another schema or one written with another cipher is
    /// replaced by an empty one: the cache is only ever a copy.
    pub fn open_with(
        dir: &Path,
        account_id: &str,
        options: Options,
        cipher: Box<dyn Cipher>,
    ) -> Result<Self> {
        let path = database_path(dir, account_id)?;
        std::fs::create_dir_all(dir)?;
        // the file exists as this user's only before SQLite opens it (its
        // `-wal`/`-shm` files take the database file's mode)
        #[cfg(unix)]
        {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .mode(0o600)
                .open(&path)?;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        }
        let conn = match connect(&path, cipher.id()) {
            Err(e) if is_damaged(&e) => {
                log::warn!("cache: damaged file, starting empty: {e}");
                remove_files(&path)?;
                connect(&path, cipher.id())?
            }
            other => other?,
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(Self {
            conn,
            path,
            cipher,
            options,
        })
    }

    /// The database file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Bytes on disk: the database and its write-ahead log.
    pub fn disk_size(&self) -> u64 {
        let mut wal = self.path.as_os_str().to_owned();
        wal.push("-wal");
        [self.path.clone(), PathBuf::from(wal)]
            .iter()
            .filter_map(|p| std::fs::metadata(p).ok())
            .map(|m| m.len())
            .sum()
    }

    /// Folds the write-ahead log into the database file and empties it.
    /// Worth calling when the app goes to the background or quits.
    pub fn checkpoint(&mut self) -> Result<()> {
        self.conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        Ok(())
    }

    /// Signs out: closes the cache and removes the account's files.
    pub fn wipe(self) -> Result<()> {
        let path = self.path.clone();
        self.conn.close().map_err(|(_, e)| Error::Sqlite(e))?;
        remove_files(&path)
    }

    /// Removes an account's files without opening them (no `Cache` open for
    /// it on this process).
    pub fn wipe_account(dir: &Path, account_id: &str) -> Result<()> {
        remove_files(&database_path(dir, account_id)?)
    }

    fn seal<T: Serialize + ?Sized>(&self, value: &T) -> Result<Vec<u8>> {
        self.cipher.seal(serde_json::to_vec(value)?)
    }

    /// `None` when the value cannot be opened or no longer fits the type
    /// (another backend version): such a value counts as absent.
    fn unseal<T: DeserializeOwned>(&self, data: Vec<u8>, what: &str) -> Option<T> {
        let plain = match self.cipher.open(data) {
            Ok(plain) => plain,
            Err(e) => {
                log::warn!("cache: cannot open {what}: {e}");
                return None;
            }
        };
        match serde_json::from_slice(&plain) {
            Ok(value) => Some(value),
            Err(e) => {
                log::warn!("cache: cannot read {what}: {e}");
                None
            }
        }
    }

    // ---- snapshot ------------------------------------------------------

    /// Replaces the stored snapshot with `snapshot`, stamped now.
    pub fn save_snapshot(&mut self, snapshot: &Snapshot) -> Result<()> {
        let parts: [Vec<u8>; 7] = [
            self.seal(&snapshot.users)?,
            self.seal(&snapshot.servers)?,
            self.seal(&snapshot.channels)?,
            self.seal(&snapshot.members)?,
            self.seal(&snapshot.emojis)?,
            self.seal(&snapshot.unreads)?,
            self.seal(&snapshot.settings)?,
        ];
        let tx = self.conn.unchecked_transaction()?;
        {
            let mut put =
                tx.prepare_cached("INSERT OR REPLACE INTO snapshot (part, data) VALUES (?1, ?2)")?;
            for (name, data) in SNAPSHOT_PARTS.iter().zip(parts.iter()) {
                put.execute(params![name, data])?;
            }
            let mut meta =
                tx.prepare_cached("INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)")?;
            meta.execute(params!["snapshot_version", SNAPSHOT_VERSION.to_string()])?;
            meta.execute(params!["snapshot_saved_at", now_ms().to_string()])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The stored snapshot, or `None` when there is none, it is of another
    /// [`SNAPSHOT_VERSION`] or any part of it cannot be read.
    pub fn load_snapshot(&self) -> Result<Option<SavedSnapshot>> {
        let meta = |key: &str| -> Result<Option<i64>> {
            let value: Option<String> = self
                .conn
                .prepare_cached("SELECT value FROM meta WHERE key = ?1")?
                .query_row([key], |r| r.get(0))
                .optional()?;
            Ok(value.and_then(|v| v.parse().ok()))
        };
        if meta("snapshot_version")? != Some(SNAPSHOT_VERSION) {
            return Ok(None);
        }
        let saved_at = UNIX_EPOCH
            + Duration::from_millis(meta("snapshot_saved_at")?.unwrap_or(0).max(0) as u64);

        let mut stmt = self
            .conn
            .prepare_cached("SELECT data FROM snapshot WHERE part = ?1")?;
        let mut part = |name: &str| -> Result<Option<Vec<u8>>> {
            Ok(stmt.query_row([name], |r| r.get(0)).optional()?)
        };
        macro_rules! read {
            ($name:literal) => {
                match part($name)?.and_then(|data| self.unseal(data, concat!("snapshot ", $name))) {
                    Some(value) => value,
                    None => return Ok(None),
                }
            };
        }
        let snapshot = Snapshot {
            users: read!("users"),
            servers: read!("servers"),
            channels: read!("channels"),
            members: read!("members"),
            emojis: read!("emojis"),
            unreads: read!("unreads"),
            settings: read!("settings"),
        };
        Ok(Some(SavedSnapshot { snapshot, saved_at }))
    }

    /// Forgets the snapshot (messages, drafts and settings stay).
    pub fn clear_snapshot(&mut self) -> Result<()> {
        self.conn.execute_batch(
            "BEGIN; DELETE FROM snapshot; DELETE FROM meta WHERE key LIKE 'snapshot_%'; COMMIT;",
        )?;
        Ok(())
    }

    // ---- messages ------------------------------------------------------

    fn write_messages(&mut self, channel: &str, messages: &[Message], replace: bool) -> Result<()> {
        let mut rows = Vec::with_capacity(messages.len());
        for message in messages {
            if message.channel != channel {
                log::warn!("cache: message {} is not in channel {channel}", message.id);
                continue;
            }
            rows.push((message.id.as_str(), self.seal(message)?));
        }
        let tx = self.conn.unchecked_transaction()?;
        if replace {
            tx.prepare_cached("DELETE FROM messages WHERE channel = ?1")?
                .execute([channel])?;
        }
        tx.prepare_cached(
            "INSERT INTO message_channels (channel, touched)
             VALUES (?1, (SELECT COALESCE(MAX(touched), 0) + 1 FROM message_channels))
             ON CONFLICT (channel) DO UPDATE SET touched = excluded.touched",
        )?
        .execute([channel])?;
        {
            let mut put = tx.prepare_cached(
                "INSERT OR REPLACE INTO messages (channel, id, data) VALUES (?1, ?2, ?3)",
            )?;
            for (id, data) in &rows {
                put.execute(params![channel, id, data])?;
            }
        }
        prune_channel(&tx, channel, self.options.messages_per_channel)?;
        let keep = self.options.channels_kept as i64;
        tx.prepare_cached(
            "DELETE FROM messages WHERE channel IN
             (SELECT channel FROM message_channels ORDER BY touched DESC LIMIT -1 OFFSET ?1)",
        )?
        .execute([keep])?;
        tx.prepare_cached(
            "DELETE FROM message_channels WHERE channel IN
             (SELECT channel FROM message_channels ORDER BY touched DESC LIMIT -1 OFFSET ?1)",
        )?
        .execute([keep])?;
        tx.commit()?;
        Ok(())
    }

    /// Adds or updates messages of `channel` (a page loaded while scrolling,
    /// say) and marks the channel as just used. Only the newest
    /// [`Options::messages_per_channel`] stay. Messages of another channel
    /// are skipped.
    pub fn save_messages(&mut self, channel: &str, messages: &[Message]) -> Result<()> {
        self.write_messages(channel, messages, false)
    }

    /// Makes `messages` the whole kept window of `channel`: for the fresh
    /// latest page, so what was deleted or edited while away is not kept.
    pub fn replace_messages(&mut self, channel: &str, messages: &[Message]) -> Result<()> {
        self.write_messages(channel, messages, true)
    }

    /// A message from the live connection (`Message`, or a `MessageUpdate`
    /// applied by the caller): stored only if its channel is already kept,
    /// and without changing which channels are kept. Returns whether it was
    /// stored.
    pub fn put_live_message(&mut self, message: &Message) -> Result<bool> {
        let data = self.seal(message)?;
        let tx = self.conn.unchecked_transaction()?;
        let kept = tx
            .prepare_cached("SELECT 1 FROM message_channels WHERE channel = ?1")?
            .exists([&message.channel])?;
        if kept {
            tx.prepare_cached(
                "INSERT OR REPLACE INTO messages (channel, id, data) VALUES (?1, ?2, ?3)",
            )?
            .execute(params![message.channel, message.id, data])?;
            prune_channel(&tx, &message.channel, self.options.messages_per_channel)?;
        }
        tx.commit()?;
        Ok(kept)
    }

    /// The newest `limit` kept messages of `channel`, oldest first (the order
    /// they are drawn in). Messages that can no longer be read are skipped.
    pub fn load_messages(&self, channel: &str, limit: usize) -> Result<Vec<Message>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT data FROM messages WHERE channel = ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let rows: Vec<Vec<u8>> = stmt
            .query_map(params![channel, limit as i64], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        let mut messages: Vec<Message> = rows
            .into_iter()
            .filter_map(|data| self.unseal(data, "message"))
            .collect();
        messages.reverse();
        Ok(messages)
    }

    /// `MessageDelete`.
    pub fn delete_message(&mut self, channel: &str, id: &str) -> Result<()> {
        self.delete_messages(channel, &[id])
    }

    /// `BulkMessageDelete`.
    pub fn delete_messages<S: AsRef<str>>(&mut self, channel: &str, ids: &[S]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        {
            let mut del =
                tx.prepare_cached("DELETE FROM messages WHERE channel = ?1 AND id = ?2")?;
            for id in ids {
                del.execute(params![channel, id.as_ref()])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// `ChannelDelete`, or leaving the server: the channel's messages and
    /// draft go. (Outbox entries stay: the caller decides what to do with
    /// them when sending fails.)
    pub fn forget_channel(&mut self, channel: &str) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for sql in [
            "DELETE FROM messages WHERE channel = ?1",
            "DELETE FROM message_channels WHERE channel = ?1",
            "DELETE FROM drafts WHERE channel = ?1",
        ] {
            tx.prepare_cached(sql)?.execute([channel])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Channels whose messages are kept, most recently saved first.
    pub fn kept_channels(&self) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT channel FROM message_channels ORDER BY touched DESC")?;
        let channels = stmt
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        Ok(channels)
    }

    // ---- drafts --------------------------------------------------------

    /// Keeps the draft of `channel`; an empty draft removes it.
    pub fn save_draft(&mut self, channel: &str, draft: &Draft) -> Result<()> {
        if draft.is_empty() {
            return self.delete_draft(channel);
        }
        let data = self.seal(draft)?;
        self.conn
            .prepare_cached("INSERT OR REPLACE INTO drafts (channel, data) VALUES (?1, ?2)")?
            .execute(params![channel, data])?;
        Ok(())
    }

    pub fn load_draft(&self, channel: &str) -> Result<Option<Draft>> {
        let data: Option<Vec<u8>> = self
            .conn
            .prepare_cached("SELECT data FROM drafts WHERE channel = ?1")?
            .query_row([channel], |r| r.get(0))
            .optional()?;
        Ok(data.and_then(|data| self.unseal(data, "draft")))
    }

    /// Every kept draft, by channel id.
    pub fn load_drafts(&self) -> Result<Vec<(String, Draft)>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT channel, data FROM drafts ORDER BY channel")?;
        let rows: Vec<(String, Vec<u8>)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        Ok(rows
            .into_iter()
            .filter_map(|(channel, data)| Some((channel, self.unseal(data, "draft")?)))
            .collect())
    }

    pub fn delete_draft(&mut self, channel: &str) -> Result<()> {
        self.conn
            .prepare_cached("DELETE FROM drafts WHERE channel = ?1")?
            .execute([channel])?;
        Ok(())
    }

    // ---- outbox --------------------------------------------------------

    /// Adds an entry, or updates the one with the same id in place (it keeps
    /// its place in the queue).
    pub fn outbox_put(&mut self, entry: &OutboxEntry) -> Result<()> {
        let data = self.seal(&entry.payload)?;
        self.conn
            .prepare_cached(
                "INSERT INTO outbox (id, channel, data) VALUES (?1, ?2, ?3)
                 ON CONFLICT (id) DO UPDATE SET channel = excluded.channel, data = excluded.data",
            )?
            .execute(params![entry.id, entry.channel, data])?;
        Ok(())
    }

    /// Every waiting entry, in the order they were first put.
    pub fn outbox_load(&self) -> Result<Vec<OutboxEntry>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT id, channel, data FROM outbox ORDER BY seq")?;
        let rows: Vec<(String, String, Vec<u8>)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        Ok(rows
            .into_iter()
            .filter_map(|(id, channel, data)| {
                Some(OutboxEntry {
                    payload: self.unseal(data, "outbox entry")?,
                    id,
                    channel,
                })
            })
            .collect())
    }

    /// The entry was sent (or given up on).
    pub fn outbox_remove(&mut self, id: &str) -> Result<()> {
        self.conn
            .prepare_cached("DELETE FROM outbox WHERE id = ?1")?
            .execute([id])?;
        Ok(())
    }

    // ---- client settings -----------------------------------------------

    /// Keeps a small client-only value (window place, last route …). Never
    /// a token or a secret.
    pub fn set_value<T: Serialize + ?Sized>(&mut self, key: &str, value: &T) -> Result<()> {
        let data = self.seal(value)?;
        self.conn
            .prepare_cached("INSERT OR REPLACE INTO kv (key, data) VALUES (?1, ?2)")?
            .execute(params![key, data])?;
        Ok(())
    }

    /// The value under `key`, or `None` if absent or of another shape.
    pub fn get_value<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let data: Option<Vec<u8>> = self
            .conn
            .prepare_cached("SELECT data FROM kv WHERE key = ?1")?
            .query_row([key], |r| r.get(0))
            .optional()?;
        Ok(data.and_then(|data| self.unseal(data, "value")))
    }

    pub fn remove_value(&mut self, key: &str) -> Result<()> {
        self.conn
            .prepare_cached("DELETE FROM kv WHERE key = ?1")?
            .execute([key])?;
        Ok(())
    }
}

/// Keeps the newest `keep` messages of `channel`. Message ids are ULIDs, so
/// their text order is their time order.
fn prune_channel(conn: &Connection, channel: &str, keep: usize) -> Result<()> {
    if keep == 0 {
        conn.prepare_cached("DELETE FROM messages WHERE channel = ?1")?
            .execute([channel])?;
        return Ok(());
    }
    conn.prepare_cached(
        "DELETE FROM messages WHERE channel = ?1 AND id <
         (SELECT id FROM messages WHERE channel = ?1 ORDER BY id DESC LIMIT 1 OFFSET ?2)",
    )?
    .execute(params![channel, keep as i64 - 1])?;
    Ok(())
}
