//! A child window of the app that shows a page as a picture of the system's
//! compositor instead of a window of the engine. Only so the page alone can
//! be shown to the others in a call (Windows takes pictures of a visual, not
//! of a child window), whatever lies over it here.
//!
//! The engine makes no window for input then: mouse, pen, touch, the pointer's
//! shape and the screen reader's question are passed on by this window. The
//! keyboard and input methods are still the engine's own.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

use anyhow::{Context as _, anyhow};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::System::{DispatcherQueue, DispatcherQueueController};
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{Compositor, ContainerVisual, ShapeVisual};
use windows::Win32::Foundation::POINTL;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Globalization::{
    GetUserDefaultUILanguage, LCIDToLocaleName, LOCALE_ALLOW_NEUTRAL_NAMES,
};
use windows::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient, ValidateRect};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{
    DROPEFFECT, IDropTarget, IDropTarget_Impl, RegisterDragDrop, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
};
use windows::Win32::UI::Accessibility::{
    IRawElementProviderSimple, UiaReturnRawElementProvider, UiaRootObjectId,
};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, GetFocus, GetKeyState, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE,
    TRACKMOUSEEVENT, TrackMouseEvent, VK_CONTROL, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON, VK_SHIFT,
    VK_XBUTTON1, VK_XBUTTON2,
};
use windows::Win32::UI::Input::Pointer::{
    GetPointerDeviceRects, GetPointerInfo, GetPointerPenInfo, GetPointerTouchInfo, GetPointerType,
    POINTER_INFO, POINTER_PEN_INFO, POINTER_TOUCH_INFO,
};
use windows::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT, RIDEV_REMOVE,
    RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{HSTRING, Interface as _, PCWSTR, Ref, implement, w};
use windows_numerics::Vector2;

/// What the engine is started with
pub struct Start<'a> {
    pub folder: &'a Path,
    pub args: String,
    pub background: (u8, u8, u8),
    pub at: (i32, i32, i32, i32),
}

pub struct Pane {
    hwnd: HWND,
    control: ICoreWebView2Controller,
    core: ICoreWebView2,
    env: ICoreWebView2Environment,
    target: DesktopWindowTarget,
    root: ContainerVisual,
    /// the page alone: this is what is shown to others
    page: ContainerVisual,
    /// over the page's corners ([`Pane::round`])
    ring: std::cell::RefCell<Option<ShapeVisual>>,
    compositor: Compositor,
}

/// What the window's procedure needs
struct Input {
    comp: ICoreWebView2CompositionController,
    env: ICoreWebView2Environment3,
    cursor: Cell<isize>,
    over: Cell<bool>,
    /// moves said again while the mouse rests
    rests: Cell<u8>,
    /// buttons held since a press in the page
    held: Cell<u32>,
    /// the last place the mouse was at, with what was held
    last: Cell<(usize, isize)>,
    /// where the engine thinks the window is on the screen
    at: Cell<(i32, i32)>,
    game: Game,
}

/// What a game needs of the pointer
#[derive(Default)]
struct Game {
    /// the person pressed in the page last
    pressed: Cell<Option<std::time::Instant>>,
    /// the page holds the pointer (it turns with it)
    lock: Cell<bool>,
    /// where the engine thinks the held pointer is ([`own_mouse`])
    at: Cell<(i32, i32)>,
    /// the mouse says places, not ways (a remote desktop): the engine's way
    places: Cell<bool>,
    /// the pointer is at the upper edge
    top: Cell<bool>,
    on_top: RefCell<Option<Box<dyn Fn()>>>,
}

/// How a page that holds the pointer hears the mouse. `false`: the engine
/// counts it itself, also without the system's acceleration (tried with a real
/// mouse, 2026-12-25). `true`: the movement is read here and told as if the
/// pointer had gone so far. Never both, or it would count twice.
const OWN_MOUSE: bool = false;

pub fn own_mouse() -> bool {
    #[cfg(debug_assertions)]
    if let Ok(v) = std::env::var("ZRZUR_GAME_MOUSE") {
        return v == "own";
    }
    OWN_MOUSE
}

/// The page holds the pointer: the engine keeps it inside the page's place
/// then. So this is known from the system, never by the page's word.
pub fn locked(hwnd: HWND) -> bool {
    super::mouse::locked(hwnd.0 as isize)
}

/// The places the engine hears for one movement of the mouse, from where it
/// thinks the pointer is. Near the edge the engine puts it back to the middle
/// and waits for the word that it is there, which counts as no movement.
fn steps(from: (i32, i32), (dx, dy): (i32, i32), (w, h): (i32, i32)) -> Vec<(i32, i32)> {
    let (w, h) = (w.max(24), h.max(24));
    let n = (dx.abs() / (w / 12)).max(dy.abs() / (h / 12)) + 1;
    let (mut at, mut out) = (from, vec![]);
    for k in 0..n {
        if at.0 < w / 10 || at.1 < h / 10 || at.0 > w - w / 10 || at.1 > h - h / 10 {
            at = (w / 2, h / 2);
            out.push(at);
        }
        at = (
            at.0 + dx * (k + 1) / n - dx * k / n,
            at.1 + dy * (k + 1) / n - dy * k / n,
        );
        out.push(at);
    }
    out
}

