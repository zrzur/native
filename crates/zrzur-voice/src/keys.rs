//! Keys in games: push to talk and the call keys heard while another window
//! (a game) is in front, like the web's desktop bridge (`gameKeys.ts`,
//! `gameKeysWiring.ts`). On Windows a low-level keyboard and mouse hook
//! (`WH_KEYBOARD_LL`, `WH_MOUSE_LL`) on its own thread; nothing is ever
//! swallowed, logged or sent: only the chosen binds are matched, and only
//! while a [`KeyHook`] lives (the app keeps one only during a call).
//!
//! A bind is the web's text: modifiers then `KeyboardEvent.code`, joined
//! by `+` ("Ctrl+Shift+KeyV", "F13", "Mouse4").

use std::collections::HashSet;

/// One parsed bind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bind {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
    pub code: String,
}

impl Bind {
    /// `parseBind`: `None` for an empty or unknown bind.
    pub fn parse(text: &str) -> Option<Bind> {
        let mut bind = Bind { ctrl: false, alt: false, shift: false, meta: false, code: String::new() };
        for part in text.split('+').map(str::trim).filter(|p| !p.is_empty()) {
            match part {
                "Ctrl" | "Control" => bind.ctrl = true,
                "Alt" => bind.alt = true,
                "Shift" => bind.shift = true,
                "Meta" | "Win" | "Cmd" => bind.meta = true,
                code => bind.code = code.to_owned(),
            }
        }
        (!bind.code.is_empty() && (vk_of(&bind.code).is_some() || mouse_of(&bind.code).is_some())).then_some(bind)
    }
}

/// The Windows virtual key of a web `KeyboardEvent.code`.
pub fn vk_of(code: &str) -> Option<u32> {
    if let Some(c) = code.strip_prefix("Key").filter(|c| c.len() == 1) {
        let b = c.as_bytes()[0];
        return b.is_ascii_uppercase().then_some(b as u32);
    }
    if let Some(c) = code.strip_prefix("Digit").filter(|c| c.len() == 1) {
        let b = c.as_bytes()[0];
        return b.is_ascii_digit().then_some(b as u32);
    }
    if let Some(c) = code.strip_prefix("Numpad").and_then(|c| c.parse::<u32>().ok()).filter(|n| *n <= 9) {
        return Some(0x60 + c);
    }
    if let Some(n) = code.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=24).contains(n)) {
        return Some(0x6F + n);
    }
    Some(match code {
        "Space" => 0x20,
        "Tab" => 0x09,
        "Enter" => 0x0D,
        "Backspace" => 0x08,
        "Delete" => 0x2E,
        "Insert" => 0x2D,
        "Home" => 0x24,
        "End" => 0x23,
        "PageUp" => 0x21,
        "PageDown" => 0x22,
        "ArrowLeft" => 0x25,
        "ArrowUp" => 0x26,
        "ArrowRight" => 0x27,
        "ArrowDown" => 0x28,
        "Backquote" => 0xC0,
        "Minus" => 0xBD,
        "Equal" => 0xBB,
        "BracketLeft" => 0xDB,
        "BracketRight" => 0xDD,
        "Backslash" => 0xDC,
        "Semicolon" => 0xBA,
        "Quote" => 0xDE,
        "Comma" => 0xBC,
        "Period" => 0xBE,
        "Slash" => 0xBF,
        "CapsLock" => 0x14,
        "Pause" => 0x13,
        "ScrollLock" => 0x91,
        "NumpadMultiply" => 0x6A,
        "NumpadAdd" => 0x6B,
        "NumpadSubtract" => 0x6D,
        "NumpadDecimal" => 0x6E,
        "NumpadDivide" => 0x6F,
        _ => return None,
    })
}

/// The mouse buttons a bind may use: 3 middle, 4 and 5 the side buttons.
pub fn mouse_of(code: &str) -> Option<u8> {
    match code {
        "Mouse3" => Some(3),
        "Mouse4" => Some(4),
        "Mouse5" => Some(5),
        _ => None,
    }
}

/// What the hook matches against: the actions and their binds.
struct Table {
    /// which [`KeyHook`] put it there (a newer hook replaces it)
    serial: u64,
    binds: Vec<(String, Bind)>,
    /// actions whose key is down now (each down is told once)
    down: HashSet<String>,
    on: Box<dyn Fn(&str, bool, bool) + Send>,
}

impl Table {
    /// A key or button went down or up; `mods` = (ctrl, alt, shift, meta).
    fn feed(&mut self, vk: Option<u32>, mouse: Option<u8>, down: bool, mods: (bool, bool, bool, bool), away: bool) {
        for (action, bind) in &self.binds {
            let same_key = match (vk, mouse) {
                (Some(vk), _) => vk_of(&bind.code) == Some(vk),
                (_, Some(m)) => mouse_of(&bind.code) == Some(m),
                _ => false,
            };
            if !same_key {
                continue;
            }
            if down {
                let mods_match = (bind.ctrl, bind.alt, bind.shift, bind.meta) == mods;
                if mods_match && self.down.insert(action.clone()) {
                    (self.on)(action, true, away);
                }
            } else if self.down.remove(action) {
                // let go: whatever the modifiers do now
                (self.on)(action, false, away);
            }
        }
    }
}

/// The running hook; dropping it stops it (every held action is let go).
pub struct KeyHook {
    #[cfg(windows)]
    thread: u32,
    #[cfg(windows)]
    serial: u64,
}

