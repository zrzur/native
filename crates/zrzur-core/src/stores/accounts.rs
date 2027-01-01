//! (lane accounts) The store half of `components/client/accountSwitch.ts`:
//! leaving an account takes out its synced settings and drafts (the web's
//! `exportAccount` + `account-drafts:<user>`) and starts the next account
//! from defaults (`resetForNextAccount`, `draft.forgetAccount`); opening it
//! again puts them back (`importAccount`). Where the taken part is kept is
//! the app's choice (the desktop keeps it in that account's encrypted
//! cache, never in a plain file).

use std::time::Instant;

use serde_json::{Value, json};
use zrzur_logic::state::account_settings::{
    export_account, import_account, reset_for_next_account,
};
use zrzur_logic::state::store::{SYNCED_KEYS, StoreKind, to_value};
use zrzur_logic::state::sync::SyncStore;

use super::Stores;

impl Stores {
    /// `leaveAccount`'s store part: what belongs to the open account
    /// (`{settings, drafts}`), then every synced store back to its default
    /// and no drafts, written to disk at once. Settings still waiting to go
    /// to the server must be taken first ([`Stores::take_sync_payload`]).
    pub fn take_account(&mut self) -> Value {
        let settings =
            serde_json::to_value(export_account(&self.sync, self)).unwrap_or(Value::Null);
        let drafts = to_value(&self.draft);
        self.draft.forget_account();
        let mut sync = std::mem::take(&mut self.sync);
        reset_for_next_account(&mut sync, self);
        self.sync = sync;
        self.write_account_part();
        json!({ "settings": settings, "drafts": drafts })
    }

    /// `openAccount`'s store part: an account's own settings and drafts back
    /// (what [`Stores::take_account`] gave for it), not sent to the server.
    pub fn put_account(&mut self, kept: &Value) {
        if let Some(settings) = kept.get("settings") {
            let mut sync = std::mem::take(&mut self.sync);
            import_account(settings, &mut sync, self);
            self.sync = sync;
        }
        if let Some(drafts) = kept.get("drafts").filter(|d| !d.is_null()) {
            self.draft = StoreKind::clean(drafts);
        }
        self.write_account_part();
    }

    /// Signing out of the open account: nothing of it stays for the next
    /// one (synced settings to defaults, drafts gone).
    pub fn forget_open_account(&mut self) {
        let _ = self.take_account();
    }

    /// The synced stores, `sync` and `draft` to disk now.
    fn write_account_part(&mut self) {
        let now = Instant::now();
        for key in SYNCED_KEYS {
            self.queue.touch(key, now);
        }
        self.queue.touch(SyncStore::KEY, now);
        self.queue.touch("draft", now);
        self.flush_all();
    }
}

#[cfg(test)]
mod tests {
    use zrzur_logic::state::store::Disk;
    use zrzur_logic::state::sync::SyncTarget;

    use super::*;

    #[test]
    fn take_resets_and_put_restores() {
        let dir =
            std::env::temp_dir().join(format!("zrzur-core-stores-accounts-{}", std::process::id()));
        let mut s = Stores::load(Disk::new(dir.clone()), &["en".to_owned()]);
        let fresh = s.get_json("pins");
        s.update("pins", |s| {
            s.pins = StoreKind::clean(&json!({"channels": ["c1"]}))
        });
        let mine = s.get_json("pins");
        assert_ne!(mine, fresh);
        let kept = s.take_account();
        // the next account starts from defaults, nothing waits to sync
        assert_eq!(s.get_json("pins"), fresh);
        assert!(s.take_sync_payload().is_none());
        s.put_account(&kept);
        assert_eq!(s.get_json("pins"), mine);
        let _ = std::fs::remove_dir_all(dir);
    }
}