fn listen(hwnd: HWND, on: bool) {
    let d = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 2,
        dwFlags: if on { Default::default() } else { RIDEV_REMOVE },
        hwndTarget: if on { hwnd } else { HWND::default() },
    };
    if let Err(e) = unsafe { RegisterRawInputDevices(&[d], size_of::<RAWINPUTDEVICE>() as u32) } {
        log::warn!("activity: the mouse's own movement: {e}");
    }
}

/// How far the mouse went; `Some(None)`: it says places
fn way(l: LPARAM) -> Option<Option<(i32, i32)>> {
    let (mut r, mut n) = (RAWINPUT::default(), size_of::<RAWINPUT>() as u32);
    let got = unsafe {
        GetRawInputData(
            HRAWINPUT(l.0 as _),
            RID_INPUT,
            Some((&raw mut r).cast()),
            &mut n,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if got == u32::MAX || r.header.dwType != 0 {
        return None;
    }
    let m = unsafe { r.data.mouse };
    Some((m.usFlags.0 & 1 == 0).then_some((m.lLastX, m.lLastY)))
}

thread_local! {
    /// by window; gone before the window is
    static INPUT: RefCell<Vec<(isize, Rc<Input>)>> = const { RefCell::new(Vec::new()) };
    /// the compositor needs one on its thread; it stays, and costs nothing at rest
    static QUEUE: RefCell<Option<DispatcherQueueController>> = const { RefCell::new(None) };
}

fn input(hwnd: HWND) -> Option<Rc<Input>> {
    INPUT.with(|l| {
        l.try_borrow()
            .ok()?
            .iter()
            .find(|(h, _)| *h == hwnd.0 as isize)
            .map(|(_, i)| i.clone())
    })
}

/// The app's window went elsewhere on the screen: the engine puts its lists
/// where it last knew the page to be.
fn moved(hwnd: HWND) {
    let Some(i) = input(hwnd) else { return };
    let mut p = POINT::default();
    let _ = unsafe { ClientToScreen(hwnd, &mut p) };
    if i.at.replace((p.x, p.y)) != (p.x, p.y)
        && let Ok(c) = i.comp.cast::<ICoreWebView2Controller>()
    {
        let _ = unsafe { c.NotifyParentWindowPositionChanged() };
    }
}

fn queue() -> windows_core::Result<()> {
    if DispatcherQueue::GetForCurrentThread().is_ok() {
        return Ok(());
    }
    let q = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        })
    }?;
    QUEUE.set(Some(q));
    Ok(())
}

const RESTS: usize = 1;
/// After the page hid the pointer its next shape takes a moment longer
const HIDDEN_RESTS: u8 = 5;

