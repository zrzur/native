//! What this computer keeps about activities, for each account on its own:
//! the last ones opened and what the person does not want to see in the
//! shelf. None of it is ever sent.

use std::path::{Path, PathBuf};

use gpui::{App, Entity};
use serde::{Deserialize, Serialize};

use crate::state::AppState;

const RECENT: usize = 8;
/// Ads end by themselves; this many of them are remembered as hidden
const HIDDEN: usize = 200;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct Local {
    /// newest first: `watch`, `draw`, or the id of a bot
    pub recent: Vec<String>,
    pub hidden_ads: Vec<String>,
    pub hidden: Vec<String>,
}

fn path(s: &AppState) -> Option<PathBuf> {
    let me = s.store.me()?.id.clone();
    // a user's id is letters and digits; anything else names no file
    me.chars()
        .all(|c| c.is_ascii_alphanumeric())
        .then(|| crate::session::data_dir().join(format!("activities-{me}.json")))
}

fn read(p: &Path) -> Local {
    std::fs::read(p)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn first(list: &mut Vec<String>, id: &str, most: usize) {
    list.retain(|x| x != id);
    list.insert(0, id.to_owned());
    list.truncate(most);
}

/// Read when the shelf opens, gone with it
pub fn load(s: &AppState) -> Local {
    path(s).map(|p| read(&p)).unwrap_or_default()
}

fn change(s: &AppState, f: impl FnOnce(&mut Local)) {
    let Some(p) = path(s) else { return };
    let mut l = read(&p);
    let before = l.clone();
    f(&mut l);
    if l != before
        && let Ok(b) = serde_json::to_vec(&l)
        && let Err(e) = std::fs::write(&p, b)
    {
        log::warn!("activities: not remembered: {e}");
    }
}

/// It opened: it comes first in the row "Recently used"
pub fn used(state: &Entity<AppState>, id: &str, cx: &App) {
    change(state.read(cx), |l| first(&mut l.recent, id, RECENT));
}

pub fn hide_ad(s: &AppState, id: &str) {
    change(s, |l| first(&mut l.hidden_ads, id, HIDDEN));
}

/// Out of the shelf, or back in it (the search finds it all the same)
pub fn hide(s: &AppState, id: &str, on: bool) {
    change(s, |l| {
        if on {
            first(&mut l.hidden, id, HIDDEN)
        } else {
            l.hidden.retain(|x| x != id)
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_comes_first_and_only_once() {
        let mut l = vec![];
        for id in ["a", "b", "a", "c"] {
            first(&mut l, id, 2);
        }
        assert_eq!(l, ["c", "a"]);
        let old: Local = serde_json::from_str(r#"{"recent":["draw"],"later":1}"#).unwrap();
        assert_eq!(
            (old.recent, old.hidden_ads.len()),
            (vec!["draw".to_owned()], 0)
        );
    }
}
