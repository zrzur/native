//! Port of `components/app/interface/channels/text/messageSelection.ts`:
//! selecting messages for a bulk delete
//! (`DELETE /channels/:channel/messages/bulk`, `{ "ids": [...] }`).
//!
//! Sets keep insertion order (as a JavaScript `Set`), so they are `Vec`s.

/// `BULK_DELETE_MAX`: most messages one bulk delete takes.
pub const BULK_DELETE_MAX: usize = 100;
/// `BULK_DELETE_MAX_AGE_MS`: oldest message one bulk delete takes (7 days).
pub const BULK_DELETE_MAX_AGE_MS: i64 = 7 * 24 * 60 * 60 * 1000;
/// `AGE_MARGIN_MS`: kept free before the age limit.
const AGE_MARGIN_MS: i64 = 60 * 1000;

/// `SelectionResult`: a selection change and whether the limit stopped it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SelectionResult {
    pub ids: Vec<String>,
    pub full: bool,
}

/// `toggleSelected`: select or unselect one message; never past the limit.
pub fn toggle_selected(ids: &[String], id: &str) -> SelectionResult {
    let mut next = ids.to_vec();
    if let Some(i) = next.iter().position(|x| x == id) {
        next.remove(i);
        return SelectionResult {
            ids: next,
            full: false,
        };
    }
    if next.len() >= BULK_DELETE_MAX {
        return SelectionResult {
            ids: next,
            full: true,
        };
    }
    next.push(id.to_string());
    SelectionResult {
        ids: next,
        full: false,
    }
}

/// `selectRange`: shift-click adds every message between the anchor and the
/// target (`ordered`: the channel's messages, oldest first).
pub fn select_range(
    ids: &[String],
    ordered: &[String],
    anchor: Option<&str>,
    target: &str,
) -> SelectionResult {
    let from = anchor.and_then(|a| ordered.iter().position(|x| x == a));
    let to = ordered.iter().position(|x| x == target);
    let (Some(from), Some(to)) = (from, to) else {
        return toggle_selected(ids, target);
    };
    let mut next = ids.to_vec();
    let (start, end) = if from < to { (from, to) } else { (to, from) };
    for id in &ordered[start..=end] {
        if next.contains(id) {
            continue;
        }
        if next.len() >= BULK_DELETE_MAX {
            return SelectionResult {
                ids: next,
                full: true,
            };
        }
        next.push(id.clone());
    }
    SelectionResult {
        ids: next,
        full: false,
    }
}

const ENCODING: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const TIME_MAX: i64 = (1 << 48) - 1;

/// `decodeTime` of the `ulid` package: when a message was sent, from its id;
/// `None` for an id that is not a ULID (the web's NaN).
pub fn decode_time(id: &str) -> Option<i64> {
    if id.chars().count() != 26 {
        return None;
    }
    let mut time: i64 = 0;
    for c in id.chars().take(10) {
        let c = c.to_ascii_uppercase();
        let at = ENCODING.iter().position(|e| *e as char == c)? as i64;
        time = time * 32 + at;
    }
    (time <= TIME_MAX).then_some(time)
}

/// `splitByAge`: `(deletable, too_old)`; an id that is not a ULID is too old.
pub fn split_by_age(ids: &[String], now_ms: i64) -> (Vec<String>, Vec<String>) {
    let mut deletable = Vec::new();
    let mut too_old = Vec::new();
    for id in ids {
        match decode_time(id) {
            Some(sent) if now_ms - sent < BULK_DELETE_MAX_AGE_MS - AGE_MARGIN_MS => {
                deletable.push(id.clone())
            }
            _ => too_old.push(id.clone()),
        }
    }
    (deletable, too_old)
}

/// One loaded message for [`pick_recent`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecentMessage {
    pub id: String,
    pub author_id: Option<String>,
}

/// `pickRecent`: "Delete recent messages": the newest `count` messages,
/// optionally only one member's, that a bulk delete still takes.
pub fn pick_recent(
    messages: &[RecentMessage],
    count: usize,
    author_id: Option<&str>,
    now_ms: i64,
) -> Vec<String> {
    let limit = count.min(BULK_DELETE_MAX);
    let candidates: Vec<String> = messages
        .iter()
        .filter(|m| match author_id {
            Some(a) if !a.is_empty() => m.author_id.as_deref() == Some(a),
            _ => true,
        })
        .map(|m| m.id.clone())
        .collect();
    let (mut deletable, _) = split_by_age(&candidates, now_ms);
    newest_first(&mut deletable);
    deletable.truncate(limit);
    deletable
}

/// The web's `sort((a, b) => (a < b ? 1 : a > b ? -1 : 0))`: by UTF-16 code
/// units, descending (ids are ASCII, so bytes compare the same).
fn newest_first(ids: &mut [String]) {
    ids.sort_by(|a, b| b.cmp(a));
}

