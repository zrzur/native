//! `components/keybinds/keymapRules.ts`: rules for a new combination while
//! the person records one, and the edits of the keybinds store: what a key
//! press means, whether the browser or the system keeps it, typing needs it,
//! or another shortcut has it.
//!
//! The store edits (`setCombo`, `swapShortcuts`, `resetShortcut`,
//! `resetAllShortcuts`) are pure here: they take the compiled table of the
//! keybinds store (`crate::state::keybinds`) and return the new `custom`
//! value (and push-to-talk key) to save with the store's `setFromSync`.

use std::collections::HashSet;
use std::sync::OnceLock;

pub use super::key_labels::combo_keys;
use super::keymap::{
    Combo, CustomCombos, KeyLike, Keymap, Platform, ShortcutId, default_combo, event_combo,
    is_modifier_code, key_of, mac_of, match_shortcut, normalize,
};
use super::keymap_compile::{Unusable, clean_custom, unusable};
use super::shortcuts::ptt_key_allowed;

/// `sameCombo`: whether two combinations are the same keys (compared as
/// written for both systems: a Mac's Control equals Ctrl only off a Mac).
pub fn same_combo(a: Option<&Combo>, b: Option<&Combo>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            key_of(a, false) == key_of(b, false) && key_of(a, true) == key_of(b, true)
        }
        _ => false,
    }
}

/// `swapCombos`: give `id` the combination `combo`, and the shortcut that
/// had it this one's old combination. `device` is `devicePlatform()`.
pub fn swap_combos(
    custom: &CustomCombos,
    id: ShortcutId,
    other: ShortcutId,
    combo: Combo,
    map: &Keymap,
    device: Platform,
) -> CustomCombos {
    let mut out = clean_custom(custom, device);
    out.insert(id, combo);
    out.insert(other, map.combo(id).clone());
    out
}

/// `readCombo`'s result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadCombo {
    Combo(Combo),
    Cancel,
    Wait,
}

/// `readCombo`: while recording a new combination, what this key press means.
pub fn read_combo(event: &KeyLike, mac: bool) -> ReadCombo {
    if is_modifier_code(&event.code) || event.code.is_empty() {
        return ReadCombo::Wait;
    }
    if event.code == "Escape"
        && !event.ctrl_key
        && !event.meta_key
        && !event.shift_key
        && !event.alt_key
    {
        return ReadCombo::Cancel;
    }
    event_combo(event, mac)
        .map(ReadCombo::Combo)
        .unwrap_or(ReadCombo::Wait)
}

/// `ComboCheck.blocked`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked {
    Browser,
    System,
    Typing,
    Ptt,
}

/// `ComboCheck.warn`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Warn {
    Browser,
}

/// `ComboCheck`
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ComboCheck {
    /// Can't be used: the browser or the system keeps it, or typing needs it.
    pub blocked: Option<Blocked>,
    /// Works, but replaces what the browser does with it.
    pub warn: Option<Warn>,
    /// Another shortcut has it.
    pub clash: Option<ShortcutId>,
}

/// `SYSTEM_KEEPS_WINDOWS`
const SYSTEM_KEEPS_WINDOWS: &[&str] = &[
    "A:F4",
    "A:Tab",
    "M:Escape",
    "MA:Delete",
    "MS:Escape",
    "S:F10",
];

/// `SYSTEM_KEEPS_LINUX`: the Windows keys, plus workspaces, the terminal,
/// locking the screen and IBus's Unicode entry.
const SYSTEM_KEEPS_LINUX_EXTRA: &[&str] = &[
    "MA:ArrowUp",
    "MA:ArrowDown",
    "MA:ArrowLeft",
    "MA:ArrowRight",
    "MSA:ArrowUp",
    "MSA:ArrowDown",
    "MSA:ArrowLeft",
    "MSA:ArrowRight",
    "MA:KeyT",
    "MA:KeyL",
    "MA:KeyD",
    "MA:Backspace",
    "MS:KeyU",
    "M:Space",
];

