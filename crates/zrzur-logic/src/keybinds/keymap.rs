//! `components/keybinds/keymap.ts`: the app's shortcuts a person can change,
//! as one lookup table (defaults and matching).
//!
//! A combination is a physical key (`KeyboardEvent.code`, so it stays the
//! same on Arabic, German or any other layout) plus modifiers. `mod` is the
//! main shortcut key: Ctrl, or Command on a Mac. `ctrl` is the Mac's Control
//! key; on other systems it is read as `mod`, so a combination synced from a
//! Mac still works on Windows. Written short as a table key: "MS:KeyM" is
//! Ctrl/Cmd+Shift+M (M mod, C Mac Control, S Shift, A Alt).
//!
//! Each system has its own full set: macOS, Windows and Linux. A default is
//! written "windows|mac|linux"; an empty or missing part is the Windows one.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

fn is_false(value: &bool) -> bool {
    !*value
}

/// `Combo`: a physical key plus modifiers. Serialises like the web value
/// (`{ code, mod?, ctrl?, shift?, alt? }`, unset flags left out).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Combo {
    pub code: String,
    /// Ctrl, or Command on a Mac.
    #[serde(default, skip_serializing_if = "is_false")]
    pub r#mod: bool,
    /// The Mac's Control key (read as `mod` elsewhere).
    #[serde(default, skip_serializing_if = "is_false")]
    pub ctrl: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub shift: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub alt: bool,
}

impl Combo {
    /// A combination of `code` without modifiers.
    pub fn new(code: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            ..Self::default()
        }
    }
    pub fn with_mod(mut self) -> Self {
        self.r#mod = true;
        self
    }
    pub fn with_ctrl(mut self) -> Self {
        self.ctrl = true;
        self
    }
    pub fn with_shift(mut self) -> Self {
        self.shift = true;
        self
    }
    pub fn with_alt(mut self) -> Self {
        self.alt = true;
        self
    }
}

/// `Platform`: the system whose conventions and reserved keys apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Mac,
    Windows,
    Linux,
}

impl Platform {
    pub const ALL: [Platform; 3] = [Platform::Mac, Platform::Windows, Platform::Linux];

    pub fn as_str(self) -> &'static str {
        match self {
            Platform::Mac => "mac",
            Platform::Windows => "windows",
            Platform::Linux => "linux",
        }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "mac" => Some(Platform::Mac),
            "windows" => Some(Platform::Windows),
            "linux" => Some(Platform::Linux),
            _ => None,
        }
    }

    /// The system this build runs on (the desktop app's `process.platform`).
    pub fn current() -> Self {
        if cfg!(target_os = "macos") || cfg!(target_os = "ios") {
            Platform::Mac
        } else if cfg!(target_os = "windows") {
            Platform::Windows
        } else if cfg!(any(
            target_os = "linux",
            target_os = "freebsd",
            target_os = "openbsd"
        )) {
            Platform::Linux
        } else {
            Platform::Windows
        }
    }
}

/// The web's `Sys` older form: `true` = Mac, `false` = Windows.
impl From<bool> for Platform {
    fn from(mac: bool) -> Self {
        if mac {
            Platform::Mac
        } else {
            Platform::Windows
        }
    }
}

/// `platformOf`: kept for parity (a `Sys` is a [`Platform`] here).
pub fn platform_of(sys: impl Into<Platform>) -> Platform {
    sys.into()
}

/// `macOf`: whether Command takes the place of Ctrl on this system.
pub fn mac_of(sys: impl Into<Platform>) -> bool {
    sys.into() == Platform::Mac
}

