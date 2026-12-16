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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_loads_and_reports_changes() {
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
