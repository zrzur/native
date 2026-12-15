//! Port of `components/client/messagePruner.ts`.
//!
//! Keeps the message cache from growing for as long as the app is open.
//! A message stays while:
//!
//! - its channel is open, or is one of the recently visited channels kept
//!   for a quick return (see MessageCache);
//! - it is on screen anywhere (search results, pins);
//! - another part of the app says it holds it ([`MessageHolds::hold`]);
//! - it became removable less than the grace time ago.
//!
//! The web's numbers (`MessageCache.tsx`): [`PRUNE_ABOVE`], [`PRUNE_GRACE`],
//! [`PRUNE_EVERY`].

use std::collections::{HashMap, HashSet};

/// Nothing is removed while the cache holds this many messages or fewer
pub const PRUNE_ABOVE: usize = 1000;
/// How long a message must have been removable before it goes (ms)
pub const PRUNE_GRACE: i64 = 6 * 60_000;
/// How often the pruner runs (ms)
pub const PRUNE_EVERY: i64 = 60_000;

/// The part of the message collection the pruner needs
pub trait PrunableMessages {
    fn size(&self) -> usize;
    /// `(message id, channel id)` of every cached message
    fn entries(&self) -> Vec<(String, String)>;
    fn delete(&mut self, id: &str);
}

/// Lists that are not a channel and keep messages in the cache while they
/// show them (the mentions panel, for one). The web keeps these in a
/// module-wide set; here the app owns one and passes it to [`MessagePruner::run`].
#[derive(Default)]
pub struct MessageHolds {
    next: u64,
    holders: HashMap<u64, Box<dyn Fn() -> Vec<String> + Send + Sync>>,
}

impl std::fmt::Debug for MessageHolds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MessageHolds")
            .field("holders", &self.holders.len())
            .finish()
    }
}

impl MessageHolds {
    /// `holdMessages`: `ids` gives the ids held right now. Returns the key to
    /// [`release`](Self::release) with (the web returns a function).
    pub fn hold(&mut self, ids: impl Fn() -> Vec<String> + Send + Sync + 'static) -> u64 {
        self.next += 1;
        self.holders.insert(self.next, Box::new(ids));
        self.next
    }

    pub fn release(&mut self, key: u64) {
        self.holders.remove(&key);
    }

    /// Every id held right now
    pub fn held(&self) -> HashSet<String> {
        self.holders.values().flat_map(|ids| ids()).collect()
    }
}

/// `createMessagePruner`
#[derive(Clone, Debug)]
pub struct MessagePruner {
    /// Nothing is removed while the cache holds this many messages or fewer
    pub limit: usize,
    /// How long a message must have been removable before it goes (ms)
    pub grace: i64,
    /// message id → when it was first seen removable
    marked: HashMap<String, i64>,
}

impl Default for MessagePruner {
    fn default() -> Self {
        Self::new(PRUNE_ABOVE, PRUNE_GRACE)
    }
}

impl MessagePruner {
    pub fn new(limit: usize, grace: i64) -> Self {
        Self {
            limit,
            grace,
            marked: HashMap::new(),
        }
    }