macro_rules! shortcut_ids {
    ($($variant:ident => $id:literal, $default:literal;)*) => {
        /// `ShortcutId`: a shortcut a person can change. Declared in the
        /// order of `DEFAULTS` (so `Ord` is the shortcuts screen's order).
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum ShortcutId {
            $($variant,)*
        }

        impl ShortcutId {
            /// `REMAPPABLE`: every shortcut that can be changed, in the
            /// order the shortcuts screen shows them.
            pub const ALL: &'static [ShortcutId] = &[$(ShortcutId::$variant,)*];

            /// The web id (`"toggle_mute"`, ...).
            pub fn as_str(self) -> &'static str {
                match self {
                    $(ShortcutId::$variant => $id,)*
                }
            }

            /// `isShortcutId`: the shortcut with this web id, if this
            /// version knows it.
            #[allow(clippy::should_implement_trait)]
            pub fn from_str(id: &str) -> Option<Self> {
                match id {
                    $($id => Some(ShortcutId::$variant),)*
                    _ => None,
                }
            }

            /// The default as written in `DEFAULTS` ("windows|mac|linux").
            pub fn default_spec(self) -> &'static str {
                match self {
                    $(ShortcutId::$variant => $default,)*
                }
            }
        }
    };
}

shortcut_ids! {
    ToggleMute => "toggle_mute", "MS:KeyM";
    ToggleDeafen => "toggle_deafen", "MS:KeyD";
    CreatePoll => "create_poll", "MS:Digit8";
    NavigationChannelUp => "navigation_channel_up", "A:ArrowUp";
    NavigationChannelDown => "navigation_channel_down", "A:ArrowDown";
    // Linux: Ctrl+Alt+arrows switch workspaces on GNOME, KDE and others
    NavigationServerUp => "navigation_server_up", "MA:ArrowUp||A:PageUp";
    NavigationServerDown => "navigation_server_down", "MA:ArrowDown||A:PageDown";
    NavigationUnreadUp => "navigation_unread_up", "AS:ArrowUp";
    NavigationUnreadDown => "navigation_unread_down", "AS:ArrowDown";
    ChatMarkServerAsRead => "chat_mark_server_as_read", "S:Escape";
    OpenEvents => "open_events", "MS:Digit9";
    ToggleStreamer => "toggle_streamer", "MS:KeyL";
    ToggleSoundboard => "toggle_soundboard", "MS:Digit6|MC:KeyS";
    // On a Mac, Command+Shift+4 and 5 take screenshots.
    ViewSaved => "view_saved", "MS:Digit4|MC:KeyB";
    ViewReminders => "view_reminders", "MS:Digit5|MC:KeyR";
    SaveClip => "save_clip", "MS:Digit3|MC:KeyK";
    OpenShortcuts => "open_shortcuts", "M:Slash";
    // Linux: Ctrl+Shift+U starts a Unicode character in IBus (GNOME)
    UploadFile => "upload_file", "MS:KeyU||MA:KeyU";
    OpenEmojiPicker => "open_emoji_picker", "M:KeyE";
    SearchChannel => "search_channel", "M:KeyF";
    // not Ctrl+I (italic in the message box)
    ViewMentions => "view_mentions", "MS:KeyF|MC:KeyI";
    LeaveCall => "leave_call", "MS:KeyH";
    OpenQuickSwitcher => "open_quick_switcher", "M:KeyK";
    // in-app tabs (P7-19): Alt+Shift on Windows and Linux, Command+Control on a Mac
    TabNew => "tab_new", "AS:KeyT|MC:KeyT";
    TabClose => "tab_close", "AS:KeyW|MC:KeyW";
    TabNext => "tab_next", "AS:ArrowRight|MC:ArrowRight";
    TabPrevious => "tab_previous", "AS:ArrowLeft|MC:ArrowLeft";
    TabPin => "tab_pin", "AS:KeyP|MC:KeyP";
    TabSplit => "tab_split", "AS:Backslash|MC:Backslash";
    TabSplitFocus => "tab_split_focus", "AS:KeyO|MC:KeyO";
    TabSwap => "tab_swap", "AS:KeyX|MC:KeyX";
    TabReopen => "tab_reopen", "AS:KeyZ|MC:KeyZ";
    TabDuplicate => "tab_duplicate", "AS:KeyD|MC:KeyD";
}

/// `REMAPPABLE`.
pub const REMAPPABLE: &[ShortcutId] = ShortcutId::ALL;

/// `CustomCombos`: a person's own combinations.
pub type CustomCombos = BTreeMap<ShortcutId, Combo>;

