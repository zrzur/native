//! Port of the non-DOM parts of `src/interface/navigation/channels/sidebarDrag.ts`
//! (and the `drop` glue of `ServerSidebar.tsx`): moving channels and
//! categories in a server's channel list by hand.
//!
//! The web measures DOM nodes; here the app hands in the list's layout (the
//! tops and heights of sections and rows in the list's own content, i.e.
//! without any glide offset, the web's `layoutTop`). Everything else (the
//! lifted copy, the glide animation, the click swallowing, touch hold) is
//! drawing and stays in the view.

use super::ordering::{
    Category, ChannelMove, DEFAULT_ID, categories_to_save, move_categories, move_channel,
    ordered_categories,
};

/// A mouse moves this far before a press becomes a drag (`MOUSE_DRAG_PX`).
pub const MOUSE_DRAG_PX: f32 = 4.0;
/// How long rows take to glide to their new place (`GLIDE_MS`).
pub const GLIDE_MS: u64 = 180;
/// How long the lifted copy takes to settle into its slot (`SETTLE_MS`).
pub const SETTLE_MS: u64 = 170;
/// The settle's fallback timer (`SETTLE_MS + 80`): a drop never waits longer.
pub const SETTLE_FALLBACK_MS: u64 = SETTLE_MS + 80;
/// The band along the top and bottom edge that scrolls the list (`EDGE_PX`).
pub const EDGE_PX: f32 = 56.0;
/// Fastest edge scroll, in pixels per frame (`EDGE_SPEED`).
pub const EDGE_SPEED: f32 = 16.0;
/// How far the lifted copy drifts sideways at most.
pub const MAX_DRIFT_PX: f32 = 10.0;
/// The glide easing, `cubic-bezier(0.2, 0, 0, 1)`.
pub const EASE: [f32; 4] = [0.2, 0.0, 0.0, 1.0];
/// A click this soon after a mouse drag ends is swallowed (ms).
pub const SWALLOW_CLICK_MS: u64 = 300;

/// What is being dragged (`Kind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragKind {
    Channel,
    Category,
}

/// `SidebarDrop`: where the hand let go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SidebarDrop {
    Channel {
        id: String,
        /// the category it now belongs to ("default": no category)
        to: String,
        /// the channel it now sits right before, if any
        before: Option<String>,
        /// the channel it now sits right after, if any
        after: Option<String>,
    },
    Categories {
        ids: Vec<String>,
    },
}

/// What a section's list takes (`data-drag-accepts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accepts {
    Any,
    Text,
    Voice,
}

/// A channel's kind (`data-drag-kind`), for lists that take only one kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelKind {
    Text,
    Voice,
}

/// One channel row in the layout.
#[derive(Clone, Debug, PartialEq)]
pub struct RowBox {
    pub id: String,
    /// top in the list's content (scroll included, no glide offset)
    pub top: f32,
    pub height: f32,
    /// drawn at all (a folded category's rows are not)
    pub visible: bool,
}

/// One section (a category, or the server's own Text/Voice group).
#[derive(Clone, Debug, PartialEq)]
pub struct SectionBox {
    /// the list's category id (`data-drag-list`)
    pub list: String,
    pub top: f32,
    pub height: f32,
    pub visible: bool,
    pub accepts: Accepts,
    /// its channel rows in order, the dragged one included
    pub rows: Vec<RowBox>,
}

/// Whether a mouse press moved far enough to become a drag.
pub fn passed_drag_threshold(dx: f32, dy: f32) -> bool {
    dx.hypot(dy) >= MOUSE_DRAG_PX
}

/// Whether a mouse press may start a drag: the main button, no modifier.
pub fn mouse_may_start(button: u8, ctrl: bool, meta: bool, shift: bool, alt: bool) -> bool {
    button == 0 && !ctrl && !meta && !shift && !alt
}

/// The edge scroll for one frame (negative: up), faster nearer the edge.
pub fn edge_scroll_speed(pointer_y: f32, root_top: f32, root_bottom: f32) -> f32 {
    if pointer_y < root_top + EDGE_PX {
        -EDGE_SPEED * f32::min(1.0, (root_top + EDGE_PX - pointer_y) / EDGE_PX)
    } else if pointer_y > root_bottom - EDGE_PX {
        EDGE_SPEED * f32::min(1.0, (pointer_y - (root_bottom - EDGE_PX)) / EDGE_PX)
    } else {
        0.0
    }
}

/// The lifted copy's offset from where it started: `(x drift, y)`. Up and
/// down with the hand, sideways only a little.
/// `grab`: where the pointer holds the copy; `origin`: where the copy
/// started, both in the host's coordinates; `host`: the host's top-left.
pub fn ghost_offset(
    pointer: (f32, f32),
    grab: (f32, f32),
    host: (f32, f32),
    origin: (f32, f32),
) -> (f32, f32) {
    let top = pointer.1 - grab.1 - host.1;
    let sideways = pointer.0 - grab.0 - host.0;
    let drift = ((sideways - origin.0) * 0.2).clamp(-MAX_DRIFT_PX, MAX_DRIFT_PX);
    (drift, top - origin.1)
}

