//! (security M1) Chats this device knows to be end-to-end encrypted: one
//! with an encrypted message seen here, or the device's own group. Kept in
//! the account's encrypted cache (`known_encrypted`), so a server that later
//! says "encryption is off" cannot make this device send readable text or
//! join a plain call there.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::RwLock;

static CHATS: RwLock<BTreeSet<String>> = RwLock::new(BTreeSet::new());
static CHANGED: AtomicBool = AtomicBool::new(false);

/// The error type a refused send or call carries (as the web's `E2eeRequired`)
pub const REQUIRED: &str = "E2eeRequired";

/// `channel` is encrypted (an encrypted message or group was seen)
pub fn mark(channel: &str) {
    if CHATS.read().contains(channel) {
        return;
    }
    CHATS.write().insert(channel.to_owned());
    CHANGED.store(true, Ordering::Relaxed);
}

/// Whether `channel` is known here to be encrypted
pub fn has(channel: &str) -> bool {
    CHATS.read().contains(channel)
}

/// Every known chat (to save)
pub fn all() -> Vec<String> {
    CHATS.read().iter().cloned().collect()
}

/// The saved list of an account (at sign-in / cache open); replaces the set
pub fn load(chats: impl IntoIterator<Item = String>) {
    *CHATS.write() = chats.into_iter().collect();
    CHANGED.store(false, Ordering::Relaxed);
}

/// Whether the set changed since the last call (then it should be saved)
pub fn take_changed() -> bool {
    CHANGED.swap(false, Ordering::Relaxed)
}

/// Forget everything (sign-out, account switch before the next load)
pub fn clear() {
    CHATS.write().clear();
    CHANGED.store(false, Ordering::Relaxed);
}

/// The last look at a message before it leaves, whoever wrote it: readable
/// text never goes into a chat known to be encrypted.
pub fn check(channel: &str, body: &serde_json::Value) -> Result<(), crate::api::ApiError> {
    if body.get("e2ee").is_none_or(|e| e.is_null()) && has(channel) {
        log::warn!("e2ee: a readable message to an encrypted chat was held back");
        return Err(crate::codec::error_of_kind(REQUIRED));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One set for the whole program: the tests take turns
    static ONE_AT_A_TIME: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

    #[test]
    fn readable_text_is_held_back() {
        let _turn = ONE_AT_A_TIME.lock();
        load(["secret".to_owned()]);
        let plain = serde_json::json!({ "content": "hello" });
        assert_eq!(
            check("secret", &plain).unwrap_err().kind().as_deref(),
            Some(REQUIRED)
        );
        assert!(
            check(
                "secret",
                &serde_json::json!({ "content": "hello", "e2ee": null })
            )
            .is_err()
        );
        assert!(check("secret", &serde_json::json!({ "e2ee": { "epoch": 1 } })).is_ok());
        assert!(check("open", &plain).is_ok());
        clear();
    }

    #[test]
    fn marks_loads_and_reports_changes() {
        let _turn = ONE_AT_A_TIME.lock();
        clear();
        assert!(!has("c1"));
        mark("c1");
        assert!(has("c1"));
        assert!(take_changed());
        mark("c1");
        assert!(!take_changed());
        load(["c2".to_owned()]);
        assert!(!has("c1") && has("c2"));
        assert_eq!(all(), vec!["c2".to_owned()]);
        clear();
    }
}