/// `parse`: a combination from its table key.
pub fn parse(key: &str) -> Combo {
    let mut parts = key.split(':');
    let flags = parts.next().unwrap_or("");
    let code = parts.next().unwrap_or("");
    Combo {
        code: code.to_string(),
        r#mod: flags.contains('M'),
        ctrl: flags.contains('C'),
        shift: flags.contains('S'),
        alt: flags.contains('A'),
    }
}

/// `defaultCombo`: the combination a shortcut has when nobody changed it.
pub fn default_combo(id: ShortcutId, sys: impl Into<Platform>) -> Combo {
    let mut parts = id.default_spec().split('|');
    let windows = parts.next().unwrap_or("");
    let mac = parts.next().unwrap_or("");
    let linux = parts.next().unwrap_or("");
    let key = match sys.into() {
        Platform::Mac if !mac.is_empty() => mac,
        Platform::Linux if !linux.is_empty() => linux,
        _ => windows,
    };
    parse(key)
}

/// `normalize`: the same combination with only the fields that are set,
/// for this system.
pub fn normalize(combo: &Combo, sys: impl Into<Platform>) -> Combo {
    parse(&key_of(combo, sys))
}

/// `keyOf`: the table key for a combination on this system.
pub fn key_of(c: &Combo, sys: impl Into<Platform>) -> String {
    let mac = mac_of(sys);
    let m = c.r#mod || (!mac && c.ctrl);
    format!(
        "{}{}{}{}:{}",
        if m { "M" } else { "" },
        if mac && c.ctrl { "C" } else { "" },
        if c.shift { "S" } else { "" },
        if c.alt { "A" } else { "" },
        c.code
    )
}

/// `Keymap`: the compiled lookup table.
#[derive(Clone, Debug, PartialEq)]
pub struct Keymap {
    /// Table key of a combination to the shortcut that has it.
    pub by_combo: HashMap<String, ShortcutId>,
    /// The combination each shortcut has now (every id is present).
    pub by_id: BTreeMap<ShortcutId, Combo>,
    /// Shortcuts the person changed.
    pub custom: BTreeSet<ShortcutId>,
    /// Shortcuts on the same keys as another one on this system, both ways.
    pub conflicts: BTreeMap<ShortcutId, ShortcutId>,
    /// Whether Ctrl+/ is still the default (then it also matches by "/").
    pub slash_default: bool,
}

impl Keymap {
    /// `byId[id]`.
    pub fn combo(&self, id: ShortcutId) -> &Combo {
        // every id is filled by `default_table` / `compile_keymap`
        &self.by_id[&id]
    }
}

/// `defaultTable`: the table with every default, for this system.
pub fn default_table(sys: impl Into<Platform>) -> Keymap {
    let sys = sys.into();
    let mut by_id = BTreeMap::new();
    let mut by_combo = HashMap::new();
    for &id in REMAPPABLE {
        let combo = default_combo(id, sys);
        by_combo.insert(key_of(&combo, sys), id);
        by_id.insert(id, combo);
    }
    Keymap {
        by_combo,
        by_id,
        custom: BTreeSet::new(),
        conflicts: BTreeMap::new(),
        slash_default: true,
    }
}

/// `KeyLike`: the parts of a key press the matching reads. `key` empty
/// stands for the web's `undefined`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyLike {
    /// `KeyboardEvent.code` (physical key, e.g. "KeyM").
    pub code: String,
    /// `KeyboardEvent.key` (the character or key name typed, e.g. "/").
    pub key: String,
    pub ctrl_key: bool,
    pub meta_key: bool,
    pub shift_key: bool,
    pub alt_key: bool,
    /// An IME composition is in progress.
    pub is_composing: bool,
    /// `keyCode` (229 = composing on some browsers); 0 when unknown.
    pub key_code: u32,
    /// A held key repeating.
    pub repeat: bool,
}

impl KeyLike {
    /// A press of `code` without modifiers.
    pub fn new(code: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            ..Self::default()
        }
    }
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = key.into();
        self
    }
    pub fn ctrl(mut self) -> Self {
        self.ctrl_key = true;
        self
    }
    pub fn meta(mut self) -> Self {
        self.meta_key = true;
        self
    }
    pub fn shift(mut self) -> Self {
        self.shift_key = true;
        self
    }
    pub fn alt(mut self) -> Self {
        self.alt_key = true;
        self
    }
    pub fn composing(mut self) -> Self {
        self.is_composing = true;
        self
    }
    pub fn repeating(mut self) -> Self {
        self.repeat = true;
        self
    }
}

