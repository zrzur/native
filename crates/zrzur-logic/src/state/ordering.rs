//! `components/state/stores/Ordering.ts`: the order of the server sidebar
//! and of the conversation list (synced key `ordering`).
//!
//! The web reads the SDK client (`client.servers`, `client.channels`) and
//! the `server-folders` / `pins` stores; here those come in as parameters:
//! the known server ids in the client's order, the folder list
//! ([`super::server_folders::ServerFolders::list`]) and conversation facts
//! ([`ConversationRef`]). The folder actions of the web class
//! (`createFolder`, `editFolder`, ...) only forward to the folder store:
//! call [`super::server_folders::ServerFolders`] directly.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::pins::pinned_first;
use super::server_folders::ServerFolder;
use super::store::StoreKind;

/// `ResolvedEntry`: one entry of the server sidebar, ready to draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolvedEntry {
    Server {
        id: String,
    },
    Folder {
        id: String,
        folder: ServerFolder,
        servers: Vec<String>,
    },
}

impl ResolvedEntry {
    pub fn id(&self) -> &str {
        match self {
            Self::Server { id } | Self::Folder { id, .. } => id,
        }
    }
}

/// `TypeOrdering`
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ordering {
    /// Ordered list of server IDs. Legacy key, read only: the starting order
    /// until `serverSidebar` is written, left as older clients last saw it.
    pub servers: Vec<String>,
    /// Ordered list of server and folder IDs for the sidebar
    #[serde(
        rename = "serverSidebar",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub server_sidebar: Option<Vec<String>>,
}

/// `cleanIds`: valid, distinct ids; a folder object (older format) gives
/// its servers.
fn clean_ids(input: Option<&Value>) -> Vec<String> {
    let mut out = vec![];
    let mut seen = HashSet::new();
    for entry in input.and_then(Value::as_array).into_iter().flatten() {
        let ids: Vec<&Value> = match entry {
            Value::String(_) => vec![entry],
            _ => entry
                .get("servers")
                .and_then(Value::as_array)
                .map(|a| a.iter().collect())
                .unwrap_or_default(),
        };
        for id in ids {
            if let Some(id) = id.as_str() {
                if !id.is_empty() && seen.insert(id.to_owned()) {
                    out.push(id.to_owned());
                }
            }
        }
    }
    out
}

impl StoreKind for Ordering {
    const KEY: &'static str = "ordering";

    fn default_value() -> Self {
        Self::default()
    }

    /// Accepts the flat `string[]` written by clients without folder
    /// support, and drops any id appearing more than once.
    fn clean(input: &Value) -> Self {
        Self {
            servers: clean_ids(input.get("servers")),
            server_sidebar: input
                .get("serverSidebar")
                .filter(|v| v.is_array())
                .map(|v| clean_ids(Some(v))),
        }
    }
}

/// The facts of a channel `orderedConversations` / `spamConversations` read.
#[derive(Clone, Debug, PartialEq)]
pub struct ConversationRef {
    pub id: String,
    /// `channel.type` ("DirectMessage", "Group", ...)
    pub channel_type: String,
    /// `channel.active` (direct messages)
    pub active: bool,
    /// `channel.updatedAt` in ms
    pub updated_at_ms: i64,
    /// `isSpamConversation(channel)` (client/spamRequests.ts)
    pub spam: bool,
    /// `isIgnoredConversation(channel)` (client/ignored.ts)
    pub ignored: bool,
}

impl Ordering {
    /// `#sidebar`: the stored sidebar order, falling back to `servers`.
    pub fn sidebar(&self) -> &[String] {
        self.server_sidebar.as_deref().unwrap_or(&self.servers)
    }