/// The mouse's own messages carry the numbers the engine wants
fn mouse_kind(msg: u32) -> Option<COREWEBVIEW2_MOUSE_EVENT_KIND> {
    matches!(
        msg,
        WM_MOUSEMOVE
            | WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_LBUTTONDBLCLK
            | WM_RBUTTONDOWN
            | WM_RBUTTONUP
            | WM_RBUTTONDBLCLK
            | WM_MBUTTONDOWN
            | WM_MBUTTONUP
            | WM_MBUTTONDBLCLK
            | WM_XBUTTONDOWN
            | WM_XBUTTONUP
            | WM_XBUTTONDBLCLK
            | WM_MOUSEWHEEL
            | WM_MOUSEHWHEEL
    )
    .then_some(COREWEBVIEW2_MOUSE_EVENT_KIND(msg as i32))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Press {
    Down,
    Up,
    None,
}

fn press(msg: u32) -> Press {
    match msg {
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_RBUTTONDBLCLK | WM_MBUTTONDOWN
        | WM_MBUTTONDBLCLK | WM_XBUTTONDOWN | WM_XBUTTONDBLCLK => Press::Down,
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP => Press::Up,
        _ => Press::None,
    }
}

/// How far the wheel turned, or which side button, as the engine wants it
fn mouse_data(msg: u32, wparam: usize) -> u32 {
    let high = (wparam >> 16) as u16;
    match msg {
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => high as i16 as i32 as u32,
        WM_XBUTTONDOWN | WM_XBUTTONUP | WM_XBUTTONDBLCLK => high as u32,
        _ => 0,
    }
}

fn point(l: LPARAM) -> POINT {
    POINT {
        x: l.0 as i16 as i32,
        y: (l.0 >> 16) as i16 as i32,
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let other = || unsafe { DefWindowProcW(hwnd, msg, w, l) };
    let Some(i) = input(hwnd) else { return other() };
    unsafe {
        if let Some(kind) = mouse_kind(msg) {
            i.follow(hwnd);
            let mut at = point(l);
            if i.own() {
                if msg == WM_MOUSEMOVE {
                    return LRESULT(0);
                }
                let (x, y) = i.game.at.get();
                at = POINT { x, y };
            } else if msg == WM_MOUSEMOVE {
                let top = at.y <= 1 && !i.game.lock.get();
                if top
                    && !i.game.top.get()
                    && let Some(f) = &*i.game.on_top.borrow()
                {
                    f();
                }
                i.game.top.set(top);
            }
            if matches!(msg, WM_MOUSEWHEEL | WM_MOUSEHWHEEL) && !i.own() {
                let _ = ScreenToClient(hwnd, &mut at);
            }
            if msg == WM_MOUSEMOVE && !i.over.replace(true) {
                let mut t = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut t);
            }
            match press(msg) {
                Press::Down => {
                    i.game.pressed.set(Some(std::time::Instant::now()));
                    moved(hwnd);
                    // a drag goes on outside the page, and its end is heard
                    if i.held.replace(i.held.get() + 1) == 0 {
                        SetCapture(hwnd);
                    }
                    take(hwnd);
                }
                Press::Up => {
                    i.held.set(i.held.get().saturating_sub(1));
                    if i.held.get() == 0 && !i.game.lock.get() && GetCapture() == hwnd {
                        let _ = ReleaseCapture();
                    }
                }
                Press::None => {}
            }
            let keys = COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS((w.0 & 0xffff) as i32);
            let _ = i.comp.SendMouseInput(kind, keys, mouse_data(msg, w.0), at);
            // the engine says the pointer's shape one move late: once the
            // mouse rests it is told again where it is
            if msg == WM_MOUSEMOVE && !i.game.lock.get() && i.last.replace((w.0, l.0)) != (w.0, l.0)
            {
                i.rests
                    .set(if i.cursor.get() == 0 { HIDDEN_RESTS } else { 1 });
                SetTimer(Some(hwnd), RESTS, 40, None);
            }
            // a drag that ended outside
            if press(msg) == Press::Up
                && i.held.get() == 0
                && !i.game.lock.get()
                && !inside(hwnd, at)
            {
                i.left();
            }
            // side buttons say they were handled
            return LRESULT(
                matches!(msg, WM_XBUTTONDOWN | WM_XBUTTONUP | WM_XBUTTONDBLCLK) as isize,
            );
        }
        match msg {
            WM_TIMER if w.0 == RESTS => {
                let left = i.rests.get().saturating_sub(1);
                i.rests.set(left);
                if left == 0 {
                    let _ = KillTimer(Some(hwnd), RESTS);
                }
                if !locked(hwnd) && (i.over.get() || i.held.get() > 0) {
                    let (w, l) = i.last.get();
                    let _ = i.comp.SendMouseInput(
                        COREWEBVIEW2_MOUSE_EVENT_KIND_MOVE,
                        COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS((w & 0xffff) as i32),
                        0,
                        point(LPARAM(l)),
                    );
                }
                LRESULT(0)
            }
            WM_INPUT => {
                i.follow(hwnd);
                match way(l) {
                    Some(Some(by)) if i.own() => i.turned(hwnd, by),
                    Some(None) => i.game.places.set(true),
                    _ => {}
                }
                other()
            }
            WM_MOUSELEAVE => {
                i.over.set(false);
                // not in a drag: the page would hear no more of it outside
                if i.held.get() == 0 {
                    i.left();
                }
                LRESULT(0)
            }
            // something else took the mouse in the middle of a drag
            WM_CAPTURECHANGED => {
                i.held.set(0);
                LRESULT(0)
            }
            WM_POINTERDOWN | WM_POINTERUP | WM_POINTERUPDATE | WM_POINTERENTER
            | WM_POINTERLEAVE | WM_POINTERACTIVATE => match pointer(&i, hwnd, msg, w) {
                Some(()) => {
                    if msg == WM_POINTERDOWN {
                        i.game.pressed.set(Some(std::time::Instant::now()));
                        take(hwnd);
                    }
                    LRESULT(0)
                }
                // a mouse: comes as its own messages
                None => other(),
            },
            WM_SETCURSOR if (l.0 as u32 & 0xffff) == HTCLIENT => {
                SetCursor(Some(HCURSOR(i.cursor.get() as _)));
                LRESULT(1)
            }
            WM_SETFOCUS => {
                drop(i);
                focus(hwnd);
                LRESULT(0)
            }
            WM_GETOBJECT if l.0 as i32 == UiaRootObjectId => match i
                .comp
                .cast::<ICoreWebView2CompositionController2>()
                .and_then(|c| c.AutomationProvider())
                .and_then(|p| p.cast::<IRawElementProviderSimple>())
            {
                Ok(page) => UiaReturnRawElementProvider(hwnd, w, l, &page),
                Err(e) => {
                    log::warn!("activity: the page is not there for a screen reader: {e}");
                    other()
                }
            },
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                let _ = ValidateRect(Some(hwnd), None);
                LRESULT(0)
            }
            _ => other(),
        }
    }
}

/// A press in the page brings the keys there, once: the page would hear that
/// it lost and got them back at every press
fn take(hwnd: HWND) {
    unsafe {
        if !IsChild(hwnd, GetFocus()).as_bool() {
            let _ = SetFocus(Some(hwnd));
        }
    }
}

