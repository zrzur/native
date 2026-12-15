//! Port of `components/client/activitySender.ts`.
//!
//! Sends what the desktop app reports (rich presence) to the server without
//! passing its limit of 5 changes in 20 seconds: at most one message every
//! `gap` ms, the newest value of each source wins, nothing is sent twice in
//! a row, and after a reconnect both are sent again.
//!
//! Sans I/O: every method takes `now_ms` and returns the messages to send
//! now; the app keeps one timer at [`ActivitySender::timer`] (absolute ms)
//! and calls [`ActivitySender::on_timer`] when it is due.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

/// Where an activity comes from
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Rpc,
    Desktop,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Rpc => "Rpc",
            Source::Desktop => "Desktop",
        }
    }
}

/// Wait between two messages; 4.5 s keeps 5 in 20 s with room
pub const DEFAULT_GAP_MS: i64 = 4500;

/// One message to send: the source and its activity (`None` clears)
pub type Send = (Source, Option<Value>);

/// `createActivitySender`
#[derive(Clone, Debug)]
pub struct ActivitySender {
    gap: i64,
    /// What the server has, as far as this side knows
    sent: HashMap<Source, String>,
    /// Values the server refused: never sent again
    refused_values: HashMap<Source, HashSet<String>>,
    /// The newest value of each source
    latest: HashMap<Source, Option<Value>>,
    last: Option<i64>,
    timer: Option<i64>,
    out: Vec<Send>,
}

impl Default for ActivitySender {
    fn default() -> Self {
        Self::new(DEFAULT_GAP_MS)
    }
}

fn key(activity: Option<&Value>) -> String {
    activity.unwrap_or(&Value::Null).to_string()
}

impl ActivitySender {
    pub fn new(gap: i64) -> Self {
        Self {
            gap,
            sent: HashMap::new(),
            refused_values: HashMap::new(),
            latest: HashMap::new(),
            last: None,
            timer: None,
            out: Vec::new(),
        }
    }

    /// When the pending timer fires (absolute ms), if any
    pub fn timer(&self) -> Option<i64> {
        self.timer
    }

    fn waiting(&self) -> Vec<Source> {
        [Source::Rpc, Source::Desktop]
            .into_iter()
            .filter(|source| {
                let Some(value) = self.latest.get(source) else {
                    return false;
                };
                let k = key(value.as_ref());
                let have = self.sent.get(source).cloned().unwrap_or_else(|| key(None));
                k != have
                    && !self
                        .refused_values
                        .get(source)
                        .is_some_and(|s| s.contains(&k))
            })
            .collect()
    }

    fn flush(&mut self, now: i64) {
        self.timer = None;
        let Some(&next) = self.waiting().first() else {
            return;
        };
        if let Some(last) = self.last {
            let wait = last + self.gap - now;
            if wait > 0 {
                self.timer = Some(now + wait);
                return;
            }
        }
        let value = self.latest.get(&next).cloned().flatten();
        self.sent.insert(next, key(value.as_ref()));
        self.last = Some(now);
        self.out.push((next, value));
        if !self.waiting().is_empty() {
            self.timer = Some(now + self.gap);
        }
    }

    fn take(&mut self) -> Vec<Send> {
        std::mem::take(&mut self.out)
    }

    /// A new value from the desktop (`None` clears)
    pub fn set(&mut self, source: Source, activity: Option<Value>, now_ms: i64) -> Vec<Send> {
        self.latest.insert(source, activity);
        if self.timer.is_none() {
            self.flush(now_ms);
        }
        self.take()
    }

    /// The gateway is back: the server forgot this session's activities
    pub fn reconnected(&mut self, now_ms: i64) -> Vec<Send> {
        self.sent.clear();
        self.timer = None;
        self.flush(now_ms);
        self.take()
    }

    /// The server refused the last value sent for `source`. Without
    /// `retry_after` the value is never sent again (not after a reconnect
    /// either); with it (a rate limit) it is tried once more after that wait.
    pub fn refused(&mut self, source: Source, retry_after: Option<i64>, now_ms: i64) {
        let Some(value) = self.sent.get(&source).cloned() else {
            return;
        };
        // what the server holds for this source is unknown now
        self.sent.insert(source, "?".into());
        if let Some(retry) = retry_after {
            self.sent.remove(&source);
            self.timer = Some(now_ms + retry.max(self.gap));
            return;
        }
        self.refused_values.entry(source).or_default().insert(value);
    }

    /// The timer fired (call at or after [`timer`](Self::timer))
    pub fn on_timer(&mut self, now_ms: i64) -> Vec<Send> {
        if self.timer.is_some_and(|at| at <= now_ms) {
            self.flush(now_ms);
        }
        self.take()
    }

