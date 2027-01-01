//! `components/state/stores/accountSettings.ts`: each account's synced
//! settings when switching accounts (export, import, reset), with its part
//! of `stores/Sync.test.ts`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::store::{SYNCED_KEYS, StoreKind};
use super::sync::{Sync, SyncStore, SyncTarget};

/// `AccountSettings`: one account's synced settings, kept on the device
/// while another account is open.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AccountSettings {
    pub revision: BTreeMap<String, i64>,
    pub data: BTreeMap<String, Value>,
}

/// What a reset needs beyond [`SyncTarget`].
pub trait AccountTarget: SyncTarget {
    /// Set a synced store to its `default()`.
    fn set_default(&mut self, key: &str);
}

/// `setQuietly(key, ...)`: set without queueing it for the server (the web's
/// `set()` runs `touchIfSyncable`, which consumes the block).
fn set_quietly(sync: &mut Sync, key: &str, apply: impl FnOnce()) {
    sync.block_next(key);
    apply();
    sync.touch_if_syncable(key, 0);
}

/// `exportAccount(state)`: this account's synced settings and when each was
/// changed (a JSON copy; missing stores are left out like `undefined`).
pub fn export_account(sync: &Sync, target: &impl SyncTarget) -> AccountSettings {
    AccountSettings {
        revision: sync.store.revision.clone(),
        data: SYNCED_KEYS
            .iter()
            .filter_map(|k| Some(((*k).to_owned(), target.get_json(k)?)))
            .collect(),
    }
}

/// `importAccount(state, sync, saved)`: put back an account's own synced
/// settings when it is opened again (not sent to the server). `saved` is
/// what was kept on the device (checked here). The caller persists
/// `sync.store` and the changed stores afterwards.
pub fn import_account(saved: &Value, sync: &mut Sync, target: &mut impl SyncTarget) {
    let Some(data) = saved
        .get("data")
        .filter(|d| !d.is_null() && d.as_bool() != Some(false))
    else {
        return;
    };
    for key in SYNCED_KEYS {
        match data.get(*key) {
            None | Some(Value::Null) => continue,
            Some(value) => set_quietly(sync, key, || target.set_from_sync(key, value)),
        }
    }
    let revision = saved.get("revision").cloned().unwrap_or(Value::Null);
    sync.store = SyncStore::clean(&serde_json::json!({ "revision": revision }));
}

/// `resetForNextAccount(state, sync)`: every synced setting back to its
/// default without telling the server, and the revisions forgotten, so the
/// next account's own settings from the server win.
pub fn reset_for_next_account(sync: &mut Sync, target: &mut impl AccountTarget) {
    sync.drop_queue();
    for key in SYNCED_KEYS {
        set_quietly(sync, key, || target.set_default(key));
    }
    sync.store = SyncStore::default_value();
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The web test's stand-in: plain objects, `clean` is the identity,
    /// `default()` is `{ empty: true }`.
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
    impl AccountTarget for Bag {
        fn set_default(&mut self, key: &str) {
            self.0.insert(key.to_owned(), json!({"empty": true}));
        }
    }

    // Sync.test.ts: "synced settings when switching accounts"
    #[test]
    fn keeps_this_accounts_settings_and_starts_next_from_defaults() {
        let mut bag = Bag::default();
        for k in SYNCED_KEYS {
            bag.0.insert((*k).to_owned(), json!({"mine": k}));
        }
        let mut sync = Sync::new(SyncStore::clean(
            &json!({"revision": {"ordering": 5, "keybinds": 7}}),
        ));

        let saved = export_account(&sync, &bag);
        assert_eq!(saved.data["ordering"], json!({"mine": "ordering"}));
        assert_eq!(
            saved.revision,
            BTreeMap::from([("keybinds".into(), 7), ("ordering".into(), 5)])
        );

        reset_for_next_account(&mut sync, &mut bag);
        assert_eq!(bag.0["ordering"], json!({"empty": true}));
        assert_eq!(bag.0["server-folders"], json!({"empty": true}));
        assert!(sync.store.revision.values().all(|ts| *ts == 0));
        // nothing of the reset goes to the server
        assert!(!sync.should_sync());
        assert!(sync.take_payload(&bag, 1).is_empty());

        let kept = serde_json::to_value(&saved).unwrap();
        import_account(&kept, &mut sync, &mut bag);
        assert_eq!(bag.0["ordering"], json!({"mine": "ordering"}));
        assert_eq!(
            sync.store.revision,
            BTreeMap::from([("keybinds".into(), 7), ("ordering".into(), 5)])
        );
        assert!(!sync.should_sync());
        // a later local change is sent again
        assert!(sync.touch("pins", 9));
        assert!(sync.should_sync());
    }

    #[test]
    fn import_ignores_garbage() {
        let mut sync = Sync::default();
        let mut bag = Bag::default();
        import_account(&json!("x"), &mut sync, &mut bag);
        import_account(&json!({"revision": {}}), &mut sync, &mut bag);
        assert!(bag.0.is_empty());
    }
}
