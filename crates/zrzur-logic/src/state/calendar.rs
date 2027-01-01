//! `components/state/stores/Calendar.ts` (synced store "calendar"): the
//! tournaments someone put in their calendar, and entries of their own.
//!
//! Note: the web keeps the newest [`LIMIT`] by insertion order. Store values
//! here pass through `serde_json::Value`, whose maps are sorted by key, so
//! the oldest *by id* are dropped (tournament ids are ULIDs and entry ids
//! start with the base-36 time, so this is the same order for real data).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::store::StoreKind;
use crate::common::js::{is_ulid, iso_string, js_trim, parse_iso, utf16_len};

/// Most entries of your own kept.
pub const ENTRY_LIMIT: usize = 300;
pub const ENTRY_TITLE_MAX: usize = 100;
pub const ENTRY_NOTE_MAX: usize = 500;
/// Most tournaments kept.
pub const LIMIT: usize = 300;

/// `ENTRY_ID`: `/^p[0-9a-z]{6,24}$/`.
pub fn is_entry_id(id: &str) -> bool {
    id.strip_prefix('p').is_some_and(|r| {
        (6..=24).contains(&r.len())
            && r.bytes()
                .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase())
    })
}

fn to_base36(mut n: u64) -> String {
    if n == 0 {
        return "0".into();
    }
    let mut out = Vec::new();
    while n > 0 {
        out.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// `newEntryId()`: `random` is two random u32 (the web's
/// `crypto.getRandomValues(new Uint32Array(2))`).
pub fn new_entry_id(now_ms: i64, random: [u32; 2]) -> String {
    let mut id = format!(
        "p{}{}{}",
        to_base36(now_ms.max(0) as u64),
        to_base36(random[0].into()),
        to_base36(random[1].into())
    );
    id.truncate(25);
    id
}

/// `string.slice(0, max)` in UTF-16 units (never splits a character).
fn slice_utf16(s: &str, max: usize) -> &str {
    let mut units = 0;
    for (i, c) in s.char_indices() {
        units += c.len_utf16();
        if units > max {
            return &s[..i];
        }
    }
    s
}

/// `CalendarTournament`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CalendarTournament {
    /// The server it belongs to.
    pub server: String,
    /// Its name when added (the page shows the current one).
    pub name: String,
    /// ISO 8601.
    pub starts_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game: Option<String>,
}

/// `CalendarEntry`: something of your own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CalendarEntry {
    /// At most 100 characters.
    pub title: String,
    /// ISO 8601.
    pub starts_at: String,
    /// ISO 8601, after the start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends_at: Option<String>,
    /// At most 500 characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// `TypeCalendar`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Calendar {
    pub tournaments: BTreeMap<String, CalendarTournament>,
    #[serde(default)]
    pub entries: BTreeMap<String, CalendarEntry>,
}

fn last(v: Option<&Value>, n: usize) -> Vec<(&String, &Value)> {
    let Some(m) = v.and_then(Value::as_object) else {
        return Vec::new();
    };
    let skip = m.len().saturating_sub(n);
    m.iter().skip(skip).collect()
}

fn clean_tournament(id: &str, item: &Value) -> Option<CalendarTournament> {
    if !is_ulid(id, false) || !item.is_object() {
        return None;
    }
    let server = item.get("server")?.as_str().filter(|s| is_ulid(s, false))?;
    let name = item
        .get("name")?
        .as_str()
        .filter(|n| !n.is_empty() && utf16_len(n) <= 200)?;
    let starts_at = item.get("starts_at")?.as_str()?;
    parse_iso(starts_at)?;
    let game = item
        .get("game")
        .and_then(Value::as_str)
        .filter(|g| utf16_len(g) <= 200)
        .map(str::to_owned);
    Some(CalendarTournament {
        server: server.into(),
        name: name.into(),
        starts_at: starts_at.into(),
        game,
    })
}

fn clean_entry(id: &str, item: &Value) -> Option<CalendarEntry> {
    if !is_entry_id(id) || !item.is_object() {
        return None;
    }
    let title = item.get("title")?.as_str()?;
    let name = slice_utf16(js_trim(title), ENTRY_TITLE_MAX);
    if name.is_empty() {
        return None;
    }
    let start = parse_iso(item.get("starts_at").and_then(Value::as_str)?)?;
    let end = item
        .get("ends_at")
        .and_then(Value::as_str)
        .and_then(parse_iso);
    let note = item
        .get("note")
        .and_then(Value::as_str)
        .map(js_trim)
        .filter(|n| !n.is_empty());
    Some(CalendarEntry {
        title: name.into(),
        starts_at: iso_string(start),
        ends_at: end.filter(|e| *e > start).map(iso_string),
        note: note.map(|n| slice_utf16(n, ENTRY_NOTE_MAX).to_owned()),
    })
}

impl StoreKind for Calendar {
    const KEY: &'static str = "calendar";

    fn default_value() -> Self {
        Self::default()
    }

    fn clean(input: &Value) -> Self {
        let tournaments = last(input.get("tournaments"), LIMIT)
            .into_iter()
            .filter_map(|(id, item)| Some((id.clone(), clean_tournament(id, item)?)))
            .collect();
        let entries = last(input.get("entries"), ENTRY_LIMIT)
            .into_iter()
            .filter_map(|(id, item)| Some((id.clone(), clean_entry(id, item)?)))
            .collect();
        Self {
            tournaments,
            entries,
        }
    }
}

impl Calendar {
    /// `entries()`: your own entries, soonest first.
    pub fn entries_sorted(&self) -> Vec<(&str, &CalendarEntry)> {
        let mut v: Vec<_> = self.entries.iter().map(|(k, e)| (k.as_str(), e)).collect();
        v.sort_by_key(|(_, e)| parse_iso(&e.starts_at).unwrap_or(i64::MAX));
        v
    }

