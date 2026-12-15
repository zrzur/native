//! `components/state/stores/ServerFolders.ts`: server folders (synced key
//! `server-folders`).
//!
//! Folders are kept in their own synced key rather than inside `ordering`:
//! clients without folder support write the whole `ordering` key back as a
//! plain list and would drop anything else stored there.
//!
//! The web makes folder ids with `ulid()`; here [`ServerFolders::create`]
//! takes the ULID from the app (no clock or randomness in this crate).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::store::StoreKind;

/// `FOLDER_PREFIX`: folder ids can never collide with a server id.
pub const FOLDER_PREFIX: &str = "folder-";

/// `ServerFolder`: a group of servers shown as one entry in the server list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerFolder {
    /// Unique id, prefixed to never collide with a server id
    pub id: String,
    /// Folder name
    pub name: String,
    /// Colour used for the folder, any valid CSS colour
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<String>,
    /// Whether the folder is currently collapsed
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collapsed: Option<bool>,
    /// Ordered list of server IDs within this folder
    pub servers: Vec<String>,
}

impl ServerFolder {
    /// `!!folder.collapsed`
    pub fn is_collapsed(&self) -> bool {
        self.collapsed == Some(true)
    }
}

/// `Partial<Pick<ServerFolder, "name" | "colour">>` for [`ServerFolders::edit`].
/// `colour: Some(None)` removes the colour.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FolderChanges {
    pub name: Option<String>,
    pub colour: Option<Option<String>>,
}

/// `TypeServerFolders`
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerFolders {
    /// Every folder which exists, in no particular order (the ordering store
    /// decides where each is drawn).
    pub folders: Vec<ServerFolder>,
}

impl StoreKind for ServerFolders {
    const KEY: &'static str = "server-folders";

    fn default_value() -> Self {
        Self::default()
    }

    /// A server may only belong to one folder: any later claim on it is
    /// dropped rather than rendering the server twice.
    fn clean(input: &Value) -> Self {
        let mut folders = vec![];
        let mut seen_folders = BTreeSet::new();
        let mut seen_servers = BTreeSet::new();

        for entry in input
            .get("folders")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(id) = entry.get("id").and_then(Value::as_str) else {
                continue;
            };
            if !entry.is_object() || id.is_empty() || seen_folders.contains(id) {
                continue;
            }
            seen_folders.insert(id.to_owned());

            let mut servers = vec![];
            for server_id in entry
                .get("servers")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Some(sid) = server_id.as_str() {
                    if seen_servers.insert(sid.to_owned()) {
                        servers.push(sid.to_owned());
                    }
                }
            }

            folders.push(ServerFolder {
                id: id.to_owned(),
                name: entry
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                colour: entry
                    .get("colour")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                collapsed: (entry.get("collapsed") == Some(&Value::Bool(true))).then_some(true),
                servers,
            });
        }

        Self { folders }
    }
}

impl ServerFolders {
    /// `list`: every folder which currently exists.
    pub fn list(&self) -> &[ServerFolder] {
        &self.folders
    }

    /// `of`: the folder a server currently belongs to.
    pub fn of(&self, server_id: &str) -> Option<&ServerFolder> {
        self.folders
            .iter()
            .find(|f| f.servers.iter().any(|s| s == server_id))
    }

    /// `create`: a new folder (open) with the given servers, taken out of
    /// any other folder. `ulid` is a fresh ULID. Returns the new folder's id.
    pub fn create(&mut self, name: &str, server_ids: &[String], ulid: &str) -> String {
        let id = format!("{FOLDER_PREFIX}{ulid}");
        let claimed: BTreeSet<&String> = server_ids.iter().collect();
        let mut folders: Vec<ServerFolder> = self
            .folders
            .iter()
            .map(|f| ServerFolder {
                servers: f
                    .servers
                    .iter()
                    .filter(|s| !claimed.contains(s))
                    .cloned()
                    .collect(),
                ..f.clone()
            })
            .collect();
        // a new folder opens, showing the servers just put in it
        folders.push(ServerFolder {
            id: id.clone(),
            name: name.to_owned(),
            colour: None,
            collapsed: Some(false),
            servers: server_ids.to_vec(),
        });
        self.write(folders);
        id
    }

    /// `edit`: change a folder's name or colour.
    pub fn edit(&mut self, id: &str, changes: &FolderChanges) {
        let folders = self
            .folders
            .iter()
            .map(|f| {
                let mut f = f.clone();
                if f.id == id {
                    if let Some(name) = &changes.name {
                        f.name = name.clone();
                    }
                    if let Some(colour) = &changes.colour {
                        f.colour = colour.clone();
                    }
                }
                f
            })
            .collect();
        self.write(folders);
    }

    /// `remove`: the folder goes, its servers stay where they are.
    pub fn remove(&mut self, id: &str) {
        let folders = self
            .folders
            .iter()
            .filter(|f| f.id != id)
            .cloned()
            .collect();
        self.write(folders);
    }

    /// `toggle`: collapse or expand a folder.
    pub fn toggle(&mut self, id: &str) {
        let folders = self
            .folders
            .iter()
            .map(|f| {
                if f.id == id {
                    ServerFolder {
                        collapsed: Some(!f.is_collapsed()),
                        ..f.clone()
                    }
                } else {
                    f.clone()
                }
            })
            .collect();
        self.write(folders);
    }

