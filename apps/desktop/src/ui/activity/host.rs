//! The system's web view for an activity: one page at a time, private, only
//! while the activity runs (Maher, K64 point 1). It shares nothing with the
//! players in messages (`ui/web_player`): its own engine and folder, both
//! gone when the activity ends. What the page could reach for is refused,
//! other addresses do not even resolve, and its memory is watched.
//!
//! What this file is told by the engine goes out as [`Ev`]; what touches the
//! web view runs outside GPUI's borrow of the app (it pumps messages).

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context as _, anyhow};
use futures::channel::mpsc::UnboundedSender;
use gpui::{Bounds, Hitbox, MouseDownEvent, Pixels, Window, px};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, WAIT_OBJECT_0};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, RGN_AND, RGN_DIFF, SetWindowRgn,
};
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    TerminateProcess, WaitForSingleObject,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetAsyncKeyState, GetFocus, SetFocus, VK_ESCAPE, VK_F, VK_F11, VK_RETURN,
};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::{
    GW_HWNDPREV, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW, IsIconic, IsWindowVisible, IsZoomed,
    WS_EX_LAYERED, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TRANSPARENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowRect, HWND_TOP, IsChild, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SetWindowPos,
};
use windows_core::{BOOL, HSTRING, Interface as _, PWSTR};

/// Older engines are not started (proposal 0067, 7.2).
const OLDEST_ENGINE: u32 = 150;
/// While it loads the page is shown far outside the window: a hidden one is
/// slowed down by the engine and took twelve seconds instead of one.
const AWAY: i32 = -20000;
/// Covered for this part or more (a dialog, a big menu): hidden whole.
const MOSTLY_COVERED: f32 = 0.6;
/// Corners of the page's place.

/// First of all in every frame, before the page: no direct connections (they
/// would show the person's address), nothing that opens a window of Windows in
/// front of the app or looks outside the page (files, folders, printing,
/// sharing, paying, devices, passkeys, the colour picker, a floating window),
/// no writing to the clipboard (what the page keeps of `execCommand` cannot be
/// talked round: nothing the page may replace is used in it), and about 60 pictures a second
/// (every second or third of the screen's, evenly), except for an activity that
/// is larger than its small box (`wide`), over the whole screen (`fast`,
/// [`super::full::FIRST`]) and while a game holds the pointer: then as many as
/// the screen shows.
/// Last: the engine loses the first shape of the pointer after a page hid it
/// (`cursor:none`), so another one stands in for a moment (`pane.rs` moves on).
const FIRST: &str = "(()=>{for(const k of ['RTCPeerConnection','webkitRTCPeerConnection','RTCDataChannel','RTCIceTransport','RTCDtlsTransport','RTCSctpTransport','WebTransport',\
'showOpenFilePicker','showSaveFilePicker','showDirectoryPicker','print','EyeDropper','documentPictureInPicture','PaymentRequest','PresentationRequest'])try{delete window[k]}catch(e){}\
for(const k of ['share','canShare','credentials','usb','hid','serial','bluetooth','clipboard','registerProtocolHandler'])try{delete Navigator.prototype[k]}catch(e){}\
try{delete HTMLVideoElement.prototype.requestPictureInPicture}catch(e){}\
try{const x=document.execCommand,ok={__proto__:null,selectAll:1,insertText:1,insertHTML:1,insertParagraph:1,delete:1,bold:1,italic:1,underline:1,undo:1,redo:1};\
Object.defineProperty(Document.prototype,'execCommand',{value:function(c,_,v){return ok[c=''+c]===1?R(x,this,[c,false,v]):false}})}catch(e){}\
const big=Math.max,low=Math.floor,locked=got(Document.prototype,'pointerLockElement'),r=requestAnimationFrame.bind(window),c=cancelAnimationFrame.bind(window),m=new Map();let id=0,t0=0,q=0,p=0,dt=16.6;const step=t=>{const d=t-p;p=t;if(d>2&&d<20)dt=d<dt?d:dt+(d-dt)*.02;\
if(!fast&&!wide()&&!R(locked,document,[])&&t-t0<dt*(big(1,low(16.7/dt+.3))-.5)){q=r(step);return}t0=t;q=0;const a=[...m.values()];m.clear();for(const f of a)try{f(t)}catch(e){reportError(e)}};\
window.requestAnimationFrame=f=>{m.set(++id,f);if(!q)q=r(step);return id};window.cancelAnimationFrame=i=>{m.delete(i);if(!m.size&&q){c(q);q=0}};\
const G=getComputedStyle.bind(window),T=setTimeout.bind(window);let hid=false,busy=false;const look=e=>{const n=e.target;if(busy||!(n instanceof Element))return;const s=G(n).cursor,was=hid;hid=s==='none';if(!was||hid)return;\
busy=true;const d=new CSSStyleSheet(),D=document;d.replaceSync('*{cursor:'+(s==='default'||s==='auto'?'pointer':'default')+'!important}');D.adoptedStyleSheets=[...D.adoptedStyleSheets,d];\
T(()=>{D.adoptedStyleSheets=D.adoptedStyleSheets.filter(x=>x!==d);busy=false},90)};\
const o={capture:true,passive:true};addEventListener('pointerover',look,o);addEventListener('pointermove',e=>{if(hid)look(e)},o)})()";

/// All that runs before a page. A video site's player asks for nothing: over
/// the whole screen it goes by our own button.
fn first_script(page: &Page) -> String {
    // our own way to hear the mouse has no acceleration at all
    let mouse = if super::pane::own_mouse() {
        "{const r=Element.prototype.requestPointerLock;Element.prototype.requestPointerLock=function(){return R(r,this,[])}}"
    } else {
        ""
    };
    let (wide, full) = if matches!(page, Page::Remote { .. }) {
        ("R(inner,window,[])>420", super::full::FIRST)
    } else {
        ("false", "")
    };
    // kept before the page runs: it may replace all of these, also `call`
    format!(
        "(()=>{{const R=Reflect.apply,got=(o,k)=>(Object.getOwnPropertyDescriptor(o,k)||{{}}).get||(()=>0),inner=got(window,'innerWidth');let fast=false;const wide=()=>{wide};{FIRST};{full}{mouse}}})()"
    )
}

use super::pane::{Pane, Start};
use super::watch::{host_of, plain_host};

/// What to open.
pub enum Page {
    /// A page of the activities service: its one-time address and its origin
    /// (`https://draw.example`), the only place it may ever be at.
    Remote { start: String, origin: String },
    /// A page made here and served from memory; `hosts` are the names it may
    /// reach (`*.example.com` for all below).
    Own {
        address: String,
        html: String,
        csp: String,
        hosts: Vec<String>,
    },
}

/// One of `hosts` (exactly, or below a `*.` one).
pub fn known_host(address: &str, hosts: &[String]) -> bool {
    let host = host_of(address);
    !host.is_empty()
        && hosts.iter().any(|h| match h.strip_prefix("*.") {
            Some(below) => {
                host == below || host.strip_suffix(below).is_some_and(|r| r.ends_with('.'))
            }
            None => host == *h,
        })
}