/// `SYSTEM_KEEPS_MAC`
const SYSTEM_KEEPS_MAC: &[&str] = &[
    "M:KeyQ",
    "M:KeyH",
    "M:KeyM",
    "M:KeyW",
    "M:Space",
    "C:Space",
    "MC:Space",
    "M:Tab",
    "M:Backquote",
    "MA:KeyH",
    "MA:KeyM",
    "MA:Escape",
    "C:ArrowUp",
    "C:ArrowDown",
    "C:ArrowLeft",
    "C:ArrowRight",
    "MS:Digit3",
    "MS:Digit4",
    "MS:Digit5",
    "MS:Digit6",
    "MC:KeyQ",
    "MC:KeyF",
];

/// `systemKeeps`: the keys this system takes before the app sees them.
pub fn system_keeps(sys: impl Into<Platform>) -> Vec<&'static str> {
    match sys.into() {
        Platform::Mac => SYSTEM_KEEPS_MAC.to_vec(),
        Platform::Linux => SYSTEM_KEEPS_WINDOWS
            .iter()
            .chain(SYSTEM_KEEPS_LINUX_EXTRA)
            .copied()
            .collect(),
        Platform::Windows => SYSTEM_KEEPS_WINDOWS.to_vec(),
    }
}

/// Whether `systemKeeps(sys).has(key)`.
pub fn system_keeps_key(key: &str, sys: impl Into<Platform>) -> bool {
    match sys.into() {
        Platform::Mac => SYSTEM_KEEPS_MAC.contains(&key),
        Platform::Linux => {
            SYSTEM_KEEPS_WINDOWS.contains(&key) || SYSTEM_KEEPS_LINUX_EXTRA.contains(&key)
        }
        Platform::Windows => SYSTEM_KEEPS_WINDOWS.contains(&key),
    }
}

/// `BROWSER_USES`: browser shortcuts a page can take over, for a warning.
fn browser_uses_set() -> &'static HashSet<String> {
    static SET: OnceLock<HashSet<String>> = OnceLock::new();
    SET.get_or_init(|| {
        let mut set = HashSet::new();
        for l in "ACVXZYFGLRPSDOKEJUBIH".chars() {
            set.insert(format!("M:Key{l}"));
        }
        for l in [
            "I", "J", "C", "R", "K", "E", "O", "A", "D", "S", "Y", "H", "P", "B", "Q", "Z", "V",
            "U", "M", "G", "X", "Delete",
        ] {
            set.insert(if l == "Delete" {
                "MS:Delete".to_string()
            } else {
                format!("MS:Key{l}")
            });
        }
        for d in [1, 2, 3, 4, 5, 6, 7, 8, 9, 0] {
            set.insert(format!("M:Digit{d}"));
        }
        for k in [
            "M:Equal",
            "M:Minus",
            ":F1",
            ":F3",
            ":F5",
            ":F6",
            ":F7",
            ":F12",
            "M:F5",
            "A:ArrowLeft",
            "A:ArrowRight",
            "A:Home",
        ] {
            set.insert(k.to_string());
        }
        set
    })
}

/// `ALT_LETTER`: `/^AS?:Key[A-Z]$/` (Alt+letter opens browser menus).
fn is_alt_letter(key: &str) -> bool {
    let rest = key.strip_prefix("AS:").or_else(|| key.strip_prefix("A:"));
    match rest.and_then(|r| r.strip_prefix("Key")) {
        Some(l) => {
            let mut chars = l.chars();
            matches!((chars.next(), chars.next()), (Some(c), None) if c.is_ascii_uppercase())
        }
        None => false,
    }
}

/// `browserUses`: browser shortcuts a page can take over (a warning, not a
/// refusal).
pub fn browser_uses(key: &str, sys: impl Into<Platform>) -> bool {
    browser_uses_set().contains(key) || (!mac_of(sys) && is_alt_letter(key))
}

/// `checkCombo`'s options.
#[derive(Clone, Copy, Debug, Default)]
pub struct CheckOptions<'a> {
    /// The push-to-talk key's code.
    pub ptt_key: Option<&'a str>,
    /// The press typed "/" (`event.key === "/"`).
    pub types_slash: bool,
}

