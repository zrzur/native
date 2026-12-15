//! `components/keybinds/keybindHandler.tsx`: the decision logic of the
//! keybind context. Screen parts bind an action while they are shown
//! ([`KeybindContext::bind`] / [`KeybindContext::unbind`], the web's
//! `createKeybind` and its cleanup); on a key press
//! [`KeybindContext::on_key_down`] says which one action fires, and the app
//! runs every callback bound to it.

use super::active::ActiveKeys;
use super::keybind_actions::{
    ACTION_PRIORITY, BoundCounts, ESCAPE_ACTIONS, KeybindAction, keybind_filter,
};
use super::keymap::KeyLike;
use super::shortcuts::KeyTarget;

/// `candidateActions`: the actions a key press can mean, before filtering.
/// One table lookup for the changeable shortcuts, plus the fixed Escape
/// actions and "start typing". `shortcut` is `shortcutFor(event)`, i.e.
/// [`ActiveKeys::shortcut_for`] with the press and its target.
pub fn candidate_actions(
    event: &KeyLike,
    shortcut: Option<super::keymap::ShortcutId>,
) -> Vec<KeybindAction> {
    let mut out = Vec::new();
    if let Some(action) = shortcut.and_then(KeybindAction::from_shortcut) {
        out.push(action);
    }
    if event.key == "Escape" {
        out.extend_from_slice(ESCAPE_ACTIONS);
    }
    // `key.length === 1` counts UTF-16 units, as the web does
    if event.key.encode_utf16().count() == 1 && event.key != " " {
        out.push(KeybindAction::ChatFocusComposition);
    }
    if out.len() > 1 {
        ACTION_PRIORITY
            .iter()
            .copied()
            .filter(|a| out.contains(a))
            .collect()
    } else {
        out
    }
}

/// `KeybindContext`: how many of each action are bound now.
#[derive(Clone, Debug, Default)]
pub struct KeybindContext {
    bound: BoundCounts,
}

impl KeybindContext {
    pub fn new() -> Self {
        Self::default()
    }

    /// `createKeybind`: a screen part binds `action` (call [`Self::unbind`]
    /// when it goes away).
    pub fn bind(&mut self, action: KeybindAction) {
        *self.bound.entry(action).or_insert(0) += 1;
    }