impl Page {
    fn first(&self) -> &str {
        match self {
            Page::Remote { start, .. } => start,
            Page::Own { address, .. } => address,
        }
    }
    /// The window itself stays at these.
    fn may_be_at(&self, to: &str) -> bool {
        to == "about:blank"
            || match self {
                Page::Remote { start, origin } => {
                    to == start || to == format!("{origin}/.zrzur/frame")
                }
                Page::Own { address, .. } => to == address,
            }
    }
    /// A frame inside it may show these.
    fn may_frame(&self, to: &str) -> bool {
        to.starts_with("about:")
            || match self {
                Page::Remote { origin, .. } => to
                    .strip_prefix("blob:")
                    .unwrap_or(to)
                    .starts_with(&format!("{origin}/")),
                Page::Own { hosts, .. } => to.starts_with("https://") && known_host(to, hosts),
            }
    }
    /// UDP past our gateway is off even if [`FIRST`] were got round, and no
    /// name but the ones the activity needs is ever looked up.
    /// Sound starts by itself: the person pressed "join" in the app, and that
    /// press counts (said here, wry's own switch is lost beside other ones).
    fn browser_args(&self) -> String {
        let mut rules = "MAP * ~NOTFOUND".to_owned();
        let own = [host_of(self.first())];
        let names: &[String] = match self {
            Page::Remote { .. } => &own,
            Page::Own { hosts, .. } => hosts,
        };
        // a name that is not plain is left out, so it does not resolve at all
        for h in names
            .iter()
            .filter(|h| plain_host(h.strip_prefix("*.").unwrap_or(h)))
        {
            rules += &format!(" , EXCLUDE {h}");
            if let Some(below) = h.strip_prefix("*.") {
                rules += &format!(" , EXCLUDE {below}");
            }
        }
        format!(
            "--autoplay-policy=no-user-gesture-required --force-webrtc-ip-handling-policy=disable_non_proxied_udp --webrtc-ip-handling-policy=disable_non_proxied_udp --host-resolver-rules=\"{rules}\" \
             --disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,WebGPU,WebGPUService,SpareRendererForSitePerProcess,Translate,MediaRouter,HardwareMediaKeyHandling \
             --disable-extensions --disable-component-update --disable-background-networking --dns-prefetch-disable --no-pings"
        )
    }
}

#[derive(Debug)]
pub enum Ev {
    Message(super::bridge::Letter),
    Loaded,
    Stopped(&'static str),
    /// a new window the page asked for (nothing opened)
    Link(String),
    Memory(u64),
    /// F11 in the page
    Full,
    /// Escape in the page while nothing holds the pointer, over the whole screen
    Leave,
    /// Escape while the page holds the pointer: the engine lets it go
    Freed,
    /// the pointer is at the page's upper edge
    Edge,
}

struct Seen {
    window: isize,
    /// only to look at: presses go to the app under it
    still: bool,
    /// of its corners
    radius: f32,
    /// the app's colour behind them
    ground: gpui::Hsla,
    bounds: Bounds<Pixels>,
    mask: Bounds<Pixels>,
    hitbox: Hitbox,
}

/// The page's window
fn pane(
    parent: isize,
    folder: &Path,
    page: &std::rc::Rc<Page>,
    tell: &UnboundedSender<Ev>,
) -> anyhow::Result<Pane> {
    const DARK: (u8, u8, u8) = (13, 14, 23);
    // the engine would stop drawing under other windows, for the
    // others too: that is decided here ([`covered`])
    let args = page.browser_args().replace(
        "--disable-features=",
        "--disable-features=CalculateNativeWinOcclusion,",
    );
    let pane = Pane::new(
        parent,
        Start {
            folder,
            args,
            background: DARK,
            at: (AWAY, 0, 800, 500),
        },
    )
    .context("web view")?;
    guarded(&pane, page, tell).context("protections")?;
    Ok(pane)
}

fn stays(page: &Page, to: &str) -> bool {
    let ok = page.may_be_at(to);
    if !ok {
        log::warn!("activity: stopped leaving the page");
    }
    ok
}

/// The page's first script, no developer tools,
/// no zoom, no menus, no filling in, no downloads, no windows, and no other
/// place than its own.
fn guarded(
    pane: &Pane,
    page: &std::rc::Rc<Page>,
    tell: &UnboundedSender<Ev>,
) -> anyhow::Result<()> {
    let core = pane.core();
    unsafe {
        let s = core.Settings()?;
        s.SetAreDefaultContextMenusEnabled(false)?;
        s.SetIsZoomControlEnabled(false)?;
        s.SetAreDevToolsEnabled(false)?;
        s.cast::<ICoreWebView2Settings3>()?
            .SetAreBrowserAcceleratorKeysEnabled(false)?;
        s.cast::<ICoreWebView2Settings4>()?
            .SetIsGeneralAutofillEnabled(false)?;
        s.cast::<ICoreWebView2Settings5>()?
            .SetIsPinchZoomEnabled(false)?;
        s.cast::<ICoreWebView2Settings6>()?
            .SetIsSwipeNavigationEnabled(false)?;
        let mut token = 0i64;
        let nav = page.clone();
        core.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(
                move |_, a: Option<ICoreWebView2NavigationStartingEventArgs>| {
                    a.map_or(Ok(()), |a| a.SetCancel(!stays(&nav, &read(|p| a.Uri(p)))))
                },
            )),
            &mut token,
        )?;
        let links = tell.clone();
        core.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(
                move |_, a: Option<ICoreWebView2NewWindowRequestedEventArgs>| {
                    let Some(a) = a else { return Ok(()) };
                    a.SetHandled(true)?;
                    let _ = links.unbounded_send(Ev::Link(read(|p| a.Uri(p))));
                    Ok(())
                },
            )),
            &mut token,
        )?;
        core.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(
                |_, a: Option<ICoreWebView2DownloadStartingEventArgs>| {
                    let Some(a) = a else { return Ok(()) };
                    a.SetHandled(true)?;
                    a.SetCancel(true)
                },
            )),
            &mut token,
        )?;
    }
    let (to, first) = (core.clone(), HSTRING::from(first_script(page)));
    AddScriptToExecuteOnDocumentCreatedCompletedHandler::wait_for_async_operation(
        Box::new(move |done| {
            unsafe { to.AddScriptToExecuteOnDocumentCreated(&first, &done) }.map_err(Into::into)
        }),
        Box::new(|e, _| e),
    )
    .map_err(|e| anyhow!("first script: {e:?}"))
}

struct Live {
    view: Pane,
    env: ICoreWebView2Environment,
    /// the window it is in now, and the main one
    parent: isize,
    home: isize,
    still: bool,
    tell: UnboundedSender<Ev>,
    procs: HashMap<u32, isize>,
    folder: PathBuf,
    /// the engine's first process: all others, the sound's too, are its own
    engine: u32,
    /// said to those who take pictures of the page when it ends; while one of
    /// them holds it the page is painted, seen here or not
    gone: std::sync::Arc<std::sync::atomic::AtomicBool>,
    painted: bool,
    /// other windows lie over all of the app
    covered: bool,
    shown: bool,
    loaded: bool,
    rect: (i32, i32, i32, i32),
    region: Vec<((i32, i32, i32, i32), i32)>,
    ground: [u8; 3],
    over: u8,
    /// the page has the keys, as the engine says
    focused: bool,
    /// lists and hints of the page stay in its place
    _lists: super::lists::Watch,
}

