//! `components/keybinds/shortcuts.ts`: app-wide shortcuts that work on every
//! screen (voice and help), the push-to-talk key rules, whether a key press
//! goes into a text field, and which system's shortcut set applies.

use super::keymap::{KeyLike, Keymap, Platform, ShortcutId};

/// `GlobalShortcut`: the app-wide ones (the regex
/// `^(toggle_\w+|open_shortcuts|open_quick_switcher|save_clip|leave_call)$`).
pub fn is_global_shortcut(id: ShortcutId) -> bool {
    let s = id.as_str();
    s.starts_with("toggle_")
        || matches!(
            s,
            "open_shortcuts" | "open_quick_switcher" | "save_clip" | "leave_call"
        )
}

/// `matchGlobalShortcut`: which app-wide shortcut this key press is, if any
/// (with the person's own keys). `shortcut` is the result of
/// [`super::active::shortcut_for`] for this press.
pub fn match_global_shortcut(shortcut: Option<ShortcutId>) -> Option<ShortcutId> {
    shortcut.filter(|id| is_global_shortcut(*id))
}

/// [`match_global_shortcut`] straight from a key press and a table (no text
/// field focused, shortcuts not paused).
pub fn match_global_shortcut_in(
    map: &Keymap,
    event: &KeyLike,
    sys: impl Into<Platform>,
) -> Option<ShortcutId> {
    match_global_shortcut(super::active::shortcut_for(
        map,
        event,
        sys.into(),
        None,
        false,
    ))
}

/// What has the keyboard focus when a key is pressed (the web reads it from
/// `event.target`): the kind of element, and whether it is editable text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyTarget {
    pub kind: TargetKind,
    /// `isContentEditable`, or inside `[contenteditable]` (the message box is
    /// a CodeMirror editor: this is true there).
    pub editable: bool,
    /// Lines of the message editor around the target (`.cm-content .cm-line`),
    /// 0 when it is not in one.
    pub editor_lines: usize,
}

/// The element kinds the web's checks tell apart.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum TargetKind {
    /// `<input type=...>` with its type ("text", "checkbox", ...).
    Input(String),
    TextArea,
    Select,
    /// `MDUI-TEXT-FIELD`
    TextField,
    /// Any other element (a button, the page, the message editor's div).
    #[default]
    Element,
}

impl KeyTarget {
    /// A plain text field (`<input type="text">`).
    pub fn text_input() -> Self {
        Self {
            kind: TargetKind::Input("text".into()),
            ..Self::default()
        }
    }
    /// The message box (a CodeMirror editor with `lines` lines).
    pub fn message_editor(lines: usize) -> Self {
        Self {
            kind: TargetKind::Element,
            editable: true,
            editor_lines: lines,
        }
    }
    /// A button or any other element that takes no text.
    pub fn element() -> Self {
        Self::default()
    }
    /// `instanceof HTMLInputElement || instanceof HTMLTextAreaElement`.
    pub fn is_input_or_textarea(&self) -> bool {
        matches!(self.kind, TargetKind::Input(_) | TargetKind::TextArea)
    }
}

/// `NOT_TYPING_INPUTS`
const NOT_TYPING_INPUTS: &[&str] = &[
    "button", "checkbox", "radio", "range", "color", "file", "submit", "reset", "image",
];

/// `isTypingTarget`: whether a key press goes into a text field (then push to
/// talk and single key shortcuts must leave it alone).
pub fn is_typing_target(target: Option<&KeyTarget>) -> bool {
    let Some(target) = target else {
        return false;
    };
    match &target.kind {
        TargetKind::Input(kind) => !NOT_TYPING_INPUTS.contains(&kind.as_str()),
        TargetKind::TextArea | TargetKind::Select | TargetKind::TextField => true,
        TargetKind::Element => target.editable,
    }
}

/// `VoiceInputMode`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceInputMode {
    Voice,
    Ptt,
}

/// `transmitting`: whether the microphone may send sound right now.
pub fn transmitting(mode: VoiceInputMode, held: bool) -> bool {
    mode == VoiceInputMode::Voice || held
}

