//! Port of `components/client/reconnectDelay.ts`.

/// Longest wait between reconnect attempts, before jitter
pub const MAX_RETRY_SECONDS: f64 = 30.0;

/// Seconds to wait before reconnect attempt number `failures`.
///
/// Exponential backoff, capped: uncapped it reached ~17 minutes after ten
/// failures, so a short outage left clients offline long after the server
/// was back. The ±20% jitter (`random` in `0..1`, the web's `Math.random()`)
/// still spreads reconnects out after an outage.
pub fn reconnect_delay(failures: u32, random: f64) -> f64 {
    let backoff = 2f64.powi(failures.min(1023) as i32) - 1.0;
    MAX_RETRY_SECONDS.min(backoff) * (0.8 + random * 0.4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grows_then_caps() {
        assert_eq!(reconnect_delay(0, 0.5), 0.0);
        assert_eq!(reconnect_delay(1, 0.5), 1.0);
        assert_eq!(reconnect_delay(3, 0.5), 7.0);
        assert_eq!(reconnect_delay(10, 0.5), 30.0);
        assert_eq!(reconnect_delay(5000, 0.5), 30.0);
    }

    #[test]
    fn jitter_is_twenty_percent() {
        assert!((reconnect_delay(10, 0.0) - 24.0).abs() < 1e-9);
        assert!((reconnect_delay(10, 1.0) - 36.0).abs() < 1e-9);
    }
}