thread_local! {
    static LIVE: RefCell<Option<Live>> = const { RefCell::new(None) };
    static SEEN: RefCell<Option<Seen>> = const { RefCell::new(None) };
    /// windows with a frame to come
    static SCHEDULED: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
}

/// The engine's main version, or None without one.
fn engine() -> Option<u32> {
    let mut v = PWSTR::null();
    unsafe { GetAvailableCoreWebView2BrowserVersionString(windows_core::PCWSTR::null(), &mut v) }
        .ok()?;
    if v.is_null() {
        return None;
    }
    take_pwstr(v).split('.').next()?.parse().ok()
}

/// Text of the engine, given back to it at the end
struct Raw(PWSTR);
impl Drop for Raw {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(self.0.0 as _)) }
    }
}

pub(super) fn read(f: impl FnOnce(*mut PWSTR) -> windows_core::Result<()>) -> String {
    let mut s = PWSTR::null();
    if f(&mut s).is_ok() && !s.is_null() {
        take_pwstr(s)
    } else {
        String::new()
    }
}

pub fn is_open() -> bool {
    LIVE.with(|l| l.borrow().is_some())
}

fn alive(pid: u32) -> bool {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else {
            return false;
        };
        let running = WaitForSingleObject(h, 0) != WAIT_OBJECT_0;
        let _ = CloseHandle(h);
        running
    }
}