    /// `orderedEntries`: all known servers grouped into their folders.
    /// A folder is drawn where its id sits in the ordering, falling back to
    /// the position of its first member; servers not yet ordered come last.
    /// `known` is `client.servers.keys()` in the client's order.
    pub fn ordered_entries(
        &self,
        known: &[String],
        folders: &[ServerFolder],
    ) -> Vec<ResolvedEntry> {
        // `new Set(keys)`: insertion order, and `delete` returns whether it was there
        let mut known_order: Vec<String> = vec![];
        let mut known_set: HashSet<String> = HashSet::new();
        for id in known {
            if known_set.insert(id.clone()) {
                known_order.push(id.clone());
            }
        }

        let mut by_id: HashMap<&str, &ServerFolder> = HashMap::new();
        let mut folder_of: HashMap<&str, &ServerFolder> = HashMap::new();
        for folder in folders {
            by_id.insert(&folder.id, folder);
            for server_id in &folder.servers {
                folder_of.entry(server_id).or_insert(folder);
            }
        }

        let mut out = vec![];
        let mut drawn: HashSet<String> = HashSet::new();

        let mut take = |id: &str, known_set: &mut HashSet<String>| {
            if let Some(folder) = by_id.get(id).or_else(|| folder_of.get(id)) {
                if !drawn.insert(folder.id.clone()) {
                    return;
                }
                let servers: Vec<String> = folder
                    .servers
                    .iter()
                    .filter(|s| known_set.remove(*s))
                    .cloned()
                    .collect();
                // a folder whose servers have all gone is not worth rendering
                if !servers.is_empty() {
                    out.push(ResolvedEntry::Folder {
                        id: folder.id.clone(),
                        folder: (*folder).clone(),
                        servers,
                    });
                }
                return;
            }
            if known_set.remove(id) {
                out.push(ResolvedEntry::Server { id: id.to_owned() });
            }
        };

        for id in self.sidebar() {
            take(id, &mut known_set);
        }
        // `[...known]` is a snapshot of what is left, in insertion order
        let rest: Vec<String> = known_order
            .into_iter()
            .filter(|id| known_set.contains(id))
            .collect();
        for id in &rest {
            take(id, &mut known_set);
        }
        out
    }

    /// `orderedServers`: the server ids as drawn, folder contents inlined
    /// (emoji picker, keyboard navigation).
    pub fn ordered_servers(&self, known: &[String], folders: &[ServerFolder]) -> Vec<String> {
        self.ordered_entries(known, folders)
            .into_iter()
            .flat_map(|e| match e {
                ResolvedEntry::Folder { servers, .. } => servers,
                ResolvedEntry::Server { id } => vec![id],
            })
            .collect()
    }

    /// `setServerOrder`: the order of top-level entries (servers or folders).
    /// Writes `serverSidebar` only; folder members trail their folder so
    /// they keep their place when it unpacks.
    pub fn set_server_order(&mut self, ids: &[String], folders: &[ServerFolder]) {
        let by_id: HashMap<&str, &ServerFolder> =
            folders.iter().map(|f| (f.id.as_str(), f)).collect();
        let mut out = vec![];
        for id in ids {
            out.push(id.clone());
            if let Some(folder) = by_id.get(id.as_str()) {
                out.extend(folder.servers.iter().cloned());
            }
        }
        self.server_sidebar = Some(out);
    }

    /// `spamConversations`: message requests in the Spam folder, newest first.
    pub fn spam_conversations(channels: &[ConversationRef]) -> Vec<ConversationRef> {
        let mut list: Vec<ConversationRef> = channels
            .iter()
            .filter(|c| c.channel_type == "DirectMessage" && c.active && c.spam)
            .cloned()
            .collect();
        list.sort_by(|a, b| b.updated_at_ms.cmp(&a.updated_at_ms));
        list
    }