/// The height in the list's content that decides the place: the copy's
/// middle, not the hand (`half` is half the copy's height).
pub fn drop_line(pointer_y: f32, grab_y: f32, half: f32, root_top: f32, scroll_top: f32) -> f32 {
    pointer_y - grab_y + half - root_top + scroll_top
}

/// A new place for the slot: into `list`, right before `before` (`None`: at
/// the end).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    pub list: String,
    pub before: Option<String>,
}

/// The space over a category's name and the name itself, px.
pub const CATEGORY_NAME_PX: f32 = 40.0;

/// Room to take a channel out of every category: the name of the first
/// category belongs to the server's own group above it. That group is 12 px
/// high while it is empty, too little to hit by hand (Maher 2026-12-22).
pub fn widen_own_group(sections: &mut [SectionBox]) {
    if let [own, first, ..] = sections
        && own.list == DEFAULT_ID
    {
        first.top += CATEGORY_NAME_PX;
    }
}

/// `placeChannel`: where the dragged channel would land with the copy's
/// middle at `at`, or `None` when its slot is already there.
/// `slot_list`/`slot_next`: the list the slot is in now and the next channel
/// row after it there (any row, drawn or not).
pub fn place_channel(
    sections: &[SectionBox],
    dragged: &str,
    kind: Option<ChannelKind>,
    slot_list: &str,
    slot_next: Option<&str>,
    at: f32,
) -> Option<Placement> {
    let fits = |s: &&SectionBox| {
        s.visible
            && match s.accepts {
                Accepts::Any => true,
                Accepts::Text => kind == Some(ChannelKind::Text),
                Accepts::Voice => kind == Some(ChannelKind::Voice),
            }
    };
    let candidates: Vec<&SectionBox> = sections.iter().filter(fits).collect();
    let mut section = *candidates.first()?;
    for candidate in &candidates {
        if candidate.top <= at {
            section = candidate;
        } else {
            break;
        }
    }
    let before = section
        .rows
        .iter()
        .filter(|r| r.id != dragged && r.visible)
        .find(|r| r.top + r.height / 2.0 > at)
        .map(|r| r.id.clone());
    if section.list == slot_list && slot_next.map(str::to_string) == before {
        return None;
    }
    Some(Placement {
        list: section.list.clone(),
        before,
    })
}

/// One movable category in the layout (`[data-drag-sections] > section`).
#[derive(Clone, Debug, PartialEq)]
pub struct CategoryBox {
    pub id: String,
    pub top: f32,
    pub height: f32,
}

/// `placeCategory`: the category the dragged one would go before (`Some(None)`:
/// the end), or `None` when it is already there. `slot_next`: the next
/// category after the dragged one now.
pub fn place_category(
    categories: &[CategoryBox],
    dragged: &str,
    slot_next: Option<&str>,
    at: f32,
) -> Option<Option<String>> {
    let before = categories
        .iter()
        .filter(|c| c.id != dragged)
        .find(|c| c.top + c.height / 2.0 > at)
        .map(|c| c.id.clone());
    if slot_next.map(str::to_string) == before {
        return None;
    }
    Some(before)
}

/// Moves `id` in a list of ids to right before `before` (`None`: the end),
/// as `insertBefore` does with the slot.
pub fn insert_before(list: &mut Vec<String>, id: &str, before: Option<&str>) {
    list.retain(|x| x != id);
    let at = before
        .and_then(|b| list.iter().position(|x| x == b))
        .unwrap_or(list.len());
    list.insert(at, id.to_string());
}

/// `readDrop` for a channel: the new place, or `None` when it did not move.
/// `home_list`/`home_next`: where it was picked up (the next row then);
/// `list`/`ids`: the list it is in now and that list's rows in order.
pub fn read_channel_drop(
    id: &str,
    home_list: &str,
    home_next: Option<&str>,
    list: &str,
    ids: &[String],
) -> Option<SidebarDrop> {
    let at = ids.iter().position(|x| x == id)?;
    let next = ids.get(at + 1).map(String::as_str);
    if list == home_list && next == home_next {
        return None;
    }
    Some(SidebarDrop::Channel {
        id: id.to_string(),
        to: list.to_string(),
        before: next.map(str::to_string),
        after: at.checked_sub(1).map(|i| ids[i].clone()),
    })
}