/// Folders left by a run that ended hard: `<pid>-<time>` of nobody.
fn sweep(all: &Path) {
    for e in std::fs::read_dir(all).into_iter().flatten().flatten() {
        let pid = e
            .file_name()
            .to_str()
            .and_then(|n| n.split_once('-')?.0.parse::<u32>().ok());
        if pid.is_some_and(|p| p != std::process::id() && !alive(p)) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// The engine's folder goes with this, unless a running page took it over
struct Tidy(Option<PathBuf>);
impl Drop for Tidy {
    fn drop(&mut self) {
        if let Some(folder) = self.0.take() {
            std::thread::spawn(move || remove(&folder));
        }
    }
}

/// The engine lets go of its files a little after its end.
fn remove(folder: &Path) {
    for _ in 0..40 {
        if std::fs::remove_dir_all(folder).is_ok() || !folder.exists() {
            return;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    log::warn!("activity: a folder stays until the next start");
}

fn all_folders() -> PathBuf {
    crate::session::data_dir().join("activities")
}

/// What a run that ended hard left behind; once, when the app starts.
pub fn sweep_old() {
    std::thread::spawn(|| {
        sweep(&all_folders());
        super::cache::sweep();
    });
}

thread_local! {
    static STARTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Starting the engine lets other work of the app in, so a second start
/// could come in the middle of the first.
pub fn is_starting() -> bool {
    STARTING.get()
}

/// Starts the engine and opens the page. `owner`: whose files may be kept for
/// the next start (`cache.rs`); the engine itself keeps nothing.
pub fn open(
    parent: isize,
    page: Page,
    owner: Option<super::cache::Owner>,
    tell: UnboundedSender<Ev>,
) -> anyhow::Result<()> {
    if STARTING.replace(true) {
        return Err(anyhow!("another one is starting"));
    }
    let r = start(parent, page, owner, tell);
    STARTING.set(false);
    r
}

fn start(
    parent: isize,
    page: Page,
    owner: Option<super::cache::Owner>,
    tell: UnboundedSender<Ev>,
) -> anyhow::Result<()> {
    close(false);
    if engine().is_none_or(|v| v < OLDEST_ENGINE) {
        return Err(anyhow!("engine"));
    }
    let all = all_folders();
    sweep(&all);
    let folder = all.join(format!(
        "{}-{}",
        std::process::id(),
        std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_millis())
    ));
    std::fs::create_dir_all(&folder).context("data folder")?;
    let mut tidy = Tidy(Some(folder.clone()));
    // `<input type=file>` opens no box of Windows; the page hears "cancel".
    // (Page.setInterceptFileChooserDialog ends with the page's first reload.)
    let settings = folder.join("EBWebView");
    std::fs::create_dir_all(&settings)
        .and_then(|()| {
            std::fs::write(
                settings.join("Local State"),
                r#"{"select_file_dialogs":{"allowed":false}}"#,
            )
        })
        .context("engine settings")?;
    let page = std::rc::Rc::new(page);
    let first = page.first().to_owned();
    let view = pane(parent, &folder, &page, &tell)?;
    let env = view.env().clone();
    let mut pid = 0u32;
    unsafe {
        let core = view.core().clone();
        let s = core.Settings()?;
        s.SetIsWebMessageEnabled(true)?;
        s.SetAreHostObjectsAllowed(false)?;
        s.SetAreDefaultScriptDialogsEnabled(false)?;
        s.SetIsStatusBarEnabled(false)?;
        s.SetIsBuiltInErrorPageEnabled(false)?;
        s.cast::<ICoreWebView2Settings4>()?
            .SetIsPasswordAutosaveEnabled(false)?;
        // the engine keeps less for later, only what the page needs now
        core.cast::<ICoreWebView2_19>()?
            .SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW)?;
        core.BrowserProcessId(&mut pid)?;
        let mut token = 0i64;
        core.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(
                |_, a: Option<ICoreWebView2PermissionRequestedEventArgs>| {
                    if let Some(a) = a {
                        a.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                    }
                    Ok(())
                },
            )),
            &mut token,
        )?;
        let frames = page.clone();
        core.add_FrameNavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(
                move |_, a: Option<ICoreWebView2NavigationStartingEventArgs>| {
                    if let Some(a) = a
                        && !frames.may_frame(&read(|p| a.Uri(p)))
                    {
                        log::warn!("activity: stopped a frame");
                        a.SetCancel(true)?;
                    }
                    Ok(())
                },
            )),
            &mut token,
        )?;
        // other programs, password boxes and pictures of the screen: never
        core.cast::<ICoreWebView2_18>()?
            .add_LaunchingExternalUriScheme(
                &LaunchingExternalUriSchemeEventHandler::create(Box::new(
                    |_, a: Option<ICoreWebView2LaunchingExternalUriSchemeEventArgs>| {
                        a.map_or(Ok(()), |a| a.SetCancel(true))
                    },
                )),
                &mut token,
            )?;
        core.cast::<ICoreWebView2_10>()?
            .add_BasicAuthenticationRequested(
                &BasicAuthenticationRequestedEventHandler::create(Box::new(
                    |_, a: Option<ICoreWebView2BasicAuthenticationRequestedEventArgs>| {
                        a.map_or(Ok(()), |a| a.SetCancel(true))
                    },
                )),
                &mut token,
            )?;
        core.cast::<ICoreWebView2_27>()?.add_ScreenCaptureStarting(
            &ScreenCaptureStartingEventHandler::create(Box::new(
                |_, a: Option<ICoreWebView2ScreenCaptureStartingEventArgs>| {
                    a.map_or(Ok(()), |a| a.SetCancel(true))
                },
            )),
            &mut token,
        )?;
        // a driven test run plays nothing aloud, videos too
        #[cfg(debug_assertions)]
        if crate::voice::test_start() {
            core.cast::<ICoreWebView2_8>()?.SetIsMuted(true)?;
        }
        let control = view.control().clone();
        control.add_GotFocus(
            &FocusChangedEventHandler::create(Box::new(|_, _| {
                note_focus(true);
                Ok(())
            })),
            &mut token,
        )?;
        control.add_LostFocus(
            &FocusChangedEventHandler::create(Box::new(|_, _| {
                note_focus(false);
                Ok(())
            })),
            &mut token,
        )?;
        // these two keys are the app's, before the page hears them and also if
        // it does not answer
        let (t, page_window) = (tell.clone(), view.hwnd().0 as isize);
        control.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(
                move |_, a: Option<ICoreWebView2AcceleratorKeyPressedEventArgs>| {
                    let Some(a) = a else { return Ok(()) };
                    let (mut kind, mut key, mut how) = (
                        COREWEBVIEW2_KEY_EVENT_KIND::default(),
                        0u32,
                        COREWEBVIEW2_PHYSICAL_KEY_STATUS::default(),
                    );
                    a.KeyEventKind(&mut kind)?;
                    a.VirtualKey(&mut key)?;
                    a.PhysicalKeyStatus(&mut how)?;
                    if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN {
                        return Ok(());
                    }
                    let first = !how.WasKeyDown.as_bool();
                    let what = match key as u16 {
                        k if k == VK_F11.0 => Ev::Full,
                        k if k == VK_ESCAPE.0 && super::pane::locked(HWND(page_window as _)) => {
                            if first {
                                let _ = t.unbounded_send(Ev::Freed);
                            }
                            return Ok(());
                        }
                        k if k == VK_ESCAPE.0 && super::full::on() => Ev::Leave,
                        _ => return Ok(()),
                    };
                    a.SetHandled(true)?;
                    if first {
                        let _ = t.unbounded_send(what);
                    }
                    Ok(())
                },
            )),
            &mut token,
        )?;
        let t = tell.clone();
        view.on_top(Box::new(move || {
            if super::full::on() {
                let _ = t.unbounded_send(Ev::Edge);
            }
        }));
        let t = tell.clone();
        core.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(move |_, _| {
                stopped(&t, "crash");
                Ok(())
            })),
            &mut token,
        )?;
        let t = tell.clone();
        let gate = RefCell::new(super::bridge::Gate::default());
        core.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(
                move |_, a: Option<ICoreWebView2WebMessageReceivedEventArgs>| {
                    let Some(a) = a else { return Ok(()) };
                    // text only; anything else is not ours
                    let mut raw = PWSTR::null();
                    if a.TryGetWebMessageAsString(&mut raw).is_err() || raw.is_null() {
                        return Ok(());
                    }
                    // looked at in the engine's own copy, freed either way
                    let raw = Raw(raw);
                    match gate
                        .borrow_mut()
                        .pass(raw.0.len(), || raw.0.to_string().unwrap_or_default())
                    {
                        Ok(Some(m)) => drop(t.unbounded_send(Ev::Message(m))),
                        Ok(None) => {}
                        Err(()) => stopped(&t, "flood"),
                    }
                    Ok(())
                },
            )),
            &mut token,
        )?;
        let t = tell.clone();
        core.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(
                move |c: Option<ICoreWebView2>,
                      a: Option<ICoreWebView2NavigationCompletedEventArgs>| {
                    if c.is_some_and(|c| read(|p| c.Source(p)) == "about:blank") {
                        return Ok(());
                    }
                    let mut ok = BOOL::default();
                    if let Some(a) = a {
                        a.IsSuccess(&mut ok)?;
                    }
                    if ok.as_bool() {
                        let _ = t.unbounded_send(Ev::Loaded);
                    } else {
                        stopped(&t, "down");
                    }
                    Ok(())
                },
            )),
            &mut token,
        )?;
        // our frame around the activity's page comes also when its server is
        // down: then the page in it is one line of the service's
        if let Page::Remote { origin, .. } = &*page {
            let (origin, t) = (origin.clone(), tell.clone());
            core.cast::<ICoreWebView2_2>()?
                .add_WebResourceResponseReceived(
                    &WebResourceResponseReceivedEventHandler::create(Box::new(
                        move |_, a: Option<ICoreWebView2WebResourceResponseReceivedEventArgs>| {
                            let Some(a) = a else { return Ok(()) };
                            let (request, answer) = (a.Request()?, a.Response()?);
                            let mut status = 0;
                            answer.StatusCode(&mut status)?;
                            if status >= 500 && is_down(&origin, &read(|p| request.Uri(p)), status)
                            {
                                stopped(&t, "down");
                            }
                            Ok(())
                        },
                    )),
                    &mut token,
                )?;
        }
        // our own page: every request to its host is answered here
        if let Page::Own { address, .. } = &*page {
            let filter = HSTRING::from(format!("https://{}/*", host_of(address)));
            core.AddWebResourceRequestedFilter(&filter, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
            let (own, maker) = (page.clone(), env.clone());
            core.add_WebResourceRequested(
                &WebResourceRequestedEventHandler::create(Box::new(move |_, a: Option<ICoreWebView2WebResourceRequestedEventArgs>| {
                    let (Some(a), Page::Own { address, html, csp, .. }) = (a, &*own) else { return Ok(()) };
                    let request = a.Request()?;
                    let (status, reason, body, headers) = if read(|p| request.Uri(p)) == *address {
                        let h = format!("Content-Type: text/html; charset=utf-8\r\nContent-Security-Policy: {csp}\r\nCache-Control: no-store\r\nReferrer-Policy: strict-origin-when-cross-origin");
                        (200, "OK", html.as_bytes(), h)
                    } else {
                        (404, "Not Found", &b""[..], "Content-Type: text/plain".to_owned())
                    };
                    let stream = SHCreateMemStream(Some(body));
                    let answer = maker.CreateWebResourceResponse(stream.as_ref(), status, &HSTRING::from(reason), &HSTRING::from(headers))?;
                    a.SetResponse(&answer)
                })),
                &mut token,
            )?;
        }
    }
    if let (Page::Remote { origin, .. }, Some(owner)) = (&*page, owner)
        && let Err(e) = super::kept::start(view.core(), &env, origin, owner)
    {
        log::warn!("activity: nothing is kept for the next start: {e}");
    }
    let mut procs = HashMap::new();
    hold(&mut procs, pid);
    unsafe { view.core().Navigate(&HSTRING::from(&first)) }.context("page")?;
    let live = Live {
        view,
        env,
        parent,
        home: parent,
        still: false,
        tell,
        procs,
        folder,
        engine: pid,
        gone: Default::default(),
        painted: false,
        covered: false,
        shown: false,
        loaded: false,
        rect: (0, 0, 0, 0),
        region: vec![],
        ground: [0; 3],
        over: 0,
        focused: false,
        _lists: super::lists::Watch::new(pid),
    };
    super::mouse::page_is(live.view.hwnd().0 as isize, parent);
    LIVE.with(|l| *l.borrow_mut() = Some(live));
    tidy.0 = None;
    Ok(())
}

