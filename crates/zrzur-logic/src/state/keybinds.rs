//! `components/state/stores/Keybinds.ts`: the person's own keyboard
//! shortcuts (synced key `keybinds`, so they follow the account to every
//! device; the desktop app's global talk combination reads the
//! push-to-talk key from here too).
//!
//! Only the store shape and its cleaning live here. Compiling the table
//! (`table()`, `tableFor()`, `keymapCompile.ts`) and the edits of
//! `keymapRules.ts` (`setCombo`, `resetAllShortcuts`) belong to
//! `crate::keybinds`, which reads [`Keybinds::custom`] and writes back with
//! [`Keybinds::set_from_sync`].

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::store::StoreKind;

/// The web's default push-to-talk key (`Voice.ts`).
pub const DEFAULT_PTT_KEY: &str = "Backquote";

/// `pttKeyAllowed` (`keybinds/shortcuts.ts`): keys that must keep their own
/// job (leaving, moving focus, sending, modifiers) cannot be held to talk.
pub fn ptt_key_allowed(code: &str) -> bool {
    if code.is_empty() {
        return false;
    }
    if matches!(
        code,
        "Escape" | "Tab" | "Enter" | "NumpadEnter" | "Backspace"
    ) {
        return false;
    }
    let base = code
        .strip_suffix("Left")
        .or_else(|| code.strip_suffix("Right"))
        .unwrap_or(code);
    !matches!(base, "Control" | "Meta" | "Shift" | "Alt" | "OS")
}

/// `TypeKeybinds`
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Keybinds {
    /// Shortcuts the person changed (`CustomCombos`: shortcut id → combo
    /// `{ code, mod?, ctrl?, shift?, alt? }`); the others keep their
    /// default. Combinations are checked when compiled, not here.
    pub custom: Map<String, Value>,
    /// Physical key (`KeyboardEvent.code`) held to talk; unset = the old
    /// device value or `Backquote`
    #[serde(rename = "pttKey", default, skip_serializing_if = "Option::is_none")]
    pub ptt_key: Option<String>,
}

impl StoreKind for Keybinds {
    const KEY: &'static str = "keybinds";

    fn default_value() -> Self {
        Self::default()
    }

    /// Only the shape (`custom` must be an object); the push-to-talk key is
    /// checked at once. The web keeps an array as `custom` too (`typeof []
    /// === "object"`); a JSON map cannot hold one, so it is dropped here, and
    /// the compiler would drop it anyway.
    fn clean(input: &Value) -> Self {
        Self {
            custom: input
                .get("custom")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default(),
            ptt_key: input
                .get("pttKey")
                .and_then(Value::as_str)
                .filter(|k| ptt_key_allowed(k))
                .map(str::to_owned),
        }
    }
}

impl Keybinds {
    /// `setFromSync(data)`: the cleaned value merged into the store the way
    /// Solid's `set(key, value)` merges: keys of the clean value replace
    /// what was there; a `pttKey` absent from `data` stays.
    pub fn set_from_sync(&mut self, data: &Value) {
        let clean = Self::clean(data);
        self.custom = clean.custom;
        if clean.ptt_key.is_some() {
            self.ptt_key = clean.ptt_key;
        }
    }

    /// `get pttKey`: the synced push-to-talk key, if one was chosen.
    pub fn ptt_key(&self) -> Option<&str> {
        self.ptt_key.as_deref()
    }

    /// `Voice.pttKey = value`: kept with the synced shortcuts (ignored when
    /// the key is not allowed). Returns whether it was stored.
    pub fn set_ptt_key(&mut self, code: &str) -> bool {
        if !ptt_key_allowed(code) {
            return false;
        }
        self.ptt_key = Some(code.to_owned());
        true
    }

    /// `Voice.pttKey` (getter): the synced key, else the one this device
    /// stored before keys were synced, else `Backquote`.
    pub fn effective_ptt_key<'a>(&'a self, device_saved: Option<&'a str>) -> &'a str {
        self.ptt_key().or(device_saved).unwrap_or(DEFAULT_PTT_KEY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // ---- Keybinds.dom.test.tsx (the parts without the compiled table) ----

    #[test]
    fn is_synced_with_the_account() {
        assert!(super::super::store::SYNCED_KEYS.contains(&Keybinds::KEY));
    }

    #[test]
    fn drops_broken_data_from_another_device() {
        let raw = Keybinds::clean(&json!({
            "custom": {
                "toggle_mute": {"code": "KeyJ", "mod": true, "shift": true},
                "later_feature": {"code": "KeyQ", "mod": true, "shift": true},
                "toggle_deafen": {"code": 5},
            },
            "pttKey": "Escape",
        }));
        // the push-to-talk key is checked at once, combinations when compiled
        assert_eq!(raw.ptt_key, None);
        assert_eq!(raw.custom.len(), 3);
        assert!(
            Keybinds::clean(&json!({"custom": "broken"}))
                .custom
                .is_empty()
        );
    }

    #[test]
    fn keeps_the_push_to_talk_key_with_the_synced_shortcuts() {
        let mut store = Keybinds::default_value();
        assert_eq!(store.effective_ptt_key(None), "Backquote");
        assert!(store.set_ptt_key("KeyV"));
        assert_eq!(store.ptt_key(), Some("KeyV"));
        assert_eq!(store.effective_ptt_key(None), "KeyV");
        // resetAllShortcuts: save(store, {}, "Backquote")
        store.set_from_sync(&json!({"custom": {}, "pttKey": "Backquote"}));
        assert_eq!(store.effective_ptt_key(None), "Backquote");
    }

    #[test]
    fn still_reads_a_device_saved_push_to_talk_key() {
        let store = Keybinds::default_value();
        assert_eq!(store.effective_ptt_key(Some("KeyB")), "KeyB");
    }

    // ---- extra ----

    #[test]
    fn ptt_key_rules_and_sync_merge() {
        for bad in [
            "",
            "Tab",
            "Enter",
            "NumpadEnter",
            "Backspace",
            "ShiftLeft",
            "ControlRight",
            "Meta",
            "OSLeft",
        ] {
            assert!(!ptt_key_allowed(bad), "{bad}");
        }
        for ok in ["KeyV", "Backquote", "F13", "AltGraph"] {
            assert!(ptt_key_allowed(ok), "{ok}");
        }
        let mut store = Keybinds::default_value();
        store.set_ptt_key("KeyV");
        store.set_from_sync(&json!({"custom": {"toggle_mute": {"code": "KeyU"}}}));
        assert_eq!(store.ptt_key(), Some("KeyV"));
        assert_eq!(store.custom.len(), 1);
        assert!(!store.set_ptt_key("Escape"));
        assert_eq!(
            serde_json::to_value(Keybinds::default_value()).unwrap(),
            json!({"custom": {}})
        );
    }
}
