//! Between the engine and the files kept of an activity (`cache.rs`). The
//! engine asks before it loads something: what is kept is handed over, all
//! else goes to the server as ever. What comes from the server and may be kept
//! is copied, one file at a time, after the page has it.
//!
//! Nothing is handed over before the server answered in this start, twice: our
//! frame with the mark of what runs now (`x-zrzur-files`), then the activity's
//! own page. Both are never kept, so a stopped activity does not open, and an
//! app without a network opens none (C4). The rules for the page (CSP and the
//! rest) are those of that second answer, never old ones from the disk.
//!
//! The disk and the seals are never waited for on the app's own thread, and
//! never long: after [`PATIENCE`] the page loads the file as if there were none.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::IStream;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, HWND_MESSAGE, KillTimer, PostMessageW, RegisterClassExW, SetTimer, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_TIMER, WNDCLASSEXW,
};
use windows_core::{BOOL, HSTRING, Interface as _, PCWSTR, PWSTR, w};

use super::cache::{self, Answer, Owner, Shelf, Writing};
use super::host::read;

const CLASS: PCWSTR = w!("ZrzurActivityFiles");
const CLOCK: usize = 1;
/// A disk that sleeps: then the network is quicker
const PATIENCE: Duration = Duration::from_secs(4);
/// Copied at once on the app's own thread
const PART: usize = 2 << 20;
/// Files waiting to be copied
const LINE: usize = 3000;
/// The gateway's rules for what the page may do, taken over as they are now
const RULES: [&str; 9] = [
    "content-security-policy",
    "permissions-policy",
    "referrer-policy",
    "x-content-type-options",
    "cross-origin-opener-policy",
    "cross-origin-embedder-policy",
    "cross-origin-resource-policy",
    "origin-agent-cluster",
    "x-frame-options",
];

/// A stream of the system's in memory: may go from one thread to another
/// (since Windows 8), and is made away from the app's own as the engine asks
struct Memory(IStream);
unsafe impl Send for Memory {}

struct File {
    path: String,
    seconds: u64,
    says: Vec<(String, String)>,
    length: Option<u64>,
}

enum Write {
    Mark(String),
    Begin(File),
    Part(Vec<u8>),
    /// `false`: it broke off
    End(bool),
}

enum News {
    Read(u64, Option<(Vec<(String, String)>, Memory)>),
    /// the writer takes the next part, or the next file
    More,
    Next,
}

/// The engine's question, open until it is answered
struct Waits {
    args: ICoreWebView2WebResourceRequestedEventArgs,
    later: ICoreWebView2Deferral,
    since: Instant,
}

struct Desk {
    window: HWND,
    env: ICoreWebView2Environment,
    origin: String,
    shelf: Arc<OnceLock<Shelf>>,
    marked: Cell<bool>,
    rules: RefCell<Option<String>>,
    waiting: RefCell<HashMap<u64, Waits>>,
    count: Cell<u64>,
    line: RefCell<VecDeque<(ICoreWebView2WebResourceResponseView, File)>>,
    /// being copied
    from: RefCell<Option<IStream>>,
    busy: Cell<bool>,
    reads: Sender<(u64, String)>,
    writes: Sender<Write>,
    news: Receiver<News>,
}

thread_local! {
    static NOW: RefCell<Option<Rc<Desk>>> = const { RefCell::new(None) };
}

fn desk(window: HWND) -> Option<Rc<Desk>> {
    NOW.with(|n| n.try_borrow().ok()?.clone()).filter(|d| d.window == window)
}

/// Rings at the app's own thread
#[derive(Clone)]
struct Bell(isize, Sender<News>);
impl Bell {
    fn say(&self, n: News) {
        if self.1.send(n).is_ok() {
            unsafe {
                let _ = PostMessageW(Some(HWND(self.0 as _)), WM_APP, WPARAM(0), LPARAM(0));
            }
        }
    }
}

unsafe extern "system" fn procedure(window: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if (msg == WM_APP || msg == WM_TIMER)
        && let Some(d) = desk(window)
    {
        if msg == WM_APP { d.hear() } else { d.late() }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(window, msg, w, l) }
}

