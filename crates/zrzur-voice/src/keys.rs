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
        let mut bind = Bind {
            ctrl: false,
            alt: false,
            shift: false,
            meta: false,
            code: String::new(),
        };
        for part in text.split('+').map(str::trim).filter(|p| !p.is_empty()) {
            match part {
                "Ctrl" | "Control" => bind.ctrl = true,
                "Alt" => bind.alt = true,
                "Shift" => bind.shift = true,
                "Meta" | "Win" | "Cmd" => bind.meta = true,
                code => bind.code = code.to_owned(),
            }
        }
        (!bind.code.is_empty() && (vk_of(&bind.code).is_some() || mouse_of(&bind.code).is_some()))
            .then_some(bind)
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
    if let Some(c) = code
        .strip_prefix("Numpad")
        .and_then(|c| c.parse::<u32>().ok())
        .filter(|n| *n <= 9)
    {
        return Some(0x60 + c);
    }
    if let Some(n) = code
        .strip_prefix('F')
        .and_then(|n| n.parse::<u32>().ok())
        .filter(|n| (1..=24).contains(n))
    {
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
    fn feed(
        &mut self,
        vk: Option<u32>,
        mouse: Option<u8>,
        down: bool,
        mods: (bool, bool, bool, bool),
        away: bool,
    ) {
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
    #[cfg(any(windows, target_os = "macos"))]
    serial: u64,
}

static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Starts listening for `binds` (action, bind). `on(action, down, away)`
/// runs on the hook's thread (`away`: another app's window is in front):
/// keep it quick (set a flag, send on a channel).
pub fn start(
    binds: Vec<(String, Bind)>,
    on: impl Fn(&str, bool, bool) + Send + 'static,
) -> anyhow::Result<KeyHook> {
    let serial = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    imp::start(Table {
        serial,
        binds,
        down: HashSet::new(),
        on: Box::new(on),
    })
}

#[cfg(windows)]
mod imp {
    use super::{KeyHook, Table};
    use parking_lot::Mutex;
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, HC_ACTION,
        KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, PostThreadMessageW, SetWindowsHookExW,
        UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP, WM_MBUTTONDOWN,
        WM_MBUTTONUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_XBUTTONDOWN, WM_XBUTTONUP,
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
        std::thread::Builder::new()
            .name("game-keys".into())
            .spawn(move || unsafe {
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

/// The Windows key code (what [`Table`] compares) of a Mac key: its place on
/// the keyboard, as `KeyboardEvent.code` is.
#[cfg(any(target_os = "macos", test))]
fn vk_of_mac(key: u16) -> Option<u32> {
    const CODES: &[(u16, &str)] = &[
        (0x00, "KeyA"),
        (0x0B, "KeyB"),
        (0x08, "KeyC"),
        (0x02, "KeyD"),
        (0x0E, "KeyE"),
        (0x03, "KeyF"),
        (0x05, "KeyG"),
        (0x04, "KeyH"),
        (0x22, "KeyI"),
        (0x26, "KeyJ"),
        (0x28, "KeyK"),
        (0x25, "KeyL"),
        (0x2E, "KeyM"),
        (0x2D, "KeyN"),
        (0x1F, "KeyO"),
        (0x23, "KeyP"),
        (0x0C, "KeyQ"),
        (0x0F, "KeyR"),
        (0x01, "KeyS"),
        (0x11, "KeyT"),
        (0x20, "KeyU"),
        (0x09, "KeyV"),
        (0x0D, "KeyW"),
        (0x07, "KeyX"),
        (0x10, "KeyY"),
        (0x06, "KeyZ"),
        (0x1D, "Digit0"),
        (0x12, "Digit1"),
        (0x13, "Digit2"),
        (0x14, "Digit3"),
        (0x15, "Digit4"),
        (0x17, "Digit5"),
        (0x16, "Digit6"),
        (0x1A, "Digit7"),
        (0x1C, "Digit8"),
        (0x19, "Digit9"),
        (0x52, "Numpad0"),
        (0x53, "Numpad1"),
        (0x54, "Numpad2"),
        (0x55, "Numpad3"),
        (0x56, "Numpad4"),
        (0x57, "Numpad5"),
        (0x58, "Numpad6"),
        (0x59, "Numpad7"),
        (0x5B, "Numpad8"),
        (0x5C, "Numpad9"),
        (0x43, "NumpadMultiply"),
        (0x45, "NumpadAdd"),
        (0x4E, "NumpadSubtract"),
        (0x41, "NumpadDecimal"),
        (0x4B, "NumpadDivide"),
        (0x7A, "F1"),
        (0x78, "F2"),
        (0x63, "F3"),
        (0x76, "F4"),
        (0x60, "F5"),
        (0x61, "F6"),
        (0x62, "F7"),
        (0x64, "F8"),
        (0x65, "F9"),
        (0x6D, "F10"),
        (0x67, "F11"),
        (0x6F, "F12"),
        (0x69, "F13"),
        (0x6B, "F14"),
        (0x71, "F15"),
        (0x6A, "F16"),
        (0x40, "F17"),
        (0x4F, "F18"),
        (0x50, "F19"),
        (0x5A, "F20"),
        (0x31, "Space"),
        (0x30, "Tab"),
        (0x24, "Enter"),
        (0x33, "Backspace"),
        (0x75, "Delete"),
        (0x72, "Insert"),
        (0x73, "Home"),
        (0x77, "End"),
        (0x74, "PageUp"),
        (0x79, "PageDown"),
        (0x7B, "ArrowLeft"),
        (0x7E, "ArrowUp"),
        (0x7C, "ArrowRight"),
        (0x7D, "ArrowDown"),
        (0x32, "Backquote"),
        (0x1B, "Minus"),
        (0x18, "Equal"),
        (0x21, "BracketLeft"),
        (0x1E, "BracketRight"),
        (0x2A, "Backslash"),
        (0x29, "Semicolon"),
        (0x27, "Quote"),
        (0x2B, "Comma"),
        (0x2F, "Period"),
        (0x2C, "Slash"),
    ];
    CODES
        .iter()
        .find(|(k, _)| *k == key)
        .and_then(|(_, code)| vk_of(code))
}

/// macOS: a listen-only event tap on a thread of its own, which hears the
/// keys in every app once the person allows it (Privacy & Security › Input
/// Monitoring; the system asks at the first call with such keys). Until
/// then the keys work while Zrzur is in front. Type-checked only: not yet
/// run on a Mac.
#[cfg(target_os = "macos")]
mod imp {
    use super::{KeyHook, Table};
    use objc2_app_kit::{
        NSEvent, NSEventMask, NSEventModifierFlags, NSEventType, NSRunningApplication,
    };
    use parking_lot::Mutex;
    use std::ffi::c_void;
    use std::ptr::{NonNull, null, null_mut};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    /// The one table both ways of listening read
    static TABLE: Mutex<Option<Table>> = Mutex::new(None);
    /// Held by the thread that listens: one at a time
    static LISTENING: Mutex<()> = Mutex::new(());
    static ASKED: AtomicBool = AtomicBool::new(false);

    type Ref = *mut c_void;
    type Callback = unsafe extern "C" fn(Ref, u32, Ref, *mut c_void) -> Ref;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGPreflightListenEventAccess() -> bool;
        fn CGRequestListenEventAccess() -> bool;
        fn CGEventTapCreate(
            tap: u32,
            place: u32,
            options: u32,
            mask: u64,
            callback: Callback,
            info: *mut c_void,
        ) -> Ref;
        fn CGEventTapEnable(tap: Ref, on: bool);
        fn CGEventGetIntegerValueField(event: Ref, field: u32) -> i64;
        fn CGEventGetFlags(event: Ref) -> u64;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFRunLoopDefaultMode: Ref;
        fn CFMachPortCreateRunLoopSource(allocator: *const c_void, port: Ref, order: isize) -> Ref;
        fn CFMachPortInvalidate(port: Ref);
        fn CFRunLoopGetCurrent() -> Ref;
        fn CFRunLoopAddSource(run_loop: Ref, source: Ref, mode: Ref);
        fn CFRunLoopRunInMode(mode: Ref, seconds: f64, one: u8) -> i32;
        fn CFRelease(object: Ref);
    }

    const KEY_DOWN: u32 = 10;
    const KEY_UP: u32 = 11;
    const OTHER_DOWN: u32 = 25;
    const OTHER_UP: u32 = 26;
    const TIMED_OUT: u32 = 0xFFFF_FFFE;
    /// kCGKeyboardEventKeycode, kCGMouseEventButtonNumber
    const KEYCODE: u32 = 9;
    const BUTTON: u32 = 3;

    /// (ctrl, alt, shift, command) of an event's flags; both kinds of event
    /// use the same bits
    fn mods(flags: u64) -> (bool, bool, bool, bool) {
        let on = |bit: u64| flags & bit != 0;
        (on(1 << 18), on(1 << 19), on(1 << 17), on(1 << 20))
    }

    fn heard(key: Option<u16>, button: Option<i64>, down: bool, flags: u64) {
        let vk = key.and_then(super::vk_of_mac);
        // buttons count from 0: 2 is the middle one, 3 and 4 the side ones
        let mouse = button.filter(|b| (2..=4).contains(b)).map(|b| b as u8 + 1);
        if vk.is_none() && mouse.is_none() {
            return;
        }
        let away = !NSRunningApplication::currentApplication().isActive();
        if let Some(mut table) = TABLE.try_lock()
            && let Some(table) = table.as_mut()
        {
            table.feed(vk, mouse, down, mods(flags), away);
        }
    }

    /// `info`: the tap itself, to turn it on again after the system paused it
    unsafe extern "C" fn tapped(_: Ref, kind: u32, event: Ref, info: *mut c_void) -> Ref {
        unsafe {
            match kind {
                KEY_DOWN | KEY_UP => heard(
                    Some(CGEventGetIntegerValueField(event, KEYCODE) as u16),
                    None,
                    kind == KEY_DOWN,
                    CGEventGetFlags(event),
                ),
                OTHER_DOWN | OTHER_UP => heard(
                    None,
                    Some(CGEventGetIntegerValueField(event, BUTTON)),
                    kind == OTHER_DOWN,
                    CGEventGetFlags(event),
                ),
                TIMED_OUT => {
                    let tap = *(info as *const Ref);
                    if !tap.is_null() {
                        CGEventTapEnable(tap, true);
                    }
                }
                _ => {}
            }
        }
        event
    }

    fn current(serial: u64) -> bool {
        TABLE.lock().as_ref().is_some_and(|t| t.serial == serial)
    }

    /// Every app's keys, until this hook is over. `false`: the system gave no tap.
    fn everywhere(serial: u64) -> bool {
        let mask = 1u64 << KEY_DOWN | 1 << KEY_UP | 1 << OTHER_DOWN | 1 << OTHER_UP;
        let mut tap: Ref = null_mut();
        let info = &raw mut tap;
        // SAFETY: the callback runs on this thread's run loop only, while `tap` lives
        unsafe {
            // the session's events, after the others, listening only
            let port = CGEventTapCreate(1, 1, 1, mask, tapped, info.cast());
            if port.is_null() {
                return false;
            }
            info.write(port);
            let source = CFMachPortCreateRunLoopSource(null(), port, 0);
            CFRunLoopAddSource(CFRunLoopGetCurrent(), source, kCFRunLoopDefaultMode);
            CGEventTapEnable(port, true);
            while current(serial) {
                CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.25, 0);
            }
            CFMachPortInvalidate(port);
            CFRelease(source);
            CFRelease(port);
        }
        true
    }

    /// Zrzur's own keys, until this hook is over or the person allows the rest
    fn here(serial: u64) {
        // AppKit's monitors belong to the main thread
        dispatch2::DispatchQueue::main().exec_async(move || {
            thread_local! {
                static ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
            }
            if ON.replace(true) {
                return; // one for as long as Zrzur runs; it reads whatever table is there
            }
            let seen = block2::RcBlock::new(|event: NonNull<NSEvent>| -> *mut NSEvent {
                let e = unsafe { event.as_ref() };
                let flags =
                    (e.modifierFlags() & NSEventModifierFlags::DeviceIndependentFlagsMask).0 as u64;
                // the tap hears these too, once it may
                if !unsafe { CGPreflightListenEventAccess() } {
                    match e.r#type() {
                        NSEventType::KeyDown => heard(Some(e.keyCode()), None, true, flags),
                        NSEventType::KeyUp => heard(Some(e.keyCode()), None, false, flags),
                        NSEventType::OtherMouseDown => {
                            heard(None, Some(e.buttonNumber() as i64), true, flags)
                        }
                        NSEventType::OtherMouseUp => {
                            heard(None, Some(e.buttonNumber() as i64), false, flags)
                        }
                        _ => {}
                    }
                }
                event.as_ptr()
            });
            let mask = NSEventMask::KeyDown
                | NSEventMask::KeyUp
                | NSEventMask::OtherMouseDown
                | NSEventMask::OtherMouseUp;
            let monitor =
                unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &seen) };
            std::mem::forget(monitor);
        });
        while current(serial) && !unsafe { CGPreflightListenEventAccess() } {
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    pub(super) fn start(table: Table) -> anyhow::Result<KeyHook> {
        let serial = table.serial;
        *TABLE.lock() = Some(table);
        std::thread::Builder::new()
            .name("game-keys".into())
            .spawn(move || {
                let _one = LISTENING.lock();
                if !unsafe { CGPreflightListenEventAccess() } {
                    if !ASKED.swap(true, Ordering::Relaxed) {
                        unsafe { CGRequestListenEventAccess() };
                    }
                    here(serial);
                }
                if current(serial) && !everywhere(serial) {
                    log::warn!("game keys: macOS gave no event tap");
                }
            })?;
        Ok(KeyHook { serial })
    }

    impl Drop for KeyHook {
        fn drop(&mut self) {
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

#[cfg(not(any(windows, target_os = "macos")))]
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
    fn mac_keys_are_the_same_places() {
        assert_eq!(vk_of_mac(0x00), vk_of("KeyA"));
        assert_eq!(vk_of_mac(0x32), vk_of("Backquote"));
        assert_eq!(vk_of_mac(0x7A), vk_of("F1"));
        // Command, Shift and the others are not keys of their own
        assert_eq!(vk_of_mac(0x37), None);
        // every place is another key
        let mut all: Vec<u32> = (0..=0x7F).filter_map(vk_of_mac).collect();
        let n = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), n);
    }

    #[test]
    fn parses_web_binds() {
        let b = Bind::parse("Ctrl+Shift+KeyV").unwrap();
        assert!(b.ctrl && b.shift && !b.alt && !b.meta);
        assert_eq!(vk_of(&b.code), Some(0x56));
        assert_eq!(Bind::parse("F13").map(|b| vk_of(&b.code)), Some(Some(0x7C)));
        assert_eq!(
            Bind::parse("Mouse4").map(|b| mouse_of(&b.code)),
            Some(Some(4))
        );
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
        assert_eq!(
            *seen.lock().unwrap(),
            vec![("talk".to_owned(), true), ("talk".to_owned(), false)]
        );
    }
}