/// The keys go to the page
fn focus(hwnd: HWND) {
    if let Some(c) = input(hwnd).and_then(|i| i.comp.cast::<ICoreWebView2Controller>().ok()) {
        let _ = unsafe { c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
    }
}

impl Input {
    /// The pointer was taken by the page or let go: held, every press is the
    /// page's
    fn follow(&self, hwnd: HWND) {
        let now = locked(hwnd);
        if self.game.lock.replace(now) == now {
            return;
        }
        let p = point(LPARAM(self.last.get().1));
        self.game.at.set((p.x, p.y));
        self.game.places.set(false);
        if own_mouse() {
            listen(hwnd, now);
        }
        unsafe {
            if now {
                SetCapture(hwnd);
            } else if self.held.get() == 0 && GetCapture() == hwnd {
                let _ = ReleaseCapture();
            }
        }
    }

    fn own(&self) -> bool {
        self.game.lock.get() && !self.game.places.get() && own_mouse()
    }

    /// Tells the engine a movement of the mouse itself
    fn turned(&self, hwnd: HWND, by: (i32, i32)) {
        let mut r = RECT::default();
        if by == (0, 0) || unsafe { GetClientRect(hwnd, &mut r) }.is_err() {
            return;
        }
        for (x, y) in steps(self.game.at.get(), by, (r.right, r.bottom)) {
            self.game.at.set((x, y));
            let _ = unsafe {
                self.comp.SendMouseInput(
                    COREWEBVIEW2_MOUSE_EVENT_KIND_MOVE,
                    buttons(),
                    0,
                    POINT { x, y },
                )
            };
        }
    }

    fn left(&self) {
        let _ = unsafe {
            self.comp.SendMouseInput(
                COREWEBVIEW2_MOUSE_EVENT_KIND_LEAVE,
                COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE,
                0,
                POINT::default(),
            )
        };
    }
}

/// What is held now, as the mouse's messages say it
fn buttons() -> COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS {
    let all = [
        (VK_LBUTTON, 1),
        (VK_RBUTTON, 2),
        (VK_SHIFT, 4),
        (VK_CONTROL, 8),
        (VK_MBUTTON, 16),
        (VK_XBUTTON1, 32),
        (VK_XBUTTON2, 64),
    ];
    COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS(
        all.into_iter()
            .filter(|(k, _)| unsafe { GetKeyState(k.0 as i32) } < 0)
            .map(|(_, v)| v)
            .sum(),
    )
}

fn inside(hwnd: HWND, p: POINT) -> bool {
    let mut r = RECT::default();
    unsafe { GetClientRect(hwnd, &mut r) }.is_ok()
        && p.x >= 0
        && p.y >= 0
        && p.x < r.right
        && p.y < r.bottom
}

/// What the person drags over the page (mostly a thing of the page itself:
/// a card, a tile). The system asks this window; the engine answers.
///
/// Files never get in: a page has no way to files here.
#[implement(IDropTarget)]
struct Drops(isize, Cell<bool>);

/// It brings files, or what would become one
fn has_files(what: &IDataObject) -> bool {
    use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC};
    use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
    let own = unsafe {
        [
            w!("FileGroupDescriptorW"),
            w!("FileGroupDescriptor"),
            w!("FileNameW"),
            w!("FileName"),
            w!("Shell IDList Array"),
        ]
        .map(|n| RegisterClipboardFormatW(n))
    };
    // 15: CF_HDROP
    [15].into_iter().chain(own).any(|f| {
        let ask = FORMATETC {
            cfFormat: f as u16,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: u32::MAX,
        };
        unsafe { what.QueryGetData(&ask) }.is_ok()
    })
}

impl Drops {
    fn none(&self, effect: *mut DROPEFFECT) -> windows_core::Result<()> {
        if !effect.is_null() {
            unsafe { *effect = DROPEFFECT(0) };
        }
        Ok(())
    }

    fn say(
        &self,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
        f: impl FnOnce(
            &ICoreWebView2CompositionController3,
            POINT,
            *mut u32,
        ) -> windows_core::Result<()>,
    ) -> windows_core::Result<()> {
        let Some(i) = input(HWND(self.0 as _)) else {
            return Ok(());
        };
        let mut p = POINT { x: pt.x, y: pt.y };
        let _ = unsafe { ScreenToClient(HWND(self.0 as _), &mut p) };
        f(&i.comp.cast()?, p, effect.cast())
    }
}