/// For the page that starts now. A fault here means only that nothing is kept.
pub fn start(core: &ICoreWebView2, env: &ICoreWebView2Environment, origin: &str, owner: Owner) -> windows_core::Result<()> {
    over();
    let window = unsafe {
        let module = GetModuleHandleW(None)?.into();
        // the second time it is there already
        RegisterClassExW(&WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(procedure), hInstance: module, lpszClassName: CLASS, ..Default::default() });
        CreateWindowExW(WINDOW_EX_STYLE(0), CLASS, PCWSTR::null(), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(module), None)?
    };
    let (tell, news) = channel();
    let bell = Bell(window.0 as isize, tell);
    let ((reads, wanted), (writes, jobs)) = (channel::<(u64, String)>(), channel());
    let shelf = Arc::new(OnceLock::new());
    let (s, b) = (shelf.clone(), bell.clone());
    std::thread::spawn(move || {
        if let Some(opened) = Shelf::open(&owner) {
            write(s.get_or_init(|| opened), jobs, &b);
        }
    });
    let wanted = Arc::new(Mutex::new(wanted));
    for _ in 0..2 {
        let (s, b, wanted) = (shelf.clone(), bell.clone(), wanted.clone());
        std::thread::spawn(move || {
            loop {
                let next = wanted.lock().unwrap_or_else(|e| e.into_inner()).recv();
                let Ok((id, path)) = next else { break };
                b.say(News::Read(id, s.get().and_then(|s| s.read(&path)).and_then(|(says, body)| Some((says, memory(&body)?)))));
            }
        });
    }
    let d = Rc::new(Desk {
        window,
        env: env.clone(),
        origin: origin.to_owned(),
        shelf,
        marked: Cell::new(false),
        rules: RefCell::new(None),
        waiting: Default::default(),
        count: Cell::new(0),
        line: Default::default(),
        from: RefCell::new(None),
        busy: Cell::new(false),
        reads,
        writes,
        news,
    });
    // from here on its window goes with it, also after a fault
    NOW.with(|n| *n.borrow_mut() = Some(d));
    let at = window.0 as isize;
    let r = (|| unsafe {
        let mut token = 0i64;
        core.AddWebResourceRequestedFilter(&HSTRING::from(format!("{origin}/*")), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
        core.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, a: Option<ICoreWebView2WebResourceRequestedEventArgs>| {
                if let (Some(a), Some(d)) = (a, desk(HWND(at as _)))
                    && let Err(e) = d.asked(a)
                {
                    log::warn!("activity: a kept file was not looked for: {e}");
                }
                Ok(())
            })),
            &mut token,
        )?;
        core.cast::<ICoreWebView2_2>()?.add_WebResourceResponseReceived(
            &WebResourceResponseReceivedEventHandler::create(Box::new(move |_, a: Option<ICoreWebView2WebResourceResponseReceivedEventArgs>| {
                if let (Some(a), Some(d)) = (a, desk(HWND(at as _)))
                    && let Err(e) = d.came(&a)
                {
                    log::warn!("activity: a file is not kept: {e}");
                }
                Ok(())
            })),
            &mut token,
        )
    })();
    if r.is_err() {
        over();
    }
    r
}

/// The page goes: nothing is handed over or copied any more
pub fn over() {
    let was = NOW.with(|n| n.try_borrow_mut().ok().and_then(|mut n| n.take()));
    drop(was);
}

impl Drop for Desk {
    fn drop(&mut self) {
        for (_, w) in self.waiting.take() {
            let _ = unsafe { w.later.Complete() };
        }
        unsafe {
            let _ = KillTimer(Some(self.window), CLOCK);
            let _ = DestroyWindow(self.window);
        }
    }
}

fn memory(body: &[u8]) -> Option<Memory> {
    unsafe { SHCreateMemStream(Some(body)) }.map(Memory)
}

fn write(shelf: &Shelf, jobs: Receiver<Write>, bell: &Bell) {
    let mut now: Option<Writing> = None;
    for job in jobs {
        bell.say(match job {
            Write::Mark(m) => {
                now = None;
                shelf.said(&m);
                continue;
            }
            Write::Begin(f) => {
                now = shelf.begin(&f.path, f.seconds, f.says, f.length);
                if now.is_some() { News::More } else { News::Next }
            }
            Write::Part(b) => {
                now = now.take().and_then(|mut w| w.push(&b).map(|()| w));
                if now.is_some() { News::More } else { News::Next }
            }
            Write::End(whole) => {
                if let Some(w) = now.take().filter(|_| whole) {
                    w.finish();
                }
                News::Next
            }
        });
    }
}

/// The rules for the page out of an answer of the server; `None`: it had none,
/// so it is not the activity's page
fn rules_of(says: impl Fn(&str) -> String) -> Option<String> {
    let plain = |v: &String| !v.is_empty() && !v.contains(['\r', '\n', '\0']);
    let all: Vec<_> = RULES.iter().map(|n| (n, says(n))).filter(|(_, v)| plain(v)).map(|(n, v)| format!("{n}: {v}")).collect();
    all.first().is_some_and(|f| f.starts_with(RULES[0])).then(|| all.join("\r\n"))
}