/// `readDrop` for a category: the new order, or `None` when it did not move.
pub fn read_category_drop(
    id: &str,
    home_next: Option<&str>,
    ids: &[String],
) -> Option<SidebarDrop> {
    let at = ids.iter().position(|x| x == id)?;
    if ids.get(at + 1).map(String::as_str) == home_next {
        return None;
    }
    Some(SidebarDrop::Categories { ids: ids.to_vec() })
}

/// `ServerSidebar.drop`: the categories to save after a drop, for
/// `PATCH /servers/:id` `{ "categories": [...] }`. `stored`: the server's
/// categories (or the pending order); `channel_ids`: every channel of the
/// server, in the server's order.
pub fn categories_after_drop(
    stored: Option<&[Category]>,
    channel_ids: &[String],
    drop: &SidebarDrop,
) -> Vec<Category> {
    let ordered = ordered_categories(stored, channel_ids);
    let stored_ids: Vec<String> = stored.unwrap_or(&[]).iter().map(|c| c.id.clone()).collect();
    match drop {
        SidebarDrop::Categories { ids } => {
            categories_to_save(&move_categories(&ordered, ids), &stored_ids, None)
        }
        SidebarDrop::Channel {
            id,
            to,
            before,
            after,
        } => {
            let from = ordered
                .iter()
                .find(|c| c.channel_ids.iter().any(|x| x == id))
                .map(|c| c.id.as_str());
            let touched = if from == Some(DEFAULT_ID) || to == DEFAULT_ID {
                DEFAULT_ID
            } else {
                to.as_str()
            };
            let mv = ChannelMove {
                id: id.clone(),
                to: to.clone(),
                before: before.clone(),
                after: after.clone(),
            };
            categories_to_save(&move_channel(&ordered, &mv), &stored_ids, Some(touched))
        }
    }
}

