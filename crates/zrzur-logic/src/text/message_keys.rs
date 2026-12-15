//! Port of `components/app/interface/channels/text/messageKeys.ts`: keys on
//! the message with keyboard focus.
//!
//! ```text
//!   R             reply
//!   E             edit (your own)
//!   Delete        delete (your own; asks first); on a Mac also Backspace
//!   Shift+Delete  delete without asking
//!   P             pin or unpin (where you may; asks first)
//!   Ctrl+C        copy the text (Command+C on a Mac), when nothing is selected
//! ```
//!
//! Keys are matched by their place on the keyboard (`event.code`). The DOM
//! parts (`targetMessageRow`, focus moving, `scrollBy`) become pure
//! functions over what the view knows.

use super::editable::editable_by_me;
use super::thread_access::{ThreadChannel, can_send, thread_is_read_only};

/// `MessageKeyAction`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MessageKeyAction {
    Reply,
    Edit,
    Delete,
    DeleteNow,
    Pin,
    Copy,
}

impl MessageKeyAction {
    pub const ALL: [MessageKeyAction; 6] = [
        MessageKeyAction::Reply,
        MessageKeyAction::Edit,
        MessageKeyAction::Delete,
        MessageKeyAction::DeleteNow,
        MessageKeyAction::Pin,
        MessageKeyAction::Copy,
    ];

    /// The web's id ("reply", "delete_now", ...).
    pub fn id(self) -> &'static str {
        match self {
            Self::Reply => "reply",
            Self::Edit => "edit",
            Self::Delete => "delete",
            Self::DeleteNow => "delete_now",
            Self::Pin => "pin",
            Self::Copy => "copy",
        }
    }

    /// `MESSAGE_KEYS`: the fixed keys, for the shortcuts screen.
    pub fn keys(self) -> &'static [&'static str] {
        match self {
            Self::Reply => &["R"],
            Self::Edit => &["E"],
            Self::Delete => &["Delete"],
            Self::DeleteNow => &["Shift", "Delete"],
            Self::Pin => &["P"],
            Self::Copy => &["Mod", "C"],
        }
    }
}

/// `KeyLike`: a key press. `code` is the DOM `KeyboardEvent.code`
/// ("KeyR", "Delete", "Backspace", "ArrowUp", "PageDown"...).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyLike<'a> {
    pub code: &'a str,
    pub ctrl: bool,
    pub meta: bool,
    pub shift: bool,
    pub alt: bool,
    /// a character is being composed (IME); also the web's keyCode 229
    pub composing: bool,
}

/// `messageKeyAction`: what this key press does to a message, if anything.
pub fn message_key_action(event: &KeyLike<'_>, mac: bool) -> Option<MessageKeyAction> {
    if event.composing {
        return None;
    }
    let modifier = if mac { event.meta } else { event.ctrl };
    let other = if mac { event.ctrl } else { event.meta };
    if event.alt || other {
        return None;
    }
    if modifier {
        return (event.code == "KeyC" && !event.shift).then_some(MessageKeyAction::Copy);
    }
    if event.code == "Delete" || (mac && event.code == "Backspace") {
        return Some(if event.shift {
            MessageKeyAction::DeleteNow
        } else {
            MessageKeyAction::Delete
        });
    }
    if event.shift {
        return None;
    }
    match event.code {
        "KeyR" => Some(MessageKeyAction::Reply),
        "KeyE" => Some(MessageKeyAction::Edit),
        "KeyP" => Some(MessageKeyAction::Pin),
        _ => None,
    }
}

/// `MessageAbilities`: what a person may do to a message with the keys.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MessageAbilities {
    pub reply: bool,
    pub edit: bool,
    pub remove: bool,
    pub pin: bool,
    pub copy: bool,
}

/// The parts of a message [`message_abilities`] reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MessageFacts {
    pub author_self: bool,
    pub author_official: bool,
    pub forwarded: bool,
    pub poll: bool,
    /// `!!message.content`
    pub has_content: bool,
}

/// The parts of the message's channel [`message_abilities`] reads.
pub struct KeyChannel<'a> {
    pub thread: ThreadChannel<'a>,
    /// `channel.type === "DirectMessage"`
    pub is_dm: bool,
}

