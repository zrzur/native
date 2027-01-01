//! (lane infra) Native crash dumps: a crash that is not a Rust panic (a
//! fault in WebRTC/C++, a GPU driver, an abort) leaves a minidump in the
//! data folder (`crashes/*.dmp`), plus a line in `crash.log` and the crash
//! marker, so the next start's notice ("Logs", parity/crash_notice.rs)
//! points at it. Nothing is ever uploaded: the files stay on this computer
//! for the person to attach to a report themselves.
//!
//! How: `crash-handler` catches the fault in the app and asks a small
//! monitor process (this same exe started with `--crash-monitor`) to write
//! the dump with `minidumper` from outside, which works even when the app's
//! own state is broken. The monitor ends when the app ends.
//! `ZRZUR_NO_MINIDUMP=1` turns it off (test lanes with many copies).
//! Stack research 2026-12-15 item 11 (Maher: K38, local dumps only).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// The argument that makes this exe the monitor: `--crash-monitor <socket> <data dir>`
const MONITOR_ARG: &str = "--crash-monitor";
/// Dumps kept; older ones are removed when a new one is written
const KEEP: usize = 5;
/// (security L1) Dumps can hold private things of the crashed session
/// (text on screen, a token): none is kept longer than this
const KEEP_FOR: Duration = Duration::from_secs(14 * 24 * 60 * 60);
/// How long the app waits for the monitor's socket. The monitor is this
/// same (big) exe started while the app itself starts: on a busy computer
/// (a build running, an antivirus scan, several copies at once) that took
/// more than the 2 s waited before, and the dumps stayed off. The wait is
/// on a background thread, so a long one costs nothing.
const ANSWER_WITHIN: Duration = Duration::from_secs(20);
/// A monitor nobody connected to ends after this (longer than [`ANSWER_WITHIN`])
const MONITOR_IDLE: Duration = Duration::from_secs(45);

/// The folder the dumps go to (inside the data folder only)
pub fn dir(data: &Path) -> PathBuf {
    data.join("crashes")
}

/// The client and the handler live as long as the app
struct Guard {
    _handler: crash_handler::CrashHandler,
    _monitor: std::process::Child,
}
static GUARD: OnceLock<Guard> = OnceLock::new();

/// First thing in `main`: when this process is the monitor, run it and
/// return `true` (the caller ends at once).
pub fn serve_if_monitor() -> bool {
    let args: Vec<String> = std::env::args().collect();
    let Some(at) = args.iter().position(|a| a == MONITOR_ARG) else {
        return false;
    };
    let (Some(socket), Some(data)) = (args.get(at + 1), args.get(at + 2)) else {
        return true;
    };
    serve(Path::new(socket), Path::new(data));
    true
}

/// In the app, after the single-instance check: start the monitor and
/// attach the crash handler, off the start path (a background thread).
pub fn start() {
    // off unless chosen in Settings (a second process costs memory)
    if !crate::desktop::current().crash_dumps
        || std::env::var_os("ZRZUR_NO_MINIDUMP").is_some_and(|v| v == "1")
    {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("crash-monitor".into())
        .spawn(|| {
            if let Err(e) = attach() {
                log::warn!("crash dumps off: {e}");
            }
        });
}

fn attach() -> Result<(), String> {
    let data = crate::session::data_dir();
    let dumps = dir(&data);
    std::fs::create_dir_all(&dumps).map_err(|e| e.to_string())?;
    owner_only(&dumps, true);
    // old dumps go at every start, not only when a new one is written
    prune(&dumps);
    clear_stale_sockets(&dumps);
    let socket = dumps.join(format!("monitor-{}.sock", std::process::id()));
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg(MONITOR_ARG).arg(&socket).arg(&data);
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        // CREATE_NO_WINDOW: no console flashes up for the monitor
        cmd.creation_flags(0x0800_0000);
    }
    let mut monitor = cmd.spawn().map_err(|e| e.to_string())?;
    // the monitor needs a moment to open its socket
    let started = std::time::Instant::now();
    let mut pause = Duration::from_millis(20);
    let client = loop {
        let last = match minidumper::Client::with_name(minidumper::SocketName::Path(&socket)) {
            Ok(c) => break c,
            Err(e) => e.to_string(),
        };
        // a monitor that ended (it could not open the socket) never answers
        if let Ok(Some(status)) = monitor.try_wait() {
            remove_socket(&socket);
            return Err(format!("the monitor ended at start ({status}; {last})"));
        }
        if started.elapsed() >= ANSWER_WITHIN {
            let _ = monitor.kill();
            let _ = monitor.wait();
            // a killed monitor cannot remove its socket file: we do
            remove_socket(&socket);
            return Err(format!(
                "the monitor did not answer within {} s ({last})",
                ANSWER_WITHIN.as_secs()
            ));
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(250));
    };
    if started.elapsed() > Duration::from_secs(2) {
        log::info!(
            "crash monitor answered after {} ms",
            started.elapsed().as_millis()
        );
    }
    // SAFETY: the closure only asks the monitor (another process) for the
    // dump over an already open socket: no allocation-heavy work, no locks
    // held by the crashed state (crash-handler's `CrashEvent` rules)
    #[allow(unsafe_code)]
    let handler = crash_handler::CrashHandler::attach(unsafe {
        crash_handler::make_crash_event(move |ctx: &crash_handler::CrashContext| {
            crash_handler::CrashEventResult::Handled(client.request_dump(ctx).is_ok())
        })
    })
    .map_err(|e| e.to_string())?;
    #[cfg(any(target_os = "linux", target_os = "android"))]
    handler.set_ptracer(Some(monitor.id()));
    let _ = GUARD.set(Guard {
        _handler: handler,
        _monitor: monitor,
    });
    log::info!("crash dumps on (local only): {}", dumps.display());
    Ok(())
}