static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Starts listening for `binds` (action, bind). `on(action, down, away)`
/// runs on the hook's thread (`away`: another app's window is in front):
/// keep it quick (set a flag, send on a channel).
pub fn start(binds: Vec<(String, Bind)>, on: impl Fn(&str, bool, bool) + Send + 'static) -> anyhow::Result<KeyHook> {
    let serial = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    imp::start(Table { serial, binds, down: HashSet::new(), on: Box::new(on) })
}

#[cfg(windows)]
mod imp {
    use super::{KeyHook, Table};
    use parking_lot::Mutex;
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, HC_ACTION, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, PostThreadMessageW, SetWindowsHookExW,
        UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_QUIT,
        WM_SYSKEYDOWN, WM_SYSKEYUP, WM_XBUTTONDOWN, WM_XBUTTONUP,
    };

    /// The one table the hook procedures read (one hook at a time).
    static TABLE: Mutex<Option<Table>> = Mutex::new(None);

    fn held(vk: i32) -> bool {
        unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
    }

    /// Is another program's window in front?
    fn away() -> bool {
        unsafe {
            let window = GetForegroundWindow();
            let mut pid = 0u32;
            GetWindowThreadProcessId(window, Some(&mut pid));
            pid != GetCurrentProcessId()
        }
    }

    fn mods() -> (bool, bool, bool, bool) {
        (held(0x11), held(0x12), held(0x10), held(0x5B) || held(0x5C))
    }

    unsafe extern "system" fn keyboard(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            let msg = wparam.0 as u32;
            let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
            if (down || up)
                && let Some(mut table) = TABLE.try_lock()
                && let Some(table) = table.as_mut()
            {
                table.feed(Some(info.vkCode), None, down, mods(), away());
            }
        }
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    unsafe extern "system" fn mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
            let msg = wparam.0 as u32;
            let button = match msg {
                WM_MBUTTONDOWN | WM_MBUTTONUP => Some(3),
                WM_XBUTTONDOWN | WM_XBUTTONUP => match (info.mouseData >> 16) & 0xFFFF {
                    1 => Some(4),
                    2 => Some(5),
                    _ => None,
                },
                _ => None,
            };
            if let Some(b) = button
                && let Some(mut table) = TABLE.try_lock()
                && let Some(table) = table.as_mut()
            {
                let down = matches!(msg, WM_MBUTTONDOWN | WM_XBUTTONDOWN);
                table.feed(None, Some(b), down, mods(), away());
            }
        }
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    pub(super) fn start(table: Table) -> anyhow::Result<KeyHook> {
        // a hook still running (another KeyHook) is replaced
        let serial = table.serial;
        *TABLE.lock() = Some(table);
        let (tx, rx) = std::sync::mpsc::channel::<Result<u32, String>>();
        std::thread::Builder::new().name("game-keys".into()).spawn(move || unsafe {
            let keyboard = match SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), None, 0) {
                Ok(h) => h,
                Err(e) => {
                    let _ = tx.send(Err(e.to_string()));
                    return;
                }
            };
            let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), None, 0).ok();
            let _ = tx.send(Ok(GetCurrentThreadId()));
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {}
            let _ = UnhookWindowsHookEx(keyboard);
            if let Some(m) = mouse {
                let _ = UnhookWindowsHookEx(m);
            }
        })?;
        match rx.recv() {
            Ok(Ok(thread)) => Ok(KeyHook { thread, serial }),
            Ok(Err(e)) => {
                *TABLE.lock() = None;
                anyhow::bail!("keyboard hook: {e}")
            }
            Err(_) => anyhow::bail!("keyboard hook thread ended"),
        }
    }

    impl Drop for KeyHook {
        fn drop(&mut self) {
            unsafe {
                let _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0));
            }
            // let go of every held action, so nothing stays pressed
            let mut slot = TABLE.lock();
            if slot.as_ref().is_some_and(|t| t.serial == self.serial)
                && let Some(mut table) = slot.take()
            {
                for action in std::mem::take(&mut table.down) {
                    (table.on)(&action, false, false);
                }
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{KeyHook, Table};

    pub(super) fn start(_table: Table) -> anyhow::Result<KeyHook> {
        anyhow::bail!("keys in games are not supported on this system yet")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_web_binds() {
        let b = Bind::parse("Ctrl+Shift+KeyV").unwrap();
        assert!(b.ctrl && b.shift && !b.alt && !b.meta);
        assert_eq!(vk_of(&b.code), Some(0x56));
        assert_eq!(Bind::parse("F13").map(|b| vk_of(&b.code)), Some(Some(0x7C)));
        assert_eq!(Bind::parse("Mouse4").map(|b| mouse_of(&b.code)), Some(Some(4)));
        assert!(Bind::parse("").is_none());
        assert!(Bind::parse("Ctrl+Nothing").is_none());
    }

    #[test]
    fn a_held_key_is_told_once_and_let_go_without_modifiers() {
        use std::sync::{Arc, Mutex};
        let seen = Arc::new(Mutex::new(vec![]));
        let s = seen.clone();
        let mut t = Table {
            serial: 1,
            binds: vec![("talk".into(), Bind::parse("Ctrl+KeyT").unwrap())],
            down: HashSet::new(),
            on: Box::new(move |a, d, _| s.lock().unwrap().push((a.to_owned(), d))),
        };
        let none = (false, false, false, false);
        let ctrl = (true, false, false, false);
        t.feed(Some(0x54), None, true, none, false); // without Ctrl: nothing
        t.feed(Some(0x54), None, true, ctrl, false);
        t.feed(Some(0x54), None, true, ctrl, false); // repeat
        t.feed(Some(0x54), None, false, none, false);
        assert_eq!(*seen.lock().unwrap(), vec![("talk".to_owned(), true), ("talk".to_owned(), false)]);
    }
}