    /// Stop all timers
    pub fn stop(&mut self) {
        self.timer = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct T {
        s: ActivitySender,
        now: i64,
        sent: Vec<(Source, Option<Value>, i64)>,
    }

    impl T {
        fn new() -> Self {
            T {
                s: ActivitySender::new(4500),
                now: 0,
                sent: vec![],
            }
        }
        fn rec(&mut self, out: Vec<Send>) {
            for (s, v) in out {
                self.sent.push((s, v, self.now));
            }
        }
        fn set(&mut self, src: Source, name: Option<&str>) {
            let out = self.s.set(src, name.map(|n| json!({"name": n})), self.now);
            self.rec(out);
        }
        fn advance(&mut self, ms: i64) {
            let end = self.now + ms;
            while let Some(at) = self.s.timer().filter(|at| *at <= end) {
                self.now = at;
                let out = self.s.on_timer(at);
                self.rec(out);
            }
            self.now = end;
        }
        fn list(&self) -> Vec<(Source, Option<Value>)> {
            self.sent.iter().map(|(s, v, _)| (*s, v.clone())).collect()
        }
    }

    fn n(name: &str) -> Option<Value> {
        Some(json!({"name": name}))
    }

    #[test]
    fn sends_first_at_once() {
        let mut t = T::new();
        t.set(Source::Desktop, Some("Code"));
        assert_eq!(t.list(), vec![(Source::Desktop, n("Code"))]);
    }

    #[test]
    fn one_per_gap_newest_wins() {
        let mut t = T::new();
        t.set(Source::Desktop, Some("A"));
        t.set(Source::Desktop, Some("B"));
        t.set(Source::Desktop, Some("C"));
        assert_eq!(t.sent.len(), 1);
        t.advance(4500);
        assert_eq!(
            t.list(),
            vec![(Source::Desktop, n("A")), (Source::Desktop, n("C"))]
        );
    }

    #[test]
    fn never_five_in_twenty_seconds() {
        let mut t = T::new();
        for i in 0..300 {
            let src = if i % 2 == 1 {
                Source::Rpc
            } else {
                Source::Desktop
            };
            t.set(src, Some(&format!("n{i}")));
            t.advance(200);
        }
        assert!(t.sent.len() > 5);
        let at: Vec<i64> = t.sent.iter().map(|x| x.2).collect();
        for &start in &at {
            assert!(
                at.iter()
                    .filter(|&&x| x >= start && x < start + 20_000)
                    .count()
                    <= 5
            );
        }
    }

    #[test]
    fn not_what_server_has() {
        let mut t = T::new();
        t.set(Source::Rpc, Some("Game"));
        t.advance(5000);
        t.set(Source::Rpc, Some("Game"));
        t.advance(5000);
        assert_eq!(t.sent.len(), 1);
        t.set(Source::Desktop, None);
        t.advance(5000);
        assert_eq!(t.sent.len(), 1);
    }

    #[test]
    fn both_sources_one_after_other() {
        let mut t = T::new();
        t.set(Source::Rpc, Some("Game"));
        t.set(Source::Desktop, Some("Code"));
        t.advance(4500);
        assert_eq!(
            t.sent.iter().map(|x| x.0).collect::<Vec<_>>(),
            vec![Source::Rpc, Source::Desktop]
        );
    }

    #[test]
    fn again_after_reconnect_not_clear() {
        let mut t = T::new();
        t.set(Source::Rpc, Some("Game"));
        t.set(Source::Desktop, None);
        t.advance(10_000);
        assert_eq!(t.sent.len(), 1);
        let out = t.s.reconnected(t.now);
        t.rec(out);
        t.advance(10_000);
        assert_eq!(
            t.list(),
            vec![(Source::Rpc, n("Game")), (Source::Rpc, n("Game"))]
        );
    }

    #[test]
    fn refused_never_again() {
        let mut t = T::new();
        t.set(Source::Rpc, Some("Bad"));
        t.s.refused(Source::Rpc, None, t.now);
        t.advance(10_000);
        let out = t.s.reconnected(t.now);
        t.rec(out);
        t.advance(10_000);
        t.set(Source::Rpc, Some("Bad"));
        t.advance(10_000);
        assert_eq!(t.list(), vec![(Source::Rpc, n("Bad"))]);
        t.set(Source::Rpc, Some("Good"));
        t.set(Source::Desktop, Some("Code"));
        t.advance(10_000);
        assert_eq!(
            t.list()[1..],
            [(Source::Rpc, n("Good")), (Source::Desktop, n("Code"))]
        );
    }

    #[test]
    fn retry_after_rate_limit() {
        let mut t = T::new();
        t.set(Source::Desktop, Some("Code"));
        t.s.refused(Source::Desktop, Some(8000), t.now);
        t.advance(7000);
        assert_eq!(t.sent.len(), 1);
        t.advance(2000);
        assert_eq!(
            t.list(),
            vec![(Source::Desktop, n("Code")), (Source::Desktop, n("Code"))]
        );
    }

    #[test]
    fn stops_timer() {
        let mut t = T::new();
        t.set(Source::Rpc, Some("A"));
        t.set(Source::Rpc, Some("B"));
        t.s.stop();
        t.advance(10_000);
        assert_eq!(t.sent.len(), 1);
    }
}
