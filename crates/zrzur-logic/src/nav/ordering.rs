//! Port of `src/interface/navigation/channels/ordering.ts`: a server's
//! channel categories in the order the sidebar shows them, moving channels
//! and categories, and what is saved to the server.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

/// A category as the API stores it (`API.Category`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Category {
    pub id: String,
    pub title: String,
    pub channels: Vec<String>,
}

/// `OrderedCategory`: a category as the sidebar shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderedCategory {
    pub id: String,
    pub title: String,
    pub channel_ids: Vec<String>,
}

/// The id of the group of channels that are in no category.
pub const DEFAULT_ID: &str = "default";
/// The synthetic default group's title (the web's literal, not translated).
pub const DEFAULT_TITLE: &str = "Default";

/// `orderedCategories`: the stored categories (channels the reader cannot
/// see kept), with every channel no category claims in "default".
pub fn ordered_categories(
    categories: Option<&[Category]>,
    known_channel_ids: &[String],
) -> Vec<OrderedCategory> {
    let known: HashSet<&str> = known_channel_ids.iter().map(String::as_str).collect();
    // insertion order of a JS Set: the order of `known_channel_ids`
    let mut claimed: HashSet<&str> = HashSet::new();

    let mut ordered: Vec<OrderedCategory> = Vec::new();
    for category in categories.unwrap_or(&[]) {
        for id in &category.channels {
            claimed.insert(id.as_str());
        }
        ordered.push(OrderedCategory {
            id: category.id.clone(),
            title: category.title.clone(),
            channel_ids: category.channels.clone(),
        });
    }
    ordered.retain(|category| {
        category.id != DEFAULT_ID
            || category
                .channel_ids
                .iter()
                .any(|id| known.contains(id.as_str()))
    });

    let mut seen = HashSet::new();
    let uncategorised: Vec<String> = known_channel_ids
        .iter()
        .filter(|id| !claimed.contains(id.as_str()) && seen.insert(id.as_str()))
        .cloned()
        .collect();

    if let Some(default) = ordered.iter_mut().find(|c| c.id == DEFAULT_ID) {
        default.channel_ids.extend(uncategorised);
    } else {
        ordered.insert(
            0,
            OrderedCategory {
                id: DEFAULT_ID.into(),
                title: DEFAULT_TITLE.into(),
                channel_ids: uncategorised,
            },
        );
    }
    ordered
}

/// `applyChannelOrdering`: a category's channels after the visible ones were
/// reordered to `reordered_ids`; hidden channels keep their place.
pub fn apply_channel_ordering(
    channel_ids: &[String],
    visible_ids: &[String],
    reordered_ids: &[String],
) -> Vec<String> {
    let visible: HashSet<&str> = visible_ids.iter().map(String::as_str).collect();
    let mut new_ordering: Vec<String> = Vec::new();
    let mut remaining: Vec<String> = channel_ids.to_vec();

    for ordered_id in reordered_ids {
        let Some(index) = remaining.iter().position(|id| id == ordered_id) else {
            new_ordering.push(ordered_id.clone());
            continue;
        };
        let leading: Vec<String> = remaining.drain(..index).collect();
        new_ordering.extend(
            leading
                .iter()
                .filter(|id| !visible.contains(id.as_str()))
                .cloned(),
        );
        // invariant: remaining[0] == ordered_id
        new_ordering.push(remaining.remove(0));
        let back: Vec<String> = leading
            .into_iter()
            .filter(|id| visible.contains(id.as_str()))
            .collect();
        remaining.splice(0..0, back);
    }

    new_ordering.extend(
        remaining
            .into_iter()
            .filter(|id| !visible.contains(id.as_str())),
    );
    new_ordering
}

/// `categoriesToSave`: the categories as the server stores them. "default" is
/// kept only when the server has it or it was the one touched.
pub fn categories_to_save(
    ordered: &[OrderedCategory],
    stored_ids: &[String],
    touched_id: Option<&str>,
) -> Vec<Category> {
    ordered
        .iter()
        .filter(|category| {
            category.id != DEFAULT_ID
                || stored_ids.iter().any(|id| id == DEFAULT_ID)
                || Some(category.id.as_str()) == touched_id
        })
        .map(|c| Category {
            id: c.id.clone(),
            title: c.title.clone(),
            channels: c.channel_ids.clone(),
        })
        .collect()
}