impl IDropTarget_Impl for Drops_Impl {
    fn DragEnter(
        &self,
        what: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows_core::Result<()> {
        self.1.set(what.as_ref().is_none_or(has_files));
        if self.1.get() {
            return self.none(effect);
        }
        self.say(pt, effect, |c, p, e| unsafe {
            c.DragEnter(what.as_ref(), keys.0, p, e)
        })
    }
    fn DragOver(
        &self,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows_core::Result<()> {
        if self.1.get() {
            return self.none(effect);
        }
        self.say(pt, effect, |c, p, e| unsafe { c.DragOver(keys.0, p, e) })
    }
    fn DragLeave(&self) -> windows_core::Result<()> {
        if self.1.replace(false) {
            return Ok(());
        }
        input(HWND(self.0 as _)).map_or(Ok(()), |i| unsafe {
            i.comp
                .cast::<ICoreWebView2CompositionController3>()?
                .DragLeave()
        })
    }
    fn Drop(
        &self,
        what: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows_core::Result<()> {
        if self.1.replace(false) || what.as_ref().is_none_or(has_files) {
            return self.none(effect);
        }
        self.say(pt, effect, |c, p, e| unsafe {
            c.Drop(what.as_ref(), keys.0, p, e)
        })
    }
}

/// Touch and pen, with all the system knows of them
fn pointer(i: &Input, hwnd: HWND, msg: u32, w: WPARAM) -> Option<()> {
    let id = (w.0 & 0xffff) as u32;
    unsafe {
        let mut kind = POINTER_INPUT_TYPE::default();
        GetPointerType(id, &mut kind).ok()?;
        if kind != PT_TOUCH && kind != PT_PEN {
            return None;
        }
        let mut base = POINTER_INFO::default();
        GetPointerInfo(id, &mut base).ok()?;
        let to = i.env.CreateCoreWebView2PointerInfo().ok()?;
        let (mut device, mut display) = (RECT::default(), RECT::default());
        let _ = GetPointerDeviceRects(base.sourceDevice, &mut device, &mut display);
        let here = |mut p: POINT| {
            let _ = ScreenToClient(hwnd, &mut p);
            p
        };
        let send = || -> windows_core::Result<()> {
            to.SetPointerKind(kind.0 as u32)?;
            to.SetPointerId(base.pointerId)?;
            to.SetFrameId(base.frameId)?;
            to.SetPointerFlags(base.pointerFlags.0)?;
            to.SetPointerDeviceRect(device)?;
            to.SetDisplayRect(display)?;
            to.SetPixelLocation(here(base.ptPixelLocation))?;
            to.SetPixelLocationRaw(here(base.ptPixelLocationRaw))?;
            to.SetHimetricLocation(base.ptHimetricLocation)?;
            to.SetHimetricLocationRaw(base.ptHimetricLocationRaw)?;
            to.SetTime(base.dwTime)?;
            to.SetHistoryCount(base.historyCount)?;
            to.SetInputData(base.InputData)?;
            to.SetKeyStates(base.dwKeyStates)?;
            to.SetPerformanceCount(base.PerformanceCount)?;
            to.SetButtonChangeKind(base.ButtonChangeType.0)?;
            if kind == PT_PEN {
                let mut p = POINTER_PEN_INFO::default();
                GetPointerPenInfo(id, &mut p)?;
                to.SetPenFlags(p.penFlags)?;
                to.SetPenMask(p.penMask)?;
                to.SetPenPressure(p.pressure)?;
                to.SetPenRotation(p.rotation)?;
                to.SetPenTiltX(p.tiltX)?;
                to.SetPenTiltY(p.tiltY)?;
            } else {
                let mut t = POINTER_TOUCH_INFO::default();
                GetPointerTouchInfo(id, &mut t)?;
                let place = |r: RECT| {
                    let (a, b) = (
                        here(POINT {
                            x: r.left,
                            y: r.top,
                        }),
                        here(POINT {
                            x: r.right,
                            y: r.bottom,
                        }),
                    );
                    RECT {
                        left: a.x,
                        top: a.y,
                        right: b.x,
                        bottom: b.y,
                    }
                };
                to.SetTouchFlags(t.touchFlags)?;
                to.SetTouchMask(t.touchMask)?;
                to.SetTouchContact(place(t.rcContact))?;
                to.SetTouchContactRaw(place(t.rcContactRaw))?;
                to.SetTouchOrientation(t.orientation)?;
                to.SetTouchPressure(t.pressure)?;
            }
            i.comp
                .SendPointerInput(COREWEBVIEW2_POINTER_EVENT_KIND(msg as i32), &to)
        };
        if let Err(e) = send() {
            log::debug!("activity: a touch did not reach the page: {e}");
        }
    }
    Some(())
}

fn window(parent: isize, at: (i32, i32, i32, i32)) -> windows_core::Result<HWND> {
    const CLASS: PCWSTR = w!("ZrzurActivity");
    unsafe {
        let module = GetModuleHandleW(None)?.into();
        // the second time it is there already
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(procedure),
            hInstance: module,
            lpszClassName: CLASS,
            ..Default::default()
        });
        // nothing of its own under the page: the corners show the app
        CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP,
            CLASS,
            PCWSTR::null(),
            WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
            at.0,
            at.1,
            at.2,
            at.3,
            Some(HWND(parent as _)),
            None,
            Some(module),
            None,
        )
    }
}

/// The window goes if the engine does not come up in it
struct Undo(Option<HWND>);
impl Drop for Undo {
    fn drop(&mut self) {
        if let Some(h) = self.0 {
            gone(h);
        }
    }
}

fn gone(h: HWND) {
    INPUT.with(|l| l.borrow_mut().retain(|(w, _)| *w != h.0 as isize));
    unsafe {
        let _ = RevokeDragDrop(h);
        UiaReturnRawElementProvider(h, WPARAM(0), LPARAM(0), None);
        let _ = DestroyWindow(h);
    }
}

