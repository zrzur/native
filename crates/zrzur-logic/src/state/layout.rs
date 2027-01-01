//! `components/state/stores/Layout.ts` (store "layout"), with
//! `Instance.relPath` and the server part of `paramsFromPathname` it uses.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::store::{StoreKind, read};

/// `LAYOUT_SECTIONS`: static section ids.
pub mod sections {
    pub const PRIMARY_SIDEBAR: &str = "PRIMARY_SIDEBAR";
    pub const MEMBER_SIDEBAR: &str = "MEMBER_SIDEBAR";
    pub const MENTION_REPLY: &str = "MENTION_REPLY";
    /// A voice room's chat beside the call (wide layouts; open by default).
    pub const VOICE_ROOM_CHAT: &str = "VOICE_ROOM_CHAT";
    pub const MATURE: &str = "nsfw";
}

/// `Instance.relPath(path)`: drops a leading `/i/<host>` and gives "/" for
/// an empty result.
pub fn rel_path(path: &str) -> String {
    let rest = path
        .strip_prefix("/i/")
        .and_then(|r| {
            let end = r.find('/').unwrap_or(r.len());
            (end > 0).then(|| &r[end..])
        })
        .unwrap_or(path);
    if rest.is_empty() {
        "/".into()
    } else {
        rest.into()
    }
}

/// `paramsFromPathname(pathname).serverId`: the first `/server/<26 x [A-Z0-9]>`.
pub fn server_id_from_path(pathname: &str) -> Option<&str> {
    let mut from = 0;
    while let Some(i) = pathname[from..].find("/server/") {
        let start = from + i + "/server/".len();
        let id = pathname.get(start..start + 26);
        if let Some(id) = id.filter(|id| {
            id.bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        }) {
            return Some(id);
        }
        from = from + i + 1;
    }
    None
}

/// `TypeLayout`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Layout {
    /// URL to redirect to after login.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_path: Option<String>,
    /// "home", "discover" or a server id.
    pub active_interface: String,
    /// Last path within each interface.
    pub active_path: BTreeMap<String, String>,
    /// Open (or closed) sections; only the contrary of the default is stored.
    pub open_sections: BTreeMap<String, bool>,
}

impl StoreKind for Layout {
    const KEY: &'static str = "layout";

    fn default_value() -> Self {
        Self {
            next_path: None,
            active_interface: "home".into(),
            active_path: BTreeMap::new(),
            open_sections: BTreeMap::new(),
        }
    }

    fn clean(input: &Value) -> Self {
        let mut layout = Self::default_value();
        layout.next_path = read::opt_str(input, "nextPath");
        if let Some(a) = read::opt_str(input, "activeInterface") {
            layout.active_interface = a;
        }
        if let Some(m) = read::obj(input, "activePath") {
            for (k, v) in m {
                if let Some(p) = v.as_str() {
                    layout.active_path.insert(k.clone(), rel_path(p));
                }
            }
        }
        if let Some(m) = read::obj(input, "openSections") {
            for (k, v) in m {
                if let Some(b) = v.as_bool() {
                    layout.open_sections.insert(k.clone(), b);
                }
            }
        }
        layout
    }
}

impl Layout {
    /// `popNextPath()`.
    pub fn pop_next_path(&mut self) -> Option<String> {
        self.next_path.take()
    }

    /// `getLastActivePath()`.
    pub fn get_last_active_path(&self) -> String {
        self.active_path
            .get(&self.active_interface)
            .cloned()
            .unwrap_or_else(|| "/".into())
    }

    /// `getLastActiveDiscoverPath()`.
    pub fn get_last_active_discover_path(&self) -> String {
        self.active_path
            .get("discover")
            .cloned()
            .unwrap_or_else(|| "/discover/servers".into())
    }

    /// `getLastActiveServerPath(serverId)`.
    pub fn get_last_active_server_path(&self, server_id: &str) -> String {
        self.active_path
            .get(server_id)
            .cloned()
            .unwrap_or_else(|| format!("/server/{server_id}"))
    }