/// `pickAll`: "Select all": every loaded message a bulk delete still takes,
/// the newest first when there are more than the limit.
pub fn pick_all(ordered: &[String], now_ms: i64) -> SelectionResult {
    let (mut newest, _) = split_by_age(ordered, now_ms);
    newest_first(&mut newest);
    let full = newest.len() > BULK_DELETE_MAX;
    newest.truncate(BULK_DELETE_MAX);
    SelectionResult { ids: newest, full }
}

/// `SelectionState`: the selection mode of the open channel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SelectionState {
    pub channel_id: String,
    pub ids: Vec<String>,
    pub anchor: Option<String>,
    /// the last change was stopped by the limit
    pub full: bool,
}

/// The module's store: one channel at a time in selection mode.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MessageSelection {
    /// `messageSelection()`
    pub selection: Option<SelectionState>,
}

impl MessageSelection {
    /// `isSelecting`
    pub fn is_selecting(&self, channel_id: Option<&str>) -> bool {
        matches!((channel_id, &self.selection), (Some(c), Some(s)) if !c.is_empty() && s.channel_id == c)
    }

    /// `isMessageSelected`
    pub fn is_message_selected(&self, channel_id: &str, message_id: &str) -> bool {
        self.selection
            .as_ref()
            .is_some_and(|s| s.channel_id == channel_id && s.ids.iter().any(|x| x == message_id))
    }

    /// `startSelection`: selection mode in a channel, maybe with a message.
    pub fn start(&mut self, channel_id: &str, message_id: Option<&str>) {
        self.selection = Some(SelectionState {
            channel_id: channel_id.to_string(),
            ids: message_id.map(|m| vec![m.to_string()]).unwrap_or_default(),
            anchor: message_id.map(str::to_string),
            full: false,
        });
    }

    /// `selectAll`
    pub fn select_all(&mut self, channel_id: &str, ordered: &[String], now_ms: i64) {
        let Some(current) = &self.selection else {
            return;
        };
        if current.channel_id != channel_id {
            return;
        }
        let result = pick_all(ordered, now_ms);
        self.selection = Some(SelectionState {
            channel_id: channel_id.to_string(),
            ids: result.ids,
            anchor: current.anchor.clone(),
            full: result.full,
        });
    }

    /// `cancelSelection`
    pub fn cancel(&mut self) {
        self.selection = None;
    }

