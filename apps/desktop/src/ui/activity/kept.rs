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
//! never long: after [`MOMENT`] or [`STILL`] the page loads the file as if there were none.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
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
    CreateWindowExW, DefWindowProcW, DestroyWindow, HWND_MESSAGE, KillTimer, PostMessageW,
    RegisterClassExW, SetTimer, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_TIMER, WNDCLASSEXW,
};
use windows_core::{BOOL, HSTRING, Interface as _, PCWSTR, w};

use super::cache::{self, Answer, Owner, Shelf, Writing};
use super::host::read;

const CLASS: PCWSTR = w!("ZrzurActivityFiles");
const CLOCK: usize = 1;
/// A kept file is never to be slower than the server: after the first moment
/// it has to come at this pace (bytes a second, what a very quick line does) ...
const MOMENT: Duration = Duration::from_millis(250);
const PACE: u64 = 50 << 20;
/// ... and a disk that gives nothing at all is not waited for (it sleeps)
const STILL: Duration = Duration::from_millis(500);
/// So many slow files, and the rest of this start is loaded from the server
const TIRED: u32 = 3;
/// Copied at once on the app's own thread
const PART: usize = 2 << 20;
/// Files the engine was asked for that are not copied yet: so many, and so
/// many bytes of files. What does not fit any more is kept at a later start.
/// The engine hands a file over whole, not piece by piece, and that costs this
/// process about seven times its size for a moment (measured 2026-12-26: 25 MB
/// 175 MB more, 50 MB 350, 75 MB 530). From 90 MB on it refuses. So at worst
/// it is about 600 MB for a second.
const LINE: usize = 3000;
const HELD: u64 = 90 << 20;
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
    /// given up, the server is quicker
    Slow(u64),
    /// the writer takes the next part, or the next file
    More,
    Next,
}

/// The engine's question, open until it is answered
struct Waits {
    args: ICoreWebView2WebResourceRequestedEventArgs,
    later: ICoreWebView2Deferral,
}

/// How the reading goes, for all files of this start
struct Pace {
    /// a piece was read, or there was nothing to read before
    moved: Mutex<Instant>,
    slow: AtomicU32,
}

impl Pace {
    fn moved(&self) {
        *self.moved.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
    }

    fn is_still(&self) -> bool {
        self.moved
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .elapsed()
            > STILL
    }

    fn is_tired(&self) -> bool {
        self.slow.load(Ordering::Relaxed) >= TIRED
    }
}

fn is_quick(spent: Duration, read: u64) -> bool {
    spent < MOMENT || read as f64 >= spent.as_secs_f64() * PACE as f64
}

struct Desk {
    window: HWND,
    env: ICoreWebView2Environment,
    origin: String,
    shelf: Arc<OnceLock<Shelf>>,
    marked: Cell<bool>,
    rules: RefCell<Option<String>>,
    waiting: RefCell<HashMap<u64, Waits>>,
    pace: Arc<Pace>,
    count: Cell<u64>,
    /// asked for: which, and how much together
    coming: RefCell<HashMap<String, u64>>,
    /// here, one is copied after the other
    line: RefCell<VecDeque<(IStream, File)>>,
    /// being copied
    from: RefCell<Option<IStream>>,
    busy: RefCell<Option<String>>,
    reads: Sender<(u64, String)>,
    writes: Sender<Write>,
    news: Receiver<News>,
}

thread_local! {
    static NOW: RefCell<Option<Rc<Desk>>> = const { RefCell::new(None) };
}

fn desk(window: HWND) -> Option<Rc<Desk>> {
    NOW.with(|n| n.try_borrow().ok()?.clone())
        .filter(|d| d.window == window)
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
        if msg == WM_APP {
            d.hear()
        } else {
            d.late()
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(window, msg, w, l) }
}

