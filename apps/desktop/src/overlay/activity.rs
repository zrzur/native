//! What you play, as the desktop app sees it (ported from the Tauri app's
//! `src-tauri/src/activity/{mod,detection,processes}.rs` and the web's
//! `ActivityWorker.tsx` / `ActivityBridge.tsx`):
//!
//! - the programs running (the system's process table, every 15 s) are
//!   matched against Zrzur's own list (`detectable.json`, the same file);
//! - the game found goes to the server as your `Desktop` activity
//!   ("Playing X") through the gateway's `SetActivity`, at most once every
//!   4.5 s (`zrzur_logic::client::activity_sender`, the web's sender);
//! - nothing runs unless the server has rich presence on and you share
//!   your activity (`GET /users/@me/privacy` `share_activity`), and nothing
//!   about what ran is ever written: only your choices (entries turned off
//!   or renamed, detection on/off) in `activity.json`.
//!
//! Not ported (the native app has no local RPC yet): apps over the local
//! pipes, the browser extension, games made for other chat apps, added
//! programs.

use std::collections::{BTreeMap, HashSet};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use gpui::{App, AppContext, AsyncApp, Context, Entity, Global, Task, WeakEntity};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use zrzur_logic::client::activity_sender::{ActivitySender, Source};

use crate::runtime::run;
use crate::state::AppState;

const SCAN_EVERY: Duration = Duration::from_secs(15);

/* The list (detection.rs) */

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Exe {
    #[serde(default)]
    pub win: Option<Vec<String>>,
    #[serde(default)]
    pub mac: Option<Vec<String>>,
    #[serde(default)]
    pub linux: Option<Vec<String>>,
}

/// One entry of Zrzur's list
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Detectable {
    pub id: String,
    pub name: String,
    /// "game" (Playing) or "app"
    pub category: String,
    pub kind: String,
    #[serde(default)]
    pub exe: Exe,
    /// Parts of the path, any one of which must be there
    #[serde(default)]
    pub hint: Option<Vec<String>>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    /// A web browser: off until the person turns it on
    #[serde(default)]
    pub browser: Option<bool>,
}

impl Detectable {
    fn is_browser(&self) -> bool {
        self.browser == Some(true)
    }
}

/// What the person changed about an entry
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Override {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off: Option<bool>,
}

pub type Overrides = BTreeMap<String, Override>;

/// A program running now
#[derive(Clone, Debug, PartialEq)]
pub struct Process {
    pub pid: u32,
    pub name: String,
    pub path: Option<String>,
}

pub fn shipped_list() -> &'static [Detectable] {
    static LIST: OnceLock<Vec<Detectable>> = OnceLock::new();
    LIST.get_or_init(|| serde_json::from_str(include_str!("detectable.json")).unwrap_or_default())
}

fn norm(value: &str) -> String {
    value.to_lowercase().replace('\\', "/")
}

/// The executable names an entry answers to on this system
pub fn names_for(entry: &Detectable) -> Vec<String> {
    let names = if cfg!(windows) {
        &entry.exe.win
    } else if cfg!(target_os = "macos") {
        &entry.exe.mac
    } else {
        &entry.exe.linux
    };
    names.iter().flatten().map(|n| n.to_lowercase()).collect()
}

fn needs_path(entry: &Detectable) -> bool {
    entry.hint.as_ref().is_some_and(|h| !h.is_empty())
}

/// Whether one running process is this entry
pub fn matches(entry: &Detectable, process: &Process) -> bool {
    if !names_for(entry).contains(&process.name.to_lowercase()) {
        return false;
    }
    if !needs_path(entry) {
        return true;
    }
    let Some(path) = &process.path else {
        return false;
    };
    let path = norm(path);
    entry
        .hint
        .iter()
        .flatten()
        .any(|hint| path.contains(&norm(hint)))
}

/// Off: the person's choice, else off for browsers
pub fn is_off(entry: &Detectable, o: Option<&Override>) -> bool {
    o.and_then(|o| o.off).unwrap_or(entry.is_browser())
}