/// The headers of a kept file: today's rules, and what the file is
fn head(rules: &str, says: &[(String, String)]) -> String {
    let mut out = rules.to_owned();
    for (n, v) in says.iter().filter(|(n, v)| cache::OF_FILE.contains(&n.as_str()) && !v.contains(['\r', '\n', '\0'])) {
        out += &format!("\r\n{n}: {v}");
    }
    // the engine asks again if it needs it again, it does not keep it twice
    out + "\r\ncache-control: no-store"
}

impl Desk {
    fn asked(&self, a: ICoreWebView2WebResourceRequestedEventArgs) -> windows_core::Result<()> {
        let Some(shelf) = self.shelf.get().filter(|_| self.rules.borrow().is_some()) else { return Ok(()) };
        unsafe {
            let request = a.Request()?;
            let address = read(|p| request.Uri(p));
            let Some(path) = cache::path_of(&self.origin, &address).filter(|p| shelf.has(p)) else { return Ok(()) };
            let mut kind = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
            a.ResourceContext(&mut kind)?;
            if kind == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT || read(|p| request.Method(p)) != "GET" {
                return Ok(());
            }
            // a part, or the page wants to hear the server
            let headers = request.Headers()?;
            for name in ["range", "if-range", "if-none-match", "if-modified-since", "authorization", "cache-control", "pragma"] {
                let mut there = BOOL::default();
                headers.Contains(&HSTRING::from(name), &mut there)?;
                if there.as_bool() {
                    return Ok(());
                }
            }
            let later = a.GetDeferral()?;
            let id = self.count.replace(self.count.get() + 1);
            self.waiting.borrow_mut().insert(id, Waits { args: a, later, since: Instant::now() });
            if self.reads.send((id, path.to_owned())).is_err() {
                self.give(id, None);
            } else {
                SetTimer(Some(self.window), CLOCK, 1000, None);
            }
        }
        Ok(())
    }

    fn give(&self, id: u64, got: Option<(Vec<(String, String)>, Memory)>) {
        // too late: the page has it from the server
        let Some(w) = self.waiting.borrow_mut().remove(&id) else { return };
        let rules = self.rules.borrow().clone();
        unsafe {
            if let (Some((says, body)), Some(rules)) = (got, rules) {
                let r = self.env.CreateWebResourceResponse(&body.0, 200, &HSTRING::from("OK"), &HSTRING::from(head(&rules, &says))).and_then(|r| w.args.SetResponse(&r));
                if let Err(e) = r {
                    log::warn!("activity: a kept file was not taken: {e}");
                }
            }
            // without an answer of ours the engine goes on to the server
            let _ = w.later.Complete();
        }
    }

    fn late(&self) {
        let over: Vec<u64> = self.waiting.borrow().iter().filter(|(_, w)| w.since.elapsed() > PATIENCE).map(|(id, _)| *id).collect();
        for id in over {
            self.give(id, None);
        }
        if self.waiting.borrow().is_empty() {
            let _ = unsafe { KillTimer(Some(self.window), CLOCK) };
        }
    }

    fn came(self: &Rc<Self>, a: &ICoreWebView2WebResourceResponseReceivedEventArgs) -> windows_core::Result<()> {
        let (request, answer) = unsafe { (a.Request()?, a.Response()?) };
        let address = read(|p| unsafe { request.Uri(p) });
        let Some(rest) = address.strip_prefix(&self.origin) else { return Ok(()) };
        let headers = unsafe { answer.Headers()? };
        let says = |name: &str| read(|p: *mut PWSTR| unsafe { headers.GetHeader(&HSTRING::from(name), p) });
        let mut status = 0;
        unsafe { answer.StatusCode(&mut status)? };
        let kind = says("content-type");
        if rest == "/.zrzur/frame" {
            let mark = says("x-zrzur-files");
            if status == 200 && cache::is_mark(&mark) {
                self.marked.set(true);
                let _ = self.writes.send(Write::Mark(mark));
            }
            return Ok(());
        }
        if !self.marked.get() {
            return Ok(());
        }
        if self.rules.borrow().is_none() {
            if status == 200 && kind.starts_with("text/html") && !rest.starts_with("/.zrzur") {
                *self.rules.borrow_mut() = rules_of(says);
            }
            return Ok(());
        }
        let Some(path) = cache::path_of(&self.origin, &address) else { return Ok(()) };
        let (cache_control, vary) = (says("cache-control"), says("vary"));
        let answered = Answer { status, cache_control: &cache_control, vary: &vary, content_type: &kind, sets_cookie: !says("set-cookie").is_empty() };
        let Some(seconds) = cache::lasts(&answered) else { return Ok(()) };
        if self.shelf.get().is_some_and(|s| s.has(path)) || read(|p| unsafe { request.Method(p) }) != "GET" {
            return Ok(());
        }
        // of a packed one it is the packed length
        let length = says("content-encoding").is_empty().then(|| says("content-length").parse().ok()).flatten();
        if length.is_some_and(|l: u64| l > cache::LIMITS.file) {
            return Ok(());
        }
        let file = File { path: path.to_owned(), seconds, says: cache::OF_FILE.iter().map(|n| ((*n).to_owned(), says(n))).filter(|(_, v)| !v.is_empty()).collect(), length };
        {
            let mut line = self.line.borrow_mut();
            if line.len() >= LINE || line.iter().any(|(_, f)| f.path == file.path) {
                return Ok(());
            }
            line.push_back((answer, file));
        }
        self.next();
        Ok(())
    }

