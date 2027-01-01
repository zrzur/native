//! (lane parity) What the emoji picker remembers on this device:
//!
//! - favourites (the web's `zrzur:emoji-favourites`: a right-click adds or
//!   removes one, newest first, at most 32),
//! - the emoji used most (Discord's "Frequently used"; shown as "Most used"),
//! - the skin tone for people and hands (Discord's tone picker).
//!
//! Kept in `emoji.json` in the data folder.

use std::collections::HashMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use super::emoji_data::EMOJI;
use super::emoji_picker::Pick;

/// The web's limit on favourites
const MAX_FAVOURITES: usize = 32;
/// Emoji kept in the usage count (the least used fall off)
const MAX_USAGE: usize = 200;
/// Shown under "Most used" (two rows)
pub const MOST_USED: usize = 18;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Prefs {
    /// keys: `u:<emoji>` or `c:<id>:<name>`
    favourites: Vec<String>,
    /// key -> (times used, last use as a counter)
    usage: HashMap<String, (u32, u64)>,
    clock: u64,
    /// 0 none, 1..=5 the Fitzpatrick tones
    tone: u8,
}

static PREFS: Mutex<Option<Prefs>> = Mutex::new(None);

fn file() -> std::path::PathBuf {
    crate::session::data_dir().join("emoji.json")
}

fn with<R>(f: impl FnOnce(&mut Prefs) -> R) -> R {
    let mut guard = PREFS.lock().unwrap_or_else(|e| e.into_inner());
    let prefs = guard.get_or_insert_with(|| {
        std::fs::read_to_string(file())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    });
    f(prefs)
}

fn save(p: &Prefs) {
    if let Ok(text) = serde_json::to_string(p) {
        let _ = std::fs::write(file(), text);
    }
}

pub fn key(pick: &Pick) -> String {
    match pick {
        Pick::Custom { id, name } => format!("c:{id}:{name}"),
        Pick::Unicode(text) => format!("u:{text}"),
    }
}

/// A saved key back to a pick (a standard emoji must still be in the list)
pub fn from_key(key: &str) -> Option<Pick> {
    if let Some(text) = key.strip_prefix("u:") {
        return EMOJI
            .iter()
            .find(|e| e.0 == text)
            .map(|e| Pick::Unicode(e.0));
    }
    let rest = key.strip_prefix("c:")?;
    let (id, name) = rest.split_once(':')?;
    Some(Pick::Custom {
        id: id.to_owned(),
        name: name.to_owned(),
    })
}

pub fn favourites() -> Vec<Pick> {
    with(|p| p.favourites.iter().filter_map(|k| from_key(k)).collect())
}

pub fn is_favourite(pick: &Pick) -> bool {
    let k = key(pick);
    with(|p| p.favourites.contains(&k))
}

/// `toggleFavourite`: added first, or removed
pub fn toggle_favourite(pick: &Pick) {
    let k = key(pick);
    with(|p| {
        if let Some(i) = p.favourites.iter().position(|f| *f == k) {
            p.favourites.remove(i);
        } else {
            p.favourites.insert(0, k);
            p.favourites.truncate(MAX_FAVOURITES);
        }
        save(p);
    });
}

/// One use of an emoji (picked in the picker)
pub fn record(pick: &Pick) {
    // (lane toggles) nothing counted unless "Most used" is on (off by default)
    if !crate::desktop::current().emoji_most_used {
        return;
    }
    let k = key(pick);
    with(|p| {
        p.clock += 1;
        let now = p.clock;
        let entry = p.usage.entry(k).or_insert((0, 0));
        entry.0 += 1;
        entry.1 = now;
        if p.usage.len() > MAX_USAGE {
            if let Some(least) = p
                .usage
                .iter()
                .min_by_key(|(_, (n, t))| (*n, *t))
                .map(|(k, _)| k.clone())
            {
                p.usage.remove(&least);
            }
        }
        save(p);
    });
}

/// (lane toggles) "Most used" turned off: the counts are forgotten too
pub fn forget_usage() {
    with(|p| {
        if !p.usage.is_empty() {
            p.usage.clear();
            p.clock = 0;
            save(p);
        }
    });
}

/// The emoji used most, most first (ties: the latest first)
pub fn most_used(limit: usize) -> Vec<Pick> {
    if !crate::desktop::current().emoji_most_used {
        return Vec::new();
    }
    with(|p| {
        let mut list: Vec<(&String, &(u32, u64))> = p.usage.iter().collect();
        list.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(b.1.1.cmp(&a.1.1)));
        list.into_iter()
            .filter_map(|(k, _)| from_key(k))
            .take(limit)
            .collect()
    })
}

