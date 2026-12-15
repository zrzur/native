//! `components/keybinds/quickSwitch.ts`: the quick switcher (Ctrl+K, ⌘K on a
//! Mac): one search over the places a person can go (channels,
//! conversations, servers and friends). Names are matched folded
//! (`crate::common::arabic_fold`), so «اسامة» finds «أسامة». A first
//! character narrows the kind: # channels, @ people and conversations,
//! * servers. Recent places: [`super::recent_places`].

use crate::common::arabic_fold::fold_text;

pub use super::recent_places::{RecentPlaces, place_from_path};

/// `SwitchKind`
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SwitchKind {
    Channel,
    Conversation,
    Server,
    Friend,
}

/// `SwitchItem`
#[derive(Clone, Debug, PartialEq)]
pub struct SwitchItem {
    pub kind: SwitchKind,
    /// Channel, server or user id.
    pub id: String,
    pub name: String,
    /// Second line: the server of a channel, "Direct message", ...
    pub place: Option<String>,
    pub unread: bool,
    pub mentions: u32,
    /// Last activity, ms.
    pub updated_at: i64,
    /// The name folded for search ([`with_folds`] fills it).
    pub folded: Option<String>,
    /// Name and second line folded for search.
    pub folded_place: Option<String>,
}

impl SwitchItem {
    pub fn new(kind: SwitchKind, id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            kind,
            id: id.into(),
            name: name.into(),
            place: None,
            unread: false,
            mentions: 0,
            updated_at: 0,
            folded: None,
            folded_place: None,
        }
    }
}

/// `withFolds`: the item with its folded name and place, done once per list.
pub fn with_folds(mut item: SwitchItem) -> SwitchItem {
    let folded = fold_text(&item.name);
    item.folded_place = Some(match &item.place {
        Some(place) if !place.is_empty() => format!("{folded} {}", fold_text(place)),
        _ => folded.clone(),
    });
    item.folded = Some(folded);
    item
}

/// The parts of a channel the switcher checks before listing it.
#[derive(Clone, Copy, Debug, Default)]
pub struct ChannelLike<'a> {
    /// "TextChannel", "DirectMessage", "Group", "SavedMessages", ...
    pub channel_type: &'a str,
    /// It belongs to a server.
    pub has_server: bool,
    /// A direct message that is open.
    pub active: bool,
    /// `havePermission("ViewChannel")`
    pub can_view: bool,
}

/// `channelListed`: server channels only with View Channel, direct messages
/// only when open.
pub fn channel_listed(channel: &ChannelLike) -> bool {
    match channel.channel_type {
        "TextChannel" => channel.has_server && channel.can_view,
        "DirectMessage" => channel.active,
        "Group" | "SavedMessages" => true,
        _ => false,
    }
}

/// `parseQuery`: what was typed: the kinds it narrows to, and the text to
/// look for.
pub fn parse_query(query: &str) -> (Option<&'static [SwitchKind]>, String) {
    let trimmed = query.trim_start();
    let kinds: Option<&'static [SwitchKind]> = match trimmed.chars().next() {
        Some('#') => Some(&[SwitchKind::Channel]),
        Some('@') => Some(&[SwitchKind::Conversation, SwitchKind::Friend]),
        Some('*') => Some(&[SwitchKind::Server]),
        _ => None,
    };
    match kinds {
        Some(kinds) => (Some(kinds), trimmed[1..].trim().to_string()),
        None => (None, trimmed.trim().to_string()),
    }
}

/// A folded word without a leading definite article (ال), if it has one.
fn without_article(word: &str) -> &str {
    if word.chars().count() > 3
        && let Some(rest) = word.strip_prefix("ال")
    {
        return rest;
    }
    word
}

/// Every folded word typed is in the folded text (with or without ال).
fn has_words(haystack: &str, words: &[&str]) -> bool {
    words
        .iter()
        .all(|w| haystack.contains(w) || haystack.contains(without_article(w)))
}

