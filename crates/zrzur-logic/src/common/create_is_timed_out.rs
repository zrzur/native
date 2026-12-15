//! Port of `components/common/lib/createIsTimedOut.ts` (no timers): whether
//! a member's timeout (a time in the future) is still running, and when to
//! look again so the answer flips exactly at expiry, never by polling.

/// The `createIsTimedOut` memo: a timeout set and later than now
pub fn is_timed_out(timeout_ms: Option<i64>, now_ms: i64) -> bool {
    matches!(timeout_ms, Some(t) if t > now_ms)
}

/// The `createEffect` timer: in how many milliseconds the answer flips, or
/// `None` when nothing needs scheduling (no timeout, or already over)
pub fn flips_in(timeout_ms: Option<i64>, now_ms: i64) -> Option<i64> {
    let ms = timeout_ms? - now_ms;
    (ms > 0).then_some(ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flips_at_expiry() {
        assert!(!is_timed_out(None, 10));
        assert!(is_timed_out(Some(20), 10));
        assert!(!is_timed_out(Some(20), 20));
        assert_eq!(flips_in(Some(20), 10), Some(10));
        assert_eq!(flips_in(Some(20), 25), None);
        assert_eq!(flips_in(None, 25), None);
    }
}