    /// `clickMessage`: a click on a message in selection mode (`ordered`:
    /// the loaded messages, oldest first, for shift).
    pub fn click_message(
        &mut self,
        channel_id: &str,
        message_id: &str,
        shift: bool,
        ordered: &[String],
    ) {
        let Some(current) = &self.selection else {
            return;
        };
        if current.channel_id != channel_id {
            return;
        }
        let result = if shift {
            select_range(&current.ids, ordered, current.anchor.as_deref(), message_id)
        } else {
            toggle_selected(&current.ids, message_id)
        };
        self.selection = Some(SelectionState {
            channel_id: channel_id.to_string(),
            ids: result.ids,
            anchor: Some(message_id.to_string()),
            full: result.full,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-11-09T12:00:00Z
    const NOW: i64 = 1_794_225_600_000;
    const DAY: i64 = 24 * 60 * 60 * 1000;

    /// A ULID for this time (the random part fixed, a counter for order).
    fn ulid(ms: i64) -> String {
        let mut time = String::new();
        let mut t = ms;
        for _ in 0..10 {
            time.insert(0, ENCODING[(t % 32) as usize] as char);
            t /= 32;
        }
        time + "0000000000000000"
    }
    fn at(ms_ago: i64) -> String {
        ulid(NOW - ms_ago)
    }
    fn sorted(mut v: Vec<String>) -> Vec<String> {
        v.sort();
        v
    }
    fn s(list: &[&str]) -> Vec<String> {
        list.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn decodes_ulids() {
        assert_eq!(decode_time(&ulid(NOW)), Some(NOW));
        assert_eq!(decode_time(&ulid(NOW).to_lowercase()), Some(NOW));
        assert_eq!(decode_time("not-an-id"), None);
        assert_eq!(
            decode_time("01M70R4TN68KPSV0TYV7GV6K6E").map(|t| t > 0),
            Some(true)
        );
        assert_eq!(decode_time("8ZZZZZZZZZ0000000000000000"), None);
    }

    #[test]
    fn pick_all_takes_deletable() {
        let fresh = vec![at(3_000), at(2_000), at(1_000)];
        let mut ordered = vec![at(8 * DAY)];
        ordered.extend(fresh.clone());
        let result = pick_all(&ordered, NOW);
        assert_eq!(sorted(result.ids), sorted(fresh));
        assert!(!result.full);
    }

    #[test]
    fn pick_all_keeps_newest_over_limit() {
        let n = BULK_DELETE_MAX + 5;
        let ordered: Vec<String> = (0..n).map(|i| at((n - i) as i64 * 1000)).collect();
        let result = pick_all(&ordered, NOW);
        assert_eq!(result.ids.len(), BULK_DELETE_MAX);
        assert!(result.full);
        assert!(result.ids.contains(ordered.last().unwrap()));
        assert!(!result.ids.contains(&ordered[0]));
    }

    #[test]
    fn toggle_adds_and_removes() {
        let one = toggle_selected(&[], "a");
        assert_eq!(one.ids, s(&["a"]));
        assert!(!one.full);
        assert!(toggle_selected(&one.ids, "a").ids.is_empty());
    }

    #[test]
    fn toggle_stops_at_limit() {
        let ids: Vec<String> = (0..BULK_DELETE_MAX).map(|i| format!("m{i}")).collect();
        let result = toggle_selected(&ids, "extra");
        assert!(result.full);
        assert_eq!(result.ids.len(), BULK_DELETE_MAX);
        assert!(!result.ids.contains(&"extra".to_string()));
        assert_eq!(toggle_selected(&ids, "m0").ids.len(), BULK_DELETE_MAX - 1);
    }

    #[test]
    fn range_cases() {
        let ordered = s(&["a", "b", "c", "d", "e"]);
        assert_eq!(
            sorted(select_range(&s(&["b"]), &ordered, Some("b"), "d").ids),
            s(&["b", "c", "d"])
        );
        assert_eq!(
            sorted(select_range(&s(&["d"]), &ordered, Some("d"), "a").ids),
            s(&["a", "b", "c", "d"])
        );
        assert_eq!(
            sorted(select_range(&s(&["e"]), &ordered, Some("a"), "b").ids),
            s(&["a", "b", "e"])
        );
        assert_eq!(select_range(&[], &ordered, None, "c").ids, s(&["c"]));
        assert_eq!(select_range(&[], &ordered, Some("zz"), "c").ids, s(&["c"]));
        let many: Vec<String> = (0..BULK_DELETE_MAX + 20)
            .map(|i| format!("{i:04}"))
            .collect();
        let result = select_range(&[], &many, Some(&many[0]), &many[many.len() - 1]);
        assert_eq!(result.ids.len(), BULK_DELETE_MAX);
        assert!(result.full);
    }

    #[test]
    fn split_by_age_cases() {
        let fresh = at(DAY);
        let old = at(8 * DAY);
        let (deletable, too_old) = split_by_age(&[fresh.clone(), old.clone()], NOW);
        assert_eq!(deletable, vec![fresh]);
        assert_eq!(too_old, vec![old]);
        let edge = at(BULK_DELETE_MAX_AGE_MS - 30_000);
        assert_eq!(split_by_age(&[edge.clone()], NOW).1, vec![edge]);
        assert_eq!(split_by_age(&s(&["not-an-id"]), NOW).1, s(&["not-an-id"]));
    }

    fn rm(id: String, author: &str) -> RecentMessage {
        RecentMessage {
            id,
            author_id: Some(author.into()),
        }
    }

    #[test]
    fn pick_recent_cases() {
        let messages = vec![
            rm(at(5 * 60_000), "x"),
            rm(at(4 * 60_000), "y"),
            rm(at(3 * 60_000), "x"),
            rm(at(2 * 60_000), "y"),
            rm(at(60_000), "x"),
        ];
        assert_eq!(
            pick_recent(&messages, 2, None, NOW),
            vec![messages[4].id.clone(), messages[3].id.clone()]
        );
        assert_eq!(
            pick_recent(&messages, 10, Some("y"), NOW),
            vec![messages[3].id.clone(), messages[1].id.clone()]
        );
        let old = rm(at(9 * DAY), "x");
        let mut with_old = vec![old.clone()];
        with_old.extend(messages.clone());
        assert!(!pick_recent(&with_old, 10, Some("x"), NOW).contains(&old.id));
        let many: Vec<RecentMessage> = (0..150).map(|i| rm(at((i + 1) * 1000), "x")).collect();
        assert_eq!(pick_recent(&many, 500, None, NOW).len(), BULK_DELETE_MAX);
    }

    #[test]
    fn selection_mode() {
        let mut sel = MessageSelection::default();
        assert!(!sel.is_selecting(Some("c")));
        sel.start("c", Some("a"));
        assert!(sel.is_selecting(Some("c")));
        assert!(!sel.is_selecting(None));
        assert!(sel.is_message_selected("c", "a"));
        let ordered = s(&["a", "b", "c2"]);
        sel.click_message("c", "c2", true, &ordered);
        assert_eq!(sel.selection.as_ref().unwrap().ids, s(&["a", "b", "c2"]));
        sel.click_message("c", "b", false, &ordered);
        assert!(!sel.is_message_selected("c", "b"));
        sel.click_message("other", "a", false, &ordered);
        assert!(sel.is_message_selected("c", "a"));
        sel.cancel();
        assert!(!sel.is_selecting(Some("c")));
    }
}
