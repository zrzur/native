//! `components/state/stores/Sync.ts` and `SyncWorker.tsx`: settings synced
//! to the server under `/sync/settings/{fetch,set}`.
//!
//! The network calls live in the app (`zrzur_core::Api::fetch_settings` /
//! `set_settings`); this module holds the revisions, the block set and the
//! queue, and decides what to merge or send. The stores themselves are
//! reached through [`SyncTarget`].

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::store::{SYNCED_KEYS, StoreKind, is_synced};

/// What the sync needs from the app's stores.
pub trait SyncTarget {
    /// The store's current value as JSON (`JSON.stringify(state.get(k))`).
    fn get_json(&self, key: &str) -> Option<Value>;
    /// `state[key].setFromSync(blob)`: set the store to `clean(blob)`.
    fn set_from_sync(&mut self, key: &str, data: &Value);
    /// `state[key].equalsClean(blob)`.
    fn equals_clean(&self, key: &str, data: &Value) -> bool;
}

/// The persisted part (`TypeSynchronisation`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SyncStore {
    pub revision: BTreeMap<String, i64>,
}

impl StoreKind for SyncStore {
    const KEY: &'static str = "sync";

    fn default_value() -> Self {
        Self {
            revision: SYNCED_KEYS.iter().map(|k| ((*k).to_owned(), 0)).collect(),
        }
    }

