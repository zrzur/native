//! `components/state/stores/tabsLogic.ts`: in-app tabs (P7-19), pure state
//! logic.
//!
//! A tab is only an address and its own back/forward history. Nothing of a
//! background tab is drawn or kept alive: switching tabs navigates the one
//! router to the tab's address. In split view a second tab is drawn beside
//! the front one, and only then.
//!
//! Every function takes the state and returns the next one (unchanged when
//! nothing applies), as the web's do. Ids the web makes with `newTabId()`
//! are given by the caller where the web takes one; [`new_tab_id`] makes one.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `MAX_TABS`: most tabs open at once (as Discord).
pub const MAX_TABS: usize = 9;

/// `MAX_HISTORY`: most history entries a tab remembers.
pub const MAX_HISTORY: usize = 50;

/// `MAX_PATH`: longest address kept (UTF-16 units).
const MAX_PATH: usize = 256;

/// `Tab`
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tab {
    /// Stable id (for keys and drag)
    pub id: String,
    /// Addresses visited in this tab, oldest first
    pub history: Vec<String>,
    /// Position of the current address in history
    pub index: usize,
    /// Pinned tabs stay on their address
    pub pinned: bool,
}

/// `TabsState`
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabsState {
    pub tabs: Vec<Tab>,
    /// Id of the tab in front (the main view, the router's address)
    pub active: String,
    /// Split view: id of the tab shown beside the tab in front
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<String>,
    /// Split view: the side view has the focus (tab clicks, keys, arrows).
    /// Only ever `Some(true)` (the web's `true | undefined`).
    #[serde(rename = "sideFocus", default, skip_serializing_if = "Option::is_none")]
    pub side_focus: Option<bool>,
}