// ------------------------------------------------------------ the monitor

static STOP: AtomicBool = AtomicBool::new(false);
static CONNECTED: AtomicBool = AtomicBool::new(false);

struct Handler {
    data: PathBuf,
}

impl minidumper::ServerHandler for Handler {
    fn create_minidump_file(&self) -> Result<(std::fs::File, PathBuf), std::io::Error> {
        let dumps = dir(&self.data);
        std::fs::create_dir_all(&dumps)?;
        let when = chrono::Utc::now().format("%Y%m%dT%H%M%SZ");
        let path = dumps.join(format!("zrzur-{when}.dmp"));
        let file = std::fs::File::create(&path)?;
        owner_only(&path, false);
        Ok((file, path))
    }

    fn on_minidump_created(
        &self,
        result: Result<minidumper::MinidumpBinary, minidumper::Error>,
    ) -> minidumper::LoopAction {
        if let Ok(mut md) = result {
            use std::io::Write as _;
            let _ = md.file.flush();
            note(&self.data, &md.path);
            prune(&dir(&self.data));
        }
        // the app is gone: the monitor's work is done
        minidumper::LoopAction::Exit
    }

    fn on_message(&self, _kind: u32, _buffer: Vec<u8>) {}

    fn on_client_connected(&self, _num_clients: usize) -> minidumper::LoopAction {
        CONNECTED.store(true, Ordering::Relaxed);
        minidumper::LoopAction::Continue
    }

    fn on_client_disconnected(&self, num_clients: usize) -> minidumper::LoopAction {
        if num_clients == 0 {
            minidumper::LoopAction::Exit
        } else {
            minidumper::LoopAction::Continue
        }
    }
}

fn serve(socket: &Path, data: &Path) {
    let Ok(mut server) = minidumper::Server::with_name(minidumper::SocketName::Path(socket)) else {
        return;
    };
    // an app that never connects (it ended first) does not leave us running
    std::thread::spawn(|| {
        std::thread::sleep(MONITOR_IDLE);
        if !CONNECTED.load(Ordering::Relaxed) {
            STOP.store(true, Ordering::Relaxed);
        }
    });
    let _ = server.run(
        Box::new(Handler {
            data: data.to_owned(),
        }),
        &STOP,
        None,
    );
    let _ = std::fs::remove_file(socket);
}

/// A line in `crash.log` (no user data: version, time, OS, the dump's file
/// name) and the marker, so the next start offers the logs.
fn note(data: &Path, dump: &Path) {
    use std::io::Write as _;
    let _ = std::fs::write(data.join("crash.pending"), b"");
    let name = dump
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let when = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(data.join("crash.log"))
    {
        let _ = writeln!(
            f,
            "{when} zrzur {} {} {}: native crash, minidump crashes/{name}",
            super::identity::VERSION,
            std::env::consts::OS,
            std::env::consts::ARCH,
        );
    }
}

/// (security L1) Linux/macOS: only the person can read the dumps
fn owner_only(path: &Path, folder: bool) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(
            path,
            std::fs::Permissions::from_mode(if folder { 0o700 } else { 0o600 }),
        );
    }
    #[cfg(not(unix))]
    let _ = (path, folder);
}

/// The app's process id in a monitor socket's name (`monitor-<pid>.sock`)
fn socket_pid(name: &str) -> Option<u32> {
    name.strip_prefix("monitor-")?
        .strip_suffix(".sock")?
        .parse()
        .ok()
}

/// Removes the socket files of monitors whose app is gone. A monitor that
/// was killed (`taskkill /F`, a forced end of the app's process tree, the
/// old 2 s give-up) cannot remove its own file, so they piled up in the
/// folder. A live app's socket is never touched: its name carries that
/// app's process id.
fn clear_stale_sockets(dumps: &Path) {
    let Ok(entries) = std::fs::read_dir(dumps) else {
        return;
    };
    let me = std::process::id();
    for entry in entries.flatten() {
        let Some(pid) = socket_pid(&entry.file_name().to_string_lossy()) else {
            continue;
        };
        // our own name: the new monitor replaces it
        if pid != me && !process_alive(pid) {
            remove_socket(&entry.path());
        }
    }
}