/// The entry to show from what is running: games before apps, then the
/// list's order; entries turned off are skipped; renamed ones carry the
/// person's name
pub fn detect(
    processes: &[Process],
    list: &[Detectable],
    overrides: &Overrides,
) -> Option<Detectable> {
    let usable: Vec<Detectable> = list
        .iter()
        .filter(|e| !is_off(e, overrides.get(&e.id)))
        .map(
            |e| match overrides.get(&e.id).and_then(|o| o.name.clone()) {
                Some(name) => Detectable { name, ..e.clone() },
                None => e.clone(),
            },
        )
        .collect();
    let games = usable.iter().filter(|e| e.category == "game");
    let others = usable.iter().filter(|e| e.category != "game");
    for entry in games.chain(others) {
        if processes.iter().any(|p| matches(entry, p)) {
            return Some(entry.clone());
        }
    }
    None
}

/// The stored override after a change, `None` when nothing differs
pub fn next_override(
    entry: &Detectable,
    before: Option<&Override>,
    name: Option<&str>,
    off: Option<bool>,
) -> Option<Override> {
    let mut next = before.cloned().unwrap_or_default();
    if let Some(name) = name {
        let name: String = name.trim().chars().take(128).collect();
        next.name = (!name.is_empty()).then_some(name);
    }
    if let Some(off) = off {
        next.off = (off != entry.is_browser()).then_some(off);
    }
    (next.name.is_some() || next.off.is_some()).then_some(next)
}

/// A link's label others read in any language: the site's name
fn link_label(url: &str) -> Option<String> {
    let host = url::Url::parse(url).ok()?.host_str()?.to_string();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_string();
    (!host.is_empty() && host.chars().count() <= 32).then_some(host)
}

/// What others see for a program that runs (`desktop_activity`): its name
/// and since when; for an entry of the list (not renamed) its picture and
/// official page too
pub fn desktop_activity(entry: &Detectable, renamed: bool, since: &str) -> Value {
    let mut v = json!({ "type": entry.kind, "name": entry.name, "started_at": since });
    if renamed {
        return v;
    }
    if let Some(icon) = entry.icon.as_ref().filter(|i| i.starts_with("https://")) {
        v["large_image"] = json!(icon);
    }
    if let Some(url) = entry.url.as_ref().filter(|u| u.starts_with("https://"))
        && let Some(label) = link_label(url)
    {
        v["buttons"] = json!([{ "label": label, "url": url }]);
    }
    v
}

/* The programs running (processes.rs) */

#[cfg(windows)]
mod procs {
    use super::Process;
    use std::ffi::c_void;

    #[repr(C)]
    struct ProcessEntry32W {
        dw_size: u32,
        cnt_usage: u32,
        th32_process_id: u32,
        th32_default_heap_id: usize,
        th32_module_id: u32,
        cnt_threads: u32,
        th32_parent_process_id: u32,
        pc_pri_class_base: i32,
        dw_flags: u32,
        sz_exe_file: [u16; 260],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> *mut c_void;
        fn Process32FirstW(snap: *mut c_void, entry: *mut ProcessEntry32W) -> i32;
        fn Process32NextW(snap: *mut c_void, entry: *mut ProcessEntry32W) -> i32;
        fn CloseHandle(h: *mut c_void) -> i32;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn QueryFullProcessImageNameW(
            h: *mut c_void,
            flags: u32,
            buf: *mut u16,
            len: *mut u32,
        ) -> i32;
    }

    pub fn list() -> Vec<Process> {
        const TH32CS_SNAPPROCESS: u32 = 2;
        let mut out = Vec::new();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap.is_null() || snap as isize == -1 {
                return out;
            }
            let mut e: ProcessEntry32W = std::mem::zeroed();
            e.dw_size = std::mem::size_of::<ProcessEntry32W>() as u32;
            let mut more = Process32FirstW(snap, &mut e) != 0;
            while more {
                let len = e
                    .sz_exe_file
                    .iter()
                    .position(|c| *c == 0)
                    .unwrap_or(e.sz_exe_file.len());
                let name = String::from_utf16_lossy(&e.sz_exe_file[..len]);
                if e.th32_process_id > 0 && !name.is_empty() {
                    out.push(Process {
                        pid: e.th32_process_id,
                        name,
                        path: None,
                    });
                }
                more = Process32NextW(snap, &mut e) != 0;
            }
            CloseHandle(snap);
        }
        out
    }

    /// The program file of one process (the person's own programs)
    pub fn path_of(pid: u32) -> Option<String> {
        const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return None;
            }
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0;
            CloseHandle(h);
            (ok && len > 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
        }
    }
}

/// (lane xplat) Linux: `/proc`; the name is the program file's (as the
/// shipped list's `linux` names), the command's first word when the
/// program file is not readable (other users' processes)
#[cfg(target_os = "linux")]
mod procs {
    use super::Process;