impl TabsState {
    fn has_side_focus(&self) -> bool {
        self.side_focus == Some(true)
    }
    fn find(&self, id: &str) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == id)
    }
    fn has(&self, id: &str) -> bool {
        self.find(id).is_some()
    }
    fn position(&self, id: &str) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }
}

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// `Number.prototype.toString(36)` for a non-negative integer.
fn base36(mut n: u64) -> String {
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if n == 0 {
        return "0".into();
    }
    let mut out = vec![];
    while n > 0 {
        out.push(DIGITS[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// `newTabId` at a given time (ms): unique within this run, short.
pub fn new_tab_id_at(now_ms: u64) -> String {
    // `counter = (counter + 1) % 1e6`
    let n = COUNTER.fetch_add(1, Ordering::Relaxed).wrapping_add(1) % 1_000_000;
    format!("{}-{}", base36(now_ms), base36(n as u64))
}

/// `newTabId`: a new tab id from the system clock and a counter (the
/// web's `Date.now()`).
pub fn new_tab_id() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    new_tab_id_at(now)
}

/// `tabPath`: current address of a tab.
pub fn tab_path(tab: &Tab) -> &str {
    tab.history
        .get(tab.index)
        .map(String::as_str)
        .unwrap_or("/app")
}

/// `activeTab`: the tab in front (the first one if `active` is unknown;
/// `None` only for a state without tabs, which [`clean_tabs`] never gives).
pub fn active_tab(state: &TabsState) -> Option<&Tab> {
    state.find(&state.active).or(state.tabs.first())
}

/// `focusedTab`: the tab the person works in, the side one while it has
/// the focus.
pub fn focused_tab(state: &TabsState) -> Option<&Tab> {
    if state.split.is_some() && state.has_side_focus() {
        if let Some(side) = state.split.as_deref().and_then(|id| state.find(id)) {
            return Some(side);
        }
    }
    active_tab(state)
}

/// `splitTab`: the tab beside the tab in front, if the view is split.
pub fn split_tab(state: &TabsState) -> Option<&Tab> {
    state.split.as_deref().and_then(|id| state.find(id))
}

/// `settle`: a split must name another open tab; otherwise the view is
/// whole again.
fn settle(mut state: TabsState) -> TabsState {
    let ok = state
        .split
        .as_deref()
        .is_some_and(|s| s != state.active && state.has(s));
    if ok {
        if !state.has_side_focus() {
            state.side_focus = None;
        }
        return state;
    }
    if state.split.is_none() && !state.has_side_focus() {
        return state;
    }
    state.split = None;
    state.side_focus = None;
    state
}

/// `createTabs`: one tab on one address.
pub fn create_tabs(path: &str, id: &str) -> TabsState {
    TabsState {
        tabs: vec![Tab {
            id: id.to_owned(),
            history: vec![path.to_owned()],
            index: 0,
            pinned: false,
        }],
        active: id.to_owned(),
        split: None,
        side_focus: None,
    }
}

/// `push`: an address onto a history, dropping what lay ahead.
fn push(tab: &Tab, path: &str) -> Tab {
    if tab_path(tab) == path {
        return tab.clone();
    }
    let mut history: Vec<String> = tab.history.iter().take(tab.index + 1).cloned().collect();
    history.push(path.to_owned());
    if history.len() > MAX_HISTORY {
        history.drain(..history.len() - MAX_HISTORY);
    }
    Tab {
        index: history.len() - 1,
        history,
        ..tab.clone()
    }
}

/// `replace`: one tab.
fn replace(state: &TabsState, tab: Tab) -> TabsState {
    let mut next = state.clone();
    for other in next.tabs.iter_mut() {
        if other.id == tab.id {
            *other = tab.clone();
        }
    }
    next
}

/// `OpenOptions`
#[derive(Clone, Debug, Default)]
pub struct OpenOptions {
    /// Tab whose history the new tab copies (default: the tab in front)
    pub from: Option<String>,
    /// Leave the current tab in front (Ctrl+click)
    pub background: bool,
    /// Id for the new tab (default: [`new_tab_id`])
    pub id: Option<String>,
}

/// `openTab`: a new tab on an address, at the end of the row, starting with
/// a copy of the history of the tab it came from. At the limit nothing
/// changes.
pub fn open_tab(state: &TabsState, path: &str, options: OpenOptions) -> TabsState {
    if state.tabs.len() >= MAX_TABS {
        return state.clone();
    }
    let from = options.from.as_deref().unwrap_or(&state.active);
    let Some(source) = state.find(from).or_else(|| active_tab(state)) else {
        return state.clone();
    };
    let id = options.id.unwrap_or_else(new_tab_id);
    let tab = push(
        &Tab {
            id: id.clone(),
            history: source
                .history
                .iter()
                .take(source.index + 1)
                .cloned()
                .collect(),
            index: source.index,
            pinned: false,
        },
        path,
    );
    // always at the end, so tabs stand in the order they were opened
    let mut next = state.clone();
    next.tabs.push(tab);
    if options.background {
        return next;
    }
    // in front: in the view that has the focus
    if state.split.is_some() && state.has_side_focus() {
        next.split = Some(id);
        return next;
    }
    next.active = id;
    settle(next)
}

/// `showInTab`: an address in a tab that is already open: it moves there (a
/// new step in its history) and comes to the front, in the view it is in.
pub fn show_in_tab(state: &TabsState, id: &str, path: &str) -> TabsState {
    let Some(tab) = state.find(id) else {
        return state.clone();
    };
    activate_tab(&replace(state, push(tab, path)), id)
}

/// `oneVideoTab`: never two tabs on the video page (Maher, 2026-12-14). When
/// a change would leave two, the video goes to the tab that already had one
/// and the other tab is undone: a new tab goes away, a tab that moved there
/// goes back to where it was.
pub fn one_video_tab(
    before: Option<&TabsState>,
    state: &TabsState,
    is_video: impl Fn(&str) -> bool,
) -> TabsState {
    let videos: Vec<Tab> = state
        .tabs
        .iter()
        .filter(|t| is_video(tab_path(t)))
        .cloned()
        .collect();
    if videos.len() < 2 {
        return state.clone();
    }
    let old: HashMap<&str, &Tab> = before
        .map(|b| b.tabs.iter().map(|t| (t.id.as_str(), t)).collect())
        .unwrap_or_default();
    let had_video = |tab: &Tab| {
        old.get(tab.id.as_str())
            .is_some_and(|was| is_video(tab_path(was)))
    };
    let keep = videos
        .iter()
        .find(|t| had_video(t))
        .unwrap_or(&videos[0])
        .clone();
    let mut next = state.clone();
    for extra in &videos {
        if extra.id == keep.id {
            continue;
        }
        let path = tab_path(extra);
        let was = old.get(extra.id.as_str());
        next = match was {
            Some(was) if !is_video(tab_path(was)) => replace(&next, (*was).clone()),
            _ => close_tab(&next, &extra.id),
        };
        // a video asked for just now plays in the one video tab
        if was.is_none_or(|was| tab_path(was) != path) {
            next = show_in_tab(&next, &keep.id, path);
        }
    }
    next
}

/// `closeTab`: the tab in front moves to the right neighbour (or the left
/// one at the end). The last tab is never closed.
pub fn close_tab(state: &TabsState, id: &str) -> TabsState {
    if state.tabs.len() <= 1 {
        return state.clone();
    }
    let Some(at) = state.position(id) else {
        return state.clone();
    };
    let tabs: Vec<Tab> = state.tabs.iter().filter(|t| t.id != id).cloned().collect();
    // split view: closing one side leaves the other one whole
    if state.split.as_deref() == Some(id) {
        return TabsState {
            tabs,
            active: state.active.clone(),
            split: None,
            side_focus: None,
        };
    }
    if let Some(split) = &state.split {
        if state.active == id {
            return TabsState {
                tabs,
                active: split.clone(),
                split: None,
                side_focus: None,
            };
        }
    }
    let active = if state.active == id {
        tabs[at.min(tabs.len() - 1)].id.clone()
    } else {
        state.active.clone()
    };
    settle(TabsState {
        tabs,
        active,
        ..state.clone()
    })
}

/// Keeps the front if it stayed, else `id` (closeOtherTabs / closeTabsToRight).
fn kept(state: &TabsState, tabs: Vec<Tab>, id: &str) -> TabsState {
    let active = if tabs.iter().any(|t| t.id == state.active) {
        state.active.clone()
    } else {
        id.to_owned()
    };
    settle(TabsState {
        tabs,
        active,
        ..state.clone()
    })
}

/// `closeOtherTabs`: every tab but this one; pinned tabs stay.
pub fn close_other_tabs(state: &TabsState, id: &str) -> TabsState {
    if !state.has(id) {
        return state.clone();
    }
    let tabs = state
        .tabs
        .iter()
        .filter(|t| t.id == id || t.pinned)
        .cloned()
        .collect();
    kept(state, tabs, id)
}

/// `closeTabsToRight`: the tabs to the right of this one; pinned tabs stay.
pub fn close_tabs_to_right(state: &TabsState, id: &str) -> TabsState {
    let Some(at) = state.position(id) else {
        return state.clone();
    };
    let tabs = state
        .tabs
        .iter()
        .enumerate()
        .filter(|(i, t)| *i <= at || t.pinned)
        .map(|(_, t)| t.clone())
        .collect();
    kept(state, tabs, id)
}

/// `activateTab`: bring a tab to the front. In split view a click on either
/// side moves the focus there; any other tab takes the place of the side
/// with the focus.
pub fn activate_tab(state: &TabsState, id: &str) -> TabsState {
    if !state.has(id) {
        return state.clone();
    }
    let mut next = state.clone();
    if state.split.is_some() {
        if id == state.active {
            next.side_focus = None;
            return settle(next);
        }
        if state.split.as_deref() == Some(id) {
            next.side_focus = Some(true);
            return next;
        }
        if state.has_side_focus() {
            next.split = Some(id.to_owned());
        } else {
            next.active = id.to_owned();
        }
        return next;
    }
    next.active = id.to_owned();
    next
}

/// `openSplit`: show a tab beside the tab in front. Without an id: the tab
/// after the front one (or before it), or a new Home tab (`new_id`) if it
/// is alone.
pub fn open_split(state: &TabsState, id: Option<&str>, new_id: Option<&str>) -> TabsState {
    let at = state
        .position(&state.active)
        .map(|i| i as isize)
        .unwrap_or(-1);
    let neighbour = || {
        let after = state.tabs.get((at + 1) as usize);
        let before = if at >= 1 {
            state.tabs.get((at - 1) as usize)
        } else {
            None
        };
        after.or(before)
    };
    if let Some(id) = id {
        if !state.has(id) {
            return state.clone();
        }
        if id != state.active {
            return TabsState {
                split: Some(id.to_owned()),
                side_focus: Some(true),
                ..state.clone()
            };
        }
        // the front tab goes to the side; its neighbour takes the main view
        return match neighbour() {
            Some(main) => split_pair(state, &main.id, id),
            None => state.clone(),
        };
    }
    if let Some(other) = neighbour() {
        return TabsState {
            split: Some(other.id.clone()),
            side_focus: Some(true),
            ..state.clone()
        };
    }
    if state.tabs.len() >= MAX_TABS {
        return state.clone();
    }
    let opened = open_tab(
        state,
        "/app",
        OpenOptions {
            background: true,
            id: new_id.map(str::to_owned),
            from: None,
        },
    );
    let split = opened.tabs.last().map(|t| t.id.clone());
    TabsState {
        split,
        side_focus: Some(true),
        ..opened
    }
}

/// `splitPair`: this tab in the main view and that one beside it.
pub fn split_pair(state: &TabsState, main: &str, side: &str) -> TabsState {
    if main == side || !state.has(main) || !state.has(side) {
        return state.clone();
    }
    TabsState {
        active: main.to_owned(),
        split: Some(side.to_owned()),
        side_focus: Some(true),
        ..state.clone()
    }
}

/// `closeSplit`: the tab in front fills the window again.
pub fn close_split(state: &TabsState) -> TabsState {
    settle(TabsState {
        split: None,
        side_focus: None,
        ..state.clone()
    })
}

/// `swapSplit`: the two sides change places.
pub fn swap_split(state: &TabsState) -> TabsState {
    let Some(split) = &state.split else {
        return state.clone();
    };
    TabsState {
        tabs: state.tabs.clone(),
        active: split.clone(),
        split: Some(state.active.clone()),
        side_focus: if state.has_side_focus() {
            None
        } else {
            Some(true)
        },
    }
}

/// `focusSide`: the focus moves to the main (false) or side (true) view.
pub fn focus_side(state: &TabsState, side: bool) -> TabsState {
    if state.split.is_none() || state.has_side_focus() == side {
        return state.clone();
    }
    TabsState {
        side_focus: side.then_some(true),
        ..state.clone()
    }
}

/// `activateTabAt`: the tab at a position (0-based) to the front.
pub fn activate_tab_at(state: &TabsState, index: usize) -> TabsState {
    match state.tabs.get(index) {
        Some(tab) => activate_tab(state, &tab.id.clone()),
        None => state.clone(),
    }
}

/// `cycleTab`: next (+1) or previous (-1) tab, wrapping around, from the
/// tab the person works in. In split view the other side is stepped over
/// (it is already on screen), so the side with the focus goes through the
/// tabs behind; with only the two sides open, the focus moves across.
pub fn cycle_tab(state: &TabsState, step: i8) -> TabsState {
    let n = state.tabs.len() as i64;
    if n == 0 {
        return state.clone();
    }
    let from = focused_tab(state).map(|t| t.id.clone()).unwrap_or_default();
    let at = state.position(&from).map(|i| i as i64).unwrap_or(-1);
    let other = split_tab(state).map(|side| {
        if side.id == from {
            state.active.clone()
        } else {
            side.id.clone()
        }
    });
    let mut to = ((at + step as i64) % n + n) % n;
    if n > 2 && other.as_deref() == state.tabs.get(to as usize).map(|t| t.id.as_str()) {
        to = ((to + step as i64) % n + n) % n;
    }
    activate_tab_at(state, to as usize)
}

/// `moveTab`: a tab to another position (drag), clamped to the ends.
pub fn move_tab(state: &TabsState, id: &str, to: i64) -> TabsState {
    let Some(from) = state.position(id) else {
        return state.clone();
    };
    let target = to.clamp(0, state.tabs.len() as i64 - 1) as usize;
    if from == target {
        return state.clone();
    }
    let mut next = state.clone();
    let tab = next.tabs.remove(from);
    next.tabs.insert(target, tab);
    next
}

/// `togglePin`: pin or unpin a tab.
pub fn toggle_pin(state: &TabsState, id: &str) -> TabsState {
    match state.find(id) {
        Some(tab) => replace(
            state,
            Tab {
                pinned: !tab.pinned,
                ..tab.clone()
            },
        ),
        None => state.clone(),
    }
}

/// `navigated`: the router moved to an address while the front tab was in
/// front. A pinned tab stays and the address opens in a new tab (`new_id`);
/// with all tabs open, the pinned tab is unpinned and moves. One step back
/// or forward follows the tab's own history.
pub fn navigated(state: &TabsState, path: &str, new_id: Option<&str>) -> TabsState {
    match active_tab(state).cloned() {
        Some(tab) => moved(state, &tab, path, false, new_id),
        None => state.clone(),
    }
}

/// `navigatedSide`: the side view of a split moved to an address.
pub fn navigated_side(state: &TabsState, path: &str, new_id: Option<&str>) -> TabsState {
    match split_tab(state).cloned() {
        Some(tab) => moved(state, &tab, path, true, new_id),
        None => state.clone(),
    }
}

fn moved(state: &TabsState, tab: &Tab, path: &str, side: bool, new_id: Option<&str>) -> TabsState {
    if tab_path(tab) == path {
        return state.clone();
    }
    if tab.pinned {
        if state.tabs.len() < MAX_TABS {
            let id = new_id.map(str::to_owned).unwrap_or_else(new_tab_id);
            let opened = open_tab(
                state,
                path,
                OpenOptions {
                    from: Some(tab.id.clone()),
                    id: Some(id.clone()),
                    background: true,
                },
            );
            return if side {
                TabsState {
                    split: Some(id),
                    ..opened
                }
            } else {
                settle(TabsState {
                    active: id,
                    ..opened
                })
            };
        }
        return replace(
            state,
            push(
                &Tab {
                    pinned: false,
                    ..tab.clone()
                },
                path,
            ),
        );
    }
    if tab.index >= 1 && tab.history.get(tab.index - 1).is_some_and(|p| p == path) {
        return replace(
            state,
            Tab {
                index: tab.index - 1,
                ..tab.clone()
            },
        );
    }
    if tab.history.get(tab.index + 1).is_some_and(|p| p == path) {
        return replace(
            state,
            Tab {
                index: tab.index + 1,
                ..tab.clone()
            },
        );
    }
    replace(state, push(tab, path))
}

/// `canGo`: whether the tab with the focus can go back (-1) / forward (+1).
pub fn can_go(state: &TabsState, step: i8) -> bool {
    focused_tab(state).is_some_and(|tab| {
        let to = tab.index as i64 + step as i64;
        to >= 0 && to < tab.history.len() as i64
    })
}

/// `go`: step the tab with the focus back (-1) or forward (+1).
pub fn go(state: &TabsState, step: i8) -> TabsState {
    if !can_go(state, step) {
        return state.clone();
    }
    let Some(tab) = focused_tab(state) else {
        return state.clone();
    };
    let index = (tab.index as i64 + step as i64) as usize;
    replace(
        state,
        Tab {
            index,
            ..tab.clone()
        },
    )
}

/// `isPath`: an address we keep.
fn is_path(value: &Value) -> bool {
    value.as_str().is_some_and(|s| {
        s.starts_with('/') && !s.starts_with("//") && s.encode_utf16().count() <= MAX_PATH
    })
}

/// `cleanTabs`: validate saved tabs (restore after a restart). Anything
/// broken is dropped; with nothing left, `None`.
pub fn clean_tabs(input: &Value) -> Option<TabsState> {
    let raw = input.as_object()?;
    let list = raw.get("tabs")?.as_array()?;

    let mut seen = HashSet::new();
    let mut tabs = vec![];
    for item in list {
        if tabs.len() >= MAX_TABS {
            break;
        }
        let Some(item) = item.as_object() else {
            continue;
        };
        let Some(id) = item.get("id").and_then(Value::as_str) else {
            continue;
        };
        if id.is_empty() || id.encode_utf16().count() > 40 || seen.contains(id) {
            continue;
        }
        let mut history: Vec<String> = item
            .get("history")
            .and_then(Value::as_array)
            .map(|h| {
                h.iter()
                    .filter(|v| is_path(v))
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        if history.len() > MAX_HISTORY {
            history.drain(..history.len() - MAX_HISTORY);
        }
        if history.is_empty() {
            continue;
        }
        let index = item
            .get("index")
            .and_then(Value::as_f64)
            .filter(|i| i.fract() == 0.0 && *i >= 0.0 && *i < history.len() as f64)
            .map(|i| i as usize)
            .unwrap_or(history.len() - 1);
        seen.insert(id.to_owned());
        tabs.push(Tab {
            id: id.to_owned(),
            history,
            index,
            pinned: item.get("pinned") == Some(&Value::Bool(true)),
        });
    }

    if tabs.is_empty() {
        return None;
    }
    let active = match raw.get("active").and_then(Value::as_str) {
        Some(a) if seen.contains(a) => a.to_owned(),
        _ => tabs[0].id.clone(),
    };
    Some(settle(TabsState {
        tabs,
        active,
        split: raw.get("split").and_then(Value::as_str).map(str::to_owned),
        side_focus: (raw.get("sideFocus") == Some(&Value::Bool(true))).then_some(true),
    }))
}

/// `reopenTab`: a closed tab brought back with its history, in the place
/// it had, in front.
pub fn reopen_tab(state: &TabsState, tab: &Tab, at: i64) -> TabsState {
    if state.tabs.len() >= MAX_TABS || state.has(&tab.id) {
        return state.clone();
    }
    let mut next = state.clone();
    let at = at.clamp(0, next.tabs.len() as i64) as usize;
    next.tabs.insert(at, tab.clone());
    next.active = tab.id.clone();
    settle(next)
}

/// `duplicateTab`: a copy of a tab (same place and history) right after
/// it, in front. `new_id` is the copy's id (web: `newTabId()`).
pub fn duplicate_tab(state: &TabsState, id: &str, new_id: Option<&str>) -> TabsState {
    if state.tabs.len() >= MAX_TABS {
        return state.clone();
    }
    let Some(at) = state.position(id) else {
        return state.clone();
    };
    let copy_id = new_id.map(str::to_owned).unwrap_or_else(new_tab_id);
    let copy = Tab {
        id: copy_id.clone(),
        pinned: false,
        ..state.tabs[at].clone()
    };
    let mut next = state.clone();
    next.tabs.insert(at + 1, copy);
    next.active = copy_id;
    settle(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ids(state: &TabsState) -> Vec<&str> {
        state.tabs.iter().map(|t| t.id.as_str()).collect()
    }
    fn paths(state: &TabsState) -> Vec<&str> {
        state.tabs.iter().map(tab_path).collect()
    }
    fn opts(id: &str, from: Option<&str>, background: bool) -> OpenOptions {
        OpenOptions {
            id: Some(id.into()),
            from: from.map(Into::into),
            background,
        }
    }
    fn active(state: &TabsState) -> &Tab {
        active_tab(state).unwrap()
    }

    /// a state with tabs a, b, c … on /a, /b, /c … (a in front)
    fn make(n: usize) -> TabsState {
        let mut state = create_tabs("/a", "a");
        for i in 1..n {
            let id = ((b'a' + i as u8) as char).to_string();
            let from = state.tabs[i - 1].id.clone();
            state = open_tab(&state, &format!("/{id}"), opts(&id, Some(&from), true));
        }
        state
    }

    // ---- tabsLogic.test.ts ----

    #[test]
    fn open_after_source_and_copy_history() {
        let mut state = create_tabs("/app", "a");
        state = navigated(&state, "/friends", None);
        state = open_tab(&state, "/channel/x", opts("b", None, false));
        assert_eq!(ids(&state), ["a", "b"]);
        assert_eq!(state.active, "b");
        assert_eq!(active(&state).history, ["/app", "/friends", "/channel/x"]);
        assert_eq!(state.tabs[0].history, ["/app", "/friends"]);
    }

    #[test]
    fn open_in_background() {
        let state = open_tab(
            &create_tabs("/app", "a"),
            "/channel/x",
            opts("b", None, true),
        );
        assert_eq!(state.active, "a");
        assert_eq!(paths(&state), ["/app", "/channel/x"]);
    }

    #[test]
    fn open_adds_at_the_end() {
        let mut state = open_tab(&make(3), "/z", opts("z", Some("a"), true));
        state = open_tab(&state, "/y", opts("y", Some("a"), true));
        assert_eq!(ids(&state), ["a", "b", "c", "z", "y"]);
    }

    #[test]
    fn open_stops_at_nine() {
        let full = make(MAX_TABS);
        assert_eq!(full.tabs.len(), 9);
        assert_eq!(open_tab(&full, "/more", OpenOptions::default()), full);
    }

    #[test]
    fn never_closes_the_last_tab() {
        let state = create_tabs("/app", "a");
        assert_eq!(close_tab(&state, "a"), state);
    }

    #[test]
    fn close_moves_front_right_or_left() {
        let mut state = activate_tab_at(&make(3), 1);
        state = close_tab(&state, "b");
        assert_eq!(ids(&state), ["a", "c"]);
        assert_eq!(state.active, "c");
        state = close_tab(&state, "c");
        assert_eq!(state.active, "a");
    }

    #[test]
    fn closing_background_keeps_front() {
        assert_eq!(close_tab(&make(3), "c").active, "a");
    }

    #[test]
    fn close_others_and_right_skip_pinned() {
        let mut state = toggle_pin(&make(5), "a");
        state = toggle_pin(&state, "e");
        assert_eq!(ids(&close_other_tabs(&state, "c")), ["a", "c", "e"]);
        assert_eq!(ids(&close_tabs_to_right(&state, "b")), ["a", "b", "e"]);
    }

    #[test]
    fn kept_tab_comes_to_front() {
        let state = activate_tab_at(&make(4), 3);
        assert_eq!(close_tabs_to_right(&state, "b").active, "b");
        assert_eq!(close_other_tabs(&state, "a").active, "a");
    }

    #[test]
    fn jumps_by_position() {
        let state = make(3);
        assert_eq!(activate_tab_at(&state, 2).active, "c");
        assert_eq!(activate_tab_at(&state, 7), state);
    }

    #[test]
    fn cycles_and_wraps() {
        let mut state = make(3);
        state = cycle_tab(&state, -1);
        assert_eq!(state.active, "c");
        state = cycle_tab(&state, 1);
        assert_eq!(state.active, "a");
        state = cycle_tab(&state, 1);
        assert_eq!(state.active, "b");
    }

    #[test]
    fn cycles_from_the_focused_side_over_the_other() {
        // a | b beside it, the side has the focus: the side goes on to c, d
        let state = split_pair(&make(4), "a", "b");
        let next = cycle_tab(&state, 1);
        assert_eq!(
            (next.active.as_str(), next.split.as_deref()),
            ("a", Some("c"))
        );
        let next = cycle_tab(&next, 1);
        assert_eq!(next.split.as_deref(), Some("d"));
        // wrapping steps over the main view's tab
        let next = cycle_tab(&next, 1);
        assert_eq!(next.split.as_deref(), Some("b"));
        // the main view has the focus: it steps over the side
        let main = focus_side(&state, false);
        let next = cycle_tab(&main, -1);
        assert_eq!(
            (next.active.as_str(), next.split.as_deref()),
            ("d", Some("b"))
        );
        // only the two sides: the focus moves across
        let two = split_pair(&make(2), "a", "b");
        assert_eq!(cycle_tab(&two, 1).side_focus, None);
    }

    #[test]
    fn moves_by_drag_clamped() {
        assert_eq!(ids(&move_tab(&make(4), "a", 2)), ["b", "c", "a", "d"]);
        assert_eq!(ids(&move_tab(&make(4), "d", -5)), ["d", "a", "b", "c"]);
    }

    #[test]
    fn each_tab_keeps_its_history() {
        let mut state = make(2);
        state = navigated(&state, "/a2", None);
        state = activate_tab_at(&state, 1);
        state = navigated(&state, "/b2", None);
        assert_eq!(state.tabs[0].history, ["/a", "/a2"]);
        assert_eq!(
            state.tabs[1].history[state.tabs[1].history.len() - 2..],
            ["/b", "/b2"]
        );
    }

    #[test]
    fn back_forward_and_new_address_drops_ahead() {
        let mut state = create_tabs("/1", "a");
        state = navigated(&state, "/2", None);
        state = navigated(&state, "/3", None);
        assert!(!can_go(&state, 1));
        state = go(&state, -1);
        assert_eq!(tab_path(active(&state)), "/2");
        assert!(can_go(&state, 1));
        state = navigated(&state, "/4", None);
        assert_eq!(active(&state).history, ["/1", "/2", "/4"]);
        assert_eq!(go(&create_tabs("/x", "x"), -1).tabs[0].index, 0);
    }

    #[test]
    fn follows_one_step_of_router_history() {
        let mut state = create_tabs("/1", "a");
        state = navigated(&state, "/2", None);
        state = navigated(&state, "/1", None);
        assert_eq!(active(&state).history, ["/1", "/2"]);
        assert_eq!(active(&state).index, 0);
        state = navigated(&state, "/2", None);
        assert_eq!(active(&state).index, 1);
    }

    #[test]
    fn ignores_same_address_and_caps_history() {
        let mut state = create_tabs("/0", "a");
        assert_eq!(navigated(&state, "/0", None), state);
        for i in 1..MAX_HISTORY + 20 {
            state = navigated(&state, &format!("/{i}"), None);
        }
        assert_eq!(active(&state).history.len(), MAX_HISTORY);
    }

    #[test]
    fn pinned_tab_stays_and_opens_a_tab() {
        let mut state = toggle_pin(&create_tabs("/home", "a"), "a");
        state = navigated(&state, "/channel/x", Some("b"));
        assert_eq!(paths(&state), ["/home", "/channel/x"]);
        assert_eq!(state.active, "b");
        assert!(state.tabs[0].pinned);
        assert!(!state.tabs[1].pinned);
    }

    #[test]
    fn with_nine_tabs_pinned_is_unpinned_and_moves() {
        let mut state = toggle_pin(&make(MAX_TABS), "a");
        state = navigated(&state, "/elsewhere", None);
        assert_eq!(state.tabs.len(), MAX_TABS);
        assert!(!state.tabs[0].pinned);
        assert_eq!(tab_path(&state.tabs[0]), "/elsewhere");
    }

    #[test]
    fn pin_toggles() {
        let state = toggle_pin(&toggle_pin(&make(2), "b"), "b");
        assert!(!state.tabs[1].pinned);
    }

    #[test]
    fn restore_round_trips_through_json() {
        let state = toggle_pin(&navigated(&make(3), "/a2", None), "b");
        assert_eq!(
            clean_tabs(&serde_json::to_value(&state).unwrap()),
            Some(state)
        );
    }

    #[test]
    fn restore_drops_broken_tabs_and_fixes_front() {
        let restored = clean_tabs(&json!({
            "active": "gone",
            "tabs": [
                null,
                {"id": "x", "history": ["https://evil.example", "//evil"], "index": 0},
                {"id": "a", "history": ["/app", 5, "/friends"], "index": 9, "pinned": "yes"},
                {"id": "a", "history": ["/dup"], "index": 0},
                {"id": "b", "history": ["/channel/1"], "index": 0, "pinned": true},
            ],
        }));
        assert_eq!(
            serde_json::to_value(restored).unwrap(),
            json!({
                "active": "a",
                "tabs": [
                    {"id": "a", "history": ["/app", "/friends"], "index": 1, "pinned": false},
                    {"id": "b", "history": ["/channel/1"], "index": 0, "pinned": true},
                ],
            })
        );
    }

    #[test]
    fn restore_keeps_nine_and_gives_up_on_nothing() {
        let tabs: Vec<Value> = (0..15)
            .map(|i| json!({"id": format!("t{i}"), "history": [format!("/{i}")], "index": 0}))
            .collect();
        assert_eq!(
            clean_tabs(&json!({"active": "t0", "tabs": tabs}))
                .unwrap()
                .tabs
                .len(),
            MAX_TABS
        );
        assert_eq!(clean_tabs(&json!({"tabs": []})), None);
        assert_eq!(clean_tabs(&json!("junk")), None);
        assert_eq!(clean_tabs(&Value::Null), None);
    }

    #[test]
    fn second_video_goes_to_the_video_tab() {
        let mut state = make(3);
        state = show_in_tab(&state, "c", "/video/kick/x");
        state = activate_tab(&state, "a");
        state = show_in_tab(&state, "c", "/video/youtube/y");
        assert_eq!(ids(&state), ["a", "b", "c"]);
        assert_eq!(state.active, "c");
        assert_eq!(paths(&state)[2], "/video/youtube/y");
        let prev = Tab {
            index: state.tabs[2].index - 1,
            ..state.tabs[2].clone()
        };
        assert_eq!(tab_path(&prev), "/video/kick/x");
        assert_eq!(show_in_tab(&state, "z", "/video/kick/x"), state);
    }

    #[test]
    fn in_split_view_the_video_side_takes_it() {
        let mut state = open_split(&make(3), Some("c"), None);
        state = show_in_tab(&state, "c", "/video/kick/x");
        state = focus_side(&state, false);
        state = show_in_tab(&state, "c", "/video/youtube/y");
        assert_eq!(
            (
                state.active.as_str(),
                state.split.as_deref(),
                state.side_focus
            ),
            ("a", Some("c"), Some(true))
        );
        assert_eq!(tab_path(split_tab(&state).unwrap()), "/video/youtube/y");
    }

    fn is_video(path: &str) -> bool {
        path.strip_prefix("/video")
            .is_some_and(|r| r.is_empty() || r.starts_with('/'))
    }
    fn with_video() -> TabsState {
        show_in_tab(&make(3), "c", "/video/kick/x")
    }

    #[test]
    fn video_opened_in_another_tab_goes_to_the_video_tab() {
        let before = activate_tab(&with_video(), "a");
        let moved = navigated(&before, "/video/youtube/y", None);
        let state = one_video_tab(Some(&before), &moved, is_video);
        assert_eq!(paths(&state), ["/a", "/b", "/video/youtube/y"]);
        assert_eq!(state.active, "c");
    }

    #[test]
    fn a_copy_of_the_video_tab_does_not_stay() {
        let before = with_video();
        let state = one_video_tab(Some(&before), &duplicate_tab(&before, "c", None), is_video);
        assert_eq!(ids(&state), ["a", "b", "c"]);
        assert_eq!(state.active, "c");
    }

    #[test]
    fn a_new_tab_on_a_video_goes_away() {
        let before = activate_tab(&with_video(), "a");
        let opened = open_tab(&before, "/video/youtube/y", opts("n", None, false));
        let state = one_video_tab(Some(&before), &opened, is_video);
        assert_eq!(ids(&state), ["a", "b", "c"]);
        assert_eq!(tab_path(&state.tabs[2]), "/video/youtube/y");
        assert_eq!(state.active, "c");
    }

    #[test]
    fn saved_with_two_video_tabs_come_back_with_one() {
        let saved = show_in_tab(&with_video(), "b", "/video/youtube/y");
        let state = one_video_tab(None, &saved, is_video);
        assert_eq!(
            state.tabs.iter().filter(|t| is_video(tab_path(t))).count(),
            1
        );
    }

    #[test]
    fn one_video_tab_or_none_changes_nothing() {
        let state = with_video();
        assert_eq!(one_video_tab(Some(&make(3)), &state, is_video), state);
        assert_eq!(one_video_tab(None, &make(3), is_video), make(3));
    }

    #[test]
    fn split_shows_another_tab_beside() {
        let state = open_split(&make(3), Some("c"), None);
        assert_eq!(state.active, "a");
        assert_eq!(state.split.as_deref(), Some("c"));
        assert_eq!(focused_tab(&state).unwrap().id, "c");
        let front = open_split(&make(3), Some("a"), None);
        assert_eq!(
            (front.active.as_str(), front.split.as_deref()),
            ("b", Some("a"))
        );
        assert_eq!(open_split(&make(1), Some("a"), None).split, None);
        let pair = split_pair(&make(3), "c", "a");
        assert_eq!(
            (pair.active.as_str(), pair.split.as_deref()),
            ("c", Some("a"))
        );
        assert_eq!(split_pair(&make(3), "a", "a").split, None);
    }

    #[test]
    fn split_without_id_takes_next_or_new_home_tab() {
        assert_eq!(open_split(&make(3), None, None).split.as_deref(), Some("b"));
        let alone = open_split(&make(1), None, Some("n"));
        assert_eq!(ids(&alone), ["a", "n"]);
        assert_eq!(alone.split.as_deref(), Some("n"));
        assert_eq!(tab_path(split_tab(&alone).unwrap()), "/app");
    }

    #[test]
    fn split_clicks_move_focus() {
        let mut state = open_split(&make(4), Some("b"), None);
        state = activate_tab(&state, "a");
        assert_eq!(state.side_focus, None);
        state = activate_tab(&state, "c");
        assert_eq!(
            (state.active.as_str(), state.split.as_deref()),
            ("c", Some("b"))
        );
        state = activate_tab(&state, "b");
        assert_eq!(state.side_focus, Some(true));
        state = activate_tab(&state, "d");
        assert_eq!(
            (state.active.as_str(), state.split.as_deref()),
            ("c", Some("d"))
        );
    }

    #[test]
    fn closing_one_side_leaves_the_other_whole() {
        let state = open_split(&make(3), Some("b"), None);
        let side_closed = close_tab(&state, "b");
        assert_eq!(
            (side_closed.active.as_str(), side_closed.split.as_deref()),
            ("a", None)
        );
        let main_closed = close_tab(&state, "a");
        assert_eq!(
            (main_closed.active.as_str(), main_closed.split.as_deref()),
            ("b", None)
        );
        assert_eq!(close_tab(&state, "c").split.as_deref(), Some("b"));
        assert_eq!(close_other_tabs(&state, "a").split, None);
    }

    #[test]
    fn each_side_keeps_its_history() {
        let mut state = open_split(&make(2), Some("b"), None);
        state = navigated_side(&state, "/b2", None);
        state = navigated(&state, "/a2", None);
        assert_eq!(paths(&state), ["/a2", "/b2"]);
        assert!(can_go(&state, -1));
        state = go(&state, -1);
        assert_eq!(paths(&state), ["/a2", "/b"]);
        state = focus_side(&state, false);
        state = go(&state, -1);
        assert_eq!(paths(&state), ["/a", "/b"]);
    }

    #[test]
    fn pinned_side_tab_opens_new_tab_beside() {
        let mut state = toggle_pin(&open_split(&make(2), Some("b"), None), "b");
        state = navigated_side(&state, "/x", Some("x"));
        assert_eq!(ids(&state), ["a", "b", "x"]);
        assert_eq!(state.split.as_deref(), Some("x"));
        assert_eq!(tab_path(&state.tabs[1]), "/b");
    }

    #[test]
    fn swap_and_close() {
        let state = open_split(&make(2), Some("b"), None);
        let swapped = swap_split(&state);
        assert_eq!(
            (swapped.active.as_str(), swapped.split.as_deref()),
            ("b", Some("a"))
        );
        assert_eq!(
            close_split(&state),
            TabsState {
                tabs: state.tabs.clone(),
                active: "a".into(),
                split: None,
                side_focus: None
            }
        );
    }

    #[test]
    fn restores_split_only_when_it_names_another_open_tab() {
        let state = open_split(&make(2), Some("b"), None);
        let mut v = serde_json::to_value(&state).unwrap();
        assert_eq!(clean_tabs(&v).unwrap().split.as_deref(), Some("b"));
        v["split"] = json!("zz");
        assert_eq!(clean_tabs(&v).unwrap().split, None);
        v["split"] = json!("a");
        assert_eq!(clean_tabs(&v).unwrap().split, None);
    }

    #[test]
    fn reopen_brings_closed_tab_back() {
        let mut s = create_tabs("/a", "a");
        s = open_tab(&s, "/b", opts("b", None, false));
        s = open_tab(&s, "/c", opts("c", None, false));
        let b = s.tabs[1].clone();
        s = close_tab(&s, "b");
        s = reopen_tab(&s, &b, 1);
        assert_eq!(ids(&s), ["a", "b", "c"]);
        assert_eq!(s.active, "b");
        assert_eq!(tab_path(&s.tabs[1]), "/b");
        assert_eq!(reopen_tab(&s, &b, 0), s);
    }

    #[test]
    fn duplicate_copies_right_after_in_front() {
        let mut s = create_tabs("/a", "a");
        s = open_tab(&s, "/b", opts("b", None, false));
        s = duplicate_tab(&s, "a", None);
        assert_eq!(s.tabs.len(), 3);
        assert_eq!(tab_path(&s.tabs[1]), "/a");
        assert_eq!(s.active, s.tabs[1].id);
        assert_ne!(s.tabs[1].id, "a");
    }

    #[test]
    fn saving_copies_into_plain_values() {
        let saved = json!({"tabs": [
            {"id": "a", "history": ["/app", "/friends"], "index": 1, "pinned": true},
            {"id": "b", "history": ["/discover"], "index": 0, "pinned": false},
        ], "active": "b"});
        let copy = clean_tabs(&saved).unwrap();
        assert_eq!(
            copy.tabs[0],
            Tab {
                id: "a".into(),
                history: vec!["/app".into(), "/friends".into()],
                index: 1,
                pinned: true
            }
        );
        assert_eq!(copy.active, "b");
    }

    // ---- extra ----

    #[test]
    fn tab_ids_are_unique_and_base36() {
        assert_eq!(base36(35), "z");
        assert_eq!(base36(36), "10");
        let a = new_tab_id_at(1000);
        let b = new_tab_id_at(1000);
        assert_ne!(a, b);
        assert!(a.starts_with("rs-"));
    }
}