thread_local! {
    /// said while the page is made or moved, when it cannot be written down
    static FOCUS: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// The activity's page itself (not one of its files) could not be had
fn is_down(origin: &str, address: &str, status: i32) -> bool {
    (500..600).contains(&status)
        && address
            .strip_prefix(origin)
            .is_some_and(|rest| rest.starts_with("/?frame_id="))
}

/// The page or its engine is no good any more: the app hears it, and the
/// pointer is free at once, before the box goes.
pub(super) fn stopped(tell: &futures::channel::mpsc::UnboundedSender<Ev>, why: &'static str) {
    super::mouse::let_go(super::mouse::Way::Failed);
    let _ = tell.unbounded_send(Ev::Stopped(why));
}

pub(super) fn note_focus(on: bool) {
    super::mouse::keys(on);
    FOCUS.set(Some(on));
    LIVE.with(|l| {
        if let Ok(mut l) = l.try_borrow_mut()
            && let Some(l) = l.as_mut()
        {
            l.focused = on;
            FOCUS.set(None);
        }
    });
}

/// How the page stands before the person
#[derive(Clone, Copy, Debug)]
struct Look {
    loaded: bool,
    shown: bool,
    /// drawn small, only to look at
    still: bool,
    /// its window is the one in front
    front: bool,
    /// and the keys go to the page
    focused: bool,
}

/// A box of the app may come up for the page only while the person is in it.
fn allows(l: Look) -> bool {
    l.loaded && l.shown && !l.still && l.front && l.focused
}

fn look() -> Option<Look> {
    LIVE.with(|l| {
        let mut l = l.try_borrow_mut().ok()?;
        let l = l.as_mut()?;
        if let Some(on) = FOCUS.take() {
            l.focused = on;
        }
        let front = unsafe { GetForegroundWindow() }.0 as isize == l.parent;
        Some(Look {
            loaded: l.loaded,
            shown: l.shown,
            still: l.still,
            front,
            focused: l.focused,
        })
    })
}

/// The engine's page, for what `answers` asks it
pub(super) fn core() -> Option<ICoreWebView2> {
    LIVE.with(|l| l.try_borrow().ok()?.as_ref().map(|l| l.view.core().clone()))
}

/// Decided from the window and the engine, never by what the page says.
pub fn may_ask() -> bool {
    #[allow(unused_mut)]
    let Some(mut l) = look() else { return false };
    #[cfg(debug_assertions)]
    if let Some(on) = dev::FRONT.get() {
        (l.front, l.focused) = (on, on);
    }
    allows(l)
}

/// The page is in sight in the window in front, though the keys may still be
/// elsewhere: enough for the sign-in box a game brings when it is opened
pub fn in_sight() -> bool {
    look().is_some_and(|l| {
        #[cfg(debug_assertions)]
        let l = Look {
            front: dev::FRONT.get().unwrap_or(l.front),
            ..l
        };
        allows(Look { focused: true, ..l })
    })
}

/// Where the page is on the screen, while it may be used
pub(super) fn place_on_screen() -> Option<(i32, i32, i32, i32)> {
    LIVE.with(|l| {
        let l = l.try_borrow().ok()?;
        let l = l.as_ref().filter(|l| l.shown && !l.still)?;
        let (x0, y0, x1, y1) = l.region.first()?.0;
        let mut r = windows::Win32::Foundation::RECT::default();
        unsafe { GetWindowRect(l.view.hwnd(), &mut r) }.ok()?;
        Some((r.left + x0, r.top + y0, r.left + x1, r.top + y1))
    })
}

/// When the person pressed in the page last, the mouse or (now) one of the two
/// keys games use for it: F and Enter. Other keys are held while playing.
pub fn pressed() -> Option<Instant> {
    if [VK_F, VK_RETURN]
        .iter()
        .any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0)
    {
        return Some(Instant::now());
    }
    LIVE.with(|l| l.try_borrow().ok()?.as_ref()?.view.pressed())
}

/// The keys go to the page
pub fn focus_page() {
    LIVE.with(|l| {
        if let Ok(l) = l.try_borrow()
            && let Some(l) = l.as_ref().filter(|l| l.loaded)
        {
            l.view.focus();
        }
    });
}

pub fn loaded() {
    LIVE.with(|l| {
        if let Some(l) = l.borrow_mut().as_mut() {
            l.loaded = true;
        }
    });
}

pub fn post(v: &serde_json::Value) {
    LIVE.with(|l| {
        if let Some(l) = l.borrow().as_ref() {
            let _ = unsafe {
                l.view
                    .core()
                    .PostWebMessageAsJson(&HSTRING::from(v.to_string()))
            };
        }
    });
}

// ------------------------------------------------------------ its place

/// The page's element was drawn: the page goes there after this frame.
pub fn seen(
    bounds: Bounds<Pixels>,
    hitbox: Hitbox,
    still: bool,
    radius: f32,
    ground: gpui::Hsla,
    window: &mut Window,
) {
    // a press in the app's own content takes the keys back from the page
    window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
        if phase == gpui::DispatchPhase::Capture {
            cx.defer(|_| {
                LIVE.with(|l| {
                    if let Ok(l) = l.try_borrow()
                        && let Some(l) = l.as_ref()
                    {
                        focus_back(l.parent)
                    }
                })
            });
        }
    });
    let mask = window.content_mask().bounds;
    SEEN.with(|s| {
        *s.borrow_mut() = Some(Seen {
            window: crate::overlay::win::hwnd_of(window),
            still,
            radius,
            ground,
            bounds,
            mask,
            hitbox,
        })
    });
    schedule(window);
}

/// Every frame of a window that may show it: a page not drawn in it hides.
pub fn after_frame(window: &mut Window) {
    if is_open() {
        schedule(window);
    }
}

fn schedule(window: &mut Window) {
    let hwnd = crate::overlay::win::hwnd_of(window);
    let new = SCHEDULED.with(|s| {
        let mut s = s.borrow_mut();
        let new = !s.contains(&hwnd);
        if new {
            s.push(hwnd);
        }
        new
    });
    if new {
        window.on_next_frame(place);
    }
}

pub(super) fn focus_back(parent: isize) {
    unsafe {
        let main = HWND(parent as _);
        let focus = GetFocus();
        if focus != main && (focus.0.is_null() || IsChild(main, focus).as_bool()) {
            let _ = SetFocus(Some(main));
        }
    }
}

fn move_to(l: &mut Live, window: isize) -> bool {
    l.view.show(false, l.painted);
    focus_back(l.parent);
    if let Err(e) = l.view.reparent(window) {
        log::warn!("activity: not moved to the other window: {e}");
        return false;
    }
    (l.parent, l.shown, l.rect) = (window, false, (0, 0, 0, 0));
    super::mouse::page_is(l.view.hwnd().0 as isize, window);
    l.region.clear();
    true
}