    /// The cleanup of `createKeybind`.
    pub fn unbind(&mut self, action: KeybindAction) {
        if let Some(n) = self.bound.get_mut(&action) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                self.bound.remove(&action);
            }
        }
    }

    /// How many bindings `action` has now.
    pub fn bound_count(&self, action: KeybindAction) -> u32 {
        self.bound.get(&action).copied().unwrap_or(0)
    }

    /// `currentlyBound`
    pub fn currently_bound(&self) -> &BoundCounts {
        &self.bound
    }

    /// `onKeyDown`: the action this key press fires, if any. A held key fires
    /// once; a character being composed (IME, or key code 229) is never a
    /// shortcut. The app runs every callback of the returned action.
    pub fn on_key_down(
        &self,
        event: &KeyLike,
        target: Option<&KeyTarget>,
        keys: &ActiveKeys,
    ) -> Option<KeybindAction> {
        if event.repeat || event.is_composing || event.key_code == 229 {
            return None;
        }
        let shortcut = keys.shortcut_for(event, target);
        candidate_actions(event, shortcut)
            .into_iter()
            .find(|&action| {
                self.bound_count(action) > 0
                    && keybind_filter(action, event, &self.bound, target, keys.platform())
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keybinds::keymap::{Combo, CustomCombos, Platform, ShortcutId};
    use crate::keybinds::keymap_compile::compile_keymap;

    fn keys() -> ActiveKeys {
        ActiveKeys::new(Platform::Windows)
    }

    // keybindHandler.dom.test.tsx, the non-DOM checks
    #[test]
    fn runs_the_bound_action_once_per_press() {
        let mut ctx = KeybindContext::new();
        ctx.bind(KeybindAction::NavigationChannelUp);
        let up = KeyLike::new("ArrowUp").key("ArrowUp").alt();
        assert_eq!(
            ctx.on_key_down(&up, None, &keys()),
            Some(KeybindAction::NavigationChannelUp)
        );
        assert_eq!(
            ctx.on_key_down(&up.clone().repeating(), None, &keys()),
            None
        );
    }

    #[test]
    fn leaves_alt_arrows_to_a_draft_of_several_lines() {
        let mut ctx = KeybindContext::new();
        ctx.bind(KeybindAction::NavigationChannelUp);
        ctx.bind(KeybindAction::NavigationUnreadDown);
        let up = KeyLike::new("ArrowUp").key("ArrowUp").alt();
        let down = KeyLike::new("ArrowDown").key("ArrowDown").alt().shift();
        let one = KeyTarget::message_editor(1);
        assert_eq!(
            ctx.on_key_down(&up, Some(&one), &keys()),
            Some(KeybindAction::NavigationChannelUp)
        );
        let two = KeyTarget::message_editor(2);
        assert_eq!(ctx.on_key_down(&up, Some(&two), &keys()), None);
        assert_eq!(ctx.on_key_down(&down, Some(&two), &keys()), None);
    }

    #[test]
    fn follows_the_persons_own_keys() {
        let mut ctx = KeybindContext::new();
        ctx.bind(KeybindAction::NavigationChannelUp);
        let mut k = keys();
        let custom: CustomCombos = [(
            ShortcutId::NavigationChannelUp,
            Combo::new("KeyU").with_mod().with_shift(),
        )]
        .into();
        k.bind_keymap(Some(compile_keymap(&custom, Platform::Windows)));
        assert_eq!(
            ctx.on_key_down(&KeyLike::new("ArrowUp").key("ArrowUp").alt(), None, &k),
            None
        );
        assert_eq!(
            ctx.on_key_down(&KeyLike::new("KeyU").key("U").ctrl().shift(), None, &k),
            Some(KeybindAction::NavigationChannelUp)
        );
    }

    #[test]
    fn gives_escape_to_the_most_important_open_thing() {
        let mut ctx = KeybindContext::new();
        ctx.bind(KeybindAction::ChatJumpEnd);
        ctx.bind(KeybindAction::CloseModal);
        assert_eq!(
            ctx.on_key_down(&KeyLike::new("Escape").key("Escape"), None, &keys()),
            Some(KeybindAction::CloseModal)
        );
    }

    #[test]
    fn stops_once_unbound() {
        let mut ctx = KeybindContext::new();
        ctx.bind(KeybindAction::NavigationChannelUp);
        ctx.unbind(KeybindAction::NavigationChannelUp);
        assert_eq!(
            ctx.on_key_down(&KeyLike::new("ArrowUp").key("ArrowUp").alt(), None, &keys()),
            None
        );
    }

    #[test]
    fn starts_typing_on_a_letter_not_with_ctrl() {
        let mut ctx = KeybindContext::new();
        ctx.bind(KeybindAction::ChatFocusComposition);
        let f = Some(KeybindAction::ChatFocusComposition);
        assert_eq!(
            ctx.on_key_down(&KeyLike::new("KeyH").key("h"), None, &keys()),
            f
        );
        assert_eq!(
            ctx.on_key_down(&KeyLike::new("KeyH").key("h").ctrl(), None, &keys()),
            None
        );
        // paste still lands in the message box
        assert_eq!(
            ctx.on_key_down(&KeyLike::new("KeyV").key("v").ctrl(), None, &keys()),
            f
        );
        // typing in the message box stays there
        assert_eq!(
            ctx.on_key_down(
                &KeyLike::new("KeyH").key("h"),
                Some(&KeyTarget::message_editor(1)),
                &keys()
            ),
            None
        );
    }

    #[test]
    fn candidate_actions_in_priority_order() {
        let k = keys();
        let esc = KeyLike::new("Escape").key("Escape").shift();
        let list = candidate_actions(&esc, k.shortcut_for(&esc, None));
        assert_eq!(
            &list[..2],
            &[KeybindAction::CloseFloating, KeybindAction::CloseModal]
        );
        assert!(list.contains(&KeybindAction::ChatMarkServerAsRead));
        let q = KeyLike::new("KeyQ").key("q").ctrl();
        assert_eq!(
            candidate_actions(&q, k.shortcut_for(&q, None)),
            vec![KeybindAction::ChatFocusComposition]
        );
    }
}
