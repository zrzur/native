//! Whose shared screens are open in this app, told to the server only when
//! it settles: tiles come and go for a moment while the call is laid out
//! again, and every report is shown to everybody in the channel.

use std::time::{Duration, Instant};

/// How long the list stays the same before it is told
pub const SETTLE: Duration = Duration::from_millis(1200);

#[derive(Debug, Default)]
pub struct Watching {
    /// What the server was told last (a new call starts with none)
    told: Vec<String>,
    /// What is open now, and since when
    open: Vec<String>,
    since: Option<Instant>,
}

impl Watching {
    /// `open`: the people whose shared screen is drawn now. The list to tell
    /// the server, once it settled and differs from the last one told.
    pub fn step(&mut self, mut open: Vec<String>, now: Instant) -> Option<Vec<String>> {
        open.sort();
        open.dedup();
        if open != self.open {
            self.open = open;
            self.since = Some(now);
            return None;
        }
        let settled = self.since.is_none_or(|t| now.duration_since(t) >= SETTLE);
        if !settled || self.open == self.told {
            return None;
        }
        self.told = self.open.clone();
        Some(self.told.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn told_once_when_it_settled() {
        let (mut w, t) = (Watching::default(), Instant::now());
        assert_eq!(w.step(vec![], t), None);
        assert_eq!(w.step(ids(&["b", "a", "b"]), t), None);
        assert_eq!(w.step(ids(&["a", "b"]), t + SETTLE / 2), None);
        assert_eq!(w.step(ids(&["a", "b"]), t + SETTLE), Some(ids(&["a", "b"])));
        assert_eq!(w.step(ids(&["b", "a"]), t + SETTLE * 3), None);
        // closed: told too
        assert_eq!(w.step(vec![], t + SETTLE * 4), None);
        assert_eq!(w.step(vec![], t + SETTLE * 5), Some(vec![]));
    }

    #[test]
    fn a_blink_is_not_told() {
        let (mut w, t) = (Watching::default(), Instant::now());
        w.step(ids(&["a"]), t);
        assert_eq!(w.step(ids(&["a"]), t + SETTLE), Some(ids(&["a"])));
        assert_eq!(w.step(vec![], t + SETTLE * 2), None);
        assert_eq!(w.step(ids(&["a"]), t + SETTLE * 2 + SETTLE / 4), None);
        assert_eq!(w.step(ids(&["a"]), t + SETTLE * 9), None);
    }
}