    /// One at a time: the engine holds a whole file until it is copied
    fn next(self: &Rc<Self>) {
        while !self.busy.get() {
            let Some((answer, file)) = self.line.borrow_mut().pop_front() else { return };
            self.busy.set(true);
            let me = Rc::downgrade(self);
            let done = WebResourceResponseViewGetContentCompletedHandler::create(Box::new(move |r, body: Option<IStream>| {
                if let Some(me) = me.upgrade() {
                    match body.filter(|_| r.is_ok()) {
                        Some(body) => {
                            *me.from.borrow_mut() = Some(body);
                            me.tell(Write::Begin(file));
                        }
                        None => me.done(),
                    }
                }
                Ok(())
            }));
            if unsafe { answer.GetContent(&done) }.is_err() {
                self.busy.set(false);
            }
        }
    }

    fn done(self: &Rc<Self>) {
        self.from.borrow_mut().take();
        self.busy.set(false);
        self.next();
    }

    /// Without a writer (no key store, no disk) nothing is copied at all
    fn tell(&self, w: Write) {
        if self.writes.send(w).is_err() {
            self.from.borrow_mut().take();
            self.line.borrow_mut().clear();
        }
    }

    fn part(&self) {
        let Some(from) = self.from.borrow().clone() else { return };
        let mut part = vec![0u8; PART];
        let mut n = 0u32;
        let r = unsafe { from.Read(part.as_mut_ptr().cast(), PART as u32, Some(&mut n)) };
        part.truncate(n as usize);
        self.tell(match (r.is_ok(), n) {
            (false, _) => Write::End(false),
            (true, 0) => Write::End(true),
            _ => Write::Part(part),
        });
    }

    fn hear(self: &Rc<Self>) {
        // one ring, one piece of news: the app stays quick
        match self.news.try_recv() {
            Ok(News::Read(id, got)) => self.give(id, got),
            Ok(News::More) => self.part(),
            Ok(News::Next) => self.done(),
            Err(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn says(all: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> String {
        move |n| all.iter().find(|(k, _)| *k == n).map(|(_, v)| (*v).to_owned()).unwrap_or_default()
    }

    /// A program of the activity (a worker) has only the rules that come with
    /// its own file: without them it could reach further than the page
    #[test]
    fn a_kept_file_has_the_rules_of_today() {
        let rules = rules_of(says(&[("content-security-policy", "default-src 'self'; sandbox allow-scripts"), ("permissions-policy", "camera=()"), ("set-cookie", "a=1"), ("x-zrzur-files", "m")])).unwrap();
        assert_eq!(rules, "content-security-policy: default-src 'self'; sandbox allow-scripts\r\npermissions-policy: camera=()");
        let kept = [("content-type", "text/javascript"), ("content-security-policy", "old"), ("set-cookie", "a=1"), ("content-language", "x\r\nset-cookie: a=1")].map(|(n, v)| (n.to_owned(), v.to_owned()));
        assert_eq!(head(&rules, &kept), format!("{rules}\r\ncontent-type: text/javascript\r\ncache-control: no-store"));
    }

    #[test]
    fn a_page_without_rules_is_not_the_activity() {
        assert!(rules_of(says(&[("permissions-policy", "camera=()"), ("x-content-type-options", "nosniff")])).is_none());
        assert!(rules_of(says(&[("content-security-policy", "a\r\nb")])).is_none());
        assert!(rules_of(says(&[])).is_none());
    }
}