impl Pane {
    /// Pumps messages until the engine is up, as wry did.
    pub fn new(parent: isize, start: Start) -> anyhow::Result<Pane> {
        queue().context("queue")?;
        let hwnd = window(parent, start.at).context("window")?;
        let mut undo = Undo(Some(hwnd));
        let env = environment(&start)?;
        let comp = controller(&env, hwnd, start.background)?;
        let compositor = Compositor::new()?;
        let target = unsafe {
            compositor
                .cast::<ICompositorDesktopInterop>()?
                .CreateDesktopWindowTarget(hwnd, false)
        }?;
        let (root, page) = (
            compositor.CreateContainerVisual()?,
            compositor.CreateContainerVisual()?,
        );
        target.SetRoot(&root)?;
        root.Children()?.InsertAtTop(&page)?;
        unsafe { comp.SetRootVisualTarget(&page) }?;
        let control: ICoreWebView2Controller = comp.cast()?;
        let core = unsafe { control.CoreWebView2() }?;
        let this = Input {
            comp: comp.clone(),
            env: env.cast()?,
            cursor: Cell::new(unsafe { LoadCursorW(None, IDC_ARROW) }?.0 as isize),
            over: Cell::new(false),
            held: Cell::new(0),
            rests: Cell::new(0),
            last: Cell::default(),
            at: Cell::default(),
            game: Game::default(),
        };
        INPUT.with(|l| l.borrow_mut().push((hwnd.0 as isize, Rc::new(this))));
        let key = hwnd.0 as isize;
        let mut token = 0;
        unsafe {
            comp.add_CursorChanged(
                &CursorChangedEventHandler::create(Box::new(
                    move |c: Option<ICoreWebView2CompositionController>, _| {
                        let mut cursor = HCURSOR::default();
                        if let Some(c) = c {
                            c.Cursor(&mut cursor)?;
                        }
                        if let Some(i) = input(HWND(key as _)) {
                            i.cursor.set(cursor.0 as isize);
                            // the system asks again only when the mouse moves
                            if i.over.get() || i.held.get() > 0 {
                                SetCursor(Some(cursor));
                            }
                        }
                        Ok(())
                    },
                )),
                &mut token,
            )?;
            // Tab past the page's last field: back to the app
            control.add_MoveFocusRequested(
                &MoveFocusRequestedEventHandler::create(Box::new(
                    move |_, a: Option<ICoreWebView2MoveFocusRequestedEventArgs>| {
                        if let Some(a) = a {
                            a.SetHandled(true)?;
                            if let Ok(root) = GetParent(HWND(key as _)) {
                                let _ = SetFocus(Some(root));
                            }
                        }
                        Ok(())
                    },
                )),
                &mut token,
            )?;
            RegisterDragDrop(hwnd, &IDropTarget::from(Drops(key, Cell::new(false))))?;
        }
        undo.0 = None;
        let pane = Pane {
            hwnd,
            control,
            core,
            env,
            target,
            root,
            page,
            ring: Default::default(),
            compositor,
        };
        pane.place(start.at);
        unsafe { pane.control.SetIsVisible(true) }?;
        Ok(pane)
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// When the person pressed in the page last
    pub fn pressed(&self) -> Option<std::time::Instant> {
        input(self.hwnd)?.game.pressed.get()
    }

    /// Told when the pointer comes to the page's upper edge
    pub fn on_top(&self, f: Box<dyn Fn()>) {
        if let Some(i) = input(self.hwnd) {
            *i.game.on_top.borrow_mut() = Some(f);
        }
    }

    /// As if the mouse had gone so far
    #[cfg(debug_assertions)]
    pub fn turned(&self, by: (i32, i32)) {
        if let Some(i) = input(self.hwnd) {
            i.follow(self.hwnd);
            i.turned(self.hwnd, by);
        }
    }

    pub fn core(&self) -> &ICoreWebView2 {
        &self.core
    }
    pub fn control(&self) -> &ICoreWebView2Controller {
        &self.control
    }
    pub fn env(&self) -> &ICoreWebView2Environment {
        &self.env
    }

    /// In pixels of the window it is in: x, y, width, height
    pub fn place(&self, at: (i32, i32, i32, i32)) {
        let size = Vector2 {
            X: at.2 as f32,
            Y: at.3 as f32,
        };
        let _ = (self.root.SetSize(size), self.page.SetSize(size));
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                None,
                at.0,
                at.1,
                at.2,
                at.3,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            let _ = self.control.SetBounds(RECT {
                left: 0,
                top: 0,
                right: at.2,
                bottom: at.3,
            });
        }
        self.moved();
    }

