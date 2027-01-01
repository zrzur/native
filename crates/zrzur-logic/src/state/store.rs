//! The store framework: `components/state/stores/index.ts` (AbstractStore),
//! `components/state/disk.ts`, `components/state/applySaved.ts`,
//! `components/state/pendingWrites.ts` and the write queue of
//! `components/state/index.tsx`.
//!
//! On the web every store is one JSON value under its key in IndexedDB. Here
//! every store is one JSON file `<data dir>/state/<key>.json` with the same
//! JSON shape, so a value synced from the web (`/sync/settings/*`) reads the
//! same on both sides.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;

/// `DISK_WRITE_WAIT_MS`: delay before a changed store is written to disk.
pub const DISK_WRITE_WAIT: Duration = Duration::from_millis(1200);

/// `IGNORE_WRITE_DELAY`: stores written at once.
pub const IGNORE_WRITE_DELAY: &[&str] = &["auth"];

/// `SYNCED_KEYS` (stores/index.ts): the stores synced to the server, in the
/// web's order.
pub const SYNCED_KEYS: &[&str] = &[
    "calendar",
    "collectibles",
    "keybinds",
    "lobby-steps",
    "notifications",
    "ordering",
    "pins",
    "release-notes",
    "server-folders",
];

/// Whether `key` is one of [`SYNCED_KEYS`].
pub fn is_synced(key: &str) -> bool {
    SYNCED_KEYS.contains(&key)
}

/// One store (`AbstractStore<T, D>`). The value type serialises to the same
/// JSON as the web's store value.
pub trait StoreKind: Sized + Clone + PartialEq + Serialize {
    /// The store's key (`getKey()`), also its file name and sync key.
    const KEY: &'static str;

    /// `default()`.
    fn default_value() -> Self;

    /// `clean(input)`: a valid value from whatever was saved or synced
    /// (an older or newer version, or garbage). Never fails.
    fn clean(input: &Value) -> Self;

    /// `forDisk(value)`: what is written to the device (all by default).
    fn for_disk(&self) -> Value {
        to_value(self)
    }

    /// `equalsClean(data)`: whether `data`, cleaned, equals this value.
    fn equals_clean(&self, data: &Value) -> bool {
        Self::clean(data) == *self
    }
}

/// Serialises a store value (never fails for plain data).
pub fn to_value<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

/// `disk.ts`: a key-value store of JSON values, one file per key.
#[derive(Clone, Debug)]
pub struct Disk {
    dir: PathBuf,
}

impl Disk {
    /// Values live in `dir` (created when first written).
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn file(&self, key: &str) -> PathBuf {
        // keys are fixed names like "server-folders"; keep them file-safe
        let safe: String = key
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        self.dir.join(format!("{safe}.json"))
    }

    /// `diskGet(key)`: the saved value, or `None` (missing or unreadable).
    pub fn get(&self, key: &str) -> Option<Value> {
        let bytes = std::fs::read(self.file(key)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// `diskSet(key, value)`: written atomically (temp file, then rename).
    pub fn set(&self, key: &str, value: &Value) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let path = self.file(key);
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(value)?)?;
        std::fs::rename(tmp, path)
    }

    /// Removes a saved value (account switch, tests).
    pub fn remove(&self, key: &str) {
        let _ = std::fs::remove_file(self.file(key));
    }
}

/// `applySaved` + `hydrate()` for one store: the cleaned value, and whether
/// the saved copy needed cleaning (then it is saved back on this device
/// only, never sent to sync).
pub fn load<S: StoreKind>(disk: &Disk) -> (S, bool) {
    match disk.get(S::KEY) {
        Some(data) => {
            let clean = S::clean(&data);
            let changed = to_value(&clean) != data;
            (clean, changed)
        }
        None => (S::default_value(), false),
    }
}

/// Loads a store and saves it back here if it needed cleaning.
pub fn hydrate<S: StoreKind>(disk: &Disk) -> S {
    let (value, changed) = load::<S>(disk);
    if changed {
        let _ = disk.set(S::KEY, &value.for_disk());
    }
    value
}

/// The write queue of `State.write`: each changed key is written after
/// [`DISK_WRITE_WAIT`] (or at once for [`IGNORE_WRITE_DELAY`]); a newer
/// change to the same key restarts its wait. The owner calls [`Self::due`]
/// from a timer and [`Self::drain`] when the app quits (`flushWrites`).
#[derive(Debug, Default)]
pub struct WriteQueue {
    queue: BTreeMap<String, Instant>,
}