/// `pttKeyAllowed`: whether a key can be used for push to talk (not the
/// keys that keep their own job: leaving, moving focus, sending, modifiers).
pub fn ptt_key_allowed(code: &str) -> bool {
    !code.is_empty()
        && !matches!(
            code,
            "Escape" | "Tab" | "Enter" | "NumpadEnter" | "Backspace"
        )
        && !super::keymap::is_modifier_code(code)
}

/// `PlatformSource`: what the browser or the desktop app tells.
#[derive(Clone, Debug, Default)]
pub struct PlatformSource {
    /// `navigator.userAgentData.platform`
    pub ua_platform: Option<String>,
    /// `navigator.platform`
    pub platform: Option<String>,
    pub user_agent: Option<String>,
    /// The desktop app's `process.platform`: "darwin", "win32", "linux"
    pub desktop: Option<String>,
}

/// `platformFrom`: which system's shortcuts apply. iPhones and iPads use the
/// Mac set; ChromeOS and anything unknown the Windows set.
pub fn platform_from(source: &PlatformSource) -> Platform {
    match source.desktop.as_deref() {
        Some("darwin") => return Platform::Mac,
        Some("win32") => return Platform::Windows,
        Some("linux" | "freebsd" | "openbsd") => return Platform::Linux,
        _ => {}
    }
    fn present(v: &Option<String>) -> Option<&str> {
        v.as_deref().filter(|s| !s.is_empty())
    }
    let text = [&source.ua_platform, &source.platform, &source.user_agent]
        .into_iter()
        .filter_map(present)
        .collect::<Vec<_>>()
        .join(" ");
    let first = present(&source.ua_platform)
        .or_else(|| present(&source.platform))
        .or(source.user_agent.as_deref())
        .unwrap_or("");
    for probe in [first.to_string(), text] {
        let p = probe.to_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| p.contains(w));
        if has(&["mac", "iphone", "ipad", "ipod", "ios"]) {
            return Platform::Mac;
        }
        if has(&["win"]) {
            return Platform::Windows;
        }
        if has(&["android", "cros"]) {
            return Platform::Windows;
        }
        if has(&["linux", "x11", "bsd"]) {
            return Platform::Linux;
        }
    }
    Platform::Windows
}

/// `detectPlatform`: this device's system (the native app knows it).
pub fn detect_platform() -> Platform {
    Platform::current()
}