    /// Rounds the corners of what is seen here, not of what others are shown
    /// (`page`): a frame in the colour of the app behind lies over them, its
    /// inner edge the arc. A clip has steps there, whatever it is asked.
    /// `boxes`: what the app draws over it (its place here, its radius) in this
    /// colour; the edge of their corners is drawn here, for the same reason.
    pub fn round(
        &self,
        radius: i32,
        ground: (u8, u8, u8),
        boxes: &[((i32, i32, i32, i32), i32)],
        colour: (u8, u8, u8),
    ) -> bool {
        let draw = || -> windows_core::Result<()> {
            let over = self.root.Children()?;
            if let Some(old) = self.ring.take() {
                over.Remove(&old)?;
            }
            if radius == 0 && boxes.is_empty() {
                return Ok(());
            }
            let paint = |c: (u8, u8, u8)| {
                self.compositor
                    .CreateColorBrushWithColor(windows::UI::Color {
                        A: 255,
                        R: c.0,
                        G: c.1,
                        B: c.2,
                    })
            };
            let (size, w) = (self.root.Size()?, radius as f32);
            let ring = self.compositor.CreateShapeVisual()?;
            ring.SetSize(size)?;
            for &((x0, y0, x1, y1), r) in boxes {
                let shape = self.compositor.CreateRoundedRectangleGeometry()?;
                shape.SetOffset(Vector2 {
                    X: x0 as f32,
                    Y: y0 as f32,
                })?;
                shape.SetSize(Vector2 {
                    X: (x1 - x0) as f32,
                    Y: (y1 - y0) as f32,
                })?;
                shape.SetCornerRadius(Vector2 {
                    X: r as f32,
                    Y: r as f32,
                })?;
                let shape = self.compositor.CreateSpriteShapeWithGeometry(&shape)?;
                shape.SetFillBrush(&paint(colour)?)?;
                ring.Shapes()?.Append(&shape)?;
            }
            let arc = self.compositor.CreateRoundedRectangleGeometry()?;
            arc.SetOffset(Vector2 {
                X: -w / 2.,
                Y: -w / 2.,
            })?;
            arc.SetSize(Vector2 {
                X: size.X + w,
                Y: size.Y + w,
            })?;
            arc.SetCornerRadius(Vector2 {
                X: w * 1.5,
                Y: w * 1.5,
            })?;
            if radius > 0 {
                let line = self.compositor.CreateSpriteShapeWithGeometry(&arc)?;
                line.SetStrokeThickness(w)?;
                line.SetStrokeBrush(&paint(ground)?)?;
                ring.Shapes()?.Append(&line)?;
            }
            over.InsertAtTop(&ring)?;
            self.ring.replace(Some(ring));
            Ok(())
        };
        draw().is_ok()
    }

    /// Every frame of the app: cheap, says something only when it is so
    pub fn moved(&self) {
        moved(self.hwnd);
    }

    /// `painted`: the engine draws, whether it is in sight here or not
    pub fn show(&self, on: bool, painted: bool) {
        unsafe {
            let _ = ShowWindow(self.hwnd, if on { SW_SHOWNA } else { SW_HIDE });
            let _ = self.control.SetIsVisible(painted);
        }
    }

    /// Pictures of the page alone, until `gone`
    pub fn take(
        &self,
        gone: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> windows_core::Result<super::take::Take> {
        super::take::Take::new(&self.page.cast()?, gone)
    }

    pub fn reparent(&self, to: isize) -> windows_core::Result<()> {
        unsafe {
            SetParent(self.hwnd, Some(HWND(to as _)))?;
            self.control.NotifyParentWindowPositionChanged()
        }
    }

    pub fn focus(&self) {
        focus(self.hwnd);
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        let _ = unsafe { self.control.Close() };
        let _ = self.target.Close();
        let _ = self.compositor.Close();
        gone(self.hwnd);
    }
}

fn environment(start: &Start) -> anyhow::Result<ICoreWebView2Environment> {
    let options = CoreWebView2EnvironmentOptions::default();
    unsafe {
        options.set_additional_browser_arguments(start.args.clone());
        options.set_are_browser_extensions_enabled(false);
        // thin, over the page: the wide ones take room from a game and are white
        options.set_scroll_bar_style(COREWEBVIEW2_SCROLLBAR_STYLE_FLUENT_OVERLAY);
        let mut lang = [0u16; 85];
        let n = LCIDToLocaleName(
            GetUserDefaultUILanguage() as u32,
            Some(&mut lang),
            LOCALE_ALLOW_NEUTRAL_NAMES,
        )
        .max(1) as usize;
        options.set_language(String::from_utf16_lossy(&lang[..n - 1]));
    }
    let options = ICoreWebView2EnvironmentOptions::from(options);
    let folder = HSTRING::from(start.folder.as_os_str());
    let (tx, rx) = std::sync::mpsc::channel();
    let done = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |e, env| {
        let _ = tx.send(e.map(|()| env));
        Ok(())
    }));
    unsafe { CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &folder, &options, &done) }
        .context("environment")?;
    webview2_com::wait_with_pump(rx)
        .map_err(|e| anyhow!("{e:?}"))??
        .ok_or_else(|| anyhow!("no environment"))
}

fn controller(
    env: &ICoreWebView2Environment,
    hwnd: HWND,
    (r, g, b): (u8, u8, u8),
) -> anyhow::Result<ICoreWebView2CompositionController> {
    let (tx, rx) = std::sync::mpsc::channel();
    let done =
        CreateCoreWebView2CompositionControllerCompletedHandler::create(Box::new(move |e, c| {
            let _ = tx.send(e.map(|()| c));
            Ok(())
        }));
    unsafe {
        let env = env.cast::<ICoreWebView2Environment10>()?;
        let o = env.CreateCoreWebView2ControllerOptions()?;
        o.SetIsInPrivateModeEnabled(true)?;
        o.cast::<ICoreWebView2ControllerOptions3>()?
            .SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                R: r,
                G: g,
                B: b,
                A: 255,
            })?;
        env.CreateCoreWebView2CompositionControllerWithOptions(hwnd, &o, &done)?;
    }
    webview2_com::wait_with_pump(rx)
        .map_err(|e| anyhow!("{e:?}"))??
        .ok_or_else(|| anyhow!("no controller"))
}