    /// `orderedConversations`: active conversations, pinned ones first in
    /// pin order, then newest first with ignored people's last.
    pub fn ordered_conversations(
        channels: &[ConversationRef],
        pins: &[String],
    ) -> Vec<ConversationRef> {
        let mut list: Vec<ConversationRef> = channels
            .iter()
            .filter(|c| {
                ((c.channel_type == "DirectMessage" && c.active) || c.channel_type == "Group")
                    && !c.spam
            })
            .cloned()
            .collect();
        // newest first; a conversation with someone ignored goes below the rest
        list.sort_by(|a, b| {
            a.ignored
                .cmp(&b.ignored)
                .then(b.updated_at_ms.cmp(&a.updated_at_ms))
        });
        pinned_first(&list, pins, |c| c.id.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn s(list: &[&str]) -> Vec<String> {
        list.iter().map(|x| x.to_string()).collect()
    }

    fn folder(id: &str, servers: &[&str]) -> ServerFolder {
        ServerFolder {
            id: id.into(),
            name: String::new(),
            colour: None,
            collapsed: None,
            servers: s(servers),
        }
    }

    #[test]
    fn clean_reads_flat_lists_and_folders_and_drops_duplicates() {
        let c = Ordering::clean(
            &json!({"servers": ["A", {"servers": ["B", "A"]}, "", 3, "C"], "serverSidebar": "x"}),
        );
        assert_eq!(
            c,
            Ordering {
                servers: s(&["A", "B", "C"]),
                server_sidebar: None
            }
        );
        let c = Ordering::clean(&json!({"serverSidebar": ["F", "A", "F"]}));
        assert_eq!(c.servers, Vec::<String>::new());
        assert_eq!(c.server_sidebar, Some(s(&["F", "A"])));
        assert_eq!(
            serde_json::to_value(Ordering::default_value()).unwrap(),
            json!({"servers": []})
        );
    }

    #[test]
    fn entries_place_folders_and_append_unordered_servers() {
        let folders = vec![folder("folder-1", &["B", "C", "gone"])];
        let ordering = Ordering {
            servers: s(&["C", "A"]),
            server_sidebar: None,
        };
        let known = s(&["A", "B", "C", "D"]);
        let entries = ordering.ordered_entries(&known, &folders);
        assert_eq!(
            entries.iter().map(ResolvedEntry::id).collect::<Vec<_>>(),
            ["folder-1", "A", "D"]
        );
        match &entries[0] {
            ResolvedEntry::Folder { servers, .. } => assert_eq!(servers, &s(&["B", "C"])),
            other => panic!("{other:?}"),
        }
        assert_eq!(
            ordering.ordered_servers(&known, &folders),
            s(&["B", "C", "A", "D"])
        );
    }

    #[test]
    fn empty_folders_are_not_drawn() {
        let folders = vec![folder("folder-1", &["X"])];
        let ordering = Ordering {
            servers: vec![],
            server_sidebar: Some(s(&["folder-1", "A"])),
        };
        let entries = ordering.ordered_entries(&s(&["A"]), &folders);
        assert_eq!(entries, vec![ResolvedEntry::Server { id: "A".into() }]);
    }

    #[test]
    fn set_order_trails_folder_members() {
        let folders = vec![folder("folder-1", &["B", "C"])];
        let mut ordering = Ordering {
            servers: s(&["A"]),
            server_sidebar: None,
        };
        ordering.set_server_order(&s(&["folder-1", "A"]), &folders);
        assert_eq!(
            ordering.server_sidebar,
            Some(s(&["folder-1", "B", "C", "A"]))
        );
        assert_eq!(ordering.servers, s(&["A"]));
    }

    #[test]
    fn conversations_pinned_first_then_newest_ignored_last() {
        let c =
            |id: &str, t: &str, active: bool, at: i64, spam: bool, ignored: bool| ConversationRef {
                id: id.into(),
                channel_type: t.into(),
                active,
                updated_at_ms: at,
                spam,
                ignored,
            };
        let channels = vec![
            c("a", "DirectMessage", true, 10, false, false),
            c("b", "DirectMessage", false, 50, false, false),
            c("c", "Group", false, 30, false, true),
            c("d", "DirectMessage", true, 40, false, false),
            c("e", "DirectMessage", true, 60, true, false),
            c("f", "TextChannel", true, 70, false, false),
            c("g", "Group", true, 5, false, false),
        ];
        let ids = |l: Vec<ConversationRef>| l.into_iter().map(|c| c.id).collect::<Vec<_>>();
        assert_eq!(
            ids(Ordering::ordered_conversations(&channels, &[])),
            ["d", "a", "g", "c"]
        );
        assert_eq!(
            ids(Ordering::ordered_conversations(&channels, &s(&["g"]))),
            ["g", "d", "a", "c"]
        );
        assert_eq!(ids(Ordering::spam_conversations(&channels)), ["e"]);
    }
}