/// The call's own window closes: the page leaves it before, or it would go
/// with it.
pub fn go_home() {
    LIVE.with(|l| {
        if let Ok(mut l) = l.try_borrow_mut()
            && let Some(l) = l.as_mut()
            && l.parent != l.home
        {
            let home = l.home;
            move_to(l, home);
            if super::full::on() {
                super::full::forget();
                let _ = unsafe {
                    l.view
                        .core()
                        .PostWebMessageAsJson(&HSTRING::from(super::full::ENDED))
                };
            }
        }
    });
}

fn area(b: &Bounds<Pixels>) -> f32 {
    f32::from(b.size.width).max(0.) * f32::from(b.size.height).max(0.)
}

fn place(window: &mut Window, cx: &mut gpui::App) {
    use gpui_component::WindowExt as _;
    // a box of ours: the pointer is the person's again
    super::mouse::drawn(window.has_active_dialog(cx));
    let hwnd = crate::overlay::win::hwnd_of(window);
    SCHEDULED.with(|s| s.borrow_mut().retain(|w| *w != hwnd));
    let scale = window.scale_factor();
    let seen = SEEN
        .with(|s| s.borrow_mut().take_if(|s| s.window == hwnd))
        .filter(|s| s.hitbox.was_drawn(window));
    let viewport = Bounds::new(gpui::point(px(0.), px(0.)), window.viewport_size());
    let at = seen.and_then(|s| {
        let visible = s.bounds.intersect(&s.mask).intersect(&viewport);
        let own = s.bounds.intersect(&s.mask);
        let mut cuts = s.hitbox.covered_in(visible, window);
        cuts.retain(|(b, _)| *b != own);
        let covered: f32 = cuts.iter().map(|(b, _)| area(&b.intersect(&visible))).sum();
        (area(&visible) >= 1. && covered < area(&visible) * MOSTLY_COVERED)
            .then_some((s.bounds, visible, cuts, s.still, s.radius, s.ground))
    });
    LIVE.with(|l| {
        let Ok(mut l) = l.try_borrow_mut() else {
            return;
        };
        let Some(l) = l.as_mut().filter(|l| l.loaded) else {
            return;
        };
        l.view.moved();
        // the app draws again: the page too, at once
        if l.covered {
            paint(l);
        }
        if l.parent != hwnd {
            // drawn in the other window now (the call's own): it moves there
            if at.is_none() || !move_to(l, hwnd) {
                return;
            }
        }
        let Some((bounds, visible, cuts, still, radius, ground)) = at else {
            // it goes on (sound, the game) while nobody looks at it
            if l.shown || l.rect.2 == 0 {
                l.shown = false;
                l.rect = (0, 0, 1, 0);
                l.show();
                l._lists.hide();
                focus_back(l.parent);
            }
            return;
        };
        let p = |v: Pixels| (f32::from(v) * scale).round() as i32;
        let rect = (
            p(bounds.origin.x),
            p(bounds.origin.y),
            p(bounds.size.width).max(1),
            p(bounds.size.height).max(1),
        );
        if rect != l.rect {
            l.rect = rect;
            l.region.clear();
            l.view.place(rect);
            unsafe {
                let _ = SetWindowPos(
                    l.view.hwnd(),
                    Some(HWND_TOP),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
        let local = |b: &Bounds<Pixels>| {
            let (x, y) = (p(b.origin.x) - rect.0, p(b.origin.y) - rect.1);
            (
                x,
                y,
                p(b.origin.x + b.size.width) - rect.0,
                p(b.origin.y + b.size.height) - rect.1,
            )
        };
        let r = (radius * scale).round() as i32;
        // the first one: what is seen of the page, and its corners
        let mut region = vec![(local(&visible), r * 2)];
        region.extend(
            cuts.iter()
                .map(|(b, r)| (local(b), (f32::from(*r) * scale).round() as i32 * 2)),
        );
        let bytes = |c: gpui::Hsla| {
            let c = gpui::Rgba::from(c);
            [c.r, c.g, c.b].map(|x| (x * 255.).round() as u8)
        };
        let ground = bytes(ground);
        // the outermost line of a menu, or our line over the whole screen
        let edge = bytes(if super::full::on() {
            crate::ui::frame::tok::bg_raised()
        } else {
            crate::ui::menus::edge()
        });
        if region != l.region || ground != l.ground {
            l.ground = ground;
            // smooth corners where the system can: a window's own shape has steps
            let boxes: Vec<_> = region[1..]
                .iter()
                .filter(|(_, d)| *d > 0)
                .map(|&(b, d)| (b, d / 2))
                .collect();
            let smooth = l.view.round(r, ground.into(), &boxes, edge.into());
            let d = if smooth { 0 } else { r * 2 };
            unsafe {
                let shape = if d > 0 {
                    CreateRoundRectRgn(0, 0, rect.2 + 1, rect.3 + 1, d, d)
                } else {
                    CreateRectRgn(0, 0, rect.2, rect.3)
                };
                let (x0, y0, x1, y1) = region[0].0;
                let clip = CreateRectRgn(x0, y0, x1, y1);
                CombineRgn(Some(shape), Some(shape), Some(clip), RGN_AND);
                let _ = DeleteObject(clip.into());
                for &((x0, y0, x1, y1), d) in &region[1..] {
                    // only what the box covers wholly: its edge is drawn by the page's side
                    let d = if smooth && d > 0 { d + 6 } else { d };
                    let cut = if d > 0 {
                        CreateRoundRectRgn(x0, y0, x1 + 1, y1 + 1, d, d)
                    } else {
                        CreateRectRgn(x0, y0, x1, y1)
                    };
                    CombineRgn(Some(shape), Some(shape), Some(cut), RGN_DIFF);
                    let _ = DeleteObject(cut.into());
                }
                // the system owns the region from here
                SetWindowRgn(l.view.hwnd(), Some(shape), true);
            }
            l.region = region;
        }
        if still != l.still {
            l.still = still;
            unsafe {
                let _ = EnableWindow(l.view.hwnd(), !still);
            }
            if still {
                focus_back(l.parent);
            }
        }
        if !l.shown {
            l.shown = true;
            l.show();
        }
    });
}

// ----------------------------------------------------------- its memory

/// The engine's processes are ended, if need be, by handles taken while they
/// ran, never by a bare number that may be somebody else's by then.
fn hold(procs: &mut HashMap<u32, isize>, pid: u32) {
    if let std::collections::hash_map::Entry::Vacant(e) = procs.entry(pid)
        && let Ok(h) = unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, pid) }
    {
        e.insert(h.0 as isize);
    }
}

fn private_bytes(pid: u32) -> u64 {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return 0;
        };
        let mut c = PROCESS_MEMORY_COUNTERS_EX {
            cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        let ok =
            GetProcessMemoryInfo(h, (&raw mut c).cast::<PROCESS_MEMORY_COUNTERS>(), c.cb).is_ok();
        let _ = CloseHandle(h);
        if ok { c.PrivateUsage as u64 } else { 0 }
    }
}

/// All processes of this engine, by its own list.
fn pids(env: &ICoreWebView2Environment) -> Vec<u32> {
    unsafe {
        let Ok(list) = env
            .cast::<ICoreWebView2Environment8>()
            .and_then(|e| e.GetProcessInfos())
        else {
            return vec![];
        };
        let mut n = 0;
        let _ = list.Count(&mut n);
        (0..n)
            .filter_map(|i| {
                let mut pid = 0i32;
                list.GetValueAtIndex(i).ok()?.ProcessId(&mut pid).ok()?;
                Some(pid as u32)
            })
            .collect()
    }
}