    /// One pass: marks what became removable, removes what has been
    /// removable for the grace time. Returns how many messages were removed.
    pub fn run(
        &mut self,
        messages: &mut impl PrunableMessages,
        is_kept_channel: impl Fn(&str) -> bool,
        is_shown: impl Fn(&str) -> bool,
        holds: &MessageHolds,
        now_ms: i64,
    ) -> usize {
        if messages.size() <= self.limit {
            self.marked.clear();
            return 0;
        }

        let held = holds.held();
        let mut seen = HashSet::new();
        let mut remove = Vec::new();
        for (id, channel_id) in messages.entries() {
            if is_kept_channel(&channel_id) || held.contains(&id) || is_shown(&id) {
                self.marked.remove(&id);
                continue;
            }
            match self.marked.get(&id) {
                None => {
                    self.marked.insert(id.clone(), now_ms);
                }
                Some(&since) if now_ms - since >= self.grace => remove.push(id.clone()),
                Some(_) => {}
            }
            seen.insert(id);
        }

        // marks of messages that left the cache another way
        self.marked.retain(|id, _| seen.contains(id));

        for id in &remove {
            self.marked.remove(id);
            messages.delete(id);
        }
        remove.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct Store(Vec<(String, String)>);

    impl PrunableMessages for Store {
        fn size(&self) -> usize {
            self.0.len()
        }
        fn entries(&self) -> Vec<(String, String)> {
            self.0.clone()
        }
        fn delete(&mut self, id: &str) {
            self.0.retain(|(i, _)| i != id);
        }
    }

    struct T {
        store: Store,
        kept: HashSet<String>,
        shown: HashSet<String>,
        holds: MessageHolds,
        pruner: MessagePruner,
        now: i64,
        counter: usize,
    }

    impl T {
        fn new(limit: usize, grace: i64) -> Self {
            T {
                store: Store::default(),
                kept: HashSet::new(),
                shown: HashSet::new(),
                holds: MessageHolds::default(),
                pruner: MessagePruner::new(limit, grace),
                now: 1_000_000,
                counter: 0,
            }
        }
        fn add(&mut self, channel: &str, count: usize) {
            for _ in 0..count {
                self.counter += 1;
                self.store
                    .0
                    .push((format!("{channel}-{}", self.counter), channel.into()));
            }
        }
        fn run(&mut self) -> usize {
            let (kept, shown) = (&self.kept, &self.shown);
            self.pruner.run(
                &mut self.store,
                |c| kept.contains(c),
                |m| shown.contains(m),
                &self.holds,
                self.now,
            )
        }
        fn ids(&self, channel: &str) -> Vec<String> {
            self.store
                .0
                .iter()
                .filter(|(_, c)| c == channel)
                .map(|(i, _)| i.clone())
                .collect()
        }
    }

    #[test]
    fn does_nothing_while_small() {
        let mut t = T::new(10, 1000);
        t.add("a", 6);
        assert_eq!(t.run(), 0);
        t.now += 5000;
        assert_eq!(t.run(), 0);
        assert_eq!(t.store.size(), 6);
    }

    #[test]
    fn removes_unkept_after_grace() {
        let mut t = T::new(4, 1000);
        t.add("old", 5);
        t.add("open", 5);
        t.kept.insert("open".into());
        assert_eq!(t.run(), 0);
        assert_eq!(t.store.size(), 10);
        t.now += 999;
        assert_eq!(t.run(), 0);
        t.now += 1;
        assert_eq!(t.run(), 5);
        assert!(t.ids("old").is_empty());
        assert_eq!(t.ids("open").len(), 5);
    }

    #[test]
    fn never_removes_on_screen() {
        let mut t = T::new(4, 1000);
        t.add("old", 6);
        let on_screen = t.ids("old")[0].clone();
        t.shown.insert(on_screen.clone());
        t.run();
        t.now += 1000;
        assert_eq!(t.run(), 5);
        assert_eq!(t.ids("old"), vec![on_screen]);
    }

    #[test]
    fn never_removes_held() {
        let mut t = T::new(4, 1000);
        t.add("old", 6);
        let held = t.ids("old")[0].clone();
        let h = Arc::new(Mutex::new(held.clone()));
        let h2 = h.clone();
        let key = t.holds.hold(move || vec![h2.lock().unwrap().clone()]);
        t.run();
        t.now += 1000;
        assert_eq!(t.run(), 5);
        assert_eq!(t.ids("old"), vec![held]);

        t.add("open", 5);
        t.kept.insert("open".into());
        t.holds.release(key);
        assert_eq!(t.run(), 0);
        t.now += 1000;
        assert_eq!(t.run(), 1);
        assert!(t.ids("old").is_empty());
        assert_eq!(t.ids("open").len(), 5);
    }

    #[test]
    fn grace_restarts_when_channel_opened_in_between() {
        let mut t = T::new(4, 1000);
        t.add("a", 6);
        t.run();
        t.now += 600;
        t.kept.insert("a".into());
        assert_eq!(t.run(), 0);
        t.kept.remove("a");
        t.now += 600;
        assert_eq!(t.run(), 0);
        assert_eq!(t.store.size(), 6);
        t.now += 1000;
        assert_eq!(t.run(), 6);
    }

    #[test]
    fn later_messages_get_own_grace() {
        let mut t = T::new(4, 1000);
        t.add("a", 6);
        t.run();
        t.now += 900;
        t.add("b", 3);
        t.run();
        t.now += 100;
        assert_eq!(t.run(), 6);
        assert_eq!(t.ids("b").len(), 3);
    }

    #[test]
    fn forgets_marks_when_small_again() {
        let mut t = T::new(4, 1000);
        t.add("a", 6);
        t.run();
        t.store.0.clear();
        t.add("a", 3);
        t.now += 5000;
        assert_eq!(t.run(), 0);
        t.add("a", 3);
        assert_eq!(t.run(), 0);
        assert_eq!(t.store.size(), 6);
    }
}