/// `isMac`
pub fn is_mac() -> bool {
    detect_platform() == Platform::Mac
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keybinds::keymap::default_table;

    fn global(event: KeyLike, mac: bool) -> Option<ShortcutId> {
        let p = Platform::from(mac);
        match_global_shortcut_in(&default_table(p), &event, p)
    }

    #[test]
    fn opens_the_soundboard() {
        assert_eq!(
            global(KeyLike::new("Digit6").ctrl().shift(), false),
            Some(ShortcutId::ToggleSoundboard)
        );
        assert_eq!(
            global(KeyLike::new("KeyS").meta().ctrl(), true),
            Some(ShortcutId::ToggleSoundboard)
        );
        // Cmd+Shift+6 is the Mac's own screenshot key
        assert_eq!(global(KeyLike::new("Digit6").meta().shift(), true), None);
    }

    #[test]
    fn finds_mute_deafen_and_the_shortcuts_list() {
        assert_eq!(
            global(KeyLike::new("KeyM").ctrl().shift(), false),
            Some(ShortcutId::ToggleMute)
        );
        assert_eq!(
            global(KeyLike::new("KeyD").ctrl().shift(), false),
            Some(ShortcutId::ToggleDeafen)
        );
        assert_eq!(
            global(KeyLike::new("Slash").ctrl(), false),
            Some(ShortcutId::OpenShortcuts)
        );
    }

    #[test]
    fn uses_command_on_a_mac() {
        assert_eq!(
            global(KeyLike::new("KeyM").meta().shift(), true),
            Some(ShortcutId::ToggleMute)
        );
        assert_eq!(global(KeyLike::new("KeyM").ctrl().shift(), true), None);
    }

    #[test]
    fn needs_the_exact_modifiers() {
        assert_eq!(global(KeyLike::new("KeyM").ctrl(), false), None);
        assert_eq!(
            global(KeyLike::new("KeyM").ctrl().shift().alt(), false),
            None
        );
        assert_eq!(global(KeyLike::new("Slash").ctrl().shift(), false), None);
        assert_eq!(global(KeyLike::new("KeyM"), false), None);
    }

    #[test]
    fn matches_the_physical_key() {
        assert_eq!(
            global(KeyLike::new("KeyM").ctrl().shift().key("ة"), false),
            Some(ShortcutId::ToggleMute)
        );
    }

    #[test]
    fn slash_on_shift_7_layouts() {
        assert_eq!(
            global(KeyLike::new("Digit7").ctrl().shift().key("/"), false),
            Some(ShortcutId::OpenShortcuts)
        );
        assert_eq!(
            global(KeyLike::new("Digit7").meta().shift().key("/"), true),
            Some(ShortcutId::OpenShortcuts)
        );
        assert_eq!(
            global(KeyLike::new("Slash").ctrl().key("/"), false),
            Some(ShortcutId::OpenShortcuts)
        );
    }

    #[test]
    fn typing_targets() {
        assert!(is_typing_target(Some(&KeyTarget::text_input())));
        assert!(is_typing_target(Some(&KeyTarget {
            kind: TargetKind::TextArea,
            ..Default::default()
        })));
        assert!(is_typing_target(Some(&KeyTarget {
            kind: TargetKind::Select,
            ..Default::default()
        })));
        // a span inside a contenteditable
        assert!(is_typing_target(Some(&KeyTarget {
            editable: true,
            ..Default::default()
        })));
        assert!(!is_typing_target(Some(&KeyTarget::element())));
        assert!(!is_typing_target(None));
        for kind in ["checkbox", "range"] {
            assert!(!is_typing_target(Some(&KeyTarget {
                kind: TargetKind::Input(kind.into()),
                ..Default::default()
            })));
        }
    }

    #[test]
    fn transmitting_modes() {
        assert!(transmitting(VoiceInputMode::Voice, false));
        assert!(!transmitting(VoiceInputMode::Ptt, false));
        assert!(transmitting(VoiceInputMode::Ptt, true));
    }

    #[test]
    fn ptt_keys() {
        for code in ["Backquote", "KeyV", "F13", "CapsLock", "Space"] {
            assert!(ptt_key_allowed(code), "{code}");
        }
        for code in [
            "",
            "Escape",
            "Tab",
            "Enter",
            "NumpadEnter",
            "Backspace",
            "ControlLeft",
            "MetaRight",
            "ShiftLeft",
            "AltLeft",
        ] {
            assert!(!ptt_key_allowed(code), "{code}");
        }
    }

    fn src(desktop: Option<&str>, ua: Option<&str>, platform: Option<&str>) -> PlatformSource {
        PlatformSource {
            desktop: desktop.map(Into::into),
            ua_platform: ua.map(Into::into),
            platform: platform.map(Into::into),
            user_agent: None,
        }
    }

    // platformKeys.test.ts "platformFrom"
    #[test]
    fn platform_from_sources() {
        assert_eq!(
            platform_from(&src(Some("darwin"), None, Some("Win32"))),
            Platform::Mac
        );
        assert_eq!(
            platform_from(&src(Some("win32"), None, None)),
            Platform::Windows
        );
        assert_eq!(
            platform_from(&src(Some("linux"), None, Some("MacIntel"))),
            Platform::Linux
        );
        assert_eq!(
            platform_from(&src(None, Some("macOS"), None)),
            Platform::Mac
        );
        assert_eq!(
            platform_from(&src(None, Some("Windows"), None)),
            Platform::Windows
        );
        assert_eq!(
            platform_from(&src(None, Some("Linux"), None)),
            Platform::Linux
        );
        assert_eq!(
            platform_from(&src(None, None, Some("MacIntel"))),
            Platform::Mac
        );
        assert_eq!(
            platform_from(&src(None, None, Some("Win32"))),
            Platform::Windows
        );
        assert_eq!(
            platform_from(&src(None, None, Some("Linux x86_64"))),
            Platform::Linux
        );
        assert_eq!(platform_from(&src(None, None, Some("iPad"))), Platform::Mac);
        assert_eq!(platform_from(&PlatformSource::default()), Platform::Windows);
        assert_eq!(
            platform_from(&src(None, Some("Chrome OS"), None)),
            Platform::Windows
        );
        assert_eq!(
            platform_from(&src(None, Some("Android"), None)),
            Platform::Windows
        );
    }
}