/// A computer with little memory gets the smaller limit.
pub fn small_computer() -> bool {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() && m.ullTotalPhys <= 9 << 30
}

/// One look of the guard; the time until the next one.
pub fn guard(limit: u64) -> Duration {
    let over = LIVE.with(|l| {
        let mut l = l.borrow_mut();
        let l = l.as_mut()?;
        paint(l);
        let mut sum = 0;
        for pid in pids(&l.env) {
            hold(&mut l.procs, pid);
            sum += private_bytes(pid);
        }
        let _ = l.tell.unbounded_send(Ev::Memory(sum));
        // twice in a row, or far over at once
        l.over = if sum > limit { l.over + 1 } else { 0 };
        let end = l.over >= 2 || sum > limit * 3 / 2;
        if end {
            stopped(&l.tell, "memory");
        }
        Some((end, sum > limit * 2 / 3))
    });
    match over {
        Some((true, _)) => {
            close(false);
            Duration::from_millis(250)
        }
        Some((_, true)) => Duration::from_millis(250),
        _ => Duration::from_secs(1),
    }
}

/// Can the page alone be shown to others?
pub fn can_take() -> bool {
    LIVE.with(|l| {
        l.try_borrow()
            .is_ok_and(|l| l.as_ref().is_some_and(|l| l.loaded))
    })
}

/// Pictures of the page alone, and the process whose sound is the page's
pub fn take() -> Option<(super::take::Take, u32)> {
    LIVE.with(|l| {
        let mut l = l.try_borrow_mut().ok()?;
        let l = l.as_mut().filter(|l| l.loaded)?;
        let take = l
            .view
            .take(l.gone.clone())
            .inspect_err(|e| log::warn!("activity picture: {e}"))
            .ok()?;
        paint(l);
        Some((take, l.engine))
    })
}

/// Painted out of sight only while somebody takes pictures
fn paint(l: &mut Live) {
    // until then it is drawn far outside the window
    if !l.loaded {
        return;
    }
    let on = std::sync::Arc::strong_count(&l.gone) > 1;
    let covered = !on && covered(l.parent);
    if (on, covered) != (l.painted, l.covered) {
        (l.painted, l.covered) = (on, covered);
        l.show();
    }
}

impl Live {
    /// The engine draws what is seen here or taken for others, nothing else
    fn show(&self) {
        self.view
            .show(self.shown, self.painted || self.shown && !self.covered);
    }
}

/// Nothing of this window can be seen: folded away, or under others. Once a
/// second at most, only while an activity is open.
fn covered(window: isize) -> bool {
    use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
    use windows::Win32::Graphics::Gdi::NULLREGION;
    let own = HWND(window as _);
    unsafe {
        if IsIconic(own).as_bool() {
            return true;
        }
        let mut r = windows::Win32::Foundation::RECT::default();
        if GetWindowRect(own, &mut r).is_err() {
            return false;
        }
        let left = CreateRectRgn(r.left, r.top, r.right, r.bottom);
        let mut empty = false;
        let mut over = GetWindow(own, GW_HWNDPREV).ok();
        // a bound, should the order change under our hands
        for _ in 0..2000 {
            let Some(h) = over.filter(|_| !empty) else {
                break;
            };
            over = GetWindow(h, GW_HWNDPREV).ok();
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
            // one that may be looked through covers nothing
            let through = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32
                & (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0 | WS_EX_NOREDIRECTIONBITMAP.0)
                != 0;
            if !IsWindowVisible(h).as_bool()
                || IsIconic(h).as_bool()
                || cloaked != 0
                || through
                || GetWindowRect(h, &mut r).is_err()
            {
                continue;
            }
            // without the thin unseen edge of a window's frame
            let edge = 8;
            let whole = IsZoomed(h).as_bool();
            let (x, y) = if whole { (0, 0) } else { (edge, 0) };
            let cut = CreateRectRgn(r.left + x, r.top + y, r.right - x, r.bottom - x);
            empty = CombineRgn(Some(left), Some(left), Some(cut), RGN_DIFF) == NULLREGION;
            let _ = DeleteObject(cut.into());
        }
        let _ = DeleteObject(left.into());
        empty
    }
}

/// Ends the page and its engine. What does not end by itself within three
/// seconds is ended; then its folder goes.
pub fn close(wait: bool) {
    super::mouse::over();
    super::kept::over();
    let Some(mut l) = LIVE.with(|l| l.borrow_mut().take()) else {
        return;
    };
    for pid in pids(&l.env) {
        hold(&mut l.procs, pid);
    }
    l.gone.store(true, std::sync::atomic::Ordering::Relaxed);
    let start = Instant::now();
    let Live {
        view,
        env,
        parent,
        procs,
        folder,
        ..
    } = l;
    view.show(false, false);
    drop(view);
    drop(env);
    focus_back(parent);
    let end = move || {
        let deadline = start + Duration::from_secs(3);
        let mut forced = 0;
        for h in procs.into_values().map(|h| HANDLE(h as _)) {
            unsafe {
                let left = deadline
                    .saturating_duration_since(Instant::now())
                    .as_millis() as u32;
                if WaitForSingleObject(h, left) != WAIT_OBJECT_0 {
                    forced += 1;
                    let _ = TerminateProcess(h, 1);
                    WaitForSingleObject(h, 2000);
                }
                let _ = CloseHandle(h);
            }
        }
        log::info!(
            "activity: the engine is gone after {:?}, {forced} processes ended by force",
            start.elapsed()
        );
        remove(&folder);
    };
    if wait {
        end()
    } else {
        std::thread::spawn(end);
    }
}

/// Development builds: a line of script in the page (its answer goes to the
/// log), a press with the rights of a real one, and a picture of the page.
#[cfg(debug_assertions)]
pub mod dev {
    use super::*;

