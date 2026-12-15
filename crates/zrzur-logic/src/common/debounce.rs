//! Port of `components/common/lib/debounce.ts` (no timers): each call
//! pushes the deadline back; the callback runs once, with the newest
//! arguments, `duration` after the last call.

#[derive(Clone, Debug)]
pub struct Debounce<A> {
    duration_ms: i64,
    pending: Option<(i64, A)>,
}

impl<A> Debounce<A> {
    pub fn new(duration_ms: i64) -> Self {
        Self {
            duration_ms,
            pending: None,
        }
    }

    /// The debounced function was called: the old timer goes, a new one starts
    pub fn call(&mut self, args: A, now_ms: i64) {
        self.pending = Some((now_ms + self.duration_ms, args));
    }

    /// When the callback is due (for the app's one timer), if a call waits
    pub fn deadline(&self) -> Option<i64> {
        self.pending.as_ref().map(|(at, _)| *at)
    }

    /// The arguments to run the callback with, once its time has come
    pub fn take_due(&mut self, now_ms: i64) -> Option<A> {
        match &self.pending {
            Some((at, _)) if *at <= now_ms => self.pending.take().map(|(_, a)| a),
            _ => None,
        }
    }

    /// `clearTimeout` without a new call
    pub fn cancel(&mut self) {
        self.pending = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_once_with_the_newest() {
        let mut d = Debounce::new(300);
        d.call("a", 0);
        d.call("ab", 200);
        assert_eq!(d.take_due(300), None);
        assert_eq!(d.deadline(), Some(500));
        assert_eq!(d.take_due(500), Some("ab"));
        assert_eq!(d.take_due(900), None);
    }
}