/// The category to open after a drop into a closed one (`None`: none).
pub fn category_to_open(drop: &SidebarDrop) -> Option<&str> {
    match drop {
        SidebarDrop::Channel { to, .. } if to != DEFAULT_ID => Some(to),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(list: &[&str]) -> Vec<String> {
        list.iter().map(|x| x.to_string()).collect()
    }
    fn row(id: &str, top: f32) -> RowBox {
        RowBox {
            id: id.into(),
            top,
            height: 30.0,
            visible: true,
        }
    }

    #[test]
    fn thresholds_and_edges() {
        assert!(!passed_drag_threshold(2.0, 3.0));
        assert!(passed_drag_threshold(3.0, 3.0));
        assert!(mouse_may_start(0, false, false, false, false));
        assert!(!mouse_may_start(0, true, false, false, false));
        assert!(!mouse_may_start(2, false, false, false, false));
        assert_eq!(edge_scroll_speed(300.0, 0.0, 600.0), 0.0);
        assert_eq!(edge_scroll_speed(0.0, 0.0, 600.0), -EDGE_SPEED);
        assert_eq!(edge_scroll_speed(28.0, 0.0, 600.0), -EDGE_SPEED / 2.0);
        assert_eq!(edge_scroll_speed(700.0, 0.0, 600.0), EDGE_SPEED);
    }

    #[test]
    fn ghost_drifts_only_a_little() {
        assert_eq!(
            ghost_offset((500.0, 100.0), (10.0, 10.0), (0.0, 0.0), (0.0, 50.0)),
            (10.0, 40.0)
        );
        assert_eq!(
            ghost_offset((20.0, 60.0), (10.0, 10.0), (0.0, 0.0), (0.0, 50.0)),
            (2.0, 0.0)
        );
        assert_eq!(drop_line(100.0, 10.0, 15.0, 50.0, 200.0), 255.0);
    }

    fn layout() -> Vec<SectionBox> {
        vec![
            SectionBox {
                list: "text".into(),
                top: 0.0,
                height: 100.0,
                visible: true,
                accepts: Accepts::Text,
                rows: vec![row("t1", 20.0), row("t2", 50.0)],
            },
            SectionBox {
                list: "voice".into(),
                top: 100.0,
                height: 70.0,
                visible: true,
                accepts: Accepts::Voice,
                rows: vec![row("v1", 120.0)],
            },
            SectionBox {
                list: "cat".into(),
                top: 200.0,
                height: 100.0,
                visible: true,
                accepts: Accepts::Any,
                rows: vec![row("c1", 220.0), row("c2", 250.0)],
            },
        ]
    }

    #[test]
    fn channel_goes_to_the_section_under_it() {
        let l = layout();
        // a text channel above t2's middle in the text list, slot already before t2
        assert_eq!(
            place_channel(&l, "t1", Some(ChannelKind::Text), "text", Some("t2"), 30.0),
            None
        );
        // past t2's middle: to the end of the text list
        assert_eq!(
            place_channel(&l, "t1", Some(ChannelKind::Text), "text", Some("t2"), 70.0),
            Some(Placement {
                list: "text".into(),
                before: None
            })
        );
        // the voice group does not take a text channel: the nearest above
        assert_eq!(
            place_channel(&l, "t1", Some(ChannelKind::Text), "text", Some("t2"), 150.0),
            Some(Placement {
                list: "text".into(),
                before: None
            })
        );
        // into a category, before c2
        assert_eq!(
            place_channel(&l, "t1", Some(ChannelKind::Text), "text", Some("t2"), 240.0),
            Some(Placement {
                list: "cat".into(),
                before: Some("c2".into())
            })
        );
        // above every section: the first that takes it (already there)
        assert_eq!(
            place_channel(&l, "v1", Some(ChannelKind::Voice), "voice", None, -10.0),
            None
        );
        // a channel of no kind only goes into lists that take any
        assert_eq!(
            place_channel(&l, "x", None, "cat", None, 10.0),
            Some(Placement {
                list: "cat".into(),
                before: Some("c1".into())
            })
        );
    }

    #[test]
    fn a_channel_leaves_its_category_at_the_first_name() {
        let section = |list: &str, top: f32, height: f32, rows: Vec<RowBox>| SectionBox {
            list: list.into(),
            top,
            height,
            visible: true,
            accepts: Accepts::Any,
            rows,
        };
        let row = |id: &str, top: f32| RowBox {
            id: id.into(),
            top,
            height: 36.0,
            visible: true,
        };
        let mut boxes = vec![
            section(DEFAULT_ID, 100.0, 12.0, vec![]),
            section(
                "first",
                112.0,
                116.0,
                vec![row("a", 152.0), row("b", 190.0)],
            ),
            section("second", 228.0, 78.0, vec![row("c", 268.0)]),
        ];
        let to = |boxes: &[SectionBox], at| {
            place_channel(boxes, "b", None, "first", None, at).map(|p| p.list)
        };
        // on the first name: it stayed in the category
        assert_eq!(to(&boxes, 130.0).as_deref(), Some("first"));
        widen_own_group(&mut boxes);
        assert_eq!(to(&boxes, 130.0).as_deref(), Some(DEFAULT_ID));
        // under the name it is the category again, and the others stay as they were
        assert_eq!(to(&boxes, 156.0).as_deref(), Some("first"));
        assert_eq!(to(&boxes, 230.0).as_deref(), Some("second"));
    }

    #[test]
    fn category_places() {
        let cats = vec![
            CategoryBox {
                id: "a".into(),
                top: 0.0,
                height: 100.0,
            },
            CategoryBox {
                id: "b".into(),
                top: 100.0,
                height: 100.0,
            },
            CategoryBox {
                id: "c".into(),
                top: 200.0,
                height: 100.0,
            },
        ];
        assert_eq!(place_category(&cats, "a", Some("b"), 40.0), None);
        assert_eq!(
            place_category(&cats, "a", Some("b"), 160.0),
            Some(Some("c".into()))
        );
        assert_eq!(place_category(&cats, "a", Some("b"), 260.0), Some(None));
    }

    #[test]
    fn drops_read_neighbours() {
        let mut list = s(&["a", "b", "c"]);
        insert_before(&mut list, "a", Some("c"));
        assert_eq!(list, s(&["b", "a", "c"]));
        assert_eq!(
            read_channel_drop("a", "x", Some("b"), "x", &list),
            Some(SidebarDrop::Channel {
                id: "a".into(),
                to: "x".into(),
                before: Some("c".into()),
                after: Some("b".into())
            })
        );
        assert_eq!(
            read_channel_drop("a", "x", Some("b"), "x", &s(&["a", "b", "c"])),
            None
        );
        assert_eq!(read_category_drop("a", Some("b"), &s(&["a", "b"])), None);
        assert_eq!(
            read_category_drop("a", Some("b"), &s(&["b", "a"])),
            Some(SidebarDrop::Categories {
                ids: s(&["b", "a"])
            })
        );
    }

    #[test]
    fn categories_after_drops() {
        let stored = vec![Category {
            id: "cat".into(),
            title: "Games".into(),
            channels: s(&["b"]),
        }];
        let channels = s(&["a", "b"]);
        // a move inside the category: the synthetic default is not saved
        let drop = SidebarDrop::Channel {
            id: "b".into(),
            to: "cat".into(),
            before: None,
            after: None,
        };
        assert_eq!(
            categories_after_drop(Some(&stored), &channels, &drop),
            stored
        );
        // out of every category: the default group is saved
        let drop = SidebarDrop::Channel {
            id: "b".into(),
            to: "default".into(),
            before: None,
            after: Some("a".into()),
        };
        let saved = categories_after_drop(Some(&stored), &channels, &drop);
        assert_eq!(saved[0].id, "default");
        assert_eq!(saved[0].channels, s(&["a", "b"]));
        assert!(saved[1].channels.is_empty());
        assert_eq!(category_to_open(&drop), None);
    }
}