/// `messageAbilities`: the keys a message takes for this person (the same
/// rules as its menu). `channel: None` when the channel is not known.
pub fn message_abilities(
    message: &MessageFacts,
    channel: Option<&KeyChannel<'_>>,
) -> MessageAbilities {
    let official = message.author_official;
    let writable = !official
        && channel.is_some_and(|c| can_send(&c.thread) && !thread_is_read_only(&c.thread));
    MessageAbilities {
        reply: writable,
        edit: writable && editable_by_me(message.author_self, message.forwarded, message.poll),
        remove: !official && message.author_self,
        pin: !official
            && channel.is_some_and(|c| c.is_dm || (c.thread.have_permission)(&["ManageMessages"])),
        copy: message.has_content,
    }
}

/// `messageAriaKeys`: the keys a message row takes, for screen readers.
pub fn message_aria_keys(mac: bool, can: &MessageAbilities) -> String {
    let copy = format!("{}+C", if mac { "Meta" } else { "Control" });
    let parts: [Option<&str>; 6] = [
        can.reply.then_some("R"),
        can.edit.then_some("E"),
        can.pin.then_some("P"),
        can.remove.then_some("Delete Shift+Delete"),
        (can.remove && mac).then_some("Backspace Shift+Backspace"),
        can.copy.then_some(copy.as_str()),
    ];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" ")
}

/// What the view knows when a key comes, for [`handle_message_key`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyContext {
    /// the key was handled already (`event.defaultPrevented`)
    pub default_prevented: bool,
    /// the focus is in a text field (`isTypingTarget`)
    pub typing: bool,
    /// a window is open over the app (then keys go to it)
    pub blocked: bool,
    /// text is selected (copy is then the system's)
    pub selection: bool,
}

/// `handleMessageKey`: the action to run for the message the keyboard is
/// on (`None`: the key is not for it; the page's own use goes on).
/// `message`: the keyboard-focused message row's message and what this
/// person may do to it (`None`: no row, or the message is not loaded).
pub fn handle_message_key(
    event: &KeyLike<'_>,
    mac: bool,
    ctx: &KeyContext,
    message: Option<(&MessageFacts, &MessageAbilities)>,
) -> Option<MessageKeyAction> {
    if ctx.default_prevented || ctx.typing {
        return None;
    }
    let action = message_key_action(event, mac)?;
    if ctx.blocked {
        return None;
    }
    let (facts, can) = message?;
    if facts.author_official {
        return None;
    }
    let ok = match action {
        MessageKeyAction::Reply => can.reply,
        MessageKeyAction::Edit => can.edit,
        MessageKeyAction::Delete | MessageKeyAction::DeleteNow => can.remove,
        MessageKeyAction::Pin => can.pin,
        MessageKeyAction::Copy => !ctx.selection && can.copy,
    };
    ok.then_some(action)
}

/// Up or Down for [`move_message_focus`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrow {
    Up,
    Down,
}

/// `moveMessageFocus`: the row to focus (index into the list's rows), or
/// `None` when focus does not move. `from_row`: the focused row's index
/// (`None`: the list itself has focus); `last_in_view`: the newest row in
/// view. Only plain Up/Down, from the list or a row (not a button in it).
pub fn move_message_focus(
    arrow: Arrow,
    modifiers: bool,
    rows: usize,
    from_row: Option<usize>,
    last_in_view: Option<usize>,
) -> Option<usize> {
    if modifiers || rows == 0 {
        return None;
    }
    match from_row {
        None => Some(last_in_view.unwrap_or(rows - 1)),
        Some(at) => match arrow {
            Arrow::Up => at.checked_sub(1),
            Arrow::Down => (at + 1 < rows).then_some(at + 1),
        },
    }
}

/// `lastInView`: the newest row that overlaps the list's box. `rows` are
/// `(top, bottom)` in the same coordinates as `view_top`/`view_bottom`.
pub fn last_in_view(rows: &[(f32, f32)], view_top: f32, view_bottom: f32) -> Option<usize> {
    rows.iter()
        .rposition(|(top, bottom)| *top < view_bottom && *bottom > view_top)
}

