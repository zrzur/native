//! `components/keybinds/keymapCompile.ts`: a person's own shortcuts,
//! compiled into the lookup table.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::Value;

use super::keymap::{
    Combo, CustomCombos, Keymap, Platform, REMAPPABLE, ShortcutId, default_combo, is_modifier_code,
    key_of, mac_of, normalize,
};

/// `isShortcutId`: whether this is a shortcut id this version knows.
pub fn is_shortcut_id(id: &str) -> bool {
    ShortcutId::from_str(id).is_some()
}

/// `validCombo`: whether data from storage or sync is a usable combination
/// (`code` of 1 to 24 ASCII letters/digits, not a modifier; flags absent or
/// booleans). Returns it written the short way.
pub fn valid_combo(value: &Value) -> Option<Combo> {
    let object = value.as_object()?;
    let code = object.get("code")?.as_str()?;
    if code.is_empty() || code.len() > 24 || !code.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    if is_modifier_code(code) {
        return None;
    }
    let mut flags = [false; 4];
    for (slot, flag) in ["mod", "ctrl", "shift", "alt"].iter().enumerate() {
        match object.get(*flag) {
            None => {}
            Some(Value::Bool(b)) => flags[slot] = *b,
            Some(_) => return None,
        }
    }
    Some(Combo {
        code: code.to_string(),
        r#mod: flags[0],
        ctrl: flags[1],
        shift: flags[2],
        alt: flags[3],
    })
}

/// `BROWSER_KEEPS`: pages never get these (tabs and windows).
pub const BROWSER_KEEPS: &[&str] = &[
    "M:KeyT", "M:KeyN", "M:KeyW", "MS:KeyT", "MS:KeyN", "MS:KeyW", "M:Tab", "MS:Tab", ":F11",
];

/// Why a combination can't be a shortcut (`unusable`'s result).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unusable {
    /// The browser keeps it.
    Browser,
    /// Typing needs it.
    Typing,
}

/// `EDITING`: `/^M:Key[ACVXZY]$/` (select all, copy, paste, cut, undo, redo).
fn is_editing(key: &str) -> bool {
    matches!(
        key,
        "M:KeyA" | "M:KeyC" | "M:KeyV" | "M:KeyX" | "M:KeyZ" | "M:KeyY"
    )
}

fn single(rest: Option<&str>, accept: impl Fn(char) -> bool) -> bool {
    match rest {
        Some(rest) => {
            let mut chars = rest.chars();
            matches!((chars.next(), chars.next()), (Some(c), None) if accept(c))
        }
        None => false,
    }
}

/// `PRINTABLE`: keys that type a character.
pub(crate) fn is_printable(code: &str) -> bool {
    single(code.strip_prefix("Key"), |c| c.is_ascii_uppercase())
        || single(code.strip_prefix("Digit"), |c| c.is_ascii_digit())
        || single(code.strip_prefix("Numpad"), |c| c.is_ascii_digit())
        || matches!(
            code,
            "Backquote"
                | "Minus"
                | "Equal"
                | "BracketLeft"
                | "BracketRight"
                | "Backslash"
                | "Semicolon"
                | "Quote"
                | "Comma"
                | "Period"
                | "Slash"
                | "IntlBackslash"
                | "IntlRo"
                | "IntlYen"
                | "Space"
        )
}

/// `FUNCTION_KEY`: `/^F([1-9]|1[0-9]|2[0-4])$/`.
pub(crate) fn is_function_key(code: &str) -> bool {
    match code.strip_prefix('F') {
        Some(n)
            if !n.is_empty() && !n.starts_with('0') && n.chars().all(|c| c.is_ascii_digit()) =>
        {
            matches!(n.parse::<u32>(), Ok(1..=24))
        }
        _ => false,
    }
}

