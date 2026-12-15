//! `components/keybinds/mention.ts`: Shift+click on a person, a role or a
//! channel writes a mention of it into the message box, at the cursor, with
//! a space after it. The open message boxes register where the text goes
//! ([`MentionTargets`]); with none open, the click does what it always did.
//!
//! The DOM parts (the document click listener, `closest(...)`, the
//! selection) are the app's; their decisions are here as plain functions.

/// Server ids are ULIDs: 26 characters of Crockford base 32
/// (`/^[0-9A-HJKMNP-TV-Z]{26}$/`).
pub fn is_ulid(id: &str) -> bool {
    id.len() == 26 && id.bytes().all(is_ulid_byte)
}

fn is_ulid_byte(b: u8) -> bool {
    b.is_ascii_digit() || (b.is_ascii_uppercase() && !matches!(b, b'I' | b'L' | b'O' | b'U'))
}

/// The ULID right at the start of `text` (26 Crockford characters), if any.
pub(crate) fn ulid_prefix(text: &str) -> Option<&str> {
    let head = text.get(..26)?;
    is_ulid(head).then_some(head)
}

/// `MentionKind`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MentionKind {
    User,
    Role,
    Channel,
}

/// `mentionText`: the text of a mention, as messages write it (with a
/// space after it); `None` for anything that is not an id.
pub fn mention_text(kind: MentionKind, id: &str) -> Option<String> {
    if !is_ulid(id) {
        return None;
    }
    let sigil = match kind {
        MentionKind::User => '@',
        MentionKind::Role => '%',
        MentionKind::Channel => '#',
    };
    Some(format!("<{sigil}{id}> "))
}

/// `MENTION_TOKEN`: a mention token on its own, as `mention_text` writes it
/// (`/^<[@%#][0-9A-HJKMNP-TV-Z]{26}> $/`).
pub fn is_mention_token(text: &str) -> bool {
    let Some(rest) = text.strip_prefix('<') else {
        return false;
    };
    let Some(rest) = rest.strip_prefix(['@', '%', '#']) else {
        return false;
    };
    ulid_prefix(rest).is_some() && &rest[26..] == "> "
}

/// `needsLeadingSpace`: whether the text that goes in front of a mention
/// needs a space first. `before` is the character just before the cursor
/// ("" at the start).
pub fn needs_leading_space(before: &str) -> bool {
    !before.is_empty() && !before.chars().all(char::is_whitespace)
}

/// A message box that takes mentions (`Target`, without its `insert`: the
/// app inserts the text into the box with this key).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionTarget {
    /// Its own key (the `data-composer` of its buttons).
    pub key: String,
    /// The channel it writes to.
    pub channel_id: String,
}

/// Handle of a registered target (the web's returned remover).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MentionTargetHandle(u64);

/// The open message boxes (`targets`) and the one focused last (`focusedKey`).
#[derive(Clone, Debug, Default)]
pub struct MentionTargets {
    targets: Vec<(MentionTargetHandle, MentionTarget)>,
    next: u64,
    focused_key: Option<String>,
}

impl MentionTargets {
    pub fn new() -> Self {
        Self::default()
    }

    /// `setMentionTarget`: where mentions go (a message box calls this when
    /// it opens). Give the handle to [`Self::remove`] when it closes.
    pub fn set_mention_target(&mut self, target: MentionTarget) -> MentionTargetHandle {
        self.next += 1;
        let handle = MentionTargetHandle(self.next);
        self.targets.push((handle, target));
        handle
    }

    /// The remover `setMentionTarget` returns.
    pub fn remove(&mut self, handle: MentionTargetHandle) {
        if let Some(at) = self.targets.iter().rposition(|(h, _)| *h == handle) {
            self.targets.remove(at);
        }
    }

    /// `noteMentionFocus`: a message box got the focus (its key).
    pub fn note_mention_focus(&mut self, key: Option<String>) {
        self.focused_key = key;
    }

    /// `canInsertMention`: whether a message box is open to take a mention.
    pub fn can_insert_mention(&self) -> bool {
        !self.targets.is_empty()
    }

    /// `mentionTarget` with this state: `active_composer` is
    /// `activeComposer()` (`crate::text::active_composer`), `shown_channel`
    /// the channel on screen ([`shown_channel`]).
    pub fn mention_target(
        &self,
        active_composer: Option<&str>,
        shown_channel: Option<&str>,
    ) -> Option<&MentionTarget> {
        let list: Vec<&MentionTarget> = self.targets.iter().map(|(_, t)| t).collect();
        let focused = active_composer.or(self.focused_key.as_deref());
        mention_target(&list, focused, shown_channel)
    }

    /// `insertMention`: the text to write and the box (by key) to write it
    /// into; `None` when there is no box or no valid id. The app inserts it
    /// and reports whether it went in (false when the box can't take it).
    pub fn insert_mention(
        &self,
        kind: MentionKind,
        id: &str,
        active_composer: Option<&str>,
        shown_channel: Option<&str>,
    ) -> Option<(String, &MentionTarget)> {
        let text = mention_text(kind, id)?;
        let target = self.mention_target(active_composer, shown_channel)?;
        Some((text, target))
    }
}