impl WriteQueue {
    /// Queues `key` (`writeQueue[key] = setTimeout(...)`).
    pub fn touch(&mut self, key: &str, now: Instant) {
        let wait = if IGNORE_WRITE_DELAY.contains(&key) {
            Duration::ZERO
        } else {
            DISK_WRITE_WAIT
        };
        self.queue.insert(key.to_owned(), now + wait);
    }

    /// The keys whose wait is over, removed from the queue.
    pub fn due(&mut self, now: Instant) -> Vec<String> {
        let keys: Vec<String> = self
            .queue
            .iter()
            .filter(|(_, t)| **t <= now)
            .map(|(k, _)| k.clone())
            .collect();
        for k in &keys {
            self.queue.remove(k);
        }
        keys
    }

    /// Every queued key (quit: write them all now).
    pub fn drain(&mut self) -> Vec<String> {
        std::mem::take(&mut self.queue).into_keys().collect()
    }

    /// When the next write is due, if any.
    pub fn next_due(&self) -> Option<Instant> {
        self.queue.values().min().copied()
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }
}

/// Lenient readers for `clean()` implementations: they mirror the web's
/// `typeof x === "..." ? x : fallback` checks.
pub mod read {
    use serde_json::Value;

    pub fn obj<'a>(v: &'a Value, key: &str) -> Option<&'a serde_json::Map<String, Value>> {
        v.get(key)?.as_object()
    }
    pub fn bool_or(v: &Value, key: &str, fallback: bool) -> bool {
        v.get(key).and_then(Value::as_bool).unwrap_or(fallback)
    }
    pub fn str_or(v: &Value, key: &str, fallback: &str) -> String {
        v.get(key)
            .and_then(Value::as_str)
            .unwrap_or(fallback)
            .to_owned()
    }
    pub fn opt_str(v: &Value, key: &str) -> Option<String> {
        v.get(key).and_then(Value::as_str).map(str::to_owned)
    }
    pub fn num_or(v: &Value, key: &str, fallback: f64) -> f64 {
        v.get(key)
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite())
            .unwrap_or(fallback)
    }
    pub fn str_list(v: &Value, key: &str) -> Vec<String> {
        v.get(key)
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
    struct Demo {
        on: bool,
    }
    impl StoreKind for Demo {
        const KEY: &'static str = "demo";
        fn default_value() -> Self {
            Demo { on: true }
        }
        fn clean(input: &Value) -> Self {
            Demo {
                on: read::bool_or(input, "on", true),
            }
        }
    }

    fn tmp() -> Disk {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("zrzur-logic-test-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Disk::new(dir)
    }

    #[test]
    fn missing_value_is_default() {
        let disk = tmp();
        assert_eq!(load::<Demo>(&disk), (Demo { on: true }, false));
    }

    #[test]
    fn saved_value_round_trips() {
        let disk = tmp();
        disk.set("demo", &serde_json::json!({"on": false})).unwrap();
        assert_eq!(load::<Demo>(&disk), (Demo { on: false }, false));
    }

    #[test]
    fn dirty_value_is_cleaned_and_resaved() {
        let disk = tmp();
        disk.set("demo", &serde_json::json!({"on": "x", "extra": 1}))
            .unwrap();
        assert_eq!(load::<Demo>(&disk), (Demo { on: true }, true));
        let v = hydrate::<Demo>(&disk);
        assert_eq!(v, Demo { on: true });
        assert_eq!(disk.get("demo"), Some(serde_json::json!({"on": true})));
    }

    #[test]
    fn write_queue_waits_and_restarts() {
        let mut q = WriteQueue::default();
        let t = Instant::now();
        q.touch("settings", t);
        q.touch("auth", t);
        assert_eq!(q.due(t), vec!["auth".to_owned()]);
        assert!(q.due(t + Duration::from_millis(1000)).is_empty());
        q.touch("settings", t + Duration::from_millis(1000));
        assert!(q.due(t + Duration::from_millis(1300)).is_empty());
        assert_eq!(
            q.due(t + Duration::from_millis(2300)),
            vec!["settings".to_owned()]
        );
        assert!(q.is_empty());
    }
}