    fn base(s: &str) -> Option<String> {
        let b = s.rsplit('/').next()?.trim();
        (!b.is_empty()).then(|| b.to_owned())
    }

    pub fn list() -> Vec<Process> {
        let Ok(dir) = std::fs::read_dir("/proc") else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for e in dir.flatten() {
            let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else {
                continue;
            };
            let name = path_of(pid).as_deref().and_then(base).or_else(|| {
                let cmd = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
                let first = cmd.split(|b| *b == 0).next()?;
                base(&String::from_utf8_lossy(first))
            });
            if let Some(name) = name {
                out.push(Process {
                    pid,
                    name,
                    path: None,
                });
            }
        }
        out
    }

    pub fn path_of(pid: u32) -> Option<String> {
        let p = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
        Some(
            p.to_string_lossy()
                .trim_end_matches(" (deleted)")
                .to_owned(),
        )
    }
}

/// (lane xplat) macOS: `ps` (its `comm` is the program's full path)
#[cfg(target_os = "macos")]
mod procs {
    use super::Process;

    fn ps(args: &[&str]) -> String {
        std::process::Command::new("/bin/ps")
            .args(args)
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
    }

    pub fn list() -> Vec<Process> {
        ps(&["-axo", "pid=,comm="])
            .lines()
            .filter_map(|l| {
                let l = l.trim_start();
                let (pid, comm) = l.split_once(' ')?;
                let name = comm.trim().rsplit('/').next()?.to_owned();
                Some(Process {
                    pid: pid.parse().ok()?,
                    name,
                    path: None,
                })
            })
            .filter(|p| p.pid > 0 && !p.name.is_empty())
            .collect()
    }