/// `MODIFIER_CODE`: `/^(Control|Meta|Shift|Alt|OS)(Left|Right)?$/`.
pub fn is_modifier_code(code: &str) -> bool {
    let base = code
        .strip_suffix("Left")
        .or_else(|| code.strip_suffix("Right"))
        .unwrap_or(code);
    matches!(base, "Control" | "Meta" | "Shift" | "Alt" | "OS")
}

/// `eventCombo`: the combination of a key press, or `None` when it can't be one.
pub fn event_combo(event: &KeyLike, sys: impl Into<Platform>) -> Option<Combo> {
    let sys = sys.into();
    let mac = mac_of(sys);
    // the Windows key belongs to the system
    if event.code.is_empty() || is_modifier_code(&event.code) || (!mac && event.meta_key) {
        return None;
    }
    Some(normalize(
        &Combo {
            code: event.code.clone(),
            r#mod: if mac { event.meta_key } else { event.ctrl_key },
            ctrl: mac && event.ctrl_key,
            shift: event.shift_key,
            alt: event.alt_key,
        },
        sys,
    ))
}

/// `matchShortcut`: which shortcut this key press is, if any. The person's
/// own combination is looked up first; on a miss or a default hit, a Ctrl
/// press that types "/" is Ctrl+/ (German, Spanish, Italian and Nordic
/// layouts: Shift+7).
pub fn match_shortcut(
    map: &Keymap,
    event: &KeyLike,
    sys: impl Into<Platform>,
) -> Option<ShortcutId> {
    let sys = sys.into();
    let mac = mac_of(sys);
    // a character being composed (Chinese, Japanese input) is never a shortcut
    if event.is_composing || event.key_code == 229 {
        return None;
    }
    let hit =
        event_combo(event, sys).and_then(|combo| map.by_combo.get(&key_of(&combo, sys)).copied());
    if let Some(hit) = hit
        && map.custom.contains(&hit)
    {
        return Some(hit);
    }
    if (if mac { event.meta_key } else { event.ctrl_key }) && !event.alt_key && event.key == "/" {
        return map.slash_default.then_some(ShortcutId::OpenShortcuts);
    }
    hit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip_and_count() {
        assert_eq!(REMAPPABLE.len(), 33);
        for &id in REMAPPABLE {
            assert_eq!(ShortcutId::from_str(id.as_str()), Some(id));
            assert_eq!(
                serde_json::to_value(id).unwrap(),
                serde_json::json!(id.as_str())
            );
        }
        assert_eq!(ShortcutId::from_str("nope"), None);
    }

    #[test]
    fn combo_serialises_like_the_web() {
        let c = Combo::new("KeyM").with_mod().with_shift();
        assert_eq!(
            serde_json::to_value(&c).unwrap(),
            serde_json::json!({"code": "KeyM", "mod": true, "shift": true})
        );
        let back: Combo = serde_json::from_value(serde_json::json!({"code": "F8"})).unwrap();
        assert_eq!(back, Combo::new("F8"));
    }

    #[test]
    fn table_keys() {
        assert_eq!(
            key_of(
                &Combo::new("KeyK").with_ctrl().with_shift(),
                Platform::Windows
            ),
            "MS:KeyK"
        );
        assert_eq!(
            key_of(&Combo::new("KeyK").with_ctrl().with_shift(), Platform::Mac),
            "CS:KeyK"
        );
        assert_eq!(
            default_combo(ShortcutId::UploadFile, Platform::Mac),
            Combo::new("KeyU").with_mod().with_shift()
        );
        assert_eq!(
            default_combo(ShortcutId::UploadFile, Platform::Linux),
            Combo::new("KeyU").with_mod().with_alt()
        );
        assert_eq!(
            default_combo(ShortcutId::ToggleSoundboard, Platform::Linux),
            Combo::new("Digit6").with_mod().with_shift()
        );
        assert!(
            is_modifier_code("ShiftLeft") && is_modifier_code("OS") && !is_modifier_code("KeyS")
        );
    }
}