pub fn tone() -> u8 {
    with(|p| p.tone.min(5))
}

/// The next tone (none, light … dark, none again)
pub fn next_tone() -> u8 {
    with(|p| {
        p.tone = (p.tone + 1) % 6;
        save(p);
        p.tone
    })
}

/// Unicode `Emoji_Modifier_Base`: the emoji a skin tone applies to
fn takes_tone(c: char) -> bool {
    matches!(c as u32,
        0x261D | 0x26F9 | 0x270A..=0x270D | 0x1F385 | 0x1F3C2..=0x1F3C4 | 0x1F3C7 | 0x1F3CA..=0x1F3CC
        | 0x1F442..=0x1F443 | 0x1F446..=0x1F450 | 0x1F466..=0x1F478 | 0x1F47C | 0x1F481..=0x1F483
        | 0x1F485..=0x1F487 | 0x1F48F | 0x1F491 | 0x1F4AA | 0x1F574..=0x1F575 | 0x1F57A | 0x1F590
        | 0x1F595..=0x1F596 | 0x1F645..=0x1F647 | 0x1F64B..=0x1F64F | 0x1F6A3 | 0x1F6B4..=0x1F6B6
        | 0x1F6C0 | 0x1F6CC | 0x1F90C | 0x1F90F | 0x1F918..=0x1F91F | 0x1F926 | 0x1F930..=0x1F939
        | 0x1F93C..=0x1F93E | 0x1F977 | 0x1F9B5..=0x1F9B6 | 0x1F9B8..=0x1F9B9 | 0x1F9BB
        | 0x1F9CD..=0x1F9CF | 0x1F9D1..=0x1F9DD | 0x1FAC3..=0x1FAC5 | 0x1FAF0..=0x1FAF8)
}

/// `text` in skin tone `tone` (1..=5), when it is one person or one hand;
/// groups and everything else stay as they are
pub fn with_tone(text: &str, tone: u8) -> String {
    if tone == 0 || tone > 5 {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let Some(first) = chars.first().copied() else {
        return text.to_owned();
    };
    if !takes_tone(first) || chars.iter().filter(|c| takes_tone(**c)).count() != 1 {
        return text.to_owned();
    }
    // already toned
    if chars
        .iter()
        .any(|c| ('\u{1F3FB}'..='\u{1F3FF}').contains(c))
    {
        return text.to_owned();
    }
    let modifier = char::from_u32(0x1F3FA + tone as u32).unwrap_or('\u{1F3FB}');
    let mut out = String::new();
    out.push(first);
    out.push(modifier);
    let mut rest = chars[1..].iter().peekable();
    // the text-or-emoji selector after the base goes: the tone makes it an emoji
    if rest.peek() == Some(&&'\u{FE0F}') {
        rest.next();
    }
    out.extend(rest);
    out
}

/// A standard emoji in the chosen tone, as a `'static` text (the picker's
/// picks are; the few toned texts are made once and kept)
pub fn toned(text: &'static str) -> &'static str {
    let tone = tone();
    if tone == 0 {
        return text;
    }
    let made = with_tone(text, tone);
    if made == text {
        return text;
    }
    static MADE: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut list = MADE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(found) = list.iter().find(|m| **m == made) {
        return found;
    }
    let leaked: &'static str = Box::leak(made.into_boxed_str());
    list.push(leaked);
    leaked
}

/// The pick as it goes out: a standard emoji in the chosen tone
pub fn toned_pick(pick: &Pick) -> Pick {
    match pick {
        Pick::Unicode(text) => Pick::Unicode(toned(text)),
        other => other.clone(),
    }
}

/// The hand on the tone button
pub fn tone_sample() -> &'static str {
    toned("✋")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tones() {
        assert_eq!(with_tone("👍", 1), "👍🏻");
        assert_eq!(with_tone("☝️", 5), "☝🏿");
        assert_eq!(with_tone("🏃‍♂️", 3), "🏃🏽‍♂️");
        // groups and things without people stay
        assert_eq!(with_tone("👨‍👩‍👧", 2), "👨‍👩‍👧");
        assert_eq!(with_tone("🍎", 2), "🍎");
        assert_eq!(with_tone("👍", 0), "👍");
    }

    #[test]
    fn keys() {
        let c = Pick::Custom {
            id: "01ABC".into(),
            name: "party".into(),
        };
        assert_eq!(from_key(&key(&c)), Some(c));
        assert_eq!(from_key("u:😀"), Some(Pick::Unicode("😀")));
        assert_eq!(from_key("u:not an emoji"), None);
    }
}
