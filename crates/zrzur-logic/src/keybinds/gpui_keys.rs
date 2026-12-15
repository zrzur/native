//! Not a web file: the bridge between the web's key notation and GPUI's.
//!
//! - [`to_gpui_keystrokes`] turns a web key sequence ("MS:KeyK" table keys,
//!   or "Control+Shift+KeyK" / "Mod+Alt+ArrowUp" as `aria-keyshortcuts` and
//!   the shortcuts code write them; several strokes separated by spaces)
//!   into GPUI keystroke notation ("ctrl-shift-k", "cmd-shift-k" on macOS,
//!   strokes separated by a space) for `gpui::KeyBinding::new`.
//! - [`combo_to_gpui`] does it for one [`Combo`] (a shortcut's keys now).
//! - [`key_like_from_gpui`] turns a GPUI key press back into the web's
//!   [`KeyLike`], so the matching here (`shortcut_for`, the keybind context)
//!   can run on native key events.
//!
//! GPUI writes modifiers in the order ctrl, alt, platform (cmd / win /
//! super), shift; keys are lower case ("k", "up", "pageup", "escape", "f8",
//! "`", "/").

use super::keymap::{Combo, KeyLike, Platform, normalize};

/// The GPUI key name of a physical key code (`KeyboardEvent.code`), if GPUI
/// has one. Numpad keys map to their main-keyboard twins (GPUI does not
/// tell them apart).
pub fn code_to_gpui_key(code: &str) -> Option<String> {
    if let Some(l) = code.strip_prefix("Key")
        && l.len() == 1
        && l.as_bytes()[0].is_ascii_uppercase()
    {
        return Some(l.to_ascii_lowercase());
    }
    for prefix in ["Digit", "Numpad"] {
        if let Some(d) = code.strip_prefix(prefix)
            && d.len() == 1
            && d.as_bytes()[0].is_ascii_digit()
        {
            return Some(d.to_string());
        }
    }
    if let Some(n) = code.strip_prefix('F')
        && let Ok(n) = n.parse::<u32>()
        && (1..=35).contains(&n)
        && !code[1..].starts_with('0')
    {
        return Some(format!("f{n}"));
    }
    let name = match code {
        "ArrowUp" => "up",
        "ArrowDown" => "down",
        "ArrowLeft" => "left",
        "ArrowRight" => "right",
        "PageUp" => "pageup",
        "PageDown" => "pagedown",
        "Home" => "home",
        "End" => "end",
        "Insert" => "insert",
        "Delete" => "delete",
        "Backspace" => "backspace",
        "Escape" => "escape",
        "Enter" | "NumpadEnter" => "enter",
        "Tab" => "tab",
        "Space" => "space",
        "Backquote" => "`",
        "Minus" | "NumpadSubtract" => "-",
        "Equal" => "=",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Backslash" | "IntlBackslash" => "\\",
        "Semicolon" => ";",
        "Quote" => "'",
        "Comma" | "NumpadComma" => ",",
        "Period" | "NumpadDecimal" => ".",
        "Slash" | "NumpadDivide" => "/",
        "NumpadAdd" => "+",
        "NumpadMultiply" => "*",
        "BrowserBack" => "back",
        "BrowserForward" => "forward",
        _ => return None,
    };
    Some(name.to_string())
}

/// The physical key code for a GPUI key name (the reverse of
/// [`code_to_gpui_key`]; numpad keys come back as main-keyboard codes).
pub fn gpui_key_to_code(key: &str) -> Option<String> {
    let mut chars = key.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if c.is_ascii_alphabetic() {
            return Some(format!("Key{}", c.to_ascii_uppercase()));
        }
        if c.is_ascii_digit() {
            return Some(format!("Digit{c}"));
        }
    }
    if let Some(n) = key.strip_prefix('f')
        && let Ok(n) = n.parse::<u32>()
        && (1..=35).contains(&n)
    {
        return Some(format!("F{n}"));
    }
    let code = match key {
        "up" => "ArrowUp",
        "down" => "ArrowDown",
        "left" => "ArrowLeft",
        "right" => "ArrowRight",
        "pageup" => "PageUp",
        "pagedown" => "PageDown",
        "home" => "Home",
        "end" => "End",
        "insert" => "Insert",
        "delete" => "Delete",
        "backspace" => "Backspace",
        "escape" => "Escape",
        "enter" => "Enter",
        "tab" => "Tab",
        "space" => "Space",
        "`" => "Backquote",
        "-" => "Minus",
        "=" => "Equal",
        "[" => "BracketLeft",
        "]" => "BracketRight",
        "\\" => "Backslash",
        ";" => "Semicolon",
        "'" => "Quote",
        "," => "Comma",
        "." => "Period",
        "/" => "Slash",
        "+" => "NumpadAdd",
        "*" => "NumpadMultiply",
        "back" => "BrowserBack",
        "forward" => "BrowserForward",
        _ => return None,
    };
    Some(code.to_string())
}

