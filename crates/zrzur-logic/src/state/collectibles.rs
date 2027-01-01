//! `components/state/stores/Collectibles.ts` (synced store "collectibles"):
//! favourite and recently worn decorations and nameplates.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::store::StoreKind;
use crate::common::js::utf16_len;

/// How many recently worn items are kept per kind.
pub const RECENT_LIMIT: usize = 8;
/// How many favourites are kept per kind.
pub const FAVOURITE_LIMIT: usize = 48;

/// `CollectibleKind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollectibleKind {
    Decorations,
    Nameplates,
}

/// `CollectibleRef`: a built-in id, or `c:<id>` for a community item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectibleRef {
    pub id: String,
    /// Image of a community item, so it shows without a lookup.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

/// `CollectibleLists`: newest first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CollectibleLists {
    pub favourites: Vec<CollectibleRef>,
    pub recent: Vec<CollectibleRef>,
}

/// `TypeCollectibles`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Collectibles {
    pub decorations: CollectibleLists,
    pub nameplates: CollectibleLists,
}

/// `cleanRefs(input, limit)` over JSON.
pub fn clean_refs_value(input: Option<&Value>, limit: usize) -> Vec<CollectibleRef> {
    let refs = input
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let id = r.get("id")?.as_str()?;
            let file = match r.get("file") {
                None => None,
                Some(Value::String(f)) => Some(f.clone()),
                Some(_) => return None,
            };
            Some(CollectibleRef {
                id: id.to_owned(),
                file,
            })
        });
    clean_refs(refs, limit)
}

/// `cleanRefs` for typed refs: valid ids (1..64 long), an empty file
/// dropped, first of each id kept, at most `limit`.
pub fn clean_refs(
    refs: impl IntoIterator<Item = CollectibleRef>,
    limit: usize,
) -> Vec<CollectibleRef> {
    let mut out: Vec<CollectibleRef> = Vec::new();
    for r in refs {
        let len = utf16_len(&r.id);
        if len == 0 || len >= 64 || out.iter().any(|o| o.id == r.id) {
            continue;
        }
        out.push(CollectibleRef {
            file: r.file.filter(|f| !f.is_empty()),
            id: r.id,
        });
    }
    out.truncate(limit);
    out
}

impl StoreKind for Collectibles {
    const KEY: &'static str = "collectibles";

    fn default_value() -> Self {
        Self::default()
    }

    fn clean(input: &Value) -> Self {
        let lists = |kind: &str| {
            let k = input.get(kind);
            CollectibleLists {
                favourites: clean_refs_value(k.and_then(|k| k.get("favourites")), FAVOURITE_LIMIT),
                recent: clean_refs_value(k.and_then(|k| k.get("recent")), RECENT_LIMIT),
            }
        };
        Self {
            decorations: lists("decorations"),
            nameplates: lists("nameplates"),
        }
    }
}

impl Collectibles {
    pub fn lists(&self, kind: CollectibleKind) -> &CollectibleLists {
        match kind {
            CollectibleKind::Decorations => &self.decorations,
            CollectibleKind::Nameplates => &self.nameplates,
        }
    }

    fn lists_mut(&mut self, kind: CollectibleKind) -> &mut CollectibleLists {
        match kind {
            CollectibleKind::Decorations => &mut self.decorations,
            CollectibleKind::Nameplates => &mut self.nameplates,
        }
    }

    /// `favourites(kind)`: newest first.
    pub fn favourites(&self, kind: CollectibleKind) -> &[CollectibleRef] {
        &self.lists(kind).favourites
    }

    /// `recent(kind)`: newest first.
    pub fn recent(&self, kind: CollectibleKind) -> &[CollectibleRef] {
        &self.lists(kind).recent
    }

    /// `isFavourite(kind, id)`.
    pub fn is_favourite(&self, kind: CollectibleKind, id: &str) -> bool {
        self.favourites(kind).iter().any(|r| r.id == id)
    }

    /// `toggleFavourite(kind, ref)`.
    pub fn toggle_favourite(&mut self, kind: CollectibleKind, r: CollectibleRef) {
        let fav = self.is_favourite(kind, &r.id);
        let lists = self.lists_mut(kind);
        lists.favourites = if fav {
            lists
                .favourites
                .iter()
                .filter(|o| o.id != r.id)
                .cloned()
                .collect()
        } else {
            clean_refs(
                std::iter::once(r).chain(lists.favourites.iter().cloned()),
                FAVOURITE_LIMIT,
            )
        };
    }

    /// `markUsed(kind, ref)`: to the front of the recently worn list.
    pub fn mark_used(&mut self, kind: CollectibleKind, r: CollectibleRef) {
        let lists = self.lists_mut(kind);
        lists.recent = clean_refs(
            std::iter::once(r).chain(lists.recent.iter().cloned()),
            RECENT_LIMIT,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn r(id: &str) -> CollectibleRef {
        CollectibleRef {
            id: id.into(),
            file: None,
        }
    }

    #[test]
    fn clean_refs_rules() {
        let c = Collectibles::clean(&json!({"decorations": {"favourites": [
            {"id": "a", "file": ""}, {"id": "a"}, {"id": ""}, {"id": "b", "file": 3}, {"id": "c:1", "file": "f.png"}, null
        ]}}));
        assert_eq!(
            c.decorations.favourites,
            vec![
                r("a"),
                CollectibleRef {
                    id: "c:1".into(),
                    file: Some("f.png".into())
                }
            ]
        );
        assert_eq!(
            serde_json::to_value(Collectibles::default()).unwrap(),
            json!({"decorations": {"favourites": [], "recent": []}, "nameplates": {"favourites": [], "recent": []}})
        );
    }

    #[test]
    fn favourites_and_recent() {
        let mut c = Collectibles::default();
        c.toggle_favourite(CollectibleKind::Nameplates, r("x"));
        assert!(c.is_favourite(CollectibleKind::Nameplates, "x"));
        c.toggle_favourite(CollectibleKind::Nameplates, r("x"));
        assert!(!c.is_favourite(CollectibleKind::Nameplates, "x"));
        for i in 0..10 {
            c.mark_used(CollectibleKind::Decorations, r(&i.to_string()));
        }
        c.mark_used(CollectibleKind::Decorations, r("5"));
        let recent: Vec<_> = c
            .recent(CollectibleKind::Decorations)
            .iter()
            .map(|r| r.id.as_str())
            .collect();
        assert_eq!(recent, ["5", "9", "8", "7", "6", "4", "3", "2"]);
    }
}