/// The `move` argument of [`move_channel`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChannelMove {
    pub id: String,
    /// the category it goes to ("default": none)
    pub to: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// `moveChannel`: one channel to its new place; every other channel stays.
/// An unknown target category leaves everything as it is.
pub fn move_channel(ordered: &[OrderedCategory], mv: &ChannelMove) -> Vec<OrderedCategory> {
    if !ordered.iter().any(|c| c.id == mv.to) {
        return ordered.to_vec();
    }
    ordered
        .iter()
        .map(|category| {
            let mut ids: Vec<String> = category
                .channel_ids
                .iter()
                .filter(|id| **id != mv.id)
                .cloned()
                .collect();
            if category.id != mv.to {
                return OrderedCategory {
                    channel_ids: ids,
                    ..category.clone()
                };
            }
            let mut at = ids.len();
            let before = mv
                .before
                .as_ref()
                .and_then(|b| ids.iter().position(|id| id == b));
            let after = mv
                .after
                .as_ref()
                .and_then(|a| ids.iter().position(|id| id == a));
            if let Some(i) = before {
                at = i;
            } else if let Some(i) = after {
                at = i + 1;
            }
            ids.insert(at, mv.id.clone());
            OrderedCategory {
                channel_ids: ids,
                ..category.clone()
            }
        })
        .collect()
}

/// `moveCategories`: categories in a new order; "default" stays first and a
/// category the list did not name keeps its place at the end.
pub fn move_categories(ordered: &[OrderedCategory], ids: &[String]) -> Vec<OrderedCategory> {
    let by_id: HashMap<&str, &OrderedCategory> =
        ordered.iter().map(|c| (c.id.as_str(), c)).collect();
    let listed: HashSet<&str> = ids.iter().map(String::as_str).collect();
    let mut out: Vec<OrderedCategory> = ordered
        .iter()
        .filter(|c| c.id == DEFAULT_ID)
        .cloned()
        .collect();
    out.extend(
        ids.iter()
            .filter_map(|id| by_id.get(id.as_str()))
            .filter(|c| c.id != DEFAULT_ID)
            .map(|c| (*c).clone()),
    );
    out.extend(
        ordered
            .iter()
            .filter(|c| c.id != DEFAULT_ID && !listed.contains(c.id.as_str()))
            .cloned(),
    );
    out
}

/// Which object [`keep_unchanged`] keeps for one place of the new list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// the unchanged category at this index of `previous`
    Previous(usize),
    /// the new category at this index of `next`
    Next(usize),
}