/// `checkCombo`: whether this combination can be used for a shortcut, and
/// what it clashes with. A shortcut's own default is always fine.
pub fn check_combo(
    id: ShortcutId,
    combo: &Combo,
    map: &Keymap,
    sys: impl Into<Platform>,
    options: CheckOptions,
) -> ComboCheck {
    let sys = sys.into();
    let key = key_of(combo, sys);
    let c = normalize(combo, sys);
    let mut result = ComboCheck::default();
    let is_default = same_combo(Some(&c), Some(&default_combo(id, sys)));

    if !is_default {
        if let Some(no) = unusable(&c, sys) {
            result.blocked = Some(match no {
                Unusable::Browser => Blocked::Browser,
                Unusable::Typing => Blocked::Typing,
            });
        } else if system_keeps_key(&key, sys) {
            result.blocked = Some(Blocked::System);
        } else if !c.r#mod && !c.ctrl && !c.alt && Some(c.code.as_str()) == options.ptt_key {
            // held to talk: the same key alone can't also be a shortcut
            result.blocked = Some(Blocked::Ptt);
        } else if browser_uses(&key, sys) {
            result.warn = Some(Warn::Browser);
        }
    }

    match map.by_combo.get(&key) {
        Some(&other) if other != id => result.clash = Some(other),
        // a press that types "/" with Ctrl is Ctrl+/ on this keyboard
        _ if options.types_slash
            && c.r#mod
            && !c.alt
            && map.slash_default
            && id != ShortcutId::OpenShortcuts =>
        {
            result.clash = Some(ShortcutId::OpenShortcuts)
        }
        _ => {}
    }
    result
}

// ---------------------------------------------------------------- store edits

/// The push-to-talk key's default (`resetAllShortcuts`, `shortcutsChanged`).
pub const DEFAULT_PTT_KEY: &str = "Backquote";

/// `withoutDefaults`: the person's changes, without the ones equal to the
/// default again.
pub fn without_defaults(custom: &CustomCombos, device: Platform) -> CustomCombos {
    clean_custom(custom, device)
        .into_iter()
        .filter(|(id, combo)| !same_combo(Some(combo), Some(&default_combo(*id, device))))
        .collect()
}

/// `customOf`: the person's own combinations, as compiled for this system.
pub fn custom_of(table: &Keymap) -> CustomCombos {
    table
        .custom
        .iter()
        .map(|id| (*id, table.combo(*id).clone()))
        .collect()
}

/// `setCombo`: give a shortcut a new combination. Returns the new `custom`
/// to save (the push-to-talk key stays).
pub fn set_combo(table: &Keymap, id: ShortcutId, combo: Combo, device: Platform) -> CustomCombos {
    let mut next = custom_of(table);
    next.insert(id, combo);
    without_defaults(&next, device)
}

/// `swapShortcuts`: give a shortcut the combination another one has; that
/// one gets this shortcut's old combination. Returns the new `custom`.
pub fn swap_shortcuts(
    table: &Keymap,
    id: ShortcutId,
    other: ShortcutId,
    combo: Combo,
    device: Platform,
) -> CustomCombos {
    without_defaults(
        &swap_combos(&custom_of(table), id, other, combo, table, device),
        device,
    )
}

/// `resetShortcut`: one shortcut back to its default. Returns the new `custom`.
pub fn reset_shortcut(table: &Keymap, id: ShortcutId) -> CustomCombos {
    let mut next = custom_of(table);
    next.remove(&id);
    next
}

/// `resetAllShortcuts`: every shortcut, and the push-to-talk key, back to
/// the defaults. Returns `(custom, pttKey)` to save.
pub fn reset_all_shortcuts() -> (CustomCombos, &'static str) {
    (CustomCombos::new(), DEFAULT_PTT_KEY)
}

/// `save(store, custom, pttKey)`: the data to give the keybinds store's
/// `set_from_sync` (`{ custom, pttKey }`; a `None` key keeps the store's).
pub fn sync_data(custom: &CustomCombos, ptt_key: Option<&str>) -> serde_json::Value {
    let mut data = serde_json::json!({ "custom": custom });
    if let Some(key) = ptt_key {
        data["pttKey"] = serde_json::Value::String(key.to_string());
    }
    data
}