    /// `entry(id)`.
    pub fn entry(&self, id: &str) -> Option<&CalendarEntry> {
        self.entries.get(id)
    }

    /// `saveEntry(id, item)`: add or change an entry; false when not valid.
    pub fn save_entry(&mut self, id: &str, item: &CalendarEntry) -> bool {
        let value = serde_json::to_value(item).unwrap_or(Value::Null);
        match clean_entry(id, &value) {
            Some(cleaned) => {
                self.entries.insert(id.to_owned(), cleaned);
                true
            }
            None => false,
        }
    }

    /// `removeEntry(id)`.
    pub fn remove_entry(&mut self, id: &str) -> bool {
        self.entries.remove(id).is_some()
    }

    /// `tournaments()`: soonest first.
    pub fn tournaments_sorted(&self) -> Vec<(&str, &CalendarTournament)> {
        let mut v: Vec<_> = self
            .tournaments
            .iter()
            .map(|(k, t)| (k.as_str(), t))
            .collect();
        v.sort_by_key(|(_, t)| parse_iso(&t.starts_at).unwrap_or(i64::MAX));
        v
    }

    /// `has(id)`.
    pub fn has(&self, id: &str) -> bool {
        self.tournaments.contains_key(id)
    }

    /// `add(id, item)`: put a tournament in (or bring its details up to
    /// date); returns whether it was valid.
    pub fn add(&mut self, id: &str, item: &CalendarTournament) -> bool {
        let value = serde_json::to_value(item).unwrap_or(Value::Null);
        match clean_tournament(id, &value) {
            Some(cleaned) => {
                self.tournaments.insert(id.to_owned(), cleaned);
                true
            }
            None => false,
        }
    }

    /// `remove(id)`.
    pub fn remove(&mut self, id: &str) -> bool {
        self.tournaments.remove(id).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn id(n: u32) -> String {
        new_entry_id(
            1_765_000_000_000 + i64::from(n),
            [n.wrapping_mul(2_654_435_761), n],
        )
    }

    // Calendar.test.ts
    #[test]
    fn keeps_valid_entry_trimmed_with_iso_times() {
        let id = id(1);
        let out = Calendar::clean(&json!({"tournaments": {}, "entries": {id.clone(): {
            "title": "  Dentist  ",
            "starts_at": "2026-12-10T09:00:00+01:00",
            "ends_at": "2026-12-10T10:00:00+01:00",
            "note": " bring the card ",
        }}}));
        assert_eq!(
            out.entries[&id],
            CalendarEntry {
                title: "Dentist".into(),
                starts_at: "2026-12-10T08:00:00.000Z".into(),
                ends_at: Some("2026-12-10T09:00:00.000Z".into()),
                note: Some("bring the card".into()),
            }
        );
    }

    #[test]
    fn drops_invalid_and_end_before_start() {
        let a = id(1);
        let out = Calendar::clean(&json!({"tournaments": {}, "entries": {
            a.clone(): {"title": "Match", "starts_at": "2026-12-10T09:00:00Z", "ends_at": "2026-12-10T08:00:00Z"},
            "bad": {"title": "x", "starts_at": "2026-12-10T09:00:00Z"},
            id(2): {"title": "   ", "starts_at": "2026-12-10T09:00:00Z"},
            id(3): {"title": "No date", "starts_at": "soon"},
        }}));
        assert_eq!(
            out.entries.keys().cloned().collect::<Vec<_>>(),
            vec![a.clone()]
        );
        assert_eq!(out.entries[&a].ends_at, None);
    }

    #[test]
    fn cuts_long_texts_keeps_tournaments() {
        let id = id(1);
        let out = Calendar::clean(&json!({"tournaments": {}, "entries": {id.clone(): {
            "title": "a".repeat(300), "starts_at": "2026-12-10T09:00:00Z", "note": "b".repeat(900)
        }}}));
        assert_eq!(out.entries[&id].title.len(), 100);
        assert_eq!(out.entries[&id].note.as_ref().unwrap().len(), 500);
        assert!(out.tournaments.is_empty());
    }

    #[test]
    fn makes_ids_its_own_check_accepts() {
        for i in 0..50u32 {
            assert!(is_entry_id(&new_entry_id(
                1_765_000_000_000,
                [i.wrapping_mul(2_654_435_761), u32::MAX - i]
            )));
        }
        assert!(is_entry_id(&new_entry_id(1_765_000_000_000, [0, 0])));
    }

    #[test]
    fn tournaments_add_and_sort() {
        const S: &str = "01ARZ3NDEKTSV4RRFFQ69G5FAV";
        let mut c = Calendar::default();
        let t = |at: &str| CalendarTournament {
            server: S.into(),
            name: "Cup".into(),
            starts_at: at.into(),
            game: None,
        };
        assert!(c.add("01ARZ3NDEKTSV4RRFFQ69G5FB0", &t("2026-12-20T10:00:00Z")));
        assert!(c.add("01ARZ3NDEKTSV4RRFFQ69G5FB1", &t("2026-12-10T10:00:00Z")));
        assert!(!c.add("short", &t("2026-12-10T10:00:00Z")));
        assert!(!c.add("01ARZ3NDEKTSV4RRFFQ69G5FB2", &t("soon")));
        assert_eq!(c.tournaments_sorted()[0].0, "01ARZ3NDEKTSV4RRFFQ69G5FB1");
        assert!(c.remove("01ARZ3NDEKTSV4RRFFQ69G5FB1"));
        assert!(!c.has("01ARZ3NDEKTSV4RRFFQ69G5FB1"));
    }
}
