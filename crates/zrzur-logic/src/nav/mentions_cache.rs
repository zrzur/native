//! Port of `src/interface/navigation/mentionsCache.ts`: the last 50 mentions
//! for the mentions box and the phone's notifications. The list read last
//! time shows at once and is refreshed behind it (`GET` mentions, limit
//! [`MENTIONS_LIMIT`]; `Api::home_mentions(50)` in the app); a failed
//! refresh keeps the list shown, only an empty box says so.

use std::collections::HashMap;

/// How many mentions are read
pub const MENTIONS_LIMIT: usize = 50;

/// The resource-like state of the list
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListState {
    Pending,
    Ready,
    Errored,
}

/// The mentions last read, per account (the web keeps one per client), and
/// the ids the message pruner must keep (`holdMessages`)
#[derive(Clone, Debug, Default)]
pub struct MentionsCache<T> {
    lists: HashMap<String, Vec<T>>,
    held_ids: Vec<String>,
}

impl<T: Clone> MentionsCache<T> {
    pub fn new() -> Self {
        Self {
            lists: HashMap::new(),
            held_ids: Vec::new(),
        }
    }

    /// `mentionsList(client)`: a list for the box, showing the cached one at
    /// once; the app starts the fetch and reports with [`Self::fresh`] or
    /// [`MentionsList::failed`]
    pub fn open(&self, account: &str) -> MentionsList<T> {
        MentionsList {
            list: self.lists.get(account).cloned(),
            error: None,
        }
    }

    /// The fetch answered: cache it, hold its messages, show it
    pub fn fresh(
        &mut self,
        account: &str,
        fresh: Vec<T>,
        id_of: impl Fn(&T) -> String,
        list: &mut MentionsList<T>,
    ) {
        self.held_ids = fresh.iter().map(id_of).collect();
        self.lists.insert(account.to_string(), fresh.clone());
        list.list = Some(fresh);
    }

    /// The message ids the pruner must not drop
    pub fn held_ids(&self) -> &[String] {
        &self.held_ids
    }
}

/// One open list (`MentionsList`)
#[derive(Clone, Debug)]
pub struct MentionsList<T> {
    list: Option<Vec<T>>,
    error: Option<String>,
}

impl<T> MentionsList<T> {
    /// The fetch failed: only an empty box shows the error
    pub fn failed(&mut self, error: impl Into<String>) {
        if self.list.is_none() {
            self.error = Some(error.into());
        }
    }

    pub fn list(&self) -> Option<&[T]> {
        self.list.as_deref()
    }

    pub fn state(&self) -> ListState {
        if self.list.is_some() {
            ListState::Ready
        } else if self.error.is_some() {
            ListState::Errored
        } else {
            ListState::Pending
        }
    }

    pub fn loading(&self) -> bool {
        self.list.is_none() && self.error.is_none()
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_list_shows_at_once_and_survives_a_failure() {
        let mut cache: MentionsCache<String> = MentionsCache::new();
        let mut first = cache.open("me");
        assert_eq!(first.state(), ListState::Pending);
        assert!(first.loading());
        cache.fresh(
            "me",
            vec!["m1".into(), "m2".into()],
            |m| m.clone(),
            &mut first,
        );
        assert_eq!(first.state(), ListState::Ready);
        assert_eq!(cache.held_ids(), ["m1", "m2"]);

        let mut again = cache.open("me");
        assert_eq!(again.list().map(<[String]>::len), Some(2));
        again.failed("offline");
        assert_eq!(again.state(), ListState::Ready);
        assert_eq!(again.error(), None);

        let mut other = cache.open("someone else");
        other.failed("offline");
        assert_eq!(other.state(), ListState::Errored);
        assert!(!other.loading());
    }
}