    /// Keeps only synced keys with a truthy revision.
    fn clean(input: &Value) -> Self {
        let revision = input
            .get("revision")
            .and_then(Value::as_object)
            .map(|m| {
                m.iter()
                    .filter(|(k, _)| is_synced(k))
                    .filter_map(|(k, v)| {
                        let n = v.as_f64()?;
                        (n != 0.0 && n.is_finite()).then(|| (k.clone(), n as i64))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self { revision }
    }
}

/// The sync engine (`class Sync`): the store plus the in-memory sets.
#[derive(Debug, Default)]
pub struct Sync {
    pub store: SyncStore,
    block: BTreeSet<String>,
    queue: BTreeSet<String>,
}

impl Sync {
    pub fn new(store: SyncStore) -> Self {
        Self {
            store,
            ..Default::default()
        }
    }

    fn ts(&self, key: &str) -> i64 {
        self.store.revision.get(key).copied().unwrap_or(0)
    }

    /// `touch(key)`: a local change; queue it unless it came from the server.
    /// Returns whether the sync store itself changed (persist it).
    pub fn touch(&mut self, key: &str, now_ms: i64) -> bool {
        if self.block.remove(key) {
            return false;
        }
        self.store.revision.insert(key.to_owned(), now_ms);
        self.queue.insert(key.to_owned());
        true
    }

    /// `touchIfSyncable(key)`: called on every store write.
    pub fn touch_if_syncable(&mut self, key: &str, now_ms: i64) -> bool {
        is_synced(key) && self.touch(key, now_ms)
    }

    /// `merge(ts, key, data)`. `data` is the JSON string from the server;
    /// malformed data is ignored (the web throws and drops it).
    pub fn merge(
        &mut self,
        ts: i64,
        key: &str,
        data: &str,
        target: &mut impl SyncTarget,
        now_ms: i64,
    ) {
        let Ok(blob) = serde_json::from_str::<Value>(data) else {
            log::warn!("sync: malformed value for {key}");
            return;
        };
        let local = self.ts(key);
        if local == 0 || ts > local {
            self.store.revision.insert(key.to_owned(), ts);
            self.block.insert(key.to_owned());
            target.set_from_sync(key, &blob);
            // the web's set() runs touchIfSyncable, which consumes the block
            self.block.remove(key);
        } else if ts != local && !target.equals_clean(key, &blob) {
            self.touch(key, now_ms);
        }
    }

    /// `initialSync`: the response of `/sync/settings/fetch` (each value
    /// `[timestamp, json string]`).
    pub fn initial_sync(&mut self, response: &Value, target: &mut impl SyncTarget, now_ms: i64) {
        let Some(map) = response.as_object() else {
            return;
        };
        for (key, pair) in map {
            if let Some((ts, data)) = pair_of(pair) {
                self.merge(ts, key, data, target, now_ms);
            }
        }
    }

    /// `consumeEvent`: a `UserSettingsUpdate` event's `update`.
    pub fn consume_event(&mut self, update: &Value, target: &mut impl SyncTarget, now_ms: i64) {
        let Some(map) = update.as_object() else {
            return;
        };
        for (key, pair) in map {
            if is_synced(key)
                && let Some((ts, data)) = pair_of(pair)
            {
                self.merge(ts, key, data, target, now_ms);
            }
        }
    }

    /// `setQuietly`: the caller sets the store; this keeps it off the queue.
    pub fn block_next(&mut self, key: &str) {
        self.block.insert(key.to_owned());
    }

    /// `dropQueue()`.
    pub fn drop_queue(&mut self) {
        self.queue.clear();
    }

    /// `shouldSync`.
    pub fn should_sync(&self) -> bool {
        !self.queue.is_empty()
    }

    /// `save()`, first half: the body for `/sync/settings/set?timestamp=ts`
    /// (values are JSON strings), with the revisions moved to `now_ms` and the
    /// queue emptied. Send it with `Api::set_settings(&body, Some(now_ms))`.
    pub fn take_payload(
        &mut self,
        target: &impl SyncTarget,
        now_ms: i64,
    ) -> serde_json::Map<String, Value> {
        let keys: Vec<String> = std::mem::take(&mut self.queue).into_iter().collect();
        let mut body = serde_json::Map::new();
        for key in keys {
            let json = target.get_json(&key).unwrap_or(Value::Null);
            body.insert(key.clone(), Value::String(json.to_string()));
            self.store.revision.insert(key, now_ms);
        }
        body
    }
}

fn pair_of(pair: &Value) -> Option<(i64, &str)> {
    let a = pair.as_array()?;
    Some((a.first()?.as_f64()? as i64, a.get(1)?.as_str()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Default)]
    struct Bag(BTreeMap<String, Value>);
    impl SyncTarget for Bag {
        fn get_json(&self, key: &str) -> Option<Value> {
            self.0.get(key).cloned()
        }
        fn set_from_sync(&mut self, key: &str, data: &Value) {
            self.0.insert(key.to_owned(), data.clone());
        }
        fn equals_clean(&self, key: &str, data: &Value) -> bool {
            self.0.get(key) == Some(data)
        }
    }

    #[test]
    fn clean_keeps_known_nonzero_revisions() {
        let s = SyncStore::clean(&json!({"revision": {"ordering": 5, "pins": 0, "other": 3}}));
        assert_eq!(s.revision, BTreeMap::from([("ordering".into(), 5)]));
    }

    #[test]
    fn newer_remote_value_wins_and_is_not_sent_back() {
        let mut sync = Sync::default();
        let mut bag = Bag::default();
        sync.merge(10, "ordering", r#"{"servers":["a"]}"#, &mut bag, 100);
        assert_eq!(bag.0["ordering"], json!({"servers":["a"]}));
        assert_eq!(sync.store.revision["ordering"], 10);
        assert!(!sync.should_sync());
        // the next local change is sent
        assert!(sync.touch("ordering", 200));
        assert!(sync.should_sync());
    }

    #[test]
    fn older_remote_value_queues_local_copy_if_different() {
        let mut sync = Sync::new(SyncStore {
            revision: BTreeMap::from([("pins".into(), 50)]),
        });
        let mut bag = Bag::default();
        bag.0.insert("pins".into(), json!({"a": 1}));
        sync.merge(40, "pins", r#"{"a":1}"#, &mut bag, 60);
        assert!(!sync.should_sync());
        sync.merge(40, "pins", r#"{"a":2}"#, &mut bag, 60);
        assert!(sync.should_sync());
        let body = sync.take_payload(&bag, 70);
        assert_eq!(body["pins"], json!(r#"{"a":1}"#));
        assert_eq!(sync.store.revision["pins"], 70);
        assert!(!sync.should_sync());
    }

    #[test]
    fn events_skip_unknown_keys_and_bad_json() {
        let mut sync = Sync::default();
        let mut bag = Bag::default();
        sync.consume_event(
            &json!({"x": [1, "{}"], "pins": [5, "{bad"], "keybinds": [6, "{}"]}),
            &mut bag,
            1,
        );
        assert!(!bag.0.contains_key("x"));
        assert!(!bag.0.contains_key("pins"));
        assert_eq!(bag.0["keybinds"], json!({}));
    }

    #[test]
    fn non_synced_keys_are_not_touched() {
        let mut sync = Sync::default();
        assert!(!sync.touch_if_syncable("settings", 1));
        assert!(!sync.should_sync());
    }
}
