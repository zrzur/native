//! The buttons under Zrzur's preview on the Windows taskbar, during a call:
//! microphone, headphones, camera, share, leave. Windows takes the set once
//! per taskbar button (`ThumbBarAddButtons`); after that they only change or
//! hide. A press comes back as `WM_COMMAND` to the window.

use std::cell::RefCell;
use std::collections::HashMap;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::{
    DefSubclassProc, ITaskbarList3, SetWindowSubclass, THB_FLAGS, THB_ICON, THB_TOOLTIP,
    THBF_ENABLED, THBF_HIDDEN, THUMBBUTTON, TaskbarList,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconFromResourceEx, GetSystemMetrics, HICON, LR_DEFAULTCOLOR, RegisterWindowMessageW,
    SM_CXSMICON, WM_COMMAND, WM_SETTINGCHANGE,
};
use windows::core::w;

use super::picture::{ORDER, look, png};
use super::{Now, Presses, To};

/// `THBN_CLICKED`
const CLICKED: usize = 0x1800;
/// The first button's id; they count up in the order of the call's bar
const FIRST: u32 = 0x5A40;

const RED: &str = "#F0474D";

struct Bar {
    hwnd: isize,
    list: Option<ITaskbarList3>,
    /// Windows has the buttons (it forgets them with the taskbar button)
    added: bool,
    now: Now,
    icons: HashMap<(&'static str, &'static str), HICON>,
    presses: Presses,
    /// "TaskbarButtonCreated", as the system numbered it
    created: u32,
}

thread_local! {
    /// Main thread only, like the window
    static BAR: RefCell<Option<Bar>> = const { RefCell::new(None) };
}

pub fn start(hwnd: isize, presses: Presses) {
    if hwnd == 0 {
        return;
    }
    let created = unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) };
    BAR.with(|b| {
        *b.borrow_mut() = Some(Bar {
            hwnd,
            list: None,
            added: false,
            now: Now::default(),
            icons: HashMap::new(),
            presses,
            created,
        })
    });
    unsafe {
        let _ = SetWindowSubclass(HWND(hwnd as _), Some(on_message), 0x5a57, 0);
    }
}

pub fn show(now: Now) {
    with(|bar| {
        bar.now = now;
        bar.draw();
    });
}

/// (a call into the shell can bring a message back in: then this waits for
/// the next change instead of a second borrow)
fn with(f: impl FnOnce(&mut Bar)) {
    BAR.with(|b| {
        if let Ok(mut b) = b.try_borrow_mut()
            && let Some(bar) = b.as_mut()
        {
            f(bar);
        }
    });
}

unsafe extern "system" fn on_message(
    h: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if msg == WM_COMMAND && (wp.0 >> 16) & 0xFFFF == CLICKED {
        let at = ((wp.0 & 0xFFFF) as u32).wrapping_sub(FIRST) as usize;
        if let Some(action) = ORDER.get(at) {
            with(|bar| {
                let _ = bar.presses.unbounded_send((*action, To::Toggle));
            });
            return LRESULT(0);
        }
    }
    let r = unsafe { DefSubclassProc(h, msg, wp, lp) };
    with(|bar| {
        if msg == bar.created {
            bar.added = false;
            bar.draw();
        } else if msg == WM_SETTINGCHANGE && bar.added && bar.now.in_call {
            // light or dark taskbar
            bar.draw();
        }
    });
    r
}

impl Bar {
    fn draw(&mut self) {
        // before the first call there is nothing to add
        if !self.added && !self.now.in_call {
            return;
        }
        if self.list.is_none() {
            let list: Option<ITaskbarList3> = unsafe {
                CoCreateInstance(
                    &TaskbarList,
                    None::<&windows::core::IUnknown>,
                    CLSCTX_INPROC_SERVER,
                )
                .ok()
            };
            self.list = list.filter(|l| unsafe { l.HrInit() }.is_ok());
        }
        let Some(list) = self.list.clone() else {
            return;
        };
        let plain = if light_taskbar() {
            "#1B1D27"
        } else {
            "#FFFFFF"
        };
        let buttons = ORDER.iter().enumerate().map(|(i, action)| {
            let l = look(*action, self.now);
            let colour = if l.red { RED } else { plain };
            let mut b = THUMBBUTTON {
                dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                iId: FIRST + i as u32,
                hIcon: self.icon(l.icon, colour),
                dwFlags: if self.now.in_call {
                    THBF_ENABLED
                } else {
                    THBF_HIDDEN
                },
                ..Default::default()
            };
            for (to, from) in b.szTip.iter_mut().take(259).zip(l.text.encode_utf16()) {
                *to = from;
            }
            b
        });
        let buttons: Vec<THUMBBUTTON> = buttons.collect();
        let hwnd = HWND(self.hwnd as _);
        let done = unsafe {
            if self.added {
                list.ThumbBarUpdateButtons(hwnd, &buttons)
            } else {
                list.ThumbBarAddButtons(hwnd, &buttons)
            }
        };
        match done {
            Ok(()) => self.added = true,
            Err(e) => log::warn!("taskbar buttons: {e}"),
        }
    }

    fn icon(&mut self, name: &'static str, colour: &'static str) -> HICON {
        if let Some(i) = self.icons.get(&(name, colour)) {
            return *i;
        }
        let side = unsafe { GetSystemMetrics(SM_CXSMICON) }.clamp(16, 64) as u32;
        // a PNG is a valid icon resource since Windows Vista
        let icon = png(name, colour, side)
            .and_then(|png| unsafe {
                CreateIconFromResourceEx(
                    &png,
                    true,
                    0x0003_0000,
                    side as i32,
                    side as i32,
                    LR_DEFAULTCOLOR,
                )
                .ok()
            })
            .unwrap_or_default();
        self.icons.insert((name, colour), icon);
        icon
    }
}

/// The taskbar is light (Settings › Personalisation › Colours)
fn light_taskbar() -> bool {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    let wide = crate::platform::identity::wide;
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let (name, mut value, mut size) = (wide("SystemUsesLightTheme"), 0u32, 4u32);
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut value).cast(),
            &mut size,
        )
    };
    r == 0 && value == 1
}
