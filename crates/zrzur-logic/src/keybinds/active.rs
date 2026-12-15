//! `components/keybinds/active.ts`: the keymap in use now. On the web this is
//! module state (signals); here it is [`ActiveKeys`], owned by the app, plus
//! the free functions the web exports.

use std::sync::OnceLock;

use super::keymap::{KeyLike, Keymap, Platform, ShortcutId, default_table, match_shortcut};
use super::shortcuts::{KeyTarget, detect_platform, is_typing_target};

/// `defaultKeymap`: the default table for this system, built once.
pub fn default_keymap(sys: impl Into<Platform>) -> &'static Keymap {
    static TABLES: [OnceLock<Keymap>; 3] = [OnceLock::new(), OnceLock::new(), OnceLock::new()];
    let sys = sys.into();
    let slot = match sys {
        Platform::Mac => 0,
        Platform::Windows => 1,
        Platform::Linux => 2,
    };
    TABLES[slot].get_or_init(|| default_table(sys))
}

/// `devicePlatform`: this device's system.
pub fn device_platform() -> Platform {
    detect_platform()
}

/// `deviceMac`: whether this device uses Command.
pub fn device_mac() -> bool {
    device_platform() == Platform::Mac
}

/// `shortcutFor`: which app shortcut this key press is, with the person's
/// own keys. `paused` is [`ActiveKeys::shortcuts_paused`]. In a text field
/// only combinations with Ctrl, Cmd or Alt act; the key itself goes to the
/// text (and nothing is prevented).
pub fn shortcut_for(
    map: &Keymap,
    event: &KeyLike,
    sys: Platform,
    target: Option<&KeyTarget>,
    paused: bool,
) -> Option<ShortcutId> {
    if paused {
        return None;
    }
    let id = match_shortcut(map, event, sys)?;
    if target.is_some() && is_typing_target(target) {
        let c = map.combo(id);
        if !c.r#mod && !c.ctrl && !c.alt {
            return None;
        }
    }
    Some(id)
}

/// A pause started by [`ActiveKeys::pause_shortcuts`]; give it back to
/// [`ActiveKeys::end_pause`] (once, as the web's returned function).
#[derive(Debug)]
#[must_use]
pub struct ShortcutPause(());

/// The app's state of `active.ts`: the bound table (`bindKeymap`, `None` =
/// the defaults), the device's system and the recording counter.
#[derive(Clone, Debug)]
pub struct ActiveKeys {
    platform: Platform,
    keymap: Option<Keymap>,
    recording: u32,
}

impl Default for ActiveKeys {
    fn default() -> Self {
        Self::new(device_platform())
    }
}

impl ActiveKeys {
    pub fn new(platform: Platform) -> Self {
        Self {
            platform,
            keymap: None,
            recording: 0,
        }
    }

    pub fn platform(&self) -> Platform {
        self.platform
    }

    /// `bindKeymap`: use this table from now on (the keybinds store compiles
    /// it with `compile_keymap_value`); `None` goes back to the defaults.
    pub fn bind_keymap(&mut self, keymap: Option<Keymap>) {
        self.keymap = keymap;
    }

    /// `activeKeymap`: the table for this device's system.
    pub fn active_keymap(&self) -> &Keymap {
        self.keymap
            .as_ref()
            .unwrap_or_else(|| default_keymap(self.platform))
    }

    /// `pauseShortcuts`: while a new combination is being recorded, no
    /// shortcut runs.
    pub fn pause_shortcuts(&mut self) -> ShortcutPause {
        self.recording += 1;
        ShortcutPause(())
    }

    /// Ends a pause (the function `pauseShortcuts` returns).
    pub fn end_pause(&mut self, pause: ShortcutPause) {
        let ShortcutPause(()) = pause;
        self.recording = self.recording.saturating_sub(1);
    }

    /// `shortcutsPaused`
    pub fn shortcuts_paused(&self) -> bool {
        self.recording > 0
    }

    /// `shortcutFor` with this state.
    pub fn shortcut_for(&self, event: &KeyLike, target: Option<&KeyTarget>) -> Option<ShortcutId> {
        shortcut_for(
            self.active_keymap(),
            event,
            self.platform,
            target,
            self.shortcuts_paused(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keybinds::keymap::{Combo, CustomCombos};
    use crate::keybinds::keymap_compile::compile_keymap;

    // shortcuts.test.ts "app shortcuts and text fields (review B2)"
    #[test]
    fn a_shortcut_without_ctrl_or_alt_leaves_a_text_field_alone() {
        let mut keys = ActiveKeys::new(Platform::Windows);
        let custom: CustomCombos = [(ShortcutId::ToggleStreamer, Combo::new("F8"))].into();
        keys.bind_keymap(Some(compile_keymap(&custom, Platform::Windows)));
        let field = KeyTarget::text_input();
        let button = KeyTarget::element();
        let f8 = KeyLike::new("F8").key("F8");
        assert_eq!(keys.shortcut_for(&f8, Some(&field)), None);
        assert_eq!(
            keys.shortcut_for(&f8, Some(&button)),
            Some(ShortcutId::ToggleStreamer)
        );
        assert_eq!(
            keys.shortcut_for(&KeyLike::new("KeyM").ctrl().shift(), Some(&field)),
            Some(ShortcutId::ToggleMute)
        );
    }

    #[test]
    fn nothing_runs_while_recording() {
        let mut keys = ActiveKeys::new(Platform::Windows);
        let press = KeyLike::new("KeyM").ctrl().shift();
        let pause = keys.pause_shortcuts();
        assert!(keys.shortcuts_paused());
        assert_eq!(keys.shortcut_for(&press, None), None);
        keys.end_pause(pause);
        assert_eq!(
            keys.shortcut_for(&press, None),
            Some(ShortcutId::ToggleMute)
        );
    }
}