    /// `addServer`: move a server into a folder (at its end), taking it out
    /// of whichever folder held it. The folder opens.
    pub fn add_server(&mut self, folder_id: &str, server_id: &str) {
        let folders = self
            .folders
            .iter()
            .map(|f| {
                if f.id == folder_id {
                    // the folder opens: a server dropped into a closed one
                    // vanished into it, out of sight (owner, 2026-11-29)
                    let mut servers = f.servers.clone();
                    if !servers.iter().any(|s| s == server_id) {
                        servers.push(server_id.to_owned());
                    }
                    return ServerFolder {
                        collapsed: Some(false),
                        servers,
                        ..f.clone()
                    };
                }
                ServerFolder {
                    servers: f
                        .servers
                        .iter()
                        .filter(|s| *s != server_id)
                        .cloned()
                        .collect(),
                    ..f.clone()
                }
            })
            .collect();
        self.write(folders);
    }

    /// `place`: put a server in front of `before` in a folder (or at its
    /// end), taking it out of wherever it was. The folder opens.
    pub fn place(&mut self, folder_id: &str, server_id: &str, before: Option<&str>) {
        let folders = self
            .folders
            .iter()
            .map(|f| {
                let mut servers: Vec<String> = f
                    .servers
                    .iter()
                    .filter(|s| *s != server_id)
                    .cloned()
                    .collect();
                if f.id != folder_id {
                    return ServerFolder {
                        servers,
                        ..f.clone()
                    };
                }
                let at = before
                    .filter(|b| !b.is_empty())
                    .and_then(|b| servers.iter().position(|s| s == b));
                let index = at.unwrap_or(servers.len());
                servers.insert(index, server_id.to_owned());
                // the folder opens to show where the server landed
                ServerFolder {
                    collapsed: Some(false),
                    servers,
                    ..f.clone()
                }
            })
            .collect();
        self.write(folders);
    }

    /// `removeServer`: move a server out of its folder.
    pub fn remove_server(&mut self, server_id: &str) {
        let folders = self
            .folders
            .iter()
            .map(|f| ServerFolder {
                servers: f
                    .servers
                    .iter()
                    .filter(|s| *s != server_id)
                    .cloned()
                    .collect(),
                ..f.clone()
            })
            .collect();
        self.write(folders);
    }

    /// `#write`: store the folders, forgetting any left empty.
    fn write(&mut self, folders: Vec<ServerFolder>) {
        self.folders = folders
            .into_iter()
            .filter(|f| !f.servers.is_empty())
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    // ---- ServerFolders.test.ts ----

    #[test]
    fn a_new_folder_starts_open() {
        let mut store = ServerFolders::default_value();
        let id = store.create("New folder", &ids(&["A", "B"]), "01");
        assert_eq!(
            store.list().iter().find(|f| f.id == id).unwrap().collapsed,
            Some(false)
        );
    }

    #[test]
    fn a_closed_folder_opens_when_a_server_is_added() {
        let mut store = ServerFolders::default_value();
        let id = store.create("New folder", &ids(&["A", "B"]), "01");
        store.toggle(&id);
        assert_eq!(store.list()[0].collapsed, Some(true));
        store.add_server(&id, "C");
        assert_eq!(store.list()[0].collapsed, Some(false));
        assert_eq!(store.list()[0].servers, ids(&["A", "B", "C"]));
    }

    #[test]
    fn and_when_a_server_is_placed_in_it() {
        let mut store = ServerFolders::default_value();
        let id = store.create("New folder", &ids(&["A", "B"]), "01");
        store.toggle(&id);
        store.place(&id, "C", Some("B"));
        assert_eq!(store.list()[0].collapsed, Some(false));
        assert_eq!(store.list()[0].servers, ids(&["A", "C", "B"]));
    }

    #[test]
    fn other_folders_keep_their_state() {
        let mut store = ServerFolders::default_value();
        let first = store.create("One", &ids(&["A", "B"]), "01");
        let second = store.create("Two", &ids(&["C", "D"]), "02");
        store.toggle(&first);
        store.add_server(&second, "E");
        assert_eq!(
            store
                .list()
                .iter()
                .find(|f| f.id == first)
                .unwrap()
                .collapsed,
            Some(true)
        );
    }

    // ---- extra ----

    #[test]
    fn clean_drops_duplicates_and_bad_entries() {
        let input = serde_json::json!({"folders": [
            {"id": "f1", "name": "One", "servers": ["A", "B", 5], "colour": "#fff", "collapsed": false},
            {"id": "f1", "servers": ["C"]},
            {"id": "", "servers": ["D"]},
            null,
            {"id": "f2", "servers": ["B", "C"], "collapsed": true},
        ]});
        let c = ServerFolders::clean(&input);
        assert_eq!(c.folders.len(), 2);
        assert_eq!(c.folders[0].servers, ids(&["A", "B"]));
        assert_eq!(c.folders[0].collapsed, None);
        assert_eq!(c.folders[0].colour.as_deref(), Some("#fff"));
        assert_eq!(c.folders[1].servers, ids(&["C"]));
        assert_eq!(c.folders[1].name, "");
        assert_eq!(c.folders[1].collapsed, Some(true));
    }

    #[test]
    fn create_claims_servers_and_empty_folders_go() {
        let mut store = ServerFolders::default_value();
        let first = store.create("One", &ids(&["A"]), "01");
        assert_eq!(first, "folder-01");
        store.create("Two", &ids(&["A", "B"]), "02");
        assert_eq!(store.list().len(), 1);
        assert_eq!(store.of("A").unwrap().id, "folder-02");
        store.edit(
            "folder-02",
            &FolderChanges {
                name: Some("Renamed".into()),
                colour: Some(Some("red".into())),
            },
        );
        assert_eq!(store.list()[0].name, "Renamed");
        store.remove_server("A");
        store.remove_server("B");
        assert!(store.list().is_empty());
    }
}