/// `rankItems`: the results in order. With nothing typed: recent places
/// first (most recent first), then places with mentions, then unread ones,
/// then the latest activity. With text: names that start with it, then
/// names that contain it, then places matched by their second line; ties go
/// to the recent and the latest. `recents`: ids visited, most recent first.
pub fn rank_items<'a>(
    items: impl IntoIterator<Item = &'a SwitchItem>,
    query: &str,
    recents: &[String],
    limit: usize,
) -> Vec<&'a SwitchItem> {
    let (kinds, text) = parse_query(query);
    let needle = fold_text(&text);
    let words: Vec<&str> = needle.split(' ').filter(|w| !w.is_empty()).collect();
    let recent_at = |id: &str| recents.iter().position(|r| r == id);
    let mut scored: Vec<(&SwitchItem, u8)> = Vec::new();

    for item in items {
        if let Some(kinds) = kinds
            && !kinds.contains(&item.kind)
        {
            continue;
        }
        let score = if !needle.is_empty() {
            let name = item.folded.clone().unwrap_or_else(|| fold_text(&item.name));
            if name.starts_with(needle.as_str()) || name.starts_with(without_article(&needle)) {
                0
            } else if has_words(&name, &words) {
                1
            } else if let Some(place) = item.place.as_deref().filter(|p| !p.is_empty())
                && has_words(
                    &item
                        .folded_place
                        .clone()
                        .unwrap_or_else(|| format!("{name} {}", fold_text(place))),
                    &words,
                )
            {
                2
            } else {
                continue;
            }
        } else if recent_at(&item.id).is_some() {
            0
        } else if item.mentions > 0 {
            1
        } else if item.unread {
            2
        } else {
            3
        };
        scored.push((item, score));
    }

    let at = |id: &str| recent_at(id).unwrap_or(usize::MAX);
    scored.sort_by(|(a, sa), (b, sb)| {
        sa.cmp(sb)
            .then_with(|| at(&a.id).cmp(&at(&b.id)))
            .then_with(|| b.updated_at.cmp(&a.updated_at))
    });
    scored
        .into_iter()
        .take(limit)
        .map(|(item, _)| item)
        .collect()
}

/// `rankItems`'s default limit.
pub const RANK_LIMIT: usize = 30;

