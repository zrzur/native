//! `components/keybinds/keybindActions.ts`: the actions of the keybind
//! context (the screen parts that bind a key while they are shown), their
//! priority, and the filter with special rules.

use std::collections::BTreeMap;

use super::keymap::{KeyLike, Platform, ShortcutId};
use super::shortcuts::{KeyTarget, TargetKind};

macro_rules! keybind_actions {
    ($($(#[$doc:meta])* $variant:ident => $id:literal,)*) => {
        /// `KeybindAction`
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum KeybindAction {
            $($(#[$doc])* $variant,)*
        }

        impl KeybindAction {
            /// Every action, in the web enum's order.
            pub const ALL: &'static [KeybindAction] = &[$(KeybindAction::$variant,)*];

            /// The web id (`"navigation_channel_up"`, ...).
            pub fn as_str(self) -> &'static str {
                match self {
                    $(KeybindAction::$variant => $id,)*
                }
            }

            /// The action with this web id.
            #[allow(clippy::should_implement_trait)]
            pub fn from_str(id: &str) -> Option<Self> {
                match id {
                    $($id => Some(KeybindAction::$variant),)*
                    _ => None,
                }
            }
        }
    };
}

keybind_actions! {
    /// Navigate to channel above current channel
    NavigationChannelUp => "navigation_channel_up",
    /// Navigate to channel below current channel
    NavigationChannelDown => "navigation_channel_down",
    /// Navigate to server above current server
    NavigationServerUp => "navigation_server_up",
    /// Navigate to server below current server
    NavigationServerDown => "navigation_server_down",
    /// Navigate to the nearest unread channel above the current one
    NavigationUnreadUp => "navigation_unread_up",
    /// Navigate to the nearest unread channel below the current one
    NavigationUnreadDown => "navigation_unread_down",
    /// Mark channel as read, jump to the end of conversation, and focus composition
    ChatJumpEnd => "chat_jump_end",
    /// Mark server as read
    ChatMarkServerAsRead => "chat_mark_server_as_read",
    /// Focus the message composition
    ChatFocusComposition => "chat_focus_composition",
    /// Remove attachment or reply from message composition
    ChatRemoveCompositionElement => "chat_remove_composition_element",
    /// Cancel editing the current message
    ChatCancelEditing => "chat_cancel_editing",
    /// Close the currently active modal
    CloseModal => "close_modal",
    /// Close the currently floating element
    CloseFloating => "close_floating",
    /// Close the open and ephemeral sidebar
    CloseSidebar => "close_sidebar",
    /// Leave message selection mode
    CancelMessageSelection => "cancel_message_selection",
}

impl KeybindAction {
    /// The changeable shortcut with the same id (`CONTEXT_ACTIONS`), if any.
    pub fn shortcut(self) -> Option<ShortcutId> {
        ShortcutId::from_str(self.as_str())
    }

    /// The context action a shortcut id is, if it is one.
    pub fn from_shortcut(id: ShortcutId) -> Option<Self> {
        Self::from_str(id.as_str())
    }
}

/// `ACTION_PRIORITY`: priority of actions relative to each other.
pub const ACTION_PRIORITY: &[KeybindAction] = &[
    // 'Escape' bindings
    KeybindAction::CloseFloating,
    KeybindAction::CloseModal,
    KeybindAction::CancelMessageSelection,
    KeybindAction::CloseSidebar,
    KeybindAction::ChatCancelEditing,
    KeybindAction::ChatRemoveCompositionElement,
    KeybindAction::ChatMarkServerAsRead,
    KeybindAction::ChatJumpEnd,
    // Navigation conflicts
    KeybindAction::NavigationServerUp,
    KeybindAction::NavigationServerDown,
    KeybindAction::NavigationChannelUp,
    KeybindAction::NavigationChannelDown,
    KeybindAction::NavigationUnreadUp,
    KeybindAction::NavigationUnreadDown,
    // ... all others
    KeybindAction::ChatFocusComposition,
];

/// `ESCAPE_ACTIONS`: actions on a plain Escape press (fixed, not
/// changeable), in priority order: the start of `ACTION_PRIORITY` without
/// "mark the server as read".
pub const ESCAPE_ACTIONS: &[KeybindAction] = &[
    KeybindAction::CloseFloating,
    KeybindAction::CloseModal,
    KeybindAction::CancelMessageSelection,
    KeybindAction::CloseSidebar,
    KeybindAction::ChatCancelEditing,
    KeybindAction::ChatRemoveCompositionElement,
    KeybindAction::ChatJumpEnd,
];

/// `LINE_KEYS`: shortcuts on keys the message editor also uses for its lines.
pub fn is_line_key(action: KeybindAction) -> bool {
    matches!(
        action,
        KeybindAction::NavigationChannelUp
            | KeybindAction::NavigationChannelDown
            | KeybindAction::NavigationUnreadUp
            | KeybindAction::NavigationUnreadDown
    )
}

/// `currentlyBound`: how many of each action are bound now.
pub type BoundCounts = BTreeMap<KeybindAction, u32>;

fn bound(counts: &BoundCounts, action: KeybindAction) -> bool {
    counts.get(&action).copied().unwrap_or(0) > 0
}

/// `keybindFilter`: filter keybinds with special logic. `device` is the
/// device's system (`deviceMac()`).
pub fn keybind_filter(
    keybind: KeybindAction,
    event: &KeyLike,
    currently_bound: &BoundCounts,
    target: Option<&KeyTarget>,
    device: Platform,
) -> bool {
    // Alt+arrows (and with Shift) move and copy lines in a draft of several
    // lines: there they belong to the editor, and the channel stays
    if is_line_key(keybind) && target.map(|t| t.editor_lines).unwrap_or(0) > 1 {
        return false;
    }
    // on a Mac, Option+arrows move by word and paragraph in a text field
    if is_line_key(keybind)
        && device == Platform::Mac
        && target.is_some_and(KeyTarget::is_input_or_textarea)
    {
        return false;
    }

    if keybind == KeybindAction::ChatFocusComposition {
        // don't allow focusing if modal/floating is open or if we're editing a message
        if bound(currently_bound, KeybindAction::CloseFloating)
            || bound(currently_bound, KeybindAction::CloseModal)
            || bound(currently_bound, KeybindAction::ChatCancelEditing)
        {
            return false;
        }

        // don't allow focusing if another input element is being typed into
        // (the message box itself and any other editable text included)
        if let Some(t) = target
            && (t.is_input_or_textarea() || t.kind == TargetKind::TextField || t.editable)
        {
            return false;
        }

        // don't allow focusing if modifier key is pressed... except for paste
        if (event.ctrl_key || event.meta_key) && !(event.key == "v" || event.key == "a") {
            return false;
        }
    }

    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip() {
        assert_eq!(KeybindAction::ALL.len(), 15);
        for &a in KeybindAction::ALL {
            assert_eq!(KeybindAction::from_str(a.as_str()), Some(a));
        }
        assert_eq!(
            KeybindAction::NavigationServerUp.shortcut(),
            Some(ShortcutId::NavigationServerUp)
        );
        assert_eq!(KeybindAction::CloseModal.shortcut(), None);
    }

    #[test]
    fn escape_actions_follow_the_priority() {
        let expected: Vec<_> = ACTION_PRIORITY[..8]
            .iter()
            .copied()
            .filter(|a| *a != KeybindAction::ChatMarkServerAsRead)
            .collect();
        assert_eq!(ESCAPE_ACTIONS, expected.as_slice());
        assert_eq!(ACTION_PRIORITY.len(), KeybindAction::ALL.len());
    }

    #[test]
    fn focus_composition_filter() {
        let none = BoundCounts::new();
        let a = KeybindAction::ChatFocusComposition;
        assert!(keybind_filter(
            a,
            &KeyLike::new("KeyH").key("h"),
            &none,
            None,
            Platform::Windows
        ));
        assert!(!keybind_filter(
            a,
            &KeyLike::new("KeyH").key("h").ctrl(),
            &none,
            None,
            Platform::Windows
        ));
        assert!(keybind_filter(
            a,
            &KeyLike::new("KeyV").key("v").ctrl(),
            &none,
            None,
            Platform::Windows
        ));
        let field = KeyTarget::text_input();
        assert!(!keybind_filter(
            a,
            &KeyLike::new("KeyH").key("h"),
            &none,
            Some(&field),
            Platform::Windows
        ));
        let modal: BoundCounts = [(KeybindAction::CloseModal, 1)].into();
        assert!(!keybind_filter(
            a,
            &KeyLike::new("KeyH").key("h"),
            &modal,
            None,
            Platform::Windows
        ));
    }

    #[test]
    fn option_arrows_stay_in_a_mac_text_field() {
        let none = BoundCounts::new();
        let up = KeyLike::new("ArrowUp").alt();
        let field = KeyTarget::text_input();
        assert!(!keybind_filter(
            KeybindAction::NavigationChannelUp,
            &up,
            &none,
            Some(&field),
            Platform::Mac
        ));
        assert!(keybind_filter(
            KeybindAction::NavigationChannelUp,
            &up,
            &none,
            Some(&field),
            Platform::Windows
        ));
        assert!(keybind_filter(
            KeybindAction::NavigationServerUp,
            &up,
            &none,
            Some(&field),
            Platform::Mac
        ));
    }
}