/// Removes a monitor's socket file. On Windows an AF_UNIX socket file is a
/// reparse point that `std::fs::remove_file` cannot open ("the system cannot
/// access the file"), so before 27.0.1 none was ever removed and one piled up
/// per start (hundreds, which also blocked uninstalling): it is opened as the
/// reparse point itself and deleted on close.
fn remove_socket(path: &Path) {
    if std::fs::remove_file(path).is_ok() {
        return;
    }
    #[cfg(windows)]
    remove_reparse_point(path);
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn remove_reparse_point(path: &Path) {
    use std::os::windows::ffi::OsStrExt as _;
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, DELETE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_DELETE_ON_CLOSE,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        OPEN_EXISTING,
    };
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: a NUL-terminated path; the handle is closed before returning,
    // which deletes the file (FILE_FLAG_DELETE_ON_CLOSE)
    unsafe {
        let handle = CreateFileW(
            wide.as_ptr(),
            DELETE,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_DELETE_ON_CLOSE | FILE_FLAG_BACKUP_SEMANTICS,
            std::ptr::null_mut(),
        );
        if handle != INVALID_HANDLE_VALUE {
            CloseHandle(handle);
        }
    }
}

/// Whether a process with this id runs (when unsure: yes, so nothing of a
/// live copy is removed)
#[cfg(windows)]
#[allow(unsafe_code)]
fn process_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, GetLastError, STILL_ACTIVE,
    };
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    // SAFETY: plain calls; the handle is closed before returning
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            // it exists but is not ours to open
            return GetLastError() == ERROR_ACCESS_DENIED;
        }
        let mut code = 0u32;
        let ok = GetExitCodeProcess(handle, &mut code) != 0;
        CloseHandle(handle);
        !ok || code == STILL_ACTIVE as u32
    }
}

#[cfg(target_os = "linux")]
fn process_alive(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

#[cfg(not(any(windows, target_os = "linux")))]
fn process_alive(_pid: u32) -> bool {
    true
}

/// Keeps the newest [`KEEP`] dumps, none older than [`KEEP_FOR`]
fn prune(dumps: &Path) {
    let Ok(entries) = std::fs::read_dir(dumps) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "dmp"))
        .filter_map(|p| Some((std::fs::metadata(&p).ok()?.modified().ok()?, p)))
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    let now = std::time::SystemTime::now();
    for (i, (at, p)) in files.into_iter().enumerate() {
        let old = now.duration_since(at).is_ok_and(|age| age > KEEP_FOR);
        if i >= KEEP || old {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Development builds: `crash-native` (dev command) makes a dump without
/// crashing, to check the monitor end to end.
#[cfg(debug_assertions)]
pub fn dev_simulate() {
    match GUARD.get() {
        Some(g) => {
            #[cfg(windows)]
            let _ = g._handler.simulate_exception(None);
            #[cfg(target_os = "macos")]
            let _ = g._handler.simulate_exception(None);
            #[cfg(any(target_os = "linux", target_os = "android"))]
            let _ = g._handler.simulate_signal(14); // SIGALRM
        }
        None => log::warn!("crash-native: crash dumps are off"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn socket_names() {
        assert_eq!(socket_pid("monitor-10236.sock"), Some(10236));
        assert_eq!(socket_pid("monitor-.sock"), None);
        assert_eq!(socket_pid("monitor-12.dmp"), None);
        assert_eq!(socket_pid("zrzur-20261219T010000Z.dmp"), None);
    }

    #[test]
    fn stale_sockets_go_live_ones_stay() {
        let dir = std::env::temp_dir().join(format!("zrzur-minidump-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // no process has id 4294967291 (ids are multiples of 4 on Windows, small on Linux)
        let stale = dir.join("monitor-4294967291.sock");
        let mine = dir.join(format!("monitor-{}.sock", std::process::id()));
        let dump = dir.join("zrzur-x.dmp");
        for p in [&stale, &mine, &dump] {
            std::fs::write(p, b"").unwrap();
        }
        // a real socket file (a reparse point on Windows), as the monitor makes
        let stale_real = dir.join("monitor-4294967287.sock");
        let listener = minidumper::Server::with_name(minidumper::SocketName::Path(&stale_real));
        drop(listener);
        clear_stale_sockets(&dir);
        assert!(!stale.exists());
        assert!(
            std::fs::symlink_metadata(&stale_real).is_err(),
            "a real socket file is removed too"
        );
        assert!(mine.exists());
        assert!(dump.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