/// `mentionTarget`: the box a mention goes to: the one focused last, else
/// the one of the channel on screen, else the newest.
pub fn mention_target<'a>(
    list: &[&'a MentionTarget],
    focused: Option<&str>,
    channel: Option<&str>,
) -> Option<&'a MentionTarget> {
    list.iter()
        .find(|t| Some(t.key.as_str()) == focused)
        .or_else(|| list.iter().find(|t| Some(t.channel_id.as_str()) == channel))
        .or_else(|| list.last())
        .copied()
}

/// The channel id after the first `/channel/<ULID>` in a path
/// (`/\/channel\/([0-9A-HJKMNP-TV-Z]{26})/`).
pub(crate) fn channel_in_path(path: &str) -> Option<&str> {
    path.match_indices("/channel/")
        .find_map(|(at, m)| ulid_prefix(&path[at + m.len()..]))
}

/// `shownChannel`: the channel the page shows, from its address (path).
pub fn shown_channel(pathname: &str) -> Option<&str> {
    channel_in_path(pathname)
}

/// `ClickLike`
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClickLike {
    pub shift_key: bool,
    pub ctrl_key: bool,
    pub meta_key: bool,
    pub alt_key: bool,
    /// 0 = the main button.
    pub button: u8,
}

/// `isMentionClick`: whether a click is the "mention this" click: Shift and
/// the main button only.
pub fn is_mention_click(event: &ClickLike) -> bool {
    event.shift_key && !event.ctrl_key && !event.meta_key && !event.alt_key && event.button == 0
}

/// `channelFromHref`: a channel's id from a link to it (`.../channel/<id>`,
/// no message part).
pub fn channel_from_href(href: Option<&str>) -> Option<&str> {
    let href = href.unwrap_or("");
    href.match_indices("/channel/").find_map(|(at, m)| {
        let rest = &href[at + m.len()..];
        let id = ulid_prefix(rest)?;
        let tail = &rest[26..];
        let tail = tail.strip_prefix('/').unwrap_or(tail);
        let ends = tail.is_empty() || (tail.starts_with(['?', '#']) && !tail.contains('\n'));
        ends.then_some(id)
    })
}

/// The marks on the nearest element around the click that has any
/// (`data-mention-user` / `-role` / `-channel`), and the `href` of the
/// nearest link around it.
#[derive(Clone, Debug, Default)]
pub struct MentionMarks<'a> {
    pub user: Option<&'a str>,
    pub role: Option<&'a str>,
    pub channel: Option<&'a str>,
    pub link_href: Option<&'a str>,
}

/// `mentionAt`: what a Shift+click on this element mentions: a marked
/// person, role or channel, or a link to a channel.
pub fn mention_at(marks: &MentionMarks) -> Option<(MentionKind, String)> {
    fn present(v: Option<&str>) -> Option<&str> {
        v.filter(|s| !s.is_empty())
    }
    if let Some(user) = present(marks.user) {
        return Some((MentionKind::User, user.to_string()));
    }
    if let Some(role) = present(marks.role) {
        return Some((MentionKind::Role, role.to_string()));
    }
    if let Some(channel) = present(marks.channel) {
        return Some((MentionKind::Channel, channel.to_string()));
    }
    channel_from_href(marks.link_href).map(|id| (MentionKind::Channel, id.to_string()))
}

/// `extendsSelection`: whether a Shift+click extends a text selection the
/// person is making in a message (then nothing is mentioned).
/// - `selected_text`: the selection's text (`None` with no selection or a
///   collapsed one)
/// - `reaches_clicked_row`: the click is in a message row
///   (`[data-message-row]`) and the selection reaches into that row
pub fn extends_selection(selected_text: Option<&str>, reaches_clicked_row: bool) -> bool {
    match selected_text {
        Some(text) if !text.trim().is_empty() => reaches_clicked_row,
        _ => false,
    }
}

