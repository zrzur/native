//! Port of `src/interface/channels/text/largeServer.ts`.

/// Servers above this size are too large to fetch all members for
pub const LARGE_SERVER_MEMBER_THRESHOLD: u64 = 1000;

/// `isLargeServer`: the server's `approximateMemberCount` (none: not large)
pub fn is_large_server(approximate_member_count: Option<u64>) -> bool {
    approximate_member_count.unwrap_or(0) > LARGE_SERVER_MEMBER_THRESHOLD
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threshold() {
        assert!(!is_large_server(None));
        assert!(!is_large_server(Some(999)));
        assert!(!is_large_server(Some(1000)));
        assert!(is_large_server(Some(1001)));
    }
}
