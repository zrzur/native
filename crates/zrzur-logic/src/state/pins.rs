//! `components/state/stores/Pins.ts`: pinned conversations and channels
//! (synced key `pins`, also read by the mobile app).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::store::StoreKind;

/// `PINS_MAX`: most conversations and channels one person may pin (the
/// server checks it too).
pub const PINS_MAX: usize = 20;

/// `TypePins`
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pins {
    /// Pinned direct messages, groups and server channels, in pin order.
    pub channels: Vec<String>,
}

/// `cleanPins`: distinct, non-empty ids (at most 64 UTF-16 units), at most
/// [`PINS_MAX`], in their order.
pub fn clean_pins(input: Option<&Value>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for id in input.and_then(Value::as_array).into_iter().flatten() {
        if let Some(id) = id.as_str() {
            if !id.is_empty() && id.encode_utf16().count() <= 64 && !out.iter().any(|x| x == id) {
                out.push(id.to_owned());
            }
        }
        if out.len() == PINS_MAX {
            break;
        }
    }
    out
}

/// `pinnedFirst`: pinned items first, in pin order; the rest keep their
/// own order.
pub fn pinned_first<T: Clone>(items: &[T], pins: &[String], id: impl Fn(&T) -> &str) -> Vec<T> {
    if pins.is_empty() {
        return items.to_vec();
    }
    let rank: HashMap<&str, usize> = pins
        .iter()
        .enumerate()
        .map(|(i, p)| (p.as_str(), i))
        .collect();
    let mut pinned: Vec<&T> = items
        .iter()
        .filter(|item| rank.contains_key(id(item)))
        .collect();
    // `Array.prototype.sort` is stable, as is `sort_by_key`
    pinned.sort_by_key(|item| rank[id(item)]);
    pinned
        .into_iter()
        .cloned()
        .chain(
            items
                .iter()
                .filter(|item| !rank.contains_key(id(item)))
                .cloned(),
        )
        .collect()
}

impl StoreKind for Pins {
    const KEY: &'static str = "pins";

    fn default_value() -> Self {
        Self::default()
    }

    fn clean(input: &Value) -> Self {
        Self {
            channels: clean_pins(input.get("channels")),
        }
    }
}

impl Pins {
    /// `list`: pinned ids in pin order.
    pub fn list(&self) -> &[String] {
        &self.channels
    }

    /// `isPinned`
    pub fn is_pinned(&self, channel_id: &str) -> bool {
        self.channels.iter().any(|c| c == channel_id)
    }

    /// `full`: whether no other pin fits.
    pub fn full(&self) -> bool {
        self.channels.len() >= PINS_MAX
    }

    /// `toggle`: pin or unpin. Returns false when the pin did not fit;
    /// unpinning always works. `known` tells which ids still exist: pins of
    /// channels that are gone make room and are dropped as the list is saved.
    pub fn toggle(&mut self, channel_id: &str, known: Option<&dyn Fn(&str) -> bool>) -> bool {
        if self.is_pinned(channel_id) {
            self.channels.retain(|c| c != channel_id);
            return true;
        }
        let mut kept: Vec<String> = match known {
            Some(known) => self.channels.iter().filter(|c| known(c)).cloned().collect(),
            None => self.channels.clone(),
        };
        if kept.len() >= PINS_MAX {
            return false;
        }
        kept.push(channel_id.to_owned());
        self.channels = kept;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // ---- Pins.test.ts ----

    #[test]
    fn pins_and_unpins_in_order() {
        let mut store = Pins::default_value();
        assert!(store.toggle("A", None));
        assert!(store.toggle("B", None));
        assert_eq!(store.list(), ["A", "B"]);
        assert!(store.is_pinned("A"));
        store.toggle("A", None);
        assert_eq!(store.list(), ["B"]);
    }

    #[test]
    fn refuses_one_pin_over_the_limit_unless_a_pinned_channel_is_gone() {
        let mut store = Pins::default_value();
        for i in 0..PINS_MAX {
            store.toggle(&format!("id{i}"), None);
        }
        assert!(store.full());
        assert!(!store.toggle("one-more", None));
        assert!(!store.is_pinned("one-more"));
        // id0 was deleted: it makes room
        assert!(store.toggle("one-more", Some(&|id: &str| id != "id0")));
        assert_eq!(store.list().len(), PINS_MAX);
        assert!(!store.is_pinned("id0"));
        assert_eq!(store.list().last().map(String::as_str), Some("one-more"));
    }

    #[test]
    fn cleans_what_sync_brings() {
        assert_eq!(clean_pins(Some(&json!(["A", "A", "", 5, "B"]))), ["A", "B"]);
        assert!(clean_pins(Some(&json!("nope"))).is_empty());
        let many: Vec<String> = (0..30).map(|i| format!("x{i}")).collect();
        assert_eq!(clean_pins(Some(&json!(many))).len(), PINS_MAX);
        assert_eq!(
            Pins::clean(&json!({"channels": ["A", "A"]})),
            Pins {
                channels: vec!["A".into()]
            }
        );
    }

    #[test]
    fn puts_pinned_items_first_in_pin_order() {
        let items = vec!["a", "b", "c", "d"];
        let pins = |p: &[&str]| p.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            pinned_first(&items, &pins(&["c", "a"]), |x| x),
            ["c", "a", "b", "d"]
        );
        assert_eq!(pinned_first(&items, &[], |x| x), items);
        assert_eq!(pinned_first(&items, &pins(&["gone"]), |x| x), items);
    }

    // ---- extra ----

    #[test]
    fn long_ids_are_dropped() {
        let long = "x".repeat(65);
        assert!(clean_pins(Some(&json!([long]))).is_empty());
    }
}
