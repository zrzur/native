//! Port of `components/app/interface/channels/text/channelStateCache.ts`:
//! what a channel looked like when the person left it, for the channels
//! they left most recently, and which channels still need their messages.

use std::collections::HashMap;

/// `createChannelStateCache<T>(limit)`.
#[derive(Clone, Debug)]
pub struct ChannelStateCache<T> {
    limit: usize,
    /// channel id → state, least recently left first
    states: Vec<(String, T)>,
    /// channel id → how many message lists show it right now
    open: HashMap<String, usize>,
}

impl<T> ChannelStateCache<T> {
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            states: Vec::new(),
            open: HashMap::new(),
        }
    }

    fn index(&self, id: &str) -> Option<usize> {
        self.states.iter().position(|(k, _)| k == id)
    }

    /// `manage`: keep the state of a channel that is being left.
    pub fn manage(&mut self, channel_id: &str, state: T) {
        if let Some(i) = self.index(channel_id) {
            self.states.remove(i);
        }
        self.states.push((channel_id.to_string(), state));
        while self.states.len() > self.limit {
            self.states.remove(0);
        }
    }

    /// `unmanage`: take the state of a channel that is being opened.
    pub fn unmanage(&mut self, channel_id: &str) -> Option<T> {
        let i = self.index(channel_id)?;
        Some(self.states.remove(i).1)
    }

    pub fn get(&self, channel_id: &str) -> Option<&T> {
        self.index(channel_id).map(|i| &self.states[i].1)
    }

    /// `set`: replace the state of a channel that is kept; others are ignored.
    pub fn set(&mut self, channel_id: &str, state: T) {
        if let Some(i) = self.index(channel_id) {
            self.states[i].1 = state;
        }
    }

    /// `clear`: forget every kept state (the open counts stay, as on the web).
    pub fn clear(&mut self) {
        self.states.clear();
    }

    /// `opened`: a message list shows the channel.
    pub fn opened(&mut self, channel_id: &str) {
        *self.open.entry(channel_id.to_string()).or_insert(0) += 1;
    }

    /// `closed`: that message list is gone or shows another channel.
    pub fn closed(&mut self, channel_id: &str) {
        let count = self.open.get(channel_id).copied().unwrap_or(0);
        if count > 1 {
            self.open.insert(channel_id.to_string(), count - 1);
        } else {
            self.open.remove(channel_id);
        }
    }

    /// `heldIds`: the ids of the messages the kept states show, and of the
    /// messages those reply to. `items_of` gives `(id, reply ids)` per item.
    pub fn held_ids<'a, I>(
        &'a self,
        items_of: impl Fn(&'a T) -> I + 'a,
    ) -> impl Iterator<Item = String> + 'a
    where
        I: IntoIterator<Item = (String, Vec<String>)> + 'a,
    {
        self.states.iter().flat_map(move |(_, state)| {
            items_of(state)
                .into_iter()
                .flat_map(|(id, replies)| std::iter::once(id).chain(replies))
        })
    }

    /// `isKept`: whether the channel's messages are still needed.
    pub fn is_kept(&self, channel_id: &str) -> bool {
        self.open.contains_key(channel_id) || self.index(channel_id).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gives_state_back_once() {
        let mut cache = ChannelStateCache::new(3);
        cache.manage("a", "state a");
        assert_eq!(cache.unmanage("a"), Some("state a"));
        assert_eq!(cache.unmanage("a"), None);
    }

    #[test]
    fn keeps_most_recent_only() {
        let mut cache = ChannelStateCache::new(3);
        for id in ["a", "b", "c", "d"] {
            cache.manage(id, id);
        }
        assert_eq!(cache.unmanage("a"), None);
        assert_eq!(cache.unmanage("b"), Some("b"));
        assert_eq!(cache.unmanage("d"), Some("d"));
    }

    #[test]
    fn leaving_again_makes_most_recent() {
        let mut cache = ChannelStateCache::new(3);
        for id in ["a", "b", "c"] {
            cache.manage(id, id.to_string());
        }
        cache.manage("a", "a again".into());
        cache.manage("d", "d".into());
        assert_eq!(cache.unmanage("b"), None);
        assert_eq!(cache.unmanage("a").as_deref(), Some("a again"));
    }

    #[test]
    fn knows_which_channels_need_messages() {
        let mut cache = ChannelStateCache::new(2);
        cache.opened("open");
        cache.manage("left", "state");
        assert!(cache.is_kept("open"));
        assert!(cache.is_kept("left"));
        assert!(!cache.is_kept("other"));
        cache.closed("open");
        assert!(!cache.is_kept("open"));
    }

    #[test]
    fn open_twice_needs_two_closes() {
        let mut cache: ChannelStateCache<&str> = ChannelStateCache::new(2);
        cache.opened("a");
        cache.opened("a");
        cache.closed("a");
        assert!(cache.is_kept("a"));
        cache.closed("a");
        assert!(!cache.is_kept("a"));
    }

    #[test]
    fn reads_changes_and_clears() {
        let mut cache = ChannelStateCache::new(3);
        cache.manage("a", "one");
        assert_eq!(cache.get("a"), Some(&"one"));
        cache.set("a", "two");
        assert_eq!(cache.get("a"), Some(&"two"));
        cache.set("unknown", "ignored");
        assert_eq!(cache.get("unknown"), None);
        cache.clear();
        assert_eq!(cache.unmanage("a"), None);
        assert!(!cache.is_kept("a"));
    }

    #[test]
    fn held_ids_include_replies() {
        let mut cache = ChannelStateCache::new(3);
        cache.manage(
            "a",
            vec![
                ("m1".to_string(), vec!["r1".to_string()]),
                ("m2".to_string(), vec![]),
            ],
        );
        let ids: Vec<String> = cache.held_ids(|s| s.clone()).collect();
        assert_eq!(ids, ["m1", "r1", "m2"]);
    }
}