/// `pageMessages`: how far Page Up / Page Down scroll the conversation from
/// the message box (negative: up), or `None` when the key is not for it.
/// `in_list`: the list has focus (it scrolls itself); `own_scroll`: the
/// message box has more text than it shows (it pages through its own);
/// `outside_box`: the focus is somewhere else than the box or the page.
pub fn page_messages(
    code: &str,
    modifiers: bool,
    in_list: bool,
    outside_box: bool,
    own_scroll: bool,
    viewport_height: f32,
) -> Option<f32> {
    if code != "PageUp" && code != "PageDown" {
        return None;
    }
    if modifiers || in_list || outside_box || own_scroll {
        return None;
    }
    let by = f32::max(40.0, viewport_height * 0.85);
    Some(if code == "PageUp" { -by } else { by })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: MessageAbilities = MessageAbilities {
        reply: true,
        edit: true,
        remove: true,
        pin: true,
        copy: true,
    };
    const NONE: MessageAbilities = MessageAbilities {
        reply: false,
        edit: false,
        remove: false,
        pin: false,
        copy: false,
    };

    fn key(code: &str) -> KeyLike<'_> {
        KeyLike {
            code,
            ..Default::default()
        }
    }

    #[test]
    fn single_keys_by_place() {
        use MessageKeyAction::*;
        assert_eq!(message_key_action(&key("KeyR"), false), Some(Reply));
        assert_eq!(message_key_action(&key("KeyE"), false), Some(Edit));
        assert_eq!(message_key_action(&key("KeyP"), false), Some(Pin));
        assert_eq!(message_key_action(&key("Delete"), false), Some(Delete));
        assert_eq!(
            message_key_action(
                &KeyLike {
                    shift: true,
                    ..key("Delete")
                },
                false
            ),
            Some(DeleteNow)
        );
    }

    #[test]
    fn copy_with_mod_c() {
        use MessageKeyAction::*;
        assert_eq!(
            message_key_action(
                &KeyLike {
                    ctrl: true,
                    ..key("KeyC")
                },
                false
            ),
            Some(Copy)
        );
        assert_eq!(
            message_key_action(
                &KeyLike {
                    meta: true,
                    ..key("KeyC")
                },
                true
            ),
            Some(Copy)
        );
        assert_eq!(
            message_key_action(
                &KeyLike {
                    ctrl: true,
                    ..key("KeyC")
                },
                true
            ),
            None
        );
        assert_eq!(
            message_key_action(
                &KeyLike {
                    ctrl: true,
                    shift: true,
                    ..key("KeyC")
                },
                false
            ),
            None
        );
    }

    #[test]
    fn other_modifiers_left_alone() {
        assert_eq!(
            message_key_action(
                &KeyLike {
                    ctrl: true,
                    ..key("KeyR")
                },
                false
            ),
            None
        );
        assert_eq!(
            message_key_action(
                &KeyLike {
                    shift: true,
                    ..key("KeyR")
                },
                false
            ),
            None
        );
        assert_eq!(
            message_key_action(
                &KeyLike {
                    alt: true,
                    ..key("KeyR")
                },
                false
            ),
            None
        );
        assert_eq!(
            message_key_action(
                &KeyLike {
                    meta: true,
                    ..key("KeyR")
                },
                false
            ),
            None
        );
        assert_eq!(
            message_key_action(
                &KeyLike {
                    ctrl: true,
                    ..key("Delete")
                },
                false
            ),
            None
        );
        assert_eq!(message_key_action(&key("KeyQ"), false), None);
    }

    #[test]
    fn never_while_composing() {
        assert_eq!(
            message_key_action(
                &KeyLike {
                    composing: true,
                    ..key("KeyR")
                },
                false
            ),
            None
        );
        assert_eq!(
            message_key_action(
                &KeyLike {
                    composing: true,
                    ..key("Enter")
                },
                false
            ),
            None
        );
    }

    #[test]
    fn backspace_on_mac_only() {
        use MessageKeyAction::*;
        assert_eq!(message_key_action(&key("Backspace"), true), Some(Delete));
        assert_eq!(
            message_key_action(
                &KeyLike {
                    shift: true,
                    ..key("Backspace")
                },
                true
            ),
            Some(DeleteNow)
        );
        assert_eq!(message_key_action(&key("Backspace"), false), None);
    }

    #[test]
    fn aria_keys() {
        assert_eq!(
            message_aria_keys(false, &ALL),
            "R E P Delete Shift+Delete Control+C"
        );
        assert!(message_aria_keys(true, &ALL).contains("Backspace Shift+Backspace"));
        assert!(message_aria_keys(true, &ALL).contains("Meta+C"));
        assert_eq!(
            message_aria_keys(false, &MessageAbilities { copy: true, ..NONE }),
            "Control+C"
        );
        assert_eq!(message_aria_keys(false, &NONE), "");
    }

    #[test]
    fn abilities_follow_the_menu_rules() {
        let held = ["SendMessage"];
        let has = |w: &[&str]| w.iter().all(|x| held.contains(x));
        let channel = KeyChannel {
            thread: ThreadChannel {
                is_forum: false,
                is_thread: false,
                parent_is_forum: None,
                threads_disabled: false,
                forums_disabled: false,
                have_permission: &has,
            },
            is_dm: false,
        };
        let mine = MessageFacts {
            author_self: true,
            has_content: true,
            ..Default::default()
        };
        let can = message_abilities(&mine, Some(&channel));
        assert_eq!(
            can,
            MessageAbilities {
                reply: true,
                edit: true,
                remove: true,
                pin: false,
                copy: true
            }
        );
        let official = MessageFacts {
            author_official: true,
            ..mine
        };
        assert_eq!(
            message_abilities(&official, Some(&channel)),
            MessageAbilities { copy: true, ..NONE }
        );
        let dm = KeyChannel {
            is_dm: true,
            ..channel
        };
        assert!(message_abilities(&mine, Some(&dm)).pin);
        assert_eq!(
            message_abilities(&mine, None),
            MessageAbilities {
                remove: true,
                copy: true,
                ..NONE
            }
        );
    }

    #[test]
    fn handle_runs_only_what_is_allowed() {
        let facts = MessageFacts {
            author_self: true,
            has_content: true,
            ..Default::default()
        };
        let ctx = KeyContext::default();
        assert_eq!(
            handle_message_key(&key("KeyR"), false, &ctx, Some((&facts, &ALL))),
            Some(MessageKeyAction::Reply)
        );
        assert_eq!(
            handle_message_key(&key("KeyR"), false, &ctx, Some((&facts, &NONE))),
            None
        );
        assert_eq!(
            handle_message_key(
                &key("KeyR"),
                false,
                &KeyContext {
                    typing: true,
                    ..ctx
                },
                Some((&facts, &ALL))
            ),
            None
        );
        assert_eq!(
            handle_message_key(
                &key("KeyR"),
                false,
                &KeyContext {
                    blocked: true,
                    ..ctx
                },
                Some((&facts, &ALL))
            ),
            None
        );
        assert_eq!(handle_message_key(&key("KeyR"), false, &ctx, None), None);
        let copy = KeyLike {
            ctrl: true,
            ..key("KeyC")
        };
        assert_eq!(
            handle_message_key(
                &copy,
                false,
                &KeyContext {
                    selection: true,
                    ..ctx
                },
                Some((&facts, &ALL))
            ),
            None
        );
        let official = MessageFacts {
            author_official: true,
            ..facts
        };
        assert_eq!(
            handle_message_key(&key("KeyR"), false, &ctx, Some((&official, &ALL))),
            None
        );
    }

    #[test]
    fn focus_moves_between_rows() {
        assert_eq!(
            move_message_focus(Arrow::Up, false, 5, None, Some(3)),
            Some(3)
        );
        assert_eq!(move_message_focus(Arrow::Up, false, 5, None, None), Some(4));
        assert_eq!(
            move_message_focus(Arrow::Up, false, 5, Some(2), None),
            Some(1)
        );
        assert_eq!(move_message_focus(Arrow::Up, false, 5, Some(0), None), None);
        assert_eq!(
            move_message_focus(Arrow::Down, false, 5, Some(4), None),
            None
        );
        assert_eq!(
            move_message_focus(Arrow::Down, true, 5, Some(1), None),
            None
        );
        assert_eq!(move_message_focus(Arrow::Down, false, 0, None, None), None);
        assert_eq!(
            last_in_view(&[(0., 10.), (10., 20.), (20., 30.)], 5., 15.),
            Some(1)
        );
        assert_eq!(last_in_view(&[(0., 10.)], 20., 30.), None);
    }

    #[test]
    fn page_keys_from_the_box() {
        assert_eq!(
            page_messages("PageDown", false, false, false, false, 400.),
            Some(340.)
        );
        assert_eq!(
            page_messages("PageUp", false, false, false, false, 20.),
            Some(-40.)
        );
        assert_eq!(
            page_messages("PageUp", true, false, false, false, 400.),
            None
        );
        assert_eq!(
            page_messages("PageUp", false, true, false, false, 400.),
            None
        );
        assert_eq!(
            page_messages("PageUp", false, false, false, true, 400.),
            None
        );
        assert_eq!(
            page_messages("KeyA", false, false, false, false, 400.),
            None
        );
    }
}