    pub fn turn(by: &str) {
        let by = by
            .split_once(' ')
            .and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?)));
        LIVE.with(|l| {
            if let (Some(l), Some(by)) = (l.borrow().as_ref(), by) {
                l.view.turned(by);
            }
        });
    }

    thread_local! {
        pub static FRONT: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    }

    /// `on`, `off`: said to be so; nothing: the page gets the keys and what
    /// the app sees goes to the log
    pub fn front(what: &str) {
        FRONT.set(match what {
            "on" => Some(true),
            "off" => Some(false),
            _ => None,
        });
        if what.is_empty() {
            LIVE.with(|l| l.borrow().as_ref().map(|l| l.view.focus()));
        }
        log::info!("activity front: {:?} {:?}", look(), place_on_screen());
    }

    fn pane(f: impl FnOnce(&Pane)) {
        LIVE.with(|l| {
            if let Some(l) = l.borrow().as_ref() {
                f(&l.view)
            }
        });
    }
    pub fn cursor() {
        pane(|p| log::info!("activity js: cursor {}", p.cursor()));
    }
    /// The page is heard again (a driven run mutes it)
    pub fn aloud() {
        LIVE.with(|l| {
            if let Some(l) = l.borrow().as_ref() {
                let _ = unsafe {
                    l.view
                        .core()
                        .cast::<ICoreWebView2_8>()
                        .and_then(|c| c.SetIsMuted(false))
                };
            }
        });
    }
    pub fn scale(s: &str) {
        pane(|p| p.scale(s.parse().unwrap_or(0.)));
    }
    /// `x y text`
    pub fn drop_text(rest: &str) {
        let mut i = rest.splitn(3, ' ');
        let mut n = || i.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        let (x, y) = (n(), n());
        pane(|p| {
            log::info!(
                "activity js: drop {:?}",
                p.drop_text(x, y, i.next().unwrap_or("text"))
            )
        });
    }

    pub fn run(js: &str) {
        LIVE.with(|l| {
            if let Some(l) = l.borrow().as_ref() {
                let answer = ExecuteScriptCompletedHandler::create(Box::new(|_, a| {
                    log::info!("activity js: {a}");
                    Ok(())
                }));
                let _ = unsafe { l.view.core().ExecuteScript(&HSTRING::from(js), &answer) };
            }
        });
    }
    pub fn click(x: &str, y: &str) {
        LIVE.with(|l| {
            if let Some(l) = l.borrow().as_ref() {
                let core = l.view.core();
                for k in ["mousePressed", "mouseReleased"] {
                    let event = format!(
                        r#"{{"type":"{k}","x":{x},"y":{y},"button":"left","clickCount":1}}"#
                    );
                    let _ = unsafe {
                        core.CallDevToolsProtocolMethod(
                            &HSTRING::from("Input.dispatchMouseEvent"),
                            &HSTRING::from(event),
                            None,
                        )
                    };
                }
            }
        });
    }
    pub fn capture(path: &str) {
        use windows::Win32::{
            System::Com::{STGM_CREATE, STGM_READWRITE},
            UI::Shell::SHCreateStreamOnFileEx,
        };
        LIVE.with(|l| {
            if let Some(l) = l.borrow().as_ref() {
                unsafe {
                    let core = l.view.core();
                    let Ok(s) = SHCreateStreamOnFileEx(
                        &HSTRING::from(path),
                        (STGM_CREATE | STGM_READWRITE).0,
                        0,
                        true,
                        None,
                    ) else {
                        return;
                    };
                    let done = CapturePreviewCompletedHandler::create(Box::new(|r| {
                        log::info!("activity: captured {r:?}");
                        Ok(())
                    }));
                    let _ = core.CapturePreview(
                        COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                        &s,
                        &done,
                    );
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page may replace what the first script calls later: it would get the
    /// original in its hands, or say what a type is called
    #[test]
    fn nothing_the_page_may_replace_is_called_later() {
        let page = Page::Remote {
            start: "https://a.example/s".into(),
            origin: "https://a.example".into(),
        };
        let script = first_script(&page);
        assert!(
            script.starts_with("(()=>{const R=Reflect.apply,")
                && script.contains("R(L,t,[])!=='downloadurl'")
        );
        for later in [
            ".call(",
            ".apply(",
            ".toLowerCase(",
            ".composedPath(",
            "Date.now(",
            "Math.max(",
            "Math.floor(",
            "innerWidth>",
            "!document.pointerLockElement",
        ] {
            assert!(!script.contains(later), "{later}");
        }
        // one missing word of the engine does not take the rest with it
        assert!(script.contains("||{}).get||(()=>0)"));
        if let Ok(to) = std::env::var("ZRZUR_FIRST_SCRIPT") {
            std::fs::write(to, script).unwrap();
        }
    }

    #[test]
    fn a_server_that_does_not_answer_ends_it_a_missing_file_does_not() {
        let o = "https://a.example";
        assert!(
            is_down(o, "https://a.example/?frame_id=1&instance_id=2", 502)
                && is_down(o, "https://a.example/?frame_id=1", 503)
        );
        for (address, status) in [
            ("https://a.example/?frame_id=1", 200),
            ("https://a.example/?frame_id=1", 404),
            ("https://a.example/game.js", 502),
            ("https://a.example/api?frame_id=1", 500),
            ("https://b.example/?frame_id=1", 502),
        ] {
            assert!(!is_down(o, address, status), "{address} {status}");
        }
    }

    #[test]
    fn a_box_only_for_a_page_the_person_is_in() {
        let all = Look {
            loaded: true,
            shown: true,
            still: false,
            front: true,
            focused: true,
        };
        assert!(allows(all));
        for no in [
            Look {
                loaded: false,
                ..all
            },
            Look {
                shown: false,
                ..all
            },
            Look { still: true, ..all },
            Look {
                front: false,
                ..all
            },
            Look {
                focused: false,
                ..all
            },
        ] {
            assert!(!allows(no), "{no:?}");
        }
    }

    #[test]
    fn hosts() {
        let hosts = ["*.youtube.com".to_owned(), "files.example".to_owned()];
        for good in [
            "https://www.youtube.com/x",
            "https://youtube.com/",
            "https://files.example:8080/a",
        ] {
            assert!(known_host(good, &hosts), "{good}");
        }
        for bad in [
            "https://notyoutube.com/",
            "https://youtube.com.evil.example/",
            "https://x.files.example/",
            "https://a@files.example/",
            "https://www.youtube.com:x@evil.example/",
            "https://evil.example\\@youtube.com/",
            "files.example",
            "",
        ] {
            assert!(!known_host(bad, &hosts), "{bad}");
        }
    }

    #[test]
    fn a_page_stays_at_its_place() {
        let p = Page::Remote {
            start: "https://draw.a.example/.zrzur/start?ticket=x".into(),
            origin: "https://draw.a.example".into(),
        };
        assert!(
            p.may_be_at("https://draw.a.example/.zrzur/frame")
                && !p.may_be_at("https://draw.a.example/")
        );
        assert!(
            p.may_frame("https://draw.a.example/?x=1")
                && p.may_frame("blob:https://draw.a.example/1")
        );
        assert!(
            !p.may_frame("https://draw.a.example.evil/")
                && !p.may_frame("file:///C:/x")
                && !p.may_frame("data:text/html,x")
        );
        assert!(
            p.browser_args()
                .contains("MAP * ~NOTFOUND , EXCLUDE draw.a.example\"")
        );
        assert!(
            p.browser_args()
                .contains("--autoplay-policy=no-user-gesture-required")
        );
        // nothing in an address adds to the engine's start line
        for bad in [
            "https://a,exclude*.example/.zrzur/start",
            "https://x\" --no-sandbox \"/.zrzur/start",
            "https://a:b@c.example/",
        ] {
            let p = Page::Remote {
                start: bad.into(),
                origin: String::new(),
            };
            assert!(
                p.browser_args().contains("\"MAP * ~NOTFOUND\""),
                "{}",
                p.browser_args()
            );
        }
        let p = Page::Own {
            address: "https://a.example/".into(),
            html: String::new(),
            csp: String::new(),
            hosts: vec!["*.b.example".into(), "c;d,e".into()],
        };
        assert!(
            p.browser_args()
                .contains("\"MAP * ~NOTFOUND , EXCLUDE *.b.example , EXCLUDE b.example\"")
        );
    }
}