    pub fn path_of(pid: u32) -> Option<String> {
        let p = ps(&["-o", "comm=", "-p", &pid.to_string()])
            .trim()
            .to_owned();
        p.starts_with('/').then_some(p)
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod procs {
    use super::Process;
    pub fn list() -> Vec<Process> {
        Vec::new()
    }
    pub fn path_of(_pid: u32) -> Option<String> {
        None
    }
}

/// One running program (the window in front, for the overlay)
pub fn process_of(pid: u32) -> Option<Process> {
    let path = procs::path_of(pid)?;
    let name = path
        .rsplit(['\\', '/'])
        .next()
        .filter(|n| !n.is_empty())?
        .to_owned();
    Some(Process {
        pid,
        name,
        path: Some(path),
    })
}

/// Does one of these programs run? (`names` in small letters)
pub fn running(names: &[&str]) -> bool {
    procs::list()
        .iter()
        .any(|p| names.contains(&p.name.to_lowercase().as_str()))
}

/// The processes, with paths only for the names an entry needs them for
fn scan() -> Vec<Process> {
    let needing: HashSet<String> = shipped_list()
        .iter()
        .filter(|e| needs_path(e))
        .flat_map(names_for)
        .collect();
    let mut all = procs::list();
    for p in &mut all {
        if needing.contains(&p.name.to_lowercase()) {
            p.path = procs::path_of(p.pid);
        }
    }
    all
}

/* The person's choices */

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Choices {
    /// Detect games and apps at all
    pub detection: bool,
    pub overrides: Overrides,
    /// Programs the person added ("Add a program")
    pub added: Vec<Added>,
    /// Apps that connected over the local RPC ("Connected apps")
    pub apps: Vec<SeenApp>,
    /// Browser extensions paired with a code (their origins)
    pub paired_origins: Vec<String>,
}

/// An app that reported once. `decided` false: held until Show or Block.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SeenApp {
    pub id: String,
    pub name: String,
    pub decided: bool,
    pub blocked: bool,
    /// (secfix) the program (full path) that reported under this id, as
    /// the system names the pipe's other end; a report from another
    /// program under the same id is not shown
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exe: Option<String>,
}

/// A program added by hand: matched by its file name
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Added {
    /// `app:<file name>`
    pub id: String,
    pub name: String,
    /// "Playing", "Using", "Listening" or "Watching"
    pub kind: String,
    /// The program's file name, as the process list shows it
    pub exe: String,
}

impl Added {
    pub fn entry(&self) -> Detectable {
        Detectable {
            id: self.id.clone(),
            name: self.name.clone(),
            category: if self.kind == "Playing" {
                "game".into()
            } else {
                "app".into()
            },
            kind: self.kind.clone(),
            exe: Exe {
                win: Some(vec![self.exe.to_lowercase()]),
                mac: Some(vec![self.exe.to_lowercase()]),
                linux: Some(vec![self.exe.to_lowercase()]),
            },
            hint: None,
            url: None,
            icon: None,
            browser: None,
        }
    }
}

/// Zrzur's list and the programs added by hand
pub fn full_list(choices: &Choices) -> Vec<Detectable> {
    shipped_list()
        .iter()
        .cloned()
        .chain(choices.added.iter().map(Added::entry))
        .collect()
}

impl Default for Choices {
    fn default() -> Self {
        // (lane toggles, Maher 2026-12-15) off until the person turns it on:
        // no process scan, no local pipe, no extension port
        Self {
            detection: false,
            overrides: Overrides::new(),
            added: Vec::new(),
            apps: Vec::new(),
            paired_origins: Vec::new(),
        }
    }
}

fn choices_file() -> std::path::PathBuf {
    crate::session::data_dir().join("activity.json")
}

/* The controller (ActivityBridge) */

pub struct Activity {
    state: Entity<AppState>,
    /// What sharing is in force (the server's answer); `None`: not known
    pub sharing: Option<bool>,
    pub choices: Choices,
    /// What runs now (shown on the settings page and in the overlay)
    pub detected: Option<Detectable>,
    pub since: Option<(String, Instant)>,
    /// Ids of list entries running now
    pub running: HashSet<String>,
    /// Running programs that are on no list (for "Add a program")
    pub addable: Vec<String>,
    /// The server has rich presence on
    pub enabled: bool,
    sender: ActivitySender,
    /// What was last sent for this computer
    last_value: Option<Value>,
    /// The local RPC (`zrzur-ipc-N`), while detection runs
    rpc: Option<super::rpc::Server>,
    /// The browser extension's WebSocket (127.0.0.1), with the pipe
    ext: Option<super::ws::ExtServer>,
    /// Pairing code and paired origins, shared with its connections
    pub pairing: super::ws::Shared,
    /// Reports from connected apps: (connection, app id, name, activity)
    pub rpc_sources: Vec<(u64, String, String, super::rpc_protocol::DataActivity)>,
    /// What an activity in a voice room says while you are in it
    /// (`ui/activity/answers.rs`): under the same switches as all the others
    room_app: Option<Value>,
    _scan: Option<Task<()>>,
    _timer: Option<Task<()>>,
}

struct ActivityGlobal(Entity<Activity>);
impl Global for ActivityGlobal {}

pub fn get(cx: &App) -> Option<Entity<Activity>> {
    cx.try_global::<ActivityGlobal>().map(|g| g.0.clone())
}

pub fn init(state: Entity<AppState>, cx: &mut App) -> Entity<Activity> {
    if let Some(e) = get(cx) {
        return e;
    }
    let choices = std::fs::read_to_string(choices_file())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let e = cx.new(|_| Activity {
        state,
        sharing: None,
        choices,
        detected: None,
        since: None,
        running: HashSet::new(),
        addable: Vec::new(),
        enabled: false,
        sender: ActivitySender::default(),
        last_value: None,
        rpc: None,
        ext: None,
        pairing: Default::default(),
        rpc_sources: Vec::new(),
        room_app: None,
        _scan: None,
        _timer: None,
    });
    cx.set_global(ActivityGlobal(e.clone()));
    e
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Whether the instance has rich presence on (`features.rich_presence`)
fn rich_presence(state: &AppState) -> bool {
    state
        .config
        .as_ref()
        .and_then(|c| c.features.get("rich_presence"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

impl Activity {
    /// A new connection (Ready): what sharing is in force, and the server
    /// forgot this session's activities
    pub fn on_ready(&mut self, cx: &mut Context<Self>) {
        self.enabled = rich_presence(self.state.read(cx));
        if !self.enabled {
            self.set_sharing(Some(false), cx);
            return;
        }
        let sends = self.sender.reconnected(now_ms());
        self.send_all(sends, cx);
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let privacy = run(async move { api.privacy_get().await }).await;
            let on = matches!(&privacy, Ok(Ok(v)) if v.get("share_activity").and_then(Value::as_bool) == Some(true));
            let _ = this.update(cx, |this, cx| this.set_sharing(Some(on), cx));
        })
        .detach();
    }

    /// Sharing changed (the server's answer, a `PrivacyUpdate`, the page)
    pub fn set_sharing(&mut self, on: Option<bool>, cx: &mut Context<Self>) {
        let was = self.sharing;
        self.sharing = on;
        if was != on {
            self.restart(cx);
        }
        cx.notify();
    }

    /// The scan runs only while sharing and detection are on
    fn wanted(&self) -> bool {
        self.sharing == Some(true) && self.choices.detection && self.enabled
    }

    /// What the activity you are in says about the game, checked already;
    /// none: nothing any more
    pub fn set_room_app(&mut self, value: Option<Value>, cx: &mut Context<Self>) {
        if self.room_app != value {
            self.room_app = value;
            if self.wanted() {
                self.push(cx);
            }
        }
    }

    fn restart(&mut self, cx: &mut Context<Self>) {
        let want = self.wanted();
        if !want {
            self._scan = None;
            if self.detected.take().is_some() || !self.running.is_empty() {
                self.running.clear();
                self.since = None;
            }
            self.rpc = None;
            self.ext = None;
            self.pairing.lock().unwrap_or_else(|e| e.into_inner()).code = None;
            self.rpc_sources.clear();
            self.last_value = None;
            let sends = self.sender.set(Source::Desktop, None, now_ms());
            self.send_all(sends, cx);
            return;
        }
        // apps that report themselves (local RPC), while detection runs
        if self.rpc.is_none() {
            self.start_rpc(cx);
        }
        if self._scan.is_some() {
            return;
        }
        self._scan = Some(
            cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
                loop {
                    let found = cx.background_executor().spawn(async move { scan() }).await;
                    if this.update(cx, |this, cx| this.apply(&found, cx)).is_err() {
                        return;
                    }
                    cx.background_executor().timer(SCAN_EVERY).await;
                }
            }),
        );
    }

    fn apply(&mut self, processes: &[Process], cx: &mut Context<Self>) {
        let full = full_list(&self.choices);
        let list = &full[..];
        let running: HashSet<String> = list
            .iter()
            .filter(|e| processes.iter().any(|p| matches(e, p)))
            .map(|e| e.id.clone())
            .collect();
        // what "Add a program" offers: running programs no entry knows
        let mut addable: Vec<String> = processes
            .iter()
            .filter(|p| !list.iter().any(|e| matches(e, p)))
            .map(|p| p.name.clone())
            .filter(|n| n.to_lowercase().ends_with(".exe") || !cfg!(windows))
            .collect();
        addable.sort_by_key(|n| n.to_lowercase());
        addable.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        if addable != self.addable {
            self.addable = addable;
            cx.notify();
        }
        let found = detect(processes, list, &self.choices.overrides);
        let changed = found.as_ref().map(|e| (&e.id, &e.name))
            != self.detected.as_ref().map(|e| (&e.id, &e.name));
        if running != self.running {
            self.running = running;
            cx.notify();
        }
        if !changed {
            return;
        }
        self.since = found.as_ref().map(|_| {
            (
                chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                Instant::now(),
            )
        });
        self.detected = found;
        self.push(cx);
    }

    /// What this computer shares now: an allowed app's own report (local
    /// RPC) before the program found running
    fn desktop_value(&self) -> Option<Value> {
        if let Some(v) = self.room_app.clone().or_else(|| self.rpc_value()) {
            return Some(v);
        }
        self.detected.as_ref().map(|e| {
            let renamed = self
                .choices
                .overrides
                .get(&e.id)
                .is_some_and(|o| o.name.is_some());
            desktop_activity(
                e,
                renamed,
                &self.since.as_ref().map(|s| s.0.clone()).unwrap_or_default(),
            )
        })
    }

    /// Send what is shared now, if it changed
    fn push(&mut self, cx: &mut Context<Self>) {
        let value = self.desktop_value();
        if value == self.last_value {
            return;
        }
        self.last_value = value.clone();
        let sends = self.sender.set(Source::Desktop, value, now_ms());
        self.send_all(sends, cx);
        cx.notify();
    }

    fn send_all(&mut self, sends: Vec<(Source, Option<Value>)>, cx: &mut Context<Self>) {
        for (source, activity) in sends {
            let msg =
                json!({ "type": "SetActivity", "source": source.as_str(), "activity": activity });
            match serde_json::from_value::<zrzur_core::types::ClientMessage>(msg) {
                Ok(m) => self.state.read(cx).socket_send(m),
                Err(e) => log::warn!("activity: not sent: {e}"),
            }
        }
        // one timer at the sender's next send
        self._timer = self.sender.timer().map(|at| {
            let wait = Duration::from_millis((at - now_ms()).max(0) as u64);
            cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |this, cx| {
                    let sends = this.sender.on_timer(now_ms());
                    this.send_all(sends, cx);
                });
            })
        });
    }

    /// The server refused the last value of a source
    pub fn refused(&mut self, error: &Value) {
        let retry = (error.get("type").and_then(Value::as_str) == Some("RateLimited")).then(|| {
            error
                .get("retry_after")
                .and_then(Value::as_i64)
                .unwrap_or(0)
        });
        self.sender.refused(Source::Desktop, retry, now_ms());
    }

    fn save(&self) {
        if let Ok(text) = serde_json::to_string_pretty(&self.choices) {
            let _ = std::fs::write(choices_file(), text);
        }
    }

    pub fn set_detection(&mut self, on: bool, cx: &mut Context<Self>) {
        self.choices.detection = on;
        self.save();
        self._scan = None;
        self.restart(cx);
        cx.notify();
    }

    /// Turn an entry on or off, or rename it
    pub fn set_entry(
        &mut self,
        id: &str,
        name: Option<&str>,
        off: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        let full = full_list(&self.choices);
        let Some(entry) = full.iter().find(|e| e.id == id) else {
            return;
        };
        match next_override(entry, self.choices.overrides.get(id), name, off) {
            Some(o) => self.choices.overrides.insert(id.to_owned(), o),
            None => self.choices.overrides.remove(id),
        };
        self.save();
        // detect again at once
        self._scan = None;
        self.detected = None;
        self.restart(cx);
        cx.notify();
    }

    /// "Add a program": a running program, the name others see, its kind
    pub fn add_program(&mut self, exe: &str, name: &str, kind: &str, cx: &mut Context<Self>) {
        let exe = exe.trim();
        let name: String = name.trim().chars().take(128).collect();
        if exe.is_empty() {
            return;
        }
        let id = format!("app:{}", exe.to_lowercase());
        let kind = if ["Playing", "Using", "Listening", "Watching"].contains(&kind) {
            kind
        } else {
            "Playing"
        };
        let name = if name.is_empty() {
            exe.trim_end_matches(".exe")
                .trim_end_matches(".EXE")
                .to_owned()
        } else {
            name
        };
        self.choices.added.retain(|a| a.id != id);
        self.choices.added.push(Added {
            id,
            name,
            kind: kind.to_owned(),
            exe: exe.to_owned(),
        });
        self.save();
        self._scan = None;
        self.detected = None;
        self.restart(cx);
        cx.notify();
    }

    /// "Remove": a program added by hand
    pub fn remove_added(&mut self, id: &str, cx: &mut Context<Self>) {
        self.choices.added.retain(|a| a.id != id);
        self.choices.overrides.remove(id);
        self.save();
        self._scan = None;
        self.detected = None;
        self.restart(cx);
        cx.notify();
    }

    /// Share your activity on/off (`PATCH /users/@me/privacy`)
    pub fn toggle_sharing(&mut self, cx: &mut Context<Self>) {
        let on = self.sharing != Some(true);
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        self.set_sharing(Some(on), cx);
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let r =
                run(async move { api.privacy_edit(json!({ "share_activity": on })).await }).await;
            let answer = match r {
                Ok(Ok(v)) => v.get("share_activity").and_then(Value::as_bool),
                _ => Some(!on),
            };
            let _ = this.update(cx, |this, cx| {
                this.set_sharing(Some(answer == Some(true)), cx)
            });
        })
        .detach();
    }
}