/// `keepUnchanged`: for each category of `next`, the unchanged one of
/// `previous` (same id, title and channels) or the new one. `None` means the
/// whole previous list is kept as it is (the web returns `previous` itself).
/// `parts` reads `(id, title, channels)` of a category.
pub fn keep_unchanged<T, C: PartialEq>(
    previous: Option<&[T]>,
    next: &[T],
    parts: impl Fn(&T) -> (&str, &str, &[C]),
) -> Option<Vec<Kept>> {
    let Some(previous) = previous else {
        return Some((0..next.len()).map(Kept::Next).collect());
    };
    let by_id: HashMap<&str, usize> = previous
        .iter()
        .enumerate()
        .map(|(i, c)| (parts(c).0, i))
        .collect();
    let kept: Vec<Kept> = next
        .iter()
        .enumerate()
        .map(|(i, category)| {
            let (id, title, channels) = parts(category);
            match by_id.get(id) {
                Some(&old) => {
                    let (_, old_title, old_channels) = parts(&previous[old]);
                    if old_title == title && old_channels == channels {
                        Kept::Previous(old)
                    } else {
                        Kept::Next(i)
                    }
                }
                None => Kept::Next(i),
            }
        })
        .collect();
    let same = kept.len() == previous.len()
        && kept
            .iter()
            .enumerate()
            .all(|(i, k)| *k == Kept::Previous(i));
    if same { None } else { Some(kept) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(list: &[&str]) -> Vec<String> {
        list.iter().map(|x| x.to_string()).collect()
    }
    fn category(id: &str, channels: &[&str]) -> Category {
        Category {
            id: id.into(),
            title: id.into(),
            channels: s(channels),
        }
    }
    fn oc(id: &str, title: &str, ids: &[&str]) -> OrderedCategory {
        OrderedCategory {
            id: id.into(),
            title: title.into(),
            channel_ids: s(ids),
        }
    }

    #[test]
    fn keeps_stored_channels_including_unseen() {
        assert_eq!(
            ordered_categories(Some(&[category("news", &["a", "hidden"])]), &s(&["a"])),
            vec![
                oc("default", "Default", &[]),
                oc("news", "news", &["a", "hidden"])
            ]
        );
    }

    #[test]
    fn collects_unclaimed_into_default() {
        assert_eq!(
            ordered_categories(Some(&[category("news", &["a"])]), &s(&["a", "b", "c"])),
            vec![
                oc("default", "Default", &["b", "c"]),
                oc("news", "news", &["a"])
            ]
        );
    }

    #[test]
    fn appends_unclaimed_to_stored_default() {
        assert_eq!(
            ordered_categories(
                Some(&[category("news", &["a"]), category("default", &["b"])]),
                &s(&["a", "b", "c"])
            ),
            vec![
                oc("news", "news", &["a"]),
                oc("default", "default", &["b", "c"])
            ]
        );
    }

    #[test]
    fn replaces_stored_default_with_no_visible_channel() {
        assert_eq!(
            ordered_categories(
                Some(&[category("default", &["hidden"]), category("news", &["a"])]),
                &s(&["a"])
            ),
            vec![oc("default", "Default", &[]), oc("news", "news", &["a"])]
        );
    }

    #[test]
    fn always_offers_default() {
        assert_eq!(
            ordered_categories(None, &[]),
            vec![oc("default", "Default", &[])]
        );
    }

    #[test]
    fn apply_ordering_cases() {
        let after = apply_channel_ordering(&s(&["text-a", "voice-a"]), &s(&["text-a"]), &[]);
        assert_eq!(
            apply_channel_ordering(&after, &s(&["voice-a"]), &s(&["voice-a", "text-a"])),
            s(&["voice-a", "text-a"])
        );
        assert_eq!(
            apply_channel_ordering(
                &s(&["text-a", "voice-a", "text-b", "voice-b"]),
                &s(&["text-a", "text-b"]),
                &s(&["text-b", "text-a"])
            ),
            s(&["voice-a", "text-b", "text-a", "voice-b"])
        );
        let all = s(&["a", "hidden", "b"]);
        let vis = s(&["a", "b"]);
        assert_eq!(
            apply_channel_ordering(&all, &vis, &s(&["b"])),
            s(&["hidden", "b"])
        );
        assert_eq!(
            apply_channel_ordering(&all, &vis, &s(&["b", "a"])),
            s(&["hidden", "b", "a"])
        );
        assert_eq!(
            apply_channel_ordering(&s(&["a", "b", "hidden"]), &vis, &s(&["b", "a"])),
            s(&["b", "a", "hidden"])
        );
        assert_eq!(
            apply_channel_ordering(&all, &vis, &s(&["a"])),
            s(&["a", "hidden"])
        );
        assert_eq!(
            apply_channel_ordering(&s(&["a", "b"]), &vis, &s(&["a", "c", "b"])),
            s(&["a", "c", "b"])
        );
        assert_eq!(
            apply_channel_ordering(&s(&["hidden", "a"]), &s(&["a"]), &[]),
            s(&["hidden"])
        );
    }

    #[test]
    fn categories_to_save_cases() {
        let ordered = vec![oc("default", "Default", &["a"]), oc("cat", "Games", &["b"])];
        let ids: Vec<String> = categories_to_save(&ordered, &s(&["cat"]), None)
            .into_iter()
            .map(|c| c.id)
            .collect();
        assert_eq!(ids, s(&["cat"]));
        assert_eq!(
            categories_to_save(&ordered, &s(&["default", "cat"]), None).len(),
            2
        );
        assert_eq!(
            categories_to_save(&ordered, &s(&["cat"]), Some("default")).len(),
            2
        );
        assert_eq!(
            categories_to_save(&ordered, &s(&["cat"]), None)[0],
            Category {
                id: "cat".into(),
                title: "Games".into(),
                channels: s(&["b"])
            }
        );
        // the API name of the list
        let json =
            serde_json::to_value(&categories_to_save(&ordered, &s(&["cat"]), None)[0]).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"id": "cat", "title": "Games", "channels": ["b"]})
        );
    }

    fn mv(id: &str, to: &str, before: Option<&str>, after: Option<&str>) -> ChannelMove {
        ChannelMove {
            id: id.into(),
            to: to.into(),
            before: before.map(Into::into),
            after: after.map(Into::into),
        }
    }

    #[test]
    fn move_channel_cases() {
        let ordered = vec![
            oc("default", "Default", &["a", "v1"]),
            oc("c1", "One", &["b", "c", "d"]),
            oc("c2", "Two", &[]),
        ];
        assert_eq!(
            move_channel(&ordered, &mv("d", "c1", Some("b"), None))[1].channel_ids,
            s(&["d", "b", "c"])
        );
        assert_eq!(
            move_channel(&ordered, &mv("b", "c1", None, Some("c")))[1].channel_ids,
            s(&["c", "b", "d"])
        );
        let into = move_channel(&ordered, &mv("c", "c2", None, None));
        assert_eq!(into[1].channel_ids, s(&["b", "d"]));
        assert_eq!(into[2].channel_ids, s(&["c"]));
        let out = move_channel(&ordered, &mv("b", "default", None, Some("a")));
        assert_eq!(out[0].channel_ids, s(&["a", "b", "v1"]));
        assert_eq!(out[1].channel_ids, s(&["c", "d"]));
        assert_eq!(
            move_channel(&ordered, &mv("b", "gone", None, None)),
            ordered
        );
    }

    #[test]
    fn move_categories_keeps_default_first() {
        let ordered = vec![
            oc("default", "Default", &[]),
            oc("x", "X", &[]),
            oc("y", "Y", &[]),
            oc("z", "Z", &[]),
        ];
        let ids: Vec<String> = move_categories(&ordered, &s(&["z", "x"]))
            .into_iter()
            .map(|c| c.id)
            .collect();
        assert_eq!(ids, s(&["default", "z", "x", "y"]));
    }

    type Cat = (String, String, Vec<&'static str>);
    fn cat(id: &str, channels: &[&'static str], title: Option<&str>) -> Cat {
        (id.into(), title.unwrap_or(id).into(), channels.to_vec())
    }
    fn parts(c: &Cat) -> (&str, &str, &[&'static str]) {
        (&c.0, &c.1, &c.2)
    }

    #[test]
    fn keep_unchanged_cases() {
        let before = vec![cat("one", &["a", "b"], None), cat("two", &["c"], None)];
        let after = vec![cat("one", &["a", "b"], None), cat("two", &["c"], None)];
        assert_eq!(keep_unchanged(Some(&before), &after, parts), None);

        let after = vec![cat("one", &["a", "b"], None), cat("two", &["c", "a"], None)];
        assert_eq!(
            keep_unchanged(Some(&before), &after, parts),
            Some(vec![Kept::Previous(0), Kept::Next(1)])
        );

        let reordered = vec![cat("one", &["b", "a"], None), cat("two", &["c"], None)];
        assert_eq!(
            keep_unchanged(Some(&before), &reordered, parts).unwrap()[0],
            Kept::Next(0)
        );
        let renamed = vec![
            cat("one", &["a", "b"], Some("One")),
            cat("two", &["c"], None),
        ];
        assert_eq!(
            keep_unchanged(Some(&before), &renamed, parts).unwrap()[0],
            Kept::Next(0)
        );
        let moved = vec![cat("two", &["c"], None), cat("one", &["a", "b"], None)];
        assert_eq!(
            keep_unchanged(Some(&before), &moved, parts),
            Some(vec![Kept::Previous(1), Kept::Previous(0)])
        );

        let first = vec![cat("one", &["a"], None)];
        assert_eq!(
            keep_unchanged(None, &first, parts),
            Some(vec![Kept::Next(0)])
        );
    }
}