/// `shortcutsChanged`: whether anything differs from the defaults.
pub fn shortcuts_changed(table: &Keymap, ptt_key: &str) -> bool {
    !table.custom.is_empty() || ptt_key != DEFAULT_PTT_KEY
}

/// `readPttKey`'s result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadPtt {
    Key(String),
    Cancel,
    Blocked,
    Wait,
}

/// `readPttKey`: while choosing a push-to-talk key, what this key press
/// means. `table` is the active keymap of the device (`device`).
pub fn read_ptt_key(code: &str, table: &Keymap, device: Platform) -> ReadPtt {
    if code == "Escape" {
        return ReadPtt::Cancel;
    }
    if is_modifier_code(code) {
        return ReadPtt::Wait;
    }
    if !ptt_key_allowed(code) {
        return ReadPtt::Blocked;
    }
    // a key that is a shortcut on its own (an F key) can't also be held to talk
    if match_shortcut(table, &KeyLike::new(code), device).is_some() {
        return ReadPtt::Blocked;
    }
    ReadPtt::Key(code.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keybinds::keymap::default_table;
    use crate::keybinds::keymap_compile::compile_keymap;

    const WIN: Platform = Platform::Windows;
    const MAC: Platform = Platform::Mac;

    fn win_map() -> Keymap {
        compile_keymap(&CustomCombos::new(), WIN)
    }
    fn check(combo: Combo, map: &Keymap, sys: Platform) -> ComboCheck {
        check_combo(
            ShortcutId::ToggleMute,
            &combo,
            map,
            sys,
            CheckOptions::default(),
        )
    }

    // keymap.test.ts "readCombo (recording a new combination)"
    #[test]
    fn read_combo_cases() {
        assert_eq!(
            read_combo(&KeyLike::new("ShiftLeft").shift(), false),
            ReadCombo::Wait
        );
        assert_eq!(
            read_combo(&KeyLike::new("ControlRight").ctrl(), false),
            ReadCombo::Wait
        );
        assert_eq!(
            read_combo(&KeyLike::new("Escape"), false),
            ReadCombo::Cancel
        );
        assert_eq!(
            read_combo(&KeyLike::new("KeyK").ctrl().shift(), false),
            ReadCombo::Combo(Combo::new("KeyK").with_mod().with_shift())
        );
        assert_eq!(
            read_combo(&KeyLike::new("KeyK").meta().ctrl(), true),
            ReadCombo::Combo(Combo::new("KeyK").with_mod().with_ctrl())
        );
    }

    // keymap.test.ts "checkCombo"
    #[test]
    fn finds_a_clash() {
        let r = check(Combo::new("KeyD").with_mod().with_shift(), &win_map(), WIN);
        assert_eq!(r.clash, Some(ShortcutId::ToggleDeafen));
        assert_eq!(r.blocked, None);
        assert_eq!(
            check(Combo::new("KeyM").with_mod().with_shift(), &win_map(), WIN).clash,
            None
        );
    }

    #[test]
    fn refuses_keys_the_browser_or_system_keeps() {
        let map = win_map();
        assert_eq!(
            check(Combo::new("KeyW").with_mod(), &map, WIN).blocked,
            Some(Blocked::Browser)
        );
        assert_eq!(
            check(Combo::new("KeyT").with_mod().with_shift(), &map, WIN).blocked,
            Some(Blocked::Browser)
        );
        assert_eq!(
            check(Combo::new("F4").with_alt(), &map, WIN).blocked,
            Some(Blocked::System)
        );
        assert_eq!(
            check(Combo::new("KeyQ").with_mod(), &map, MAC).blocked,
            Some(Blocked::System)
        );
        assert_eq!(
            check(Combo::new("Digit4").with_mod().with_shift(), &map, MAC).blocked,
            Some(Blocked::System)
        );
    }

    #[test]
    fn refuses_plain_keys_needed_for_typing() {
        let map = win_map();
        assert_eq!(
            check(Combo::new("KeyK"), &map, WIN).blocked,
            Some(Blocked::Typing)
        );
        assert_eq!(
            check(Combo::new("KeyK").with_shift(), &map, WIN).blocked,
            Some(Blocked::Typing)
        );
        assert_eq!(
            check(Combo::new("Enter"), &map, WIN).blocked,
            Some(Blocked::Typing)
        );
        assert_eq!(
            check(Combo::new("KeyQ").with_mod().with_alt(), &map, WIN).blocked,
            Some(Blocked::Typing)
        );
        assert_eq!(
            check(Combo::new("KeyK").with_alt(), &map, MAC).blocked,
            Some(Blocked::Typing)
        );
    }

    #[test]
    fn refuses_editing_keys() {
        let map = win_map();
        for code in ["KeyA", "KeyC", "KeyV", "KeyX", "KeyZ", "KeyY"] {
            assert_eq!(
                check(Combo::new(code).with_mod(), &map, WIN).blocked,
                Some(Blocked::Typing),
                "{code}"
            );
            assert_eq!(
                check(Combo::new(code).with_mod(), &map, MAC).blocked,
                Some(Blocked::Typing),
                "{code}"
            );
        }
    }

    #[test]
    fn refuses_the_ptt_key_alone() {
        let map = win_map();
        let opts = CheckOptions {
            ptt_key: Some("F8"),
            types_slash: false,
        };
        assert_eq!(
            check_combo(ShortcutId::ToggleMute, &Combo::new("F8"), &map, WIN, opts).blocked,
            Some(Blocked::Ptt)
        );
        assert_eq!(
            check_combo(
                ShortcutId::ToggleMute,
                &Combo::new("F8").with_mod(),
                &map,
                WIN,
                opts
            )
            .blocked,
            None
        );
    }

    #[test]
    fn reports_ctrl_slash_for_a_press_that_types_slash() {
        let opts = CheckOptions {
            ptt_key: None,
            types_slash: true,
        };
        let r = check_combo(
            ShortcutId::CreatePoll,
            &Combo::new("Digit7").with_mod().with_shift(),
            &win_map(),
            WIN,
            opts,
        );
        assert_eq!(r.clash, Some(ShortcutId::OpenShortcuts));
    }

    #[test]
    fn warnings_and_allowed() {
        let map = win_map();
        assert_eq!(
            check(Combo::new("KeyK").with_alt(), &map, WIN).warn,
            Some(Warn::Browser)
        );
        assert_eq!(check(Combo::new("F8"), &map, WIN), ComboCheck::default());
        assert_eq!(
            check(Combo::new("KeyF").with_mod(), &map, WIN).warn,
            Some(Warn::Browser)
        );
        assert_eq!(
            check(Combo::new("KeyR").with_mod(), &map, WIN).warn,
            Some(Warn::Browser)
        );
        assert_eq!(
            check_combo(
                ShortcutId::ChatMarkServerAsRead,
                &Combo::new("Escape").with_shift(),
                &map,
                WIN,
                CheckOptions::default()
            ),
            ComboCheck::default()
        );
    }

    // keymap.test.ts "swapCombos"
    #[test]
    fn swap_gives_the_other_the_old_combination() {
        let map = win_map();
        let custom = swap_combos(
            &CustomCombos::new(),
            ShortcutId::ToggleMute,
            ShortcutId::ToggleDeafen,
            Combo::new("KeyD").with_mod().with_shift(),
            &map,
            WIN,
        );
        let next = compile_keymap(&custom, WIN);
        assert!(same_combo(
            Some(next.combo(ShortcutId::ToggleMute)),
            Some(&Combo::new("KeyD").with_mod().with_shift())
        ));
        assert!(same_combo(
            Some(next.combo(ShortcutId::ToggleDeafen)),
            Some(&Combo::new("KeyM").with_mod().with_shift())
        ));
    }

    // platformKeys.test.ts: "refuses keys each system keeps when a person records them"
    #[test]
    fn each_system_keeps_its_keys() {
        let linux = default_table(Platform::Linux);
        assert_eq!(
            check(
                Combo::new("ArrowUp").with_mod().with_alt(),
                &linux,
                Platform::Linux
            )
            .blocked,
            Some(Blocked::System)
        );
        let mac = default_table(MAC);
        assert_eq!(
            check(Combo::new("ArrowUp").with_ctrl(), &mac, MAC).blocked,
            Some(Blocked::System)
        );
        assert_eq!(
            check(Combo::new("KeyW").with_mod(), &mac, MAC).blocked,
            Some(Blocked::Browser)
        );
        let win = default_table(WIN);
        assert_eq!(
            check(Combo::new("KeyI").with_mod().with_shift(), &win, WIN).warn,
            Some(Warn::Browser)
        );
    }

    // shortcuts.test.ts "readPttKey" and "push-to-talk key and bare shortcut keys (review S6)"
    #[test]
    fn read_ptt_key_cases() {
        let map = default_table(WIN);
        assert_eq!(read_ptt_key("KeyV", &map, WIN), ReadPtt::Key("KeyV".into()));
        assert_eq!(read_ptt_key("Escape", &map, WIN), ReadPtt::Cancel);
        assert_eq!(read_ptt_key("Enter", &map, WIN), ReadPtt::Blocked);
        assert_eq!(read_ptt_key("ShiftLeft", &map, WIN), ReadPtt::Wait);
        let custom: CustomCombos = [(ShortcutId::ToggleStreamer, Combo::new("F8"))].into();
        let map = compile_keymap(&custom, WIN);
        assert_eq!(read_ptt_key("F8", &map, WIN), ReadPtt::Blocked);
        assert_eq!(read_ptt_key("F9", &map, WIN), ReadPtt::Key("F9".into()));
    }

    #[test]
    fn store_edits() {
        let table = default_table(WIN);
        // setting a default back is no change
        assert!(
            set_combo(
                &table,
                ShortcutId::ToggleMute,
                Combo::new("KeyM").with_mod().with_shift(),
                WIN
            )
            .is_empty()
        );
        let custom = set_combo(
            &table,
            ShortcutId::ToggleMute,
            Combo::new("KeyJ").with_mod().with_shift(),
            WIN,
        );
        assert_eq!(custom.len(), 1);
        let table = compile_keymap(&custom, WIN);
        assert!(shortcuts_changed(&table, DEFAULT_PTT_KEY));
        let swapped = swap_shortcuts(
            &table,
            ShortcutId::ToggleDeafen,
            ShortcutId::ToggleMute,
            Combo::new("KeyJ").with_mod().with_shift(),
            WIN,
        );
        assert_eq!(
            swapped.get(&ShortcutId::ToggleDeafen),
            Some(&Combo::new("KeyJ").with_mod().with_shift())
        );
        assert_eq!(
            swapped.get(&ShortcutId::ToggleMute),
            Some(&Combo::new("KeyD").with_mod().with_shift())
        );
        assert!(reset_shortcut(&table, ShortcutId::ToggleMute).is_empty());
        assert_eq!(reset_all_shortcuts(), (CustomCombos::new(), "Backquote"));
        assert!(!shortcuts_changed(&default_table(WIN), "Backquote"));
        assert!(shortcuts_changed(&default_table(WIN), "F8"));
    }

    #[test]
    fn edits_round_trip_through_the_keybinds_store() {
        use crate::keybinds::keymap_compile::table_for;
        use crate::state::keybinds::Keybinds;
        let mut store = Keybinds::default();
        let custom = set_combo(
            &table_for(&store, WIN),
            ShortcutId::ToggleMute,
            Combo::new("KeyJ").with_mod().with_shift(),
            WIN,
        );
        store.set_from_sync(&sync_data(&custom, None));
        assert_eq!(
            serde_json::Value::Object(store.custom.clone()),
            serde_json::json!({"toggle_mute": {"code": "KeyJ", "mod": true, "shift": true}})
        );
        let table = table_for(&store, WIN);
        assert_eq!(
            table.combo(ShortcutId::ToggleMute),
            &Combo::new("KeyJ").with_mod().with_shift()
        );
        let (custom, ptt) = reset_all_shortcuts();
        store.set_from_sync(&sync_data(&custom, Some(ptt)));
        assert!(store.custom.is_empty());
        assert_eq!(store.ptt_key(), Some("Backquote"));
    }
}