/// `unusable`: why a combination can't be a shortcut on this system: the
/// browser keeps it, or typing needs it (plain keys, editing keys, AltGr on
/// Windows, Option+key on a Mac).
pub fn unusable(combo: &Combo, sys: impl Into<Platform>) -> Option<Unusable> {
    let sys = sys.into();
    let mac = mac_of(sys);
    let windows = sys == Platform::Windows;
    let c = normalize(combo, sys);
    let key = key_of(&c, sys);
    if BROWSER_KEEPS.contains(&key.as_str()) {
        return Some(Unusable::Browser);
    }
    if !c.r#mod && !c.ctrl && !c.alt && !is_function_key(&c.code) {
        return Some(Unusable::Typing);
    }
    if is_editing(&key) {
        return Some(Unusable::Typing);
    }
    if is_printable(&c.code)
        && ((windows && c.r#mod && c.alt) || (mac && c.alt && !c.r#mod && !c.ctrl))
    {
        return Some(Unusable::Typing);
    }
    None
}

/// `cleanCustom` on raw stored or synced data: only known ids with usable
/// combinations for this system, written the short way.
pub fn clean_custom_value(input: &Value, sys: impl Into<Platform>) -> CustomCombos {
    let sys = sys.into();
    let mut out = CustomCombos::new();
    let Some(object) = input.as_object() else {
        return out;
    };
    for (id, combo) in object {
        let (Some(id), Some(short)) = (ShortcutId::from_str(id), valid_combo(combo)) else {
            continue;
        };
        if key_of(&short, sys) != key_of(&default_combo(id, sys), sys)
            && unusable(&short, sys).is_some()
        {
            continue;
        }
        out.insert(id, short);
    }
    out
}

/// `cleanCustom` on typed combinations.
pub fn clean_custom(input: &CustomCombos, sys: impl Into<Platform>) -> CustomCombos {
    let sys = sys.into();
    input
        .iter()
        .filter(|(id, combo)| {
            valid_combo(&serde_json::to_value(combo).unwrap_or(Value::Null)).is_some()
                && (key_of(combo, sys) == key_of(&default_combo(**id, sys), sys)
                    || unusable(combo, sys).is_none())
        })
        .map(|(id, combo)| (*id, combo.clone()))
        .collect()
}

/// `compileKeymap`: build the lookup table once (when the settings change,
/// not per key press). A person's own combination wins over a default that
/// has the same keys; the pair is kept in `conflicts`.
pub fn compile_keymap(custom: &CustomCombos, sys: impl Into<Platform>) -> Keymap {
    let sys = sys.into();
    build(clean_custom(custom, sys), sys)
}

/// `compileKeymap` on the raw `custom` value of the keybinds store.
pub fn compile_keymap_value(custom: &Value, sys: impl Into<Platform>) -> Keymap {
    let sys = sys.into();
    build(clean_custom_value(custom, sys), sys)
}

/// `Keybinds.table()` / `tableFor(platform)`: the keybinds store's own
/// shortcuts compiled for a system.
pub fn table_for(store: &crate::state::keybinds::Keybinds, sys: impl Into<Platform>) -> Keymap {
    compile_keymap_value(&Value::Object(store.custom.clone()), sys)
}

fn build(clean: CustomCombos, sys: Platform) -> Keymap {
    let mut by_id = BTreeMap::new();
    for &id in REMAPPABLE {
        by_id.insert(
            id,
            clean
                .get(&id)
                .cloned()
                .unwrap_or_else(|| default_combo(id, sys)),
        );
    }
    let mut by_combo: HashMap<String, ShortcutId> = HashMap::new();
    let mut conflicts = BTreeMap::new();
    // defaults first, then the person's own on top
    let ids = REMAPPABLE
        .iter()
        .filter(|id| !clean.contains_key(id))
        .chain(REMAPPABLE.iter().filter(|id| clean.contains_key(id)));
    for &id in ids {
        let key = key_of(&by_id[&id], sys);
        if let Some(&other) = by_combo.get(&key) {
            conflicts.insert(id, other);
            conflicts.insert(other, id);
        }
        by_combo.insert(key, id);
    }
    Keymap {
        by_combo,
        by_id,
        slash_default: !clean.contains_key(&ShortcutId::OpenShortcuts),
        custom: clean.keys().copied().collect::<BTreeSet<_>>(),
        conflicts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn valid_combo_checks_shape() {
        assert!(valid_combo(&json!({"code": "KeyA", "mod": true})).is_some());
        assert!(valid_combo(&json!({"code": ""})).is_none());
        assert!(valid_combo(&json!({"code": "ShiftLeft"})).is_none());
        assert!(valid_combo(&json!({"code": "Key-A"})).is_none());
        assert!(valid_combo(&json!({"code": "KeyA", "mod": "yes"})).is_none());
        assert!(valid_combo(&json!({"code": "KeyA", "mod": null})).is_none());
        assert!(valid_combo(&json!("KeyA")).is_none());
        assert!(
            is_function_key("F24")
                && !is_function_key("F25")
                && !is_function_key("F0")
                && !is_function_key("F")
        );
    }

    use crate::keybinds::keymap::{KeyLike, default_table, match_shortcut};
    use crate::keybinds::keymap_rules::{CheckOptions, ComboCheck, check_combo, system_keeps_key};

    const WIN: Platform = Platform::Windows;
    const MAC: Platform = Platform::Mac;

    fn empty(sys: Platform) -> Keymap {
        compile_keymap(&CustomCombos::new(), sys)
    }
    fn m(map: &Keymap, press: KeyLike, sys: Platform) -> Option<ShortcutId> {
        match_shortcut(map, &press, sys)
    }
    fn custom(pairs: &[(ShortcutId, Combo)]) -> CustomCombos {
        pairs.iter().cloned().collect()
    }

    // ---- keymap.test.ts "compileKeymap"
    #[test]
    fn finds_every_default_by_its_keys() {
        let map = empty(WIN);
        assert_eq!(
            m(&map, KeyLike::new("KeyM").ctrl().shift(), WIN),
            Some(ShortcutId::ToggleMute)
        );
        assert_eq!(
            m(&map, KeyLike::new("KeyD").ctrl().shift(), WIN),
            Some(ShortcutId::ToggleDeafen)
        );
        assert_eq!(
            m(&map, KeyLike::new("KeyL").ctrl().shift(), WIN),
            Some(ShortcutId::ToggleStreamer)
        );
        assert_eq!(
            m(&map, KeyLike::new("Digit8").ctrl().shift().key("*"), WIN),
            Some(ShortcutId::CreatePoll)
        );
        assert_eq!(
            m(&map, KeyLike::new("ArrowUp").alt(), WIN),
            Some(ShortcutId::NavigationChannelUp)
        );
        assert_eq!(
            m(&map, KeyLike::new("ArrowDown").ctrl().alt(), WIN),
            Some(ShortcutId::NavigationServerDown)
        );
        assert_eq!(
            m(&map, KeyLike::new("Escape").shift(), WIN),
            Some(ShortcutId::ChatMarkServerAsRead)
        );
    }

    #[test]
    fn is_one_lookup_table() {
        let map = empty(WIN);
        assert_eq!(map.by_combo.len(), REMAPPABLE.len());
        assert_eq!(m(&map, KeyLike::new("KeyQ").ctrl(), WIN), None);
    }

    #[test]
    fn uses_command_on_a_mac() {
        let map = empty(MAC);
        assert_eq!(
            m(&map, KeyLike::new("KeyM").meta().shift(), MAC),
            Some(ShortcutId::ToggleMute)
        );
        assert_eq!(m(&map, KeyLike::new("KeyM").ctrl().shift(), MAC), None);
        assert_eq!(
            m(&map, KeyLike::new("ArrowUp").meta().alt(), MAC),
            Some(ShortcutId::NavigationServerUp)
        );
        // Control+arrows is Mission Control on a Mac
        assert_eq!(m(&map, KeyLike::new("ArrowUp").ctrl().alt(), MAC), None);
    }

    #[test]
    fn never_matches_the_windows_key_off_a_mac() {
        assert_eq!(
            m(&empty(WIN), KeyLike::new("KeyM").ctrl().meta().shift(), WIN),
            None
        );
    }

    #[test]
    fn takes_the_persons_own_combination() {
        let map = compile_keymap(
            &custom(&[(
                ShortcutId::ToggleMute,
                Combo::new("KeyJ").with_mod().with_shift(),
            )]),
            WIN,
        );
        assert_eq!(
            m(&map, KeyLike::new("KeyJ").ctrl().shift(), WIN),
            Some(ShortcutId::ToggleMute)
        );
        assert_eq!(m(&map, KeyLike::new("KeyM").ctrl().shift(), WIN), None);
    }

    #[test]
    fn drops_unknown_ids_and_broken_combos() {
        let map = compile_keymap_value(
            &json!({"nope": {"code": "KeyA", "mod": true}, "toggle_deafen": {"code": ""}}),
            WIN,
        );
        assert_eq!(
            map.combo(ShortcutId::ToggleDeafen),
            &default_combo(ShortcutId::ToggleDeafen, WIN)
        );
        assert!(map.custom.is_empty());
    }

    #[test]
    fn reads_a_macs_control_as_ctrl_on_windows() {
        let map = compile_keymap(
            &custom(&[(
                ShortcutId::ToggleMute,
                Combo::new("KeyK").with_ctrl().with_shift(),
            )]),
            WIN,
        );
        assert_eq!(
            m(&map, KeyLike::new("KeyK").ctrl().shift(), WIN),
            Some(ShortcutId::ToggleMute)
        );
    }

    // ---- keymap.test.ts "non-US keyboard layouts"
    #[test]
    fn matches_the_physical_key_on_an_arabic_layout() {
        assert_eq!(
            m(
                &empty(WIN),
                KeyLike::new("KeyM").ctrl().shift().key("ة"),
                WIN
            ),
            Some(ShortcutId::ToggleMute)
        );
    }

    #[test]
    fn opens_the_shortcuts_screen_where_slash_is_shift_7() {
        assert_eq!(
            m(
                &empty(WIN),
                KeyLike::new("Digit7").ctrl().shift().key("/"),
                WIN
            ),
            Some(ShortcutId::OpenShortcuts)
        );
    }

    #[test]
    fn own_combination_wins_over_the_slash_rule() {
        let map = compile_keymap(
            &custom(&[
                (
                    ShortcutId::CreatePoll,
                    Combo::new("Digit7").with_mod().with_shift(),
                ),
                (
                    ShortcutId::OpenShortcuts,
                    Combo::new("Digit8").with_mod().with_shift(),
                ),
            ]),
            WIN,
        );
        assert_eq!(
            m(&map, KeyLike::new("Digit7").ctrl().shift().key("/"), WIN),
            Some(ShortcutId::CreatePoll)
        );
        assert_eq!(
            m(&map, KeyLike::new("Digit8").ctrl().shift().key("("), WIN),
            Some(ShortcutId::OpenShortcuts)
        );
    }

    #[test]
    fn keeps_ctrl_slash_by_the_character() {
        assert_eq!(
            m(
                &empty(WIN),
                KeyLike::new("Digit7").ctrl().shift().key("/"),
                WIN
            ),
            Some(ShortcutId::OpenShortcuts)
        );
        assert_eq!(
            m(&empty(WIN), KeyLike::new("Slash").ctrl().key("/"), WIN),
            Some(ShortcutId::OpenShortcuts)
        );
    }

    #[test]
    fn does_nothing_while_composing() {
        assert_eq!(
            m(
                &empty(WIN),
                KeyLike::new("KeyM").ctrl().shift().composing(),
                WIN
            ),
            None
        );
        let mut ime = KeyLike::new("KeyM").ctrl().shift();
        ime.key_code = 229;
        assert_eq!(m(&empty(WIN), ime, WIN), None);
    }

    // ---- keymap.test.ts "synced combinations that can't work here (review B2)"
    #[test]
    fn drops_keys_without_ctrl_alt_or_cmd_except_f_keys() {
        let map = compile_keymap(
            &custom(&[
                (ShortcutId::ToggleMute, Combo::new("KeyK")),
                (ShortcutId::ToggleDeafen, Combo::new("KeyK").with_shift()),
                (ShortcutId::CreatePoll, Combo::new("F8")),
            ]),
            WIN,
        );
        assert_eq!(
            map.combo(ShortcutId::ToggleMute),
            &default_combo(ShortcutId::ToggleMute, WIN)
        );
        assert_eq!(
            map.combo(ShortcutId::ToggleDeafen),
            &default_combo(ShortcutId::ToggleDeafen, WIN)
        );
        assert_eq!(map.combo(ShortcutId::CreatePoll), &Combo::new("F8"));
    }

    #[test]
    fn drops_editing_altgr_and_browser_kept_keys() {
        for combo in [
            Combo::new("KeyC").with_mod(),
            Combo::new("KeyV").with_mod(),
            Combo::new("KeyA").with_mod(),
            Combo::new("KeyX").with_mod(),
            Combo::new("KeyZ").with_mod(),
            Combo::new("KeyY").with_mod(),
            Combo::new("KeyQ").with_mod().with_alt(),
            Combo::new("KeyW").with_mod(),
            Combo::new("KeyT").with_mod().with_shift(),
        ] {
            let map = compile_keymap(&custom(&[(ShortcutId::ToggleMute, combo.clone())]), WIN);
            assert_eq!(
                map.combo(ShortcutId::ToggleMute),
                &default_combo(ShortcutId::ToggleMute, WIN),
                "{combo:?}"
            );
        }
    }

    #[test]
    fn flags_two_shortcuts_on_the_same_keys_here() {
        let both = custom(&[
            (
                ShortcutId::ToggleMute,
                Combo::new("KeyJ").with_ctrl().with_shift(),
            ),
            (
                ShortcutId::ToggleDeafen,
                Combo::new("KeyJ").with_mod().with_shift(),
            ),
        ]);
        let map = compile_keymap(&both, WIN);
        assert_eq!(
            map.conflicts.get(&ShortcutId::ToggleMute),
            Some(&ShortcutId::ToggleDeafen)
        );
        assert_eq!(
            map.conflicts.get(&ShortcutId::ToggleDeafen),
            Some(&ShortcutId::ToggleMute)
        );
        assert!(compile_keymap(&both, MAC).conflicts.is_empty());
    }

    #[test]
    fn flags_a_synced_combination_that_takes_another_default() {
        let map = compile_keymap(
            &custom(&[(
                ShortcutId::ToggleMute,
                Combo::new("KeyD").with_mod().with_shift(),
            )]),
            WIN,
        );
        assert_eq!(
            map.conflicts.get(&ShortcutId::ToggleMute),
            Some(&ShortcutId::ToggleDeafen)
        );
    }

    // ---- platformKeys.test.ts "conflict guard: every default on every system"
    const DEVTOOLS: &[&str] = &["MS:KeyI", "MS:KeyJ", "MS:KeyC", "MA:KeyI"];

    #[test]
    fn conflict_guard_every_default_on_every_system() {
        for sys in Platform::ALL {
            let mut seen = std::collections::HashMap::new();
            for &id in REMAPPABLE {
                let key = key_of(&default_combo(id, sys), sys);
                assert_eq!(seen.get(&key), None, "{sys:?} {id:?} {key}");
                seen.insert(key.clone(), id);
                assert!(!system_keeps_key(&key, sys), "{sys:?} {id:?}: {key}");
                assert!(
                    !BROWSER_KEEPS.contains(&key.as_str()),
                    "{sys:?} {id:?}: {key}"
                );
                assert!(!DEVTOOLS.contains(&key.as_str()), "{sys:?} {id:?}");
            }
            assert_eq!(default_table(sys).by_combo.len(), REMAPPABLE.len());
            // Shift+Esc types nothing; it is the only default without Ctrl or Alt
            let plain: Vec<_> = REMAPPABLE
                .iter()
                .filter(|id| unusable(&default_combo(**id, sys), sys).is_some())
                .collect();
            assert_eq!(plain, [&ShortcutId::ChatMarkServerAsRead], "{sys:?}");
            let map = default_table(sys);
            for &id in REMAPPABLE {
                assert_eq!(
                    check_combo(
                        id,
                        &default_combo(id, sys),
                        &map,
                        sys,
                        CheckOptions::default()
                    ),
                    ComboCheck::default(),
                    "{sys:?} {id:?}"
                );
            }
        }
    }

    #[test]
    fn linux_and_mac_avoid_their_system_keys() {
        for &id in REMAPPABLE {
            let key = key_of(&default_combo(id, Platform::Linux), false);
            assert!(
                !(key.starts_with("MA:Arrow") || key.starts_with("MSA:Arrow")),
                "{id:?}"
            );
            assert_ne!(key, "MS:KeyU", "{id:?}");
            let c = default_combo(id, MAC);
            assert!(
                !(c.ctrl && !c.r#mod && c.code.starts_with("Arrow")),
                "{id:?}"
            );
            assert!(
                !(c.alt && !c.r#mod && !c.ctrl && c.code.starts_with("Key")),
                "{id:?}"
            );
        }
    }

    // ---- platformKeys.test.ts "each system's own set"
    #[test]
    fn each_systems_own_set() {
        for sys in Platform::ALL {
            let t = default_table(sys);
            assert_eq!(
                m(&t, KeyLike::new("ArrowDown").alt(), sys),
                Some(ShortcutId::NavigationChannelDown)
            );
            assert_eq!(
                m(&t, KeyLike::new("ArrowUp").alt().shift(), sys),
                Some(ShortcutId::NavigationUnreadUp)
            );
        }
        let (w, mc, l) = (
            default_table(WIN),
            default_table(MAC),
            default_table(Platform::Linux),
        );
        let lx = Platform::Linux;
        assert_eq!(
            m(&w, KeyLike::new("ArrowDown").ctrl().alt(), WIN),
            Some(ShortcutId::NavigationServerDown)
        );
        assert_eq!(
            m(&mc, KeyLike::new("ArrowDown").meta().alt(), MAC),
            Some(ShortcutId::NavigationServerDown)
        );
        assert_eq!(
            m(&l, KeyLike::new("PageDown").alt(), lx),
            Some(ShortcutId::NavigationServerDown)
        );
        assert_eq!(m(&l, KeyLike::new("ArrowDown").ctrl().alt(), lx), None);
        assert_eq!(
            m(&w, KeyLike::new("KeyU").ctrl().shift(), WIN),
            Some(ShortcutId::UploadFile)
        );
        assert_eq!(
            m(&mc, KeyLike::new("KeyU").meta().shift(), MAC),
            Some(ShortcutId::UploadFile)
        );
        assert_eq!(
            m(&l, KeyLike::new("KeyU").ctrl().alt(), lx),
            Some(ShortcutId::UploadFile)
        );
        assert_eq!(
            m(&w, KeyLike::new("KeyE").ctrl(), WIN),
            Some(ShortcutId::OpenEmojiPicker)
        );
        assert_eq!(
            m(&mc, KeyLike::new("KeyE").meta(), MAC),
            Some(ShortcutId::OpenEmojiPicker)
        );
        assert_eq!(
            m(&w, KeyLike::new("KeyF").ctrl(), WIN),
            Some(ShortcutId::SearchChannel)
        );
        assert_eq!(
            m(&mc, KeyLike::new("KeyF").meta(), MAC),
            Some(ShortcutId::SearchChannel)
        );
        assert_eq!(
            m(&w, KeyLike::new("KeyF").ctrl().shift(), WIN),
            Some(ShortcutId::ViewMentions)
        );
        assert_eq!(m(&w, KeyLike::new("Digit2").ctrl().shift(), WIN), None);
        assert_eq!(
            m(&mc, KeyLike::new("KeyI").meta().ctrl(), MAC),
            Some(ShortcutId::ViewMentions)
        );
        assert_eq!(
            m(&w, KeyLike::new("KeyH").ctrl().shift(), WIN),
            Some(ShortcutId::LeaveCall)
        );
        // Ctrl+I stays italic in the message box
        assert_eq!(m(&w, KeyLike::new("KeyI").ctrl(), WIN), None);
        assert_eq!(
            m(&mc, KeyLike::new("KeyM").meta().shift(), MAC),
            Some(ShortcutId::ToggleMute)
        );
        assert_eq!(
            m(&l, KeyLike::new("KeyD").ctrl().shift(), lx),
            Some(ShortcutId::ToggleDeafen)
        );
        assert_eq!(
            m(&w, KeyLike::new("KeyE").ctrl().key("ث"), WIN),
            Some(ShortcutId::OpenEmojiPicker)
        );
    }
}