    /// `setNextPath(pathname)`.
    pub fn set_next_path(&mut self, pathname: &str) {
        self.next_path = Some(pathname.to_owned());
    }

    /// `setLastActivePath(pathname)`: settings and invite pages are not
    /// remembered. Returns whether anything was set.
    pub fn set_last_active_path(&mut self, pathname: &str) -> bool {
        if pathname.starts_with("/settings") || pathname.starts_with("/invite") {
            return false;
        }
        let section = if pathname.starts_with("/discover") {
            "discover".to_owned()
        } else {
            server_id_from_path(pathname).unwrap_or("home").to_owned()
        };
        self.active_path.insert(section.clone(), rel_path(pathname));
        self.active_interface = section;
        true
    }

    /// `getSectionState(id, defaultValue = false)`.
    pub fn get_section_state(&self, id: &str, default_value: bool) -> bool {
        self.open_sections.get(id).copied().unwrap_or(default_value)
    }

    /// `setSectionState(id, value, defaultValue = false)`: the default is
    /// not stored.
    pub fn set_section_state(&mut self, id: &str, value: bool, default_value: bool) {
        if value == default_value {
            self.open_sections.remove(id);
        } else {
            self.open_sections.insert(id.to_owned(), value);
        }
    }

    /// `toggleSectionState(id, defaultValue)`.
    pub fn toggle_section_state(&mut self, id: &str, default_value: bool) {
        let next = !self.get_section_state(id, default_value);
        self.set_section_state(id, next, default_value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::store::to_value;
    use serde_json::json;

    const S: &str = "01ARZ3NDEKTSV4RRFFQ69G5FAV";

    #[test]
    fn rel_path_strips_instance() {
        assert_eq!(rel_path("/i/example.org/server/x"), "/server/x");
        assert_eq!(rel_path("/i/example.org"), "/");
        assert_eq!(rel_path(""), "/");
        assert_eq!(rel_path("/app"), "/app");
    }

    #[test]
    fn clean_and_shape() {
        let l = Layout::clean(&json!({
            "nextPath": 5,
            "activeInterface": "discover",
            "activePath": {"discover": "/i/h/discover/bots", "x": 1},
            "openSections": {"a": true, "b": "no"},
        }));
        assert_eq!(l.next_path, None);
        assert_eq!(l.active_path["discover"], "/discover/bots");
        assert!(!l.active_path.contains_key("x"));
        assert_eq!(l.open_sections.len(), 1);
        assert_eq!(
            to_value(&Layout::default_value()),
            json!({"activeInterface": "home", "activePath": {}, "openSections": {}})
        );
    }

    #[test]
    fn last_active_paths() {
        let mut l = Layout::default_value();
        assert_eq!(l.get_last_active_path(), "/");
        assert!(!l.set_last_active_path("/settings/account"));
        let p = format!("/server/{S}/channel/{S}");
        assert!(l.set_last_active_path(&p));
        assert_eq!(l.active_interface, S);
        assert_eq!(l.get_last_active_path(), p);
        l.set_last_active_path("/discover/servers");
        assert_eq!(l.get_last_active_discover_path(), "/discover/servers");
        assert_eq!(l.get_last_active_server_path("Z"), "/server/Z");
        l.set_last_active_path("/friends");
        assert_eq!(l.active_interface, "home");
        l.set_next_path("/x");
        assert_eq!(l.pop_next_path().as_deref(), Some("/x"));
        assert_eq!(l.pop_next_path(), None);
    }

    #[test]
    fn sections_store_only_the_contrary() {
        let mut l = Layout::default_value();
        l.toggle_section_state(sections::MEMBER_SIDEBAR, true);
        assert_eq!(l.open_sections.get(sections::MEMBER_SIDEBAR), Some(&false));
        l.toggle_section_state(sections::MEMBER_SIDEBAR, true);
        assert!(l.open_sections.is_empty());
        assert!(l.get_section_state(sections::MEMBER_SIDEBAR, true));
    }
}
