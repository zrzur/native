//! Port of `components/client/threads.ts`.
//!
//! Threads by the channel and message they started from. One index per channel list, built in
//! one pass and rebuilt when a channel or a thread changes (the web rebuilds it in a memo; the
//! app rebuilds it when its channel list changes and can compare with [`ThreadIndex::same_threads`]
//! to skip waking the messages when no thread came, went or moved).

use std::collections::HashMap;

/// What the index needs of one channel
#[derive(Clone, Copy, Debug)]
pub struct ThreadChannel<'a> {
    /// Channel id
    pub id: &'a str,
    /// `channel.parentId` (the channel a thread belongs to)
    pub parent_id: Option<&'a str>,
    /// `channel.thread?.starterMessageId`
    pub starter_message_id: Option<&'a str>,
}

/// `parentId:starterMessageId` → thread channel id
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThreadIndex {
    by_starter: HashMap<String, String>,
}

fn key(channel_id: &str, message_id: &str) -> String {
    format!("{channel_id}:{message_id}")
}

impl ThreadIndex {
    /// Build the index in one pass over the channel list
    pub fn build<'a>(channels: impl IntoIterator<Item = ThreadChannel<'a>>) -> Self {
        let mut by_starter = HashMap::new();
        for channel in channels {
            let Some(starter) = channel.starter_message_id.filter(|s| !s.is_empty()) else {
                continue;
            };
            let Some(parent) = channel.parent_id.filter(|p| !p.is_empty()) else {
                continue;
            };
            // the first match wins, as the search it replaces did
            by_starter
                .entry(key(parent, starter))
                .or_insert_with(|| channel.id.to_string());
        }
        Self { by_starter }
    }

    /// `findThread`: the thread started from a message of a channel, if one is known
    pub fn find_thread(&self, channel_id: &str, message_id: &str) -> Option<&str> {
        self.by_starter
            .get(&key(channel_id, message_id))
            .map(String::as_str)
    }

    /// `sameThreads`: same keys pointing at the same channels
    pub fn same_threads(&self, other: &ThreadIndex) -> bool {
        self == other
    }

    /// Number of known threads
    pub fn len(&self) -> usize {
        self.by_starter.len()
    }

    /// No thread known
    pub fn is_empty(&self) -> bool {
        self.by_starter.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch<'a>(id: &'a str, parent: Option<&'a str>, starter: Option<&'a str>) -> ThreadChannel<'a> {
        ThreadChannel {
            id,
            parent_id: parent,
            starter_message_id: starter,
        }
    }

    #[test]
    fn one_pass_for_a_page_of_messages() {
        let others: Vec<String> = (0..500).map(|i| format!("other-{i}")).collect();
        let mut list = vec![ch("text", None, None)];
        list.extend(others.iter().map(|id| ch(id, None, None)));
        list.push(ch("t1", Some("text"), Some("m7")));
        let index = ThreadIndex::build(list);
        let found: Vec<&str> = (0..50)
            .filter_map(|i| index.find_thread("text", &format!("m{i}")))
            .collect();
        assert_eq!(found, vec!["t1"]);
    }

    #[test]
    fn matches_only_that_channel_and_message_and_sees_new_threads() {
        let mut list = vec![ch("t1", Some("other"), Some("m1"))];
        assert_eq!(
            ThreadIndex::build(list.clone()).find_thread("text", "m1"),
            None
        );
        list.push(ch("t2", Some("text"), Some("m1")));
        assert_eq!(
            ThreadIndex::build(list).find_thread("text", "m1"),
            Some("t2")
        );
    }

    #[test]
    fn follows_threads_created_moved_changed_deleted() {
        let empty = ThreadIndex::build(vec![ch("text", None, None)]);
        assert_eq!(empty.find_thread("text", "m1"), None);
        let created = ThreadIndex::build(vec![
            ch("text", None, None),
            ch("t1", Some("text"), Some("m1")),
        ]);
        assert_eq!(created.find_thread("text", "m1"), Some("t1"));
        let moved = ThreadIndex::build(vec![ch("t1", Some("other"), Some("m1"))]);
        assert_eq!(moved.find_thread("text", "m1"), None);
        assert_eq!(moved.find_thread("other", "m1"), Some("t1"));
        let changed = ThreadIndex::build(vec![ch("t1", Some("text"), Some("m2"))]);
        assert_eq!(changed.find_thread("text", "m1"), None);
        assert_eq!(changed.find_thread("text", "m2"), Some("t1"));
    }

    #[test]
    fn same_threads_ignores_plain_channels() {
        let a = ThreadIndex::build(vec![ch("t1", Some("text"), Some("m1"))]);
        let b = ThreadIndex::build(vec![
            ch("t1", Some("text"), Some("m1")),
            ch("plain", None, None),
        ]);
        assert!(a.same_threads(&b));
        let c = ThreadIndex::build(vec![
            ch("t1", Some("text"), Some("m1")),
            ch("t2", Some("text"), Some("m9")),
        ]);
        assert!(!a.same_threads(&c));
        // the first match wins
        let d = ThreadIndex::build(vec![
            ch("a", Some("x"), Some("m")),
            ch("b", Some("x"), Some("m")),
        ]);
        assert_eq!(d.find_thread("x", "m"), Some("a"));
    }
}
