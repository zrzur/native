//! Port of `components/common/lib/unique.ts`: an id unique within this
//! client only, never to identify something across the network.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};

/// Generation counter
static COUNTER: AtomicU64 = AtomicU64::new(0);

/// `insecureUniqueId`: random digits, the time and a counter
pub fn insecure_unique_id(now_ms: i64) -> String {
    let count = COUNTER.fetch_add(1, Ordering::Relaxed) + 1;
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u64(count);
    format!("{}{now_ms}{count}", hasher.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_the_same() {
        assert_ne!(insecure_unique_id(1), insecure_unique_id(1));
    }
}
