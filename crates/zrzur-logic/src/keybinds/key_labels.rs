//! `components/keybinds/keyLabels.ts`: key names for the screens that show
//! shortcuts. Key caps are the same on Windows and Linux ("Ctrl", "Shift",
//! "+" between them); a Mac uses the symbols (⌘ ⇧ ⌥ ⌃) written together.

use super::keymap::{Combo, Platform, mac_of, normalize};

/// `NAMED`: names of keys that are not a letter or a digit.
fn named(code: &str) -> Option<&'static str> {
    Some(match code {
        "Backquote" => "`",
        "Minus" => "-",
        "Equal" => "=",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Backslash" => "\\",
        "Semicolon" => ";",
        "Quote" => "'",
        "Comma" => ",",
        "Period" => ".",
        "Slash" => "/",
        "IntlBackslash" => "\\",
        "CapsLock" => "Caps Lock",
        "ScrollLock" => "Scroll Lock",
        "NumLock" => "Num Lock",
        "PageUp" => "Page Up",
        "PageDown" => "Page Down",
        "ArrowUp" => "↑",
        "ArrowDown" => "↓",
        "ArrowLeft" => "←",
        "ArrowRight" => "→",
        "ContextMenu" => "Menu",
        "Escape" => "Esc",
        _ => return None,
    })
}

/// `keyLabel`: the name printed on a key, from its physical code.
pub fn key_label(code: &str) -> String {
    let one = |rest: Option<&str>, ok: fn(char) -> bool| -> Option<char> {
        let mut chars = rest?.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) if ok(c) => Some(c),
            _ => None,
        }
    };
    if let Some(c) = one(code.strip_prefix("Key"), |c| c.is_ascii_uppercase())
        .or_else(|| one(code.strip_prefix("Digit"), |c| c.is_ascii_digit()))
    {
        return c.to_string();
    }
    if let Some(rest) = code.strip_prefix("Numpad")
        && !rest.is_empty()
    {
        return format!("Num {}", named(rest).unwrap_or(rest));
    }
    named(code)
        .map(str::to_string)
        .unwrap_or_else(|| code.to_string())
}

/// `comboLabel`: key caps for a combo; "Mod" is Ctrl, or Command on a Mac.
pub fn combo_label<S: AsRef<str>>(keys: &[S], mac: bool) -> Vec<String> {
    keys.iter()
        .map(|key| {
            let key = key.as_ref();
            if mac {
                match key {
                    "Mod" => "⌘",
                    "Shift" => "⇧",
                    "Alt" => "⌥",
                    "Ctrl" => "⌃",
                    "Delete" => "⌦",
                    other => other,
                }
                .to_string()
            } else if key == "Mod" {
                "Ctrl".to_string()
            } else {
                key.to_string()
            }
        })
        .collect()
}

/// `comboKeys` (keymapRules.ts): key caps for a combination, before
/// `combo_label`, in a fixed order.
pub fn combo_keys(combo: &Combo) -> Vec<String> {
    let mut keys = Vec::new();
    if combo.ctrl {
        keys.push("Ctrl".to_string());
    }
    if combo.r#mod {
        keys.push("Mod".to_string());
    }
    if combo.alt {
        keys.push("Alt".to_string());
    }
    if combo.shift {
        keys.push("Shift".to_string());
    }
    keys.push(key_label(&combo.code));
    keys
}

/// How the shortcuts screen writes a combination (`label` in
/// `ShortcutRow`): "Ctrl+Shift+M" on Windows and Linux, "⌘⇧M" on a Mac.
pub fn combo_text(combo: &Combo, sys: impl Into<Platform>) -> String {
    let mac = mac_of(sys);
    combo_label(&combo_keys(combo), mac).join(if mac { "" } else { "+" })
}

/// `globalPttCombo`: how the global combination reads on this device,
/// e.g. Ctrl+Shift+`.
pub fn global_ptt_combo(code: &str, mac: bool) -> String {
    combo_label(
        &["Mod".to_string(), "Shift".to_string(), key_label(code)],
        mac,
    )
    .join(if mac { "" } else { "+" })
}

/// `ariaKeys`: the combination as `aria-keyshortcuts` writes it, e.g.
/// "Control+Shift+9".
pub fn aria_keys(combo: &Combo, mac: bool) -> String {
    let c = normalize(combo, mac);
    let mut parts: Vec<String> = Vec::new();
    if c.ctrl {
        parts.push("Control".into());
    }
    if c.r#mod {
        parts.push(if mac { "Meta" } else { "Control" }.into());
    }
    if c.alt {
        parts.push("Alt".into());
    }
    if c.shift {
        parts.push("Shift".into());
    }
    let code = c
        .code
        .strip_prefix("Key")
        .or_else(|| c.code.strip_prefix("Digit"))
        .unwrap_or(&c.code);
    if !code.is_empty() {
        parts.push(code.to_string());
    }
    parts.join("+")
}

#[cfg(test)]
mod tests {
    use super::*;

    // shortcuts.test.ts "labels"
    #[test]
    fn names_keys_the_way_they_are_printed() {
        assert_eq!(key_label("KeyV"), "V");
        assert_eq!(key_label("Digit3"), "3");
        assert_eq!(key_label("Backquote"), "`");
        assert_eq!(key_label("F13"), "F13");
        assert_eq!(key_label("Numpad5"), "Num 5");
        assert_eq!(key_label("CapsLock"), "Caps Lock");
        assert_eq!(key_label("ArrowUp"), "↑");
    }

    #[test]
    fn writes_combos_per_platform() {
        assert_eq!(
            combo_label(&["Mod", "Shift", "M"], false),
            ["Ctrl", "Shift", "M"]
        );
        assert_eq!(combo_label(&["Mod", "Shift", "M"], true), ["⌘", "⇧", "M"]);
        assert_eq!(combo_label(&["Alt", "↑"], true), ["⌥", "↑"]);
    }

    // keymap.test.ts "comboKeys"
    #[test]
    fn lists_the_keys_in_a_fixed_order() {
        assert_eq!(
            combo_keys(&Combo::new("KeyM").with_mod().with_shift()),
            ["Mod", "Shift", "M"]
        );
        assert_eq!(
            combo_keys(&Combo::new("ArrowUp").with_ctrl().with_alt()),
            ["Ctrl", "Alt", "↑"]
        );
        assert_eq!(
            combo_keys(&Combo::new("Escape").with_shift()),
            ["Shift", "Esc"]
        );
    }

    // keymap.test.ts "ariaKeys"
    #[test]
    fn follows_the_keys_for_aria() {
        assert_eq!(
            aria_keys(&Combo::new("Digit9").with_mod().with_shift(), false),
            "Control+Shift+9"
        );
        assert_eq!(
            aria_keys(&Combo::new("KeyJ").with_mod().with_alt(), true),
            "Meta+Alt+J"
        );
    }

    #[test]
    fn combo_text_per_platform() {
        let c = Combo::new("KeyM").with_mod().with_shift();
        assert_eq!(combo_text(&c, Platform::Windows), "Ctrl+Shift+M");
        assert_eq!(combo_text(&c, Platform::Linux), "Ctrl+Shift+M");
        assert_eq!(combo_text(&c, Platform::Mac), "⌘⇧M");
        assert_eq!(global_ptt_combo("Backquote", false), "Ctrl+Shift+`");
        assert_eq!(global_ptt_combo("Backquote", true), "⌘⇧`");
    }
}