/// For the page that starts now. A fault here means only that nothing is kept.
pub fn start(
    core: &ICoreWebView2,
    env: &ICoreWebView2Environment,
    origin: &str,
    owner: Owner,
) -> windows_core::Result<()> {
    over();
    let window = unsafe {
        let module = GetModuleHandleW(None)?.into();
        // the second time it is there already
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(procedure),
            hInstance: module,
            lpszClassName: CLASS,
            ..Default::default()
        });
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            PCWSTR::null(),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(module),
            None,
        )?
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
    let pace = Arc::new(Pace {
        moved: Mutex::new(Instant::now()),
        slow: AtomicU32::new(0),
    });
    for _ in 0..2 {
        let (s, b, wanted, pace) = (shelf.clone(), bell.clone(), wanted.clone(), pace.clone());
        std::thread::spawn(move || {
            loop {
                let next = wanted.lock().unwrap_or_else(|e| e.into_inner()).recv();
                let Ok((id, path)) = next else { break };
                if pace.is_tired() {
                    b.say(News::Slow(id));
                    continue;
                }
                let since = Instant::now();
                pace.moved();
                let got = s.get().map_or(Ok(None), |s| {
                    s.read_while(&path, |read| {
                        pace.moved();
                        is_quick(since.elapsed(), read)
                    })
                });
                b.say(match got {
                    Ok(got) => News::Read(
                        id,
                        got.and_then(|(says, body)| Some((says, memory(&body)?))),
                    ),
                    Err(cache::Slow) => {
                        pace.slow.fetch_add(1, Ordering::Relaxed);
                        News::Slow(id)
                    }
                });
                pace.moved();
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
        pace,
        count: Cell::new(0),
        coming: Default::default(),
        line: Default::default(),
        from: RefCell::new(None),
        busy: Default::default(),
        reads,
        writes,
        news,
    });
    // from here on its window goes with it, also after a fault
    NOW.with(|n| *n.borrow_mut() = Some(d));
    let at = window.0 as isize;
    let r = (|| unsafe {
        let mut token = 0i64;
        core.AddWebResourceRequestedFilter(
            &HSTRING::from(format!("{origin}/*")),
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
        )?;
        core.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(
                move |_, a: Option<ICoreWebView2WebResourceRequestedEventArgs>| {
                    if let (Some(a), Some(d)) = (a, desk(HWND(at as _)))
                        && let Err(e) = d.asked(a)
                    {
                        log::warn!("activity: a kept file was not looked for: {e}");
                    }
                    Ok(())
                },
            )),
            &mut token,
        )?;
        core.cast::<ICoreWebView2_2>()?
            .add_WebResourceResponseReceived(
                &WebResourceResponseReceivedEventHandler::create(Box::new(
                    move |_, a: Option<ICoreWebView2WebResourceResponseReceivedEventArgs>| {
                        if let (Some(a), Some(d)) = (a, desk(HWND(at as _)))
                            && let Err(e) = d.came(&a)
                        {
                            log::warn!("activity: a file is not kept: {e}");
                        }
                        Ok(())
                    },
                )),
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
                if now.is_some() {
                    News::More
                } else {
                    News::Next
                }
            }
            Write::Part(b) => {
                now = now.take().and_then(|mut w| w.push(&b).map(|()| w));
                if now.is_some() {
                    News::More
                } else {
                    News::Next
                }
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

/// All headers as the server sent them. The engine's `GetHeader` gives only
/// what stands before the first comma: of `private, max-age=60` the `private`,
/// of the closed browser features the first one.
fn headers_of(
    headers: &ICoreWebView2HttpResponseHeaders,
) -> windows_core::Result<Vec<(String, String)>> {
    let mut all = vec![];
    unsafe {
        let at = headers.GetIterator()?;
        let mut more = BOOL::default();
        at.HasCurrentHeader(&mut more)?;
        while more.as_bool() {
            let mut value = String::new();
            let mut got = Ok(());
            let name = read(|n| {
                value = read(|v| {
                    got = at.GetCurrentHeader(n, v);
                    got.clone()
                });
                got.clone()
            });
            got?;
            all.push((name, value));
            at.MoveNext(&mut more)?;
        }
    }
    Ok(all)
}

/// A header with all its values; empty if it is not there
fn whole(all: &[(String, String)], name: &str) -> String {
    all.iter()
        .filter(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

fn fits(coming: &HashMap<String, u64>, path: &str, weight: u64) -> bool {
    coming.len() < LINE
        && !coming.contains_key(path)
        && coming.values().sum::<u64>().saturating_add(weight) <= HELD
}

/// The rules for the page out of an answer of the server; `None`: it had none,
/// so it is not the activity's page
fn rules_of(says: impl Fn(&str) -> String) -> Option<String> {
    let plain = |v: &String| !v.is_empty() && !v.contains(['\r', '\n', '\0']);
    let all: Vec<_> = RULES
        .iter()
        .map(|n| (n, says(n)))
        .filter(|(_, v)| plain(v))
        .map(|(n, v)| format!("{n}: {v}"))
        .collect();
    all.first()
        .is_some_and(|f| f.starts_with(RULES[0]))
        .then(|| all.join("\r\n"))
}

/// The headers of a kept file: today's rules, and what the file is
fn head(rules: &str, says: &[(String, String)]) -> String {
    let mut out = rules.to_owned();
    for (n, v) in says
        .iter()
        .filter(|(n, v)| cache::OF_FILE.contains(&n.as_str()) && !v.contains(['\r', '\n', '\0']))
    {
        out += &format!("\r\n{n}: {v}");
    }
    // the engine asks again if it needs it again, it does not keep it twice
    out + "\r\ncache-control: no-store"
}

/// What a file counts in [`HELD`], and its length if that is known; `None`: too
/// large to be kept. One that comes packed or does not say its length may be as
/// large as the engine hands over (0.1 MB that unpack to 75 MB cost 530 MB), so
/// it counts as everything: it is copied when nothing else is.
fn weight(length: &str, encoding: &str) -> Option<(u64, Option<u64>)> {
    match length.parse::<u64>() {
        Ok(l) if l > cache::LIMITS.file => None,
        Ok(l) if encoding.is_empty() => Some((l, Some(l))),
        _ => Some((HELD, None)),
    }
}

impl Desk {
    fn asked(&self, a: ICoreWebView2WebResourceRequestedEventArgs) -> windows_core::Result<()> {
        let Some(shelf) = self
            .shelf
            .get()
            .filter(|_| self.rules.borrow().is_some() && !self.pace.is_tired())
        else {
            return Ok(());
        };
        unsafe {
            let request = a.Request()?;
            let address = read(|p| request.Uri(p));
            let Some(path) = cache::path_of(&self.origin, &address).filter(|p| shelf.has(p)) else {
                return Ok(());
            };
            let mut kind = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
            a.ResourceContext(&mut kind)?;
            if kind == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT
                || !crate::runtime::only_reads(&read(|p| request.Method(p)))
            {
                return Ok(());
            }
            // a part, or the page wants to hear the server
            let headers = request.Headers()?;
            for name in [
                "range",
                "if-range",
                "if-none-match",
                "if-modified-since",
                "authorization",
                "cache-control",
                "pragma",
            ] {
                let mut there = BOOL::default();
                headers.Contains(&HSTRING::from(name), &mut there)?;
                if there.as_bool() {
                    return Ok(());
                }
            }
            let later = a.GetDeferral()?;
            let id = self.count.replace(self.count.get() + 1);
            if self.waiting.borrow().is_empty() {
                self.pace.moved();
            }
            self.waiting
                .borrow_mut()
                .insert(id, Waits { args: a, later });
            if self.reads.send((id, path.to_owned())).is_err() {
                self.give(id, None);
            } else {
                SetTimer(Some(self.window), CLOCK, 100, None);
            }
        }
        Ok(())
    }

    fn give(&self, id: u64, got: Option<(Vec<(String, String)>, Memory)>) {
        // too late: the page has it from the server
        let Some(w) = self.waiting.borrow_mut().remove(&id) else {
            return;
        };
        let rules = self.rules.borrow().clone();
        unsafe {
            if let (Some((says, body)), Some(rules)) = (got, rules) {
                let r = self
                    .env
                    .CreateWebResourceResponse(
                        &body.0,
                        200,
                        &HSTRING::from("OK"),
                        &HSTRING::from(head(&rules, &says)),
                    )
                    .and_then(|r| w.args.SetResponse(&r));
                if let Err(e) = r {
                    log::warn!("activity: a kept file was not taken: {e}");
                }
            }
            // without an answer of ours the engine goes on to the server
            let _ = w.later.Complete();
        }
    }

    fn late(&self) {
        if self.pace.is_still() && !self.waiting.borrow().is_empty() {
            log::info!("activity: the disk gives nothing, the files come from the server");
            self.pace.slow.store(TIRED, Ordering::Relaxed);
            let all: Vec<u64> = self.waiting.borrow().keys().copied().collect();
            for id in all {
                self.give(id, None);
            }
        }
        if self.waiting.borrow().is_empty() {
            let _ = unsafe { KillTimer(Some(self.window), CLOCK) };
        }
    }

    fn came(
        self: &Rc<Self>,
        a: &ICoreWebView2WebResourceResponseReceivedEventArgs,
    ) -> windows_core::Result<()> {
        let (request, answer) = unsafe { (a.Request()?, a.Response()?) };
        let address = read(|p| unsafe { request.Uri(p) });
        let Some(rest) = address.strip_prefix(&self.origin) else {
            return Ok(());
        };
        let all = headers_of(&unsafe { answer.Headers()? })?;
        let says = |name: &str| whole(&all, name);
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
        let Some(path) = cache::path_of(&self.origin, &address) else {
            return Ok(());
        };
        let (cache_control, vary) = (says("cache-control"), says("vary"));
        let answered = Answer {
            status,
            cache_control: &cache_control,
            vary: &vary,
            content_type: &kind,
            sets_cookie: !says("set-cookie").is_empty(),
        };
        let Some(seconds) = cache::lasts(&answered) else {
            return Ok(());
        };
        if self.shelf.get().is_some_and(|s| s.has(path))
            || !crate::runtime::only_reads(&read(|p| unsafe { request.Method(p) }))
        {
            return Ok(());
        }
        let Some((weight, length)) = weight(&says("content-length"), &says("content-encoding"))
        else {
            return Ok(());
        };
        if !fits(&self.coming.borrow(), path, weight) {
            return Ok(());
        }
        let file = File {
            path: path.to_owned(),
            seconds,
            says: cache::OF_FILE
                .iter()
                .map(|n| ((*n).to_owned(), says(n)))
                .filter(|(_, v)| !v.is_empty())
                .collect(),
            length,
        };
        self.coming.borrow_mut().insert(path.to_owned(), weight);
        // now or never: asked for its content later, when the page has it
        // already, the engine refuses (E_FAIL)
        let (me, mut file) = (Rc::downgrade(self), Some(file));
        let done = WebResourceResponseViewGetContentCompletedHandler::create(Box::new(
            move |r, body: Option<IStream>| {
                if let (Some(me), Some(file)) = (me.upgrade(), file.take()) {
                    match body.filter(|_| r.is_ok()) {
                        Some(body) => {
                            me.line.borrow_mut().push_back((body, file));
                            me.next();
                        }
                        None => {
                            me.coming.borrow_mut().remove(&file.path);
                        }
                    }
                }
                Ok(())
            },
        ));
        let asked = unsafe { answer.GetContent(&done) };
        if asked.is_err() {
            self.coming.borrow_mut().remove(path);
        }
        asked
    }

    /// One after the other goes to the disk
    fn next(&self) {
        if self.busy.borrow().is_some() {
            return;
        }
        let Some((body, file)) = self.line.borrow_mut().pop_front() else {
            return;
        };
        *self.busy.borrow_mut() = Some(file.path.clone());
        *self.from.borrow_mut() = Some(body);
        self.tell(Write::Begin(file));
    }

    fn done(&self) {
        self.from.borrow_mut().take();
        if let Some(path) = self.busy.borrow_mut().take() {
            self.coming.borrow_mut().remove(&path);
        }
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
        let Some(from) = self.from.borrow().clone() else {
            return;
        };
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

    fn hear(&self) {
        // one ring, one piece of news: the app stays quick
        match self.news.try_recv() {
            Ok(News::Read(id, got)) => self.give(id, got),
            Ok(News::Slow(id)) => self.give(id, None),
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
        move |n| {
            all.iter()
                .find(|(k, _)| *k == n)
                .map(|(_, v)| (*v).to_owned())
                .unwrap_or_default()
        }
    }

    /// A program of the activity (a worker) has only the rules that come with
    /// its own file: without them it could reach further than the page
    #[test]
    fn a_kept_file_has_the_rules_of_today() {
        let rules = rules_of(says(&[
            (
                "content-security-policy",
                "default-src 'self'; sandbox allow-scripts",
            ),
            ("permissions-policy", "camera=()"),
            ("set-cookie", "a=1"),
            ("x-zrzur-files", "m"),
        ]))
        .unwrap();
        assert_eq!(
            rules,
            "content-security-policy: default-src 'self'; sandbox allow-scripts\r\npermissions-policy: camera=()"
        );
        let kept = [
            ("content-type", "text/javascript"),
            ("content-security-policy", "old"),
            ("set-cookie", "a=1"),
            ("content-language", "x\r\nset-cookie: a=1"),
        ]
        .map(|(n, v)| (n.to_owned(), v.to_owned()));
        assert_eq!(
            head(&rules, &kept),
            format!("{rules}\r\ncontent-type: text/javascript\r\ncache-control: no-store")
        );
    }

    /// The words behind the first comma count too, and so does a second line
    #[test]
    fn headers_are_whole() {
        let all = [
            ("Cache-Control", "private, max-age=31536000, immutable"),
            ("vary", "accept-encoding"),
            ("Vary", "cookie"),
            ("permissions-policy", "camera=(), microphone=()"),
            ("content-security-policy", "default-src 'self'"),
        ];
        let all = all.map(|(n, v)| (n.to_owned(), v.to_owned()));
        assert_eq!(
            whole(&all, "cache-control"),
            "private, max-age=31536000, immutable"
        );
        assert_eq!(whole(&all, "vary"), "accept-encoding, cookie");
        assert_eq!(whole(&all, "set-cookie"), "");
        assert!(
            rules_of(|n| whole(&all, n))
                .unwrap()
                .contains("camera=(), microphone=()")
        );
    }

    #[test]
    fn a_file_of_an_unknown_size_counts_as_everything() {
        let (most, more) = (&*(75 << 20).to_string(), &*((75 << 20) + 1).to_string());
        assert_eq!(weight("5000", ""), Some((5000, Some(5000))));
        assert_eq!(weight(most, ""), Some((75 << 20, Some(75 << 20))));
        for (length, encoding) in [
            ("5000", "br"),
            ("5000", "gzip"),
            ("", ""),
            ("-1", ""),
            ("", "zstd"),
        ] {
            assert_eq!(
                weight(length, encoding),
                Some((90 << 20, None)),
                "{length} {encoding}"
            );
        }
        assert_eq!((weight(more, ""), weight(more, "gzip")), (None, None));
    }

    #[test]
    fn a_kept_file_is_not_slower_than_the_server() {
        let ms = Duration::from_millis;
        assert!(is_quick(ms(249), 0), "it may begin slowly");
        assert!(!is_quick(ms(250), 0) && !is_quick(ms(250), PACE / 5));
        assert!(is_quick(ms(1000), PACE) && !is_quick(ms(1000), PACE - 1));
        let pace = Pace {
            moved: Mutex::new(Instant::now()),
            slow: AtomicU32::new(TIRED - 1),
        };
        assert!(!pace.is_still() && !pace.is_tired());
        *pace.moved.lock().unwrap() -= STILL + ms(1);
        pace.slow.fetch_add(1, Ordering::Relaxed);
        assert!(pace.is_still() && pace.is_tired());
        pace.moved();
        assert!(!pace.is_still());
    }

    #[test]
    fn the_engine_does_not_hold_everything_at_once() {
        let mut coming = HashMap::new();
        assert!(fits(&coming, "/big", HELD) && !fits(&coming, "/big", HELD + 1));
        // two of 50 MB side by side: one now, one at the next start
        coming.insert("/one".to_owned(), 50 << 20);
        assert!(!fits(&coming, "/two", 50 << 20) && fits(&coming, "/small", 1 << 20));
        // a packed one beside any other, and the other way round
        assert!(!fits(&coming, "/packed", HELD));
        let packed = HashMap::from([("/packed".to_owned(), HELD)]);
        assert!(!fits(&packed, "/b", 1));
        coming = HashMap::from([("/a".to_owned(), HELD - 10)]);
        assert!(!fits(&coming, "/a", 1), "twice");
        assert!(fits(&coming, "/b", 10) && !fits(&coming, "/b", 11));
        let many = (0..LINE).map(|i| (i.to_string(), 0)).collect();
        assert!(!fits(&many, "/b", 0));
    }

    #[test]
    fn a_page_without_rules_is_not_the_activity() {
        assert!(
            rules_of(says(&[
                ("permissions-policy", "camera=()"),
                ("x-content-type-options", "nosniff")
            ]))
            .is_none()
        );
        assert!(rules_of(says(&[("content-security-policy", "a\r\nb")])).is_none());
        assert!(rules_of(says(&[])).is_none());
    }
}
