//! `components/keybinds/recentPlaces.ts`: the places a person visited on this
//! device, newest first; the quick switcher lists them first.
//!
//! The web keeps one `localStorage` entry per account (`KEY + userId`, a
//! JSON array of ids). [`RecentPlaces`] holds the same entries; the app
//! saves [`RecentPlaces::entries`] wherever it keeps device data.

use std::collections::BTreeMap;

use serde_json::Value;

use super::mention::{channel_in_path, is_ulid, ulid_prefix};

/// `KEY`: the storage key prefix (one entry per account).
pub const KEY: &str = "zrzur:recent-places:";
/// `MAX`: places kept per account.
pub const MAX: usize = 12;

/// `placeFromPath`: the place an address stands for: a channel, or a
/// server without one.
pub fn place_from_path(pathname: &str) -> Option<&str> {
    if let Some(channel) = channel_in_path(pathname) {
        return Some(channel);
    }
    // /^\/server\/(ULID)\/?$/
    let rest = pathname.strip_prefix("/server/")?;
    let id = ulid_prefix(rest)?;
    matches!(&rest[26..], "" | "/").then_some(id)
}

/// The ids in a stored entry (a JSON array; anything else is empty).
pub fn parse_entry(raw: Option<&str>) -> Vec<String> {
    let Ok(Value::Array(list)) = serde_json::from_str::<Value>(raw.unwrap_or("[]")) else {
        return Vec::new();
    };
    list.into_iter()
        .filter_map(|v| v.as_str().filter(|id| is_ulid(id)).map(str::to_string))
        .collect()
}

/// Every account's recent places on this device.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecentPlaces {
    /// Storage key (`KEY + userId`) to the stored JSON text.
    entries: BTreeMap<String, String>,
}

impl RecentPlaces {
    pub fn new() -> Self {
        Self::default()
    }

    /// From saved entries (storage key to JSON text); other keys are kept
    /// out.
    pub fn from_entries(entries: impl IntoIterator<Item = (String, String)>) -> Self {
        Self {
            entries: entries
                .into_iter()
                .filter(|(k, _)| k.starts_with(KEY))
                .collect(),
        }
    }

    /// The entries to save (storage key to JSON text).
    pub fn entries(&self) -> &BTreeMap<String, String> {
        &self.entries
    }

    /// `recentPlaces`: ids of places this account visited on this device,
    /// most recent first.
    pub fn recent_places(&self, user_id: Option<&str>) -> Vec<String> {
        match user_id {
            Some(user) if !user.is_empty() => parse_entry(
                self.entries
                    .get(&format!("{KEY}{user}"))
                    .map(String::as_str),
            ),
            _ => Vec::new(),
        }
    }

    /// `notePlace`: remember a visit (the app calls this on every
    /// navigation). Returns whether anything was recorded.
    pub fn note_place(&mut self, pathname: &str, user_id: Option<&str>) -> bool {
        let (Some(id), Some(user)) = (place_from_path(pathname), user_id.filter(|u| !u.is_empty()))
        else {
            return false;
        };
        let mut next = vec![id.to_string()];
        next.extend(
            self.recent_places(Some(user))
                .into_iter()
                .filter(|other| other != id),
        );
        next.truncate(MAX);
        let text = serde_json::to_string(&next).unwrap_or_else(|_| "[]".into());
        self.entries.insert(format!("{KEY}{user}"), text);
        true
    }

    /// `forgetRecentPlaces`: signing out, every account's recent places go.
    pub fn forget_recent_places(&mut self) {
        self.entries.retain(|k, _| !k.starts_with(KEY));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u32) -> String {
        format!("01HZX8Y2K3M4N5P6Q7R8S9T0{n:02}")
    }

    // quickSwitch.test.ts "recent places"
    #[test]
    fn keeps_channels_and_servers_newest_first_once_each() {
        assert_eq!(
            place_from_path(&format!("/server/{}/channel/{}", id(1), id(2))),
            Some(id(2).as_str())
        );
        assert_eq!(
            place_from_path(&format!("/channel/{}", id(3))),
            Some(id(3).as_str())
        );
        assert_eq!(
            place_from_path(&format!("/server/{}", id(4))),
            Some(id(4).as_str())
        );
        assert_eq!(place_from_path("/settings"), None);
        let me = id(90);
        let mut r = RecentPlaces::new();
        r.note_place(&format!("/channel/{}", id(3)), Some(&me));
        r.note_place(&format!("/server/{}", id(4)), Some(&me));
        r.note_place(&format!("/channel/{}", id(3)), Some(&me));
        r.note_place("/friends", Some(&me));
        assert_eq!(r.recent_places(Some(&me)), vec![id(3), id(4)]);
    }

    #[test]
    fn keeps_each_account_apart_and_forgets_all_on_sign_out() {
        let mut r = RecentPlaces::new();
        r.note_place(&format!("/channel/{}", id(3)), Some(&id(90)));
        r.note_place(&format!("/channel/{}", id(5)), Some(&id(91)));
        assert_eq!(r.recent_places(Some(&id(90))), vec![id(3)]);
        assert_eq!(r.recent_places(Some(&id(91))), vec![id(5)]);
        assert!(r.recent_places(None).is_empty());
        r.forget_recent_places();
        assert!(r.recent_places(Some(&id(90))).is_empty());
        assert!(r.entries().is_empty());
    }

    #[test]
    fn keeps_twelve_and_drops_garbage() {
        let mut r = RecentPlaces::new();
        for n in 0..20 {
            r.note_place(&format!("/channel/{}", id(n)), Some("me"));
        }
        let list = r.recent_places(Some("me"));
        assert_eq!(list.len(), MAX);
        assert_eq!(list[0], id(19));
        assert!(parse_entry(Some("{bad")).is_empty());
        assert_eq!(
            parse_entry(Some(&format!("[\"x\", 3, \"{}\"]", id(1)))),
            vec![id(1)]
        );
    }
}