/// Socket events for the activity (from `state.rs` `on_gateway`). Called
/// while the app state is being updated: the work waits until it is done.
pub fn on_gateway(event: &zrzur_core::types::EventV1, cx: &mut App) {
    use zrzur_core::types::EventV1;
    let Some(a) = get(cx) else { return };
    match event {
        EventV1::Ready { .. } => cx.defer(move |cx| a.update(cx, |a, cx| a.on_ready(cx))),
        EventV1::PrivacyUpdate { privacy } => {
            let on = privacy.share_activity == Some(true);
            cx.defer(move |cx| a.update(cx, |a, cx| a.set_sharing(Some(on), cx)));
        }
        EventV1::ActivityRefused { error, .. } => {
            let v = serde_json::to_value(error).unwrap_or_default();
            a.update(cx, |a, _| a.refused(&v));
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(name: &str, path: Option<&str>) -> Process {
        Process {
            pid: 1,
            name: name.into(),
            path: path.map(Into::into),
        }
    }

    #[test]
    fn the_list_loads_and_games_come_first() {
        let list = shipped_list();
        assert!(list.len() > 50);
        let cs2 = list
            .iter()
            .find(|e| e.id == "game.counter-strike-2")
            .unwrap();
        // the hint needs the path
        assert!(!matches(cs2, &p("cs2.exe", None)));
        assert!(matches(
            cs2,
            &p("CS2.EXE", Some("D:\\Steam\\steamapps\\common\\cs2.exe"))
        ));
    }

    #[test]
    fn entries_turned_off_or_renamed() {
        let list = shipped_list();
        let cs2 = list
            .iter()
            .find(|e| e.id == "game.counter-strike-2")
            .unwrap()
            .clone();
        let running = [p("cs2.exe", Some("C:/steamapps/cs2.exe"))];
        assert_eq!(
            detect(&running, list, &Overrides::new()).map(|e| e.id),
            Some(cs2.id.clone())
        );
        let mut o = Overrides::new();
        o.insert(
            cs2.id.clone(),
            next_override(&cs2, None, Some("Secret"), None).unwrap(),
        );
        assert_eq!(
            detect(&running, list, &o).map(|e| e.name),
            Some("Secret".into())
        );
        o.insert(
            cs2.id.clone(),
            next_override(&cs2, None, None, Some(true)).unwrap(),
        );
        assert!(detect(&running, list, &o).is_none());
        assert!(next_override(&cs2, None, None, Some(false)).is_none());
    }

    #[test]
    fn what_others_see() {
        let e = shipped_list()
            .iter()
            .find(|e| e.id == "game.counter-strike-2")
            .unwrap();
        let v = desktop_activity(e, false, "2026-12-15T00:00:00.000Z");
        assert_eq!(v["type"], "Playing");
        assert_eq!(v["buttons"][0]["label"], "store.steampowered.com");
        let r = desktop_activity(e, true, "x");
        assert!(r.get("large_image").is_none());
    }
}

/* The local RPC: apps and games that report what you do */

impl Activity {
    fn start_rpc(&mut self, cx: &mut Context<Self>) {
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<super::rpc::Event>();
        let Some(server) = super::rpc::Server::start(tx.clone()) else {
            return;
        };
        self.rpc = Some(server);
        self.pairing
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .paired = self.choices.paired_origins.clone();
        self.ext = super::ws::ExtServer::start(self.pairing.clone(), tx);
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            use futures::StreamExt as _;
            while let Some(ev) = rx.next().await {
                if this.update(cx, |this, cx| this.on_rpc(ev, cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn on_rpc(&mut self, ev: super::rpc::Event, cx: &mut Context<Self>) {
        match ev {
            super::rpc::Event::Activity {
                conn,
                client_id,
                pid,
                activity,
            } => {
                // (secfix) `pid` is the pipe's other end as the system names it
                let exe = pid.and_then(procs::path_of);
                // the program's file name names a new app
                let name = if client_id == super::ws::EXTENSION_ID {
                    Some(super::ws::EXTENSION_NAME.to_owned())
                } else {
                    None
                };
                let name = name
                    .or_else(|| {
                        exe.as_deref().and_then(|p| {
                            std::path::Path::new(p)
                                .file_stem()
                                .map(|s| s.to_string_lossy().into_owned())
                        })
                    })
                    .or_else(|| activity.as_ref().and_then(|a| a.name.clone()))
                    .unwrap_or_else(|| client_id.clone());
                match self.choices.apps.iter_mut().find(|a| a.id == client_id) {
                    None => {
                        self.choices.apps.push(SeenApp {
                            id: client_id.clone(),
                            name: name.clone(),
                            decided: false,
                            blocked: false,
                            exe: exe.clone(),
                        });
                        self.save();
                    }
                    // (secfix) the id was seen from another program: its
                    // reports are not this app's (the choice stays with the first)
                    Some(seen)
                        if seen.exe.is_some()
                            && exe.is_some()
                            && !same_path(seen.exe.as_deref(), exe.as_deref()) =>
                    {
                        log::info!("activity: an app id reported from another program; ignored");
                        return;
                    }
                    Some(seen) if seen.exe.is_none() && exe.is_some() => {
                        seen.exe = exe.clone();
                        self.save();
                    }
                    Some(_) => {}
                }
                // the same thing keeps the time it started
                let before = self
                    .rpc_sources
                    .iter()
                    .find(|(c, ..)| *c == conn)
                    .map(|(.., a)| (a.name.clone(), a.started_at.clone()));
                self.rpc_sources.retain(|(c, ..)| *c != conn);
                if let Some(mut a) = activity {
                    if let Some((n, at)) = before {
                        if n == a.name && at.is_some() {
                            a.started_at = at;
                        }
                    }
                    self.rpc_sources.push((conn, client_id, name, *a));
                }
            }
            super::rpc::Event::Closed { conn } => self.rpc_sources.retain(|(c, ..)| *c != conn),
            super::rpc::Event::Paired { origins } => {
                self.choices.paired_origins = origins;
                // paired on purpose with a code: shown without asking again
                let id = super::ws::EXTENSION_ID;
                self.choices.apps.retain(|a| a.id != id);
                self.choices.apps.push(SeenApp {
                    id: id.into(),
                    name: super::ws::EXTENSION_NAME.into(),
                    decided: true,
                    blocked: false,
                    exe: None,
                });
                self.save();
            }
            super::rpc::Event::PairingOver => {}
        }
        self.push(cx);
        cx.notify();
    }

    /// The newest report of an app the person allowed
    fn rpc_value(&self) -> Option<Value> {
        // (secfix) see `same_path`: decisions belong to (id, program)
        let (_, id, name, a) = self.rpc_sources.iter().rev().find(|(_, id, ..)| {
            self.choices
                .apps
                .iter()
                .any(|x| &x.id == id && x.decided && !x.blocked)
        })?;
        let mut a = a.clone();
        if a.name.is_none() {
            a.name = Some(name.clone());
        }
        // the app's own id: an app can be stopped by it
        a.application_id = Some(id.clone());
        if a.started_at.is_none() {
            a.started_at = Some(super::rpc_protocol::now_iso());
        }
        serde_json::to_value(a).ok()
    }

    /// Show (true) or Block (false) an app that asked; Block again flips
    pub fn decide_app(&mut self, id: &str, show: bool, cx: &mut Context<Self>) {
        if let Some(a) = self.choices.apps.iter_mut().find(|a| a.id == id) {
            a.decided = true;
            a.blocked = !show;
        }
        self.save();
        self.push(cx);
        cx.notify();
    }

    /// "Forget": the app asks again next time
    pub fn forget_app(&mut self, id: &str, cx: &mut Context<Self>) {
        self.choices.apps.retain(|a| a.id != id);
        if id == super::ws::EXTENSION_ID {
            self.choices.paired_origins.clear();
            self.pairing
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .paired
                .clear();
        }
        self.save();
        self.push(cx);
        cx.notify();
    }

    /// "Pair": show a code for five minutes
    pub fn start_pairing(&mut self, cx: &mut Context<Self>) {
        {
            let mut p = self.pairing.lock().unwrap_or_else(|e| e.into_inner());
            p.misses = 0;
            p.code = Some((
                super::ws::new_pairing_code(),
                Instant::now() + super::ws::PAIRING_FOR,
            ));
        }
        // the shown code goes away by itself when it runs out
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            cx.background_executor()
                .timer(super::ws::PAIRING_FOR + Duration::from_secs(1))
                .await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        cx.notify();
    }

    pub fn stop_pairing(&mut self, cx: &mut Context<Self>) {
        self.pairing.lock().unwrap_or_else(|e| e.into_inner()).code = None;
        cx.notify();
    }

    /// The code shown now, if any
    pub fn pairing_code(&self) -> Option<String> {
        self.pairing
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .code()
    }

    /// The extension's port, while it listens
    pub fn ext_port(&self) -> Option<u16> {
        self.ext.as_ref().map(|e| e.port)
    }

    pub fn rpc_running(&self) -> bool {
        self.rpc.is_some()
    }

    /// The app reports now and is shown
    pub fn app_active(&self, id: &str) -> bool {
        self.rpc_sources.iter().any(|(_, i, ..)| i == id)
    }
}

/// (secfix) Two program paths are the same file (Windows paths ignore case).
fn same_path(a: Option<&str>, b: Option<&str>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) if cfg!(windows) => a.eq_ignore_ascii_case(b),
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}