/// What a test cannot do from outside
#[cfg(debug_assertions)]
impl Pane {
    /// The number of the pointer's shape (32512 the arrow, 0 none)
    pub fn cursor(&self) -> u32 {
        let mut id = 0;
        let _ = self
            .control
            .cast::<ICoreWebView2CompositionController>()
            .and_then(|c| unsafe { c.SystemCursorId(&mut id) });
        id
    }

    /// As on a screen of another scale; 0: what the screen says again
    pub fn scale(&self, scale: f64) {
        if let Ok(c) = self.control.cast::<ICoreWebView2Controller3>() {
            unsafe {
                let mut was = 0.;
                let _ = c.RasterizationScale(&mut was);
                let _ = c.SetShouldDetectMonitorScaleChanges(scale == 0.);
                if scale > 0. {
                    let _ = c.SetRasterizationScale(scale);
                }
                log::info!("activity scale: {was} before");
            }
        }
    }

    /// Text let go over the page, through the window's own drop target
    pub fn drop_text(&self, x: i32, y: i32, text: &str) -> windows_core::Result<()> {
        use windows::Win32::System::Com::{
            DVASPECT_CONTENT, FORMATETC, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
        };
        use windows::Win32::System::Memory::{
            GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock,
        };
        let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
        let mut p = POINT { x, y };
        unsafe {
            let what: IDataObject =
                windows::Win32::UI::Shell::SHCreateDataObject(None, None, None)?;
            let g = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2)?;
            std::ptr::copy_nonoverlapping(units.as_ptr(), GlobalLock(g).cast(), units.len());
            let _ = GlobalUnlock(g);
            let kind = FORMATETC {
                cfFormat: 13,
                ptd: std::ptr::null_mut(),
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: TYMED_HGLOBAL.0 as u32,
            };
            what.SetData(
                &kind,
                &STGMEDIUM {
                    tymed: TYMED_HGLOBAL.0 as u32,
                    u: STGMEDIUM_0 { hGlobal: g },
                    pUnkForRelease: Default::default(),
                },
                true,
            )?;
            let _ = ClientToScreen(self.hwnd, &mut p);
            let (at, to) = (
                POINTL { x: p.x, y: p.y },
                IDropTarget::from(Drops(self.hwnd.0 as isize, Cell::new(false))),
            );
            let mut e = DROPEFFECT(1);
            to.DragEnter(&what, MODIFIERKEYS_FLAGS(1), at, &mut e)?;
            for _ in 0..3 {
                e = DROPEFFECT(1);
                to.DragOver(MODIFIERKEYS_FLAGS(1), at, &mut e)?;
            }
            to.Drop(&what, MODIFIERKEYS_FLAGS(0), at, &mut e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mouse_reaches_the_page_as_the_system_says_it() {
        for (msg, kind) in [
            (WM_MOUSEMOVE, COREWEBVIEW2_MOUSE_EVENT_KIND_MOVE),
            (
                WM_LBUTTONDOWN,
                COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_DOWN,
            ),
            (WM_RBUTTONUP, COREWEBVIEW2_MOUSE_EVENT_KIND_RIGHT_BUTTON_UP),
            (
                WM_MBUTTONDBLCLK,
                COREWEBVIEW2_MOUSE_EVENT_KIND_MIDDLE_BUTTON_DOUBLE_CLICK,
            ),
            (WM_XBUTTONDOWN, COREWEBVIEW2_MOUSE_EVENT_KIND_X_BUTTON_DOWN),
            (WM_MOUSEWHEEL, COREWEBVIEW2_MOUSE_EVENT_KIND_WHEEL),
            (
                WM_MOUSEHWHEEL,
                COREWEBVIEW2_MOUSE_EVENT_KIND_HORIZONTAL_WHEEL,
            ),
        ] {
            assert_eq!(mouse_kind(msg), Some(kind));
        }
        assert_eq!(mouse_kind(WM_KEYDOWN), None);
        // down one notch, with control held; the second side button
        assert_eq!(mouse_data(WM_MOUSEWHEEL, 0xFF88_0008) as i32, -120);
        assert_eq!(mouse_data(WM_XBUTTONUP, 0x0002_0000), 2);
        assert_eq!(mouse_data(WM_LBUTTONDOWN, 0xFFFF_0001), 0);
        // left of and above the page, in a drag
        assert_eq!(
            point(LPARAM(0xFFF6_FFFBu32 as isize)),
            POINT { x: -5, y: -10 }
        );
        // turning on and on: every way adds up, the middle only in between
        let (size, mut at, mut went) = ((800, 600), (400, 300), 0);
        for _ in 0..500 {
            for next in steps(at, (137, 0), size) {
                assert!(
                    (0..=size.0).contains(&next.0) && (0..=size.1).contains(&next.1),
                    "{next:?}"
                );
                if next != (400, 300) || at.0 >= 80 && at.0 <= 720 {
                    went += next.0 - at.0;
                }
                at = next;
            }
        }
        assert_eq!(went, 137 * 500);
        assert_eq!(
            [
                press(WM_XBUTTONDBLCLK),
                press(WM_MBUTTONUP),
                press(WM_MOUSEMOVE)
            ],
            [Press::Down, Press::Up, Press::None]
        );
    }
}