/// `selectedId`: the chosen result after the list changed or a key moved
/// it: the same item (by id) while it is still listed, else the first.
/// `step`: ↑ (-1) or ↓ (1) moves from the current one; 0 stays.
pub fn selected_id<S: AsRef<str>>(list: &[S], current: Option<&str>, step: i32) -> Option<String> {
    if list.is_empty() {
        return None;
    }
    let pick = |i: usize| Some(list[i].as_ref().to_string());
    match list.iter().position(|item| Some(item.as_ref()) == current) {
        None => pick(if step < 0 { list.len() - 1 } else { 0 }),
        Some(at) => pick((at as i64 + step as i64).clamp(0, list.len() as i64 - 1) as usize),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u32) -> String {
        format!("01HZX8Y2K3M4N5P6Q7R8S9T0{n:02}")
    }

    fn item(n: u32, kind: SwitchKind, name: &str, place: Option<&str>) -> SwitchItem {
        let mut it = SwitchItem::new(kind, id(n), name);
        it.place = place.map(Into::into);
        it.updated_at = n as i64;
        it
    }

    fn items() -> Vec<SwitchItem> {
        use SwitchKind::*;
        let mut random = item(6, Channel, "random", Some("Game Hall"));
        random.unread = true;
        let mut help = item(7, Channel, "help", Some("Support"));
        help.mentions = 2;
        vec![
            item(1, Channel, "general", Some("Game Hall")),
            item(2, Channel, "أخبار", Some("مجتمع")),
            item(3, Conversation, "أسامة", Some("Direct message")),
            item(4, Server, "Game Hall", None),
            item(5, Friend, "Samira", None),
            random,
            help,
            item(8, Channel, "المكتبة", Some("مجتمع")),
        ]
    }

    fn names(list: Vec<&SwitchItem>) -> Vec<String> {
        list.into_iter().map(|i| i.name.clone()).collect()
    }

    fn rank(items: &[SwitchItem], q: &str) -> Vec<String> {
        names(rank_items(items, q, &[], RANK_LIMIT))
    }

    #[test]
    fn parse_query_reads_a_kind() {
        assert_eq!(
            parse_query("#gen"),
            (Some(&[SwitchKind::Channel][..]), "gen".into())
        );
        assert_eq!(
            parse_query("@ sam"),
            (
                Some(&[SwitchKind::Conversation, SwitchKind::Friend][..]),
                "sam".into()
            )
        );
        assert_eq!(
            parse_query("*game"),
            (Some(&[SwitchKind::Server][..]), "game".into())
        );
        assert_eq!(parse_query(" help "), (None, "help".into()));
    }

    #[test]
    fn with_nothing_typed() {
        let all = items();
        let list = names(rank_items(&all, "", &[id(2), id(5)], RANK_LIMIT));
        assert_eq!(&list[..4], ["أخبار", "Samira", "help", "random"]);
    }

    #[test]
    fn starts_before_contains() {
        assert_eq!(rank(&items(), "ra"), ["random", "Samira", "general"]);
    }

    #[test]
    fn folds_arabic() {
        assert_eq!(rank(&items(), "اسامه"), ["أسامة"]);
        assert_eq!(rank(&items(), "اخبـار"), ["أخبار"]);
        assert_eq!(rank(&items(), "مكتبة"), ["المكتبة"]);
    }

    #[test]
    fn filters_by_kind() {
        assert_eq!(rank(&items(), "#game"), ["random", "general"]);
        assert_eq!(rank(&items(), "*game"), ["Game Hall"]);
        assert_eq!(rank(&items(), "@"), ["Samira", "أسامة"]);
    }

    #[test]
    fn by_server_name_and_nothing() {
        assert_eq!(rank(&items(), "support"), ["help"]);
        assert!(rank(&items(), "zzz").is_empty());
    }

    #[test]
    fn folded_once_ranks_the_same() {
        let plain = items();
        let folded: Vec<SwitchItem> = plain.iter().cloned().map(with_folds).collect();
        for q in ["", "ra", "اسامه", "مكتبة", "#game", "support"] {
            assert_eq!(rank(&folded, q), rank(&plain, q), "{q}");
        }
        assert_eq!(folded[1].folded.as_deref(), Some("اخبار"));
    }

    #[test]
    fn channel_listed_cases() {
        let c = |t, server, view, active| ChannelLike {
            channel_type: t,
            has_server: server,
            can_view: view,
            active,
        };
        assert!(channel_listed(&c("TextChannel", true, true, false)));
        assert!(!channel_listed(&c("TextChannel", true, false, false)));
        assert!(!channel_listed(&c("TextChannel", false, true, false)));
        assert!(channel_listed(&c("DirectMessage", true, true, true)));
        assert!(!channel_listed(&c("DirectMessage", true, true, false)));
        assert!(channel_listed(&c("Group", true, true, false)));
        assert!(channel_listed(&c("SavedMessages", true, true, false)));
        assert!(!channel_listed(&c("VoiceChannel", true, true, false)));
    }

    #[test]
    fn selected_id_cases() {
        let list = ["a", "b", "c"];
        assert_eq!(selected_id(&list, Some("b"), 0).as_deref(), Some("b"));
        assert_eq!(selected_id(&["x", "b"], Some("b"), 0).as_deref(), Some("b"));
        assert_eq!(selected_id(&["x"], Some("b"), 0).as_deref(), Some("x"));
        assert_eq!(selected_id(&list, Some("a"), 1).as_deref(), Some("b"));
        assert_eq!(selected_id(&list, Some("c"), 1).as_deref(), Some("c"));
        assert_eq!(selected_id(&list, Some("a"), -1).as_deref(), Some("a"));
        assert_eq!(selected_id(&list, None, -1).as_deref(), Some("c"));
        assert_eq!(selected_id::<&str>(&[], Some("a"), 1), None);
    }
}