/// GPUI's name for the platform modifier on this system.
fn platform_modifier(sys: Platform) -> &'static str {
    match sys {
        Platform::Mac => "cmd",
        Platform::Windows => "win",
        Platform::Linux => "super",
    }
}

#[derive(Default)]
struct Mods {
    ctrl: bool,
    alt: bool,
    platform: bool,
    shift: bool,
}

fn write_stroke(m: &Mods, key: &str, sys: Platform) -> String {
    let mut out = String::new();
    if m.ctrl {
        out.push_str("ctrl-");
    }
    if m.alt {
        out.push_str("alt-");
    }
    if m.platform {
        out.push_str(platform_modifier(sys));
        out.push('-');
    }
    if m.shift {
        out.push_str("shift-");
    }
    out.push_str(key);
    out
}

/// One combination as one GPUI keystroke: `mod` is Cmd on a Mac and Ctrl
/// elsewhere; a Mac's Control is "ctrl" (read as Ctrl off a Mac, as the web
/// does). `None` when GPUI has no name for the key.
pub fn combo_to_gpui(combo: &Combo, sys: impl Into<Platform>) -> Option<String> {
    let sys = sys.into();
    let mac = sys == Platform::Mac;
    let c = normalize(combo, sys);
    let key = code_to_gpui_key(&c.code)?;
    let m = Mods {
        ctrl: (mac && c.ctrl) || (!mac && c.r#mod),
        alt: c.alt,
        platform: mac && c.r#mod,
        shift: c.shift,
    };
    Some(write_stroke(&m, &key, sys))
}

/// A key part of a "+"-joined stroke: a code ("KeyK", "ArrowUp"), or a
/// single printed letter or digit ("K", "9", as `aria_keys` writes them).
fn key_part_to_gpui(part: &str) -> Option<String> {
    code_to_gpui_key(part).or_else(|| {
        let mut chars = part.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) if c.is_ascii_alphanumeric() => {
                Some(c.to_ascii_lowercase().to_string())
            }
            _ => gpui_key_to_code(&part.to_ascii_lowercase())
                .and_then(|code| code_to_gpui_key(&code)),
        }
    })
}

/// One web stroke ("MS:KeyK" or "Control+Shift+KeyK") as GPUI notation.
pub fn stroke_to_gpui(stroke: &str, sys: impl Into<Platform>) -> Option<String> {
    let sys = sys.into();
    let mac = sys == Platform::Mac;
    let stroke = stroke.trim();
    if stroke.is_empty() {
        return None;
    }
    // a table key: flags ":" code
    if let Some((flags, code)) = stroke.split_once(':')
        && flags.chars().all(|f| matches!(f, 'M' | 'C' | 'S' | 'A'))
        && !code.is_empty()
    {
        return combo_to_gpui(&super::keymap::parse(stroke), sys);
    }
    // "+"-joined: modifiers, then the key (a lone "+" key is "NumpadAdd")
    let (mods_part, key_part) = match stroke.rsplit_once('+') {
        Some((head, "")) => (head.strip_suffix('+').unwrap_or(head), "+"),
        Some((head, key)) => (head, key),
        None => ("", stroke),
    };
    let mut m = Mods::default();
    for name in mods_part.split('+').filter(|s| !s.is_empty()) {
        match name.to_ascii_lowercase().as_str() {
            "mod" | "cmdorctrl" | "secondary" => {
                if mac {
                    m.platform = true
                } else {
                    m.ctrl = true
                }
            }
            "control" | "ctrl" => m.ctrl = true,
            "meta" | "cmd" | "command" | "super" | "win" | "os" | "platform" => m.platform = true,
            "alt" | "option" | "opt" => m.alt = true,
            "shift" => m.shift = true,
            _ => return None,
        }
    }
    let key = if key_part == "+" {
        "+".to_string()
    } else {
        key_part_to_gpui(key_part)?
    };
    Some(write_stroke(&m, &key, sys))
}