/// The whole decision of the document click listener
/// (`listenForMentionClicks`): what to mention, or `None` to let the click
/// do what it always does. On `Some`, the app inserts it with
/// [`MentionTargets::insert_mention`] and, if it went in, stops the click.
pub fn mention_click(
    event: &ClickLike,
    targets: &MentionTargets,
    selected_text: Option<&str>,
    reaches_clicked_row: bool,
    marks: &MentionMarks,
) -> Option<(MentionKind, String)> {
    if !is_mention_click(event) || !targets.can_insert_mention() {
        return None;
    }
    if extends_selection(selected_text, reaches_clicked_row) {
        return None;
    }
    mention_at(marks)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "01HZX8Y2K3M4N5P6Q7R8S9T0VW";

    #[test]
    fn mention_text_cases() {
        assert_eq!(
            mention_text(MentionKind::User, ID).unwrap(),
            format!("<@{ID}> ")
        );
        assert_eq!(
            mention_text(MentionKind::Role, ID).unwrap(),
            format!("<%{ID}> ")
        );
        assert_eq!(
            mention_text(MentionKind::Channel, ID).unwrap(),
            format!("<#{ID}> ")
        );
        assert_eq!(mention_text(MentionKind::User, "everyone"), None);
        assert_eq!(mention_text(MentionKind::User, &format!("{ID}>")), None);
        assert!(is_mention_token(
            &mention_text(MentionKind::User, ID).unwrap()
        ));
        assert!(!is_mention_token("hello "));
    }

    #[test]
    fn leading_space_only_after_a_word() {
        assert!(!needs_leading_space(""));
        assert!(!needs_leading_space(" "));
        assert!(!needs_leading_space("\n"));
        assert!(needs_leading_space("a"));
        assert!(needs_leading_space("ب"));
    }

    #[test]
    fn mention_click_is_shift_and_main_button() {
        let c = |shift, ctrl, meta, button| ClickLike {
            shift_key: shift,
            ctrl_key: ctrl,
            meta_key: meta,
            alt_key: false,
            button,
        };
        assert!(is_mention_click(&c(true, false, false, 0)));
        assert!(!is_mention_click(&c(false, false, false, 0)));
        assert!(!is_mention_click(&c(true, true, false, 0)));
        assert!(!is_mention_click(&c(true, false, true, 0)));
        assert!(!is_mention_click(&c(true, false, false, 1)));
    }

    fn target(key: &str, channel: &str) -> MentionTarget {
        MentionTarget {
            key: key.into(),
            channel_id: channel.into(),
        }
    }

    #[test]
    fn goes_to_the_newest_box_and_nowhere_once_closed() {
        let mut t = MentionTargets::new();
        let first = t.set_mention_target(target("a", "C1"));
        let second = t.set_mention_target(target("b", "C2"));
        let (text, to) = t.insert_mention(MentionKind::User, ID, None, None).unwrap();
        assert_eq!(
            (text.as_str(), to.key.as_str()),
            (format!("<@{ID}> ").as_str(), "b")
        );
        t.remove(second);
        let (text, to) = t.insert_mention(MentionKind::Role, ID, None, None).unwrap();
        assert_eq!(
            (text.as_str(), to.key.as_str()),
            (format!("<%{ID}> ").as_str(), "a")
        );
        t.remove(first);
        assert!(
            t.insert_mention(MentionKind::User, ID, None, None)
                .is_none()
        );
    }

    #[test]
    fn prefers_focused_then_shown_channel_then_newest() {
        let boxes = [
            target("thread", "T"),
            target("main", "C"),
            target("other", "O"),
        ];
        let list: Vec<&MentionTarget> = boxes.iter().collect();
        assert_eq!(
            mention_target(&list, Some("thread"), Some("C"))
                .unwrap()
                .key,
            "thread"
        );
        assert_eq!(mention_target(&list, None, Some("C")).unwrap().key, "main");
        assert_eq!(
            mention_target(&list, Some("gone"), Some("C")).unwrap().key,
            "main"
        );
        assert_eq!(mention_target(&list, None, None).unwrap().key, "other");
        assert!(mention_target(&[], Some("main"), Some("C")).is_none());
        // the focus noted last counts when no composer is active
        let mut t = MentionTargets::new();
        for b in &boxes {
            let _ = t.set_mention_target(b.clone());
        }
        t.note_mention_focus(Some("thread".into()));
        assert_eq!(t.mention_target(None, Some("C")).unwrap().key, "thread");
        assert_eq!(t.mention_target(Some("main"), None).unwrap().key, "main");
    }

    #[test]
    fn channel_from_href_cases() {
        assert_eq!(
            channel_from_href(Some(&format!("/server/{ID}/channel/{ID}"))),
            Some(ID)
        );
        assert_eq!(
            channel_from_href(Some(&format!("https://app.zrzur.com/channel/{ID}"))),
            Some(ID)
        );
        assert_eq!(
            channel_from_href(Some(&format!("/server/{ID}/channel/{ID}/{ID}"))),
            None
        );
        assert_eq!(channel_from_href(Some("/settings")), None);
        assert_eq!(channel_from_href(None), None);
        assert_eq!(
            channel_from_href(Some(&format!("/channel/{ID}/?x=1"))),
            Some(ID)
        );
    }

    // mentionSelection.dom.test.tsx "extendsSelection", the non-DOM checks
    #[test]
    fn extends_selection_cases() {
        assert!(!extends_selection(None, true));
        assert!(extends_selection(Some("hello @Omar there"), true));
        assert!(!extends_selection(Some("hello @Omar there"), false));
        assert!(!extends_selection(Some("   "), true));
    }

    #[test]
    fn mention_at_marks() {
        let m = MentionMarks {
            role: Some(ID),
            ..Default::default()
        };
        assert_eq!(mention_at(&m), Some((MentionKind::Role, ID.to_string())));
        let link = format!("/channel/{ID}");
        let m = MentionMarks {
            link_href: Some(&link),
            ..Default::default()
        };
        assert_eq!(mention_at(&m), Some((MentionKind::Channel, ID.to_string())));
        assert_eq!(mention_at(&MentionMarks::default()), None);
    }
}