/// A web key sequence as GPUI keystroke notation: each stroke converted,
/// strokes separated by one space ("ctrl-k ctrl-c"). `None` when any stroke
/// can't be written for GPUI.
pub fn to_gpui_keystrokes(sequence: &str, sys: impl Into<Platform>) -> Option<String> {
    let sys = sys.into();
    let strokes: Option<Vec<String>> = sequence
        .split_whitespace()
        .map(|s| stroke_to_gpui(s, sys))
        .collect();
    strokes.filter(|s| !s.is_empty()).map(|s| s.join(" "))
}

/// A GPUI key press as the web's [`KeyLike`]: `key` is GPUI's
/// `keystroke.key`, `key_char` its `key_char` (the text typed, if any);
/// `platform_mod` is Cmd on a Mac and the Windows/Super key elsewhere.
/// `None` for keys without a web code.
#[allow(clippy::too_many_arguments)]
pub fn key_like_from_gpui(
    key: &str,
    key_char: Option<&str>,
    control: bool,
    alt: bool,
    shift: bool,
    platform_mod: bool,
    repeat: bool,
) -> Option<KeyLike> {
    let code = gpui_key_to_code(key)?;
    // the web's `event.key`: the character typed, or the key's name
    let web_key = match key_char {
        Some(text) if !text.is_empty() => text.to_string(),
        _ => match code.as_str() {
            "Escape" | "Enter" | "Tab" | "Backspace" | "Delete" | "Home" | "End" | "PageUp"
            | "PageDown" | "Insert" | "ArrowUp" | "ArrowDown" | "ArrowLeft" | "ArrowRight" => {
                code.clone()
            }
            c if c.starts_with('F')
                && c.len() > 1
                && c[1..].chars().all(|d| d.is_ascii_digit()) =>
            {
                code.clone()
            }
            _ if key.chars().count() == 1 => {
                if shift {
                    key.to_uppercase()
                } else {
                    key.to_string()
                }
            }
            _ => String::new(),
        },
    };
    Some(KeyLike {
        code,
        key: web_key,
        ctrl_key: control,
        meta_key: platform_mod,
        shift_key: shift,
        alt_key: alt,
        is_composing: false,
        key_code: 0,
        repeat,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keybinds::active::shortcut_for;
    use crate::keybinds::keymap::{REMAPPABLE, ShortcutId, default_combo, default_table};

    const WIN: Platform = Platform::Windows;
    const MAC: Platform = Platform::Mac;
    const LINUX: Platform = Platform::Linux;

    #[test]
    fn table_keys_to_gpui() {
        assert_eq!(
            to_gpui_keystrokes("MS:KeyK", WIN).as_deref(),
            Some("ctrl-shift-k")
        );
        assert_eq!(
            to_gpui_keystrokes("MS:KeyK", MAC).as_deref(),
            Some("cmd-shift-k")
        );
        assert_eq!(
            to_gpui_keystrokes("MC:KeyS", MAC).as_deref(),
            Some("ctrl-cmd-s")
        );
        assert_eq!(
            to_gpui_keystrokes("MC:KeyS", WIN).as_deref(),
            Some("ctrl-s")
        );
        assert_eq!(
            to_gpui_keystrokes("MA:ArrowUp", WIN).as_deref(),
            Some("ctrl-alt-up")
        );
        assert_eq!(
            to_gpui_keystrokes("AS:ArrowRight", LINUX).as_deref(),
            Some("alt-shift-right")
        );
        assert_eq!(
            to_gpui_keystrokes("S:Escape", WIN).as_deref(),
            Some("shift-escape")
        );
        assert_eq!(to_gpui_keystrokes("M:Slash", MAC).as_deref(), Some("cmd-/"));
        assert_eq!(to_gpui_keystrokes(":F8", WIN).as_deref(), Some("f8"));
        assert_eq!(
            to_gpui_keystrokes("AS:Backslash", WIN).as_deref(),
            Some("alt-shift-\\")
        );
    }

    #[test]
    fn plus_notation_to_gpui() {
        assert_eq!(
            to_gpui_keystrokes("Control+Shift+KeyK", WIN).as_deref(),
            Some("ctrl-shift-k")
        );
        assert_eq!(
            to_gpui_keystrokes("Control+Shift+9", WIN).as_deref(),
            Some("ctrl-shift-9")
        );
        assert_eq!(
            to_gpui_keystrokes("Meta+Alt+J", MAC).as_deref(),
            Some("alt-cmd-j")
        );
        assert_eq!(
            to_gpui_keystrokes("Mod+Shift+KeyM", MAC).as_deref(),
            Some("cmd-shift-m")
        );
        assert_eq!(
            to_gpui_keystrokes("Mod+Shift+KeyM", LINUX).as_deref(),
            Some("ctrl-shift-m")
        );
        assert_eq!(
            to_gpui_keystrokes("Shift+Escape", WIN).as_deref(),
            Some("shift-escape")
        );
        assert_eq!(to_gpui_keystrokes("Control+Plus", WIN), None);
        assert_eq!(to_gpui_keystrokes("Hyper+KeyK", WIN), None);
    }

    #[test]
    fn sequences_are_separated_by_a_space() {
        assert_eq!(
            to_gpui_keystrokes("Control+KeyK Control+KeyC", WIN).as_deref(),
            Some("ctrl-k ctrl-c")
        );
        assert_eq!(
            to_gpui_keystrokes("M:KeyK  M:KeyC", MAC).as_deref(),
            Some("cmd-k cmd-c")
        );
        assert_eq!(to_gpui_keystrokes("   ", WIN), None);
        assert_eq!(to_gpui_keystrokes("M:KeyK M:Nope", WIN), None);
    }

    #[test]
    fn every_default_has_a_gpui_keystroke() {
        for sys in Platform::ALL {
            for &id in REMAPPABLE {
                assert!(
                    combo_to_gpui(&default_combo(id, sys), sys).is_some(),
                    "{sys:?} {id:?}"
                );
            }
        }
        assert_eq!(
            combo_to_gpui(&default_combo(ShortcutId::NavigationServerUp, LINUX), LINUX).as_deref(),
            Some("alt-pageup")
        );
    }

    #[test]
    fn gpui_presses_match_the_web_shortcuts() {
        let press = |key, ch, ctrl, alt, shift, cmd| {
            key_like_from_gpui(key, ch, ctrl, alt, shift, cmd, false).unwrap()
        };
        let win = default_table(WIN);
        let mac = default_table(MAC);
        assert_eq!(
            shortcut_for(
                &win,
                &press("m", None, true, false, true, false),
                WIN,
                None,
                false
            ),
            Some(ShortcutId::ToggleMute)
        );
        assert_eq!(
            shortcut_for(
                &mac,
                &press("m", None, false, false, true, true),
                MAC,
                None,
                false
            ),
            Some(ShortcutId::ToggleMute)
        );
        assert_eq!(
            shortcut_for(
                &win,
                &press("up", None, false, true, false, false),
                WIN,
                None,
                false
            ),
            Some(ShortcutId::NavigationChannelUp)
        );
        // German layout: Ctrl+Shift+7 types "/"
        assert_eq!(
            shortcut_for(
                &win,
                &press("7", Some("/"), true, false, true, false),
                WIN,
                None,
                false
            ),
            Some(ShortcutId::OpenShortcuts)
        );
        assert_eq!(
            press("escape", None, false, false, false, false).key,
            "Escape"
        );
        assert_eq!(press("a", None, false, false, true, false).key, "A");
        assert!(key_like_from_gpui("hyper", None, false, false, false, false, false).is_none());
    }

    #[test]
    fn round_trip_codes() {
        for code in [
            "KeyA",
            "Digit0",
            "F12",
            "ArrowUp",
            "PageDown",
            "Escape",
            "Space",
            "Backquote",
            "Slash",
            "Backslash",
        ] {
            let key = code_to_gpui_key(code).unwrap();
            assert_eq!(gpui_key_to_code(&key).as_deref(), Some(code), "{code}");
        }
    }
}
