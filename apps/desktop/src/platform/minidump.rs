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
    let Some(at) = args.iter().position(|a| a == MONITOR_ARG) else { return false };
    let (Some(socket), Some(data)) = (args.get(at + 1), args.get(at + 2)) else { return true };
    serve(Path::new(socket), Path::new(data));
    true
}

/// In the app, after the single-instance check: start the monitor and
/// attach the crash handler, off the start path (a background thread).
pub fn start() {
    if std::env::var_os("ZRZUR_NO_MINIDUMP").is_some_and(|v| v == "1") {
        return;
    }
    let _ = std::thread::Builder::new().name("crash-monitor".into()).spawn(|| {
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
    let socket = dumps.join(format!("monitor-{}.sock", std::process::id()));
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg(MONITOR_ARG).arg(&socket).arg(&data);
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        // CREATE_NO_WINDOW: no console flashes up for the monitor
        cmd.creation_flags(0x0800_0000);
    }
    let mut monitor = cmd.spawn().map_err(|e| e.to_string())?;
    // the monitor needs a moment to open its socket
    let mut client = None;
    for _ in 0..50 {
        if let Ok(c) = minidumper::Client::with_name(minidumper::SocketName::Path(&socket)) {
            client = Some(c);
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    let Some(client) = client else {
        let _ = monitor.kill();
        return Err("the monitor did not answer".into());
    };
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
    let _ = GUARD.set(Guard { _handler: handler, _monitor: monitor });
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

    fn on_minidump_created(&self, result: Result<minidumper::MinidumpBinary, minidumper::Error>) -> minidumper::LoopAction {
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
        if num_clients == 0 { minidumper::LoopAction::Exit } else { minidumper::LoopAction::Continue }
    }
}

fn serve(socket: &Path, data: &Path) {
    let Ok(mut server) = minidumper::Server::with_name(minidumper::SocketName::Path(socket)) else { return };
    // an app that never connects (it ended first) does not leave us running
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(15));
        if !CONNECTED.load(Ordering::Relaxed) {
            STOP.store(true, Ordering::Relaxed);
        }
    });
    let _ = server.run(Box::new(Handler { data: data.to_owned() }), &STOP, None);
    let _ = std::fs::remove_file(socket);
}

/// A line in `crash.log` (no user data: version, time, OS, the dump's file
/// name) and the marker, so the next start offers the logs.
fn note(data: &Path, dump: &Path) {
    use std::io::Write as _;
    let _ = std::fs::write(data.join("crash.pending"), b"");
    let name = dump.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let when = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(data.join("crash.log")) {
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
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(if folder { 0o700 } else { 0o600 }));
    }
    #[cfg(not(unix))]
    let _ = (path, folder);
}

/// Keeps the newest [`KEEP`] dumps, none older than [`KEEP_FOR`]
fn prune(dumps: &Path) {
    let Ok(entries) = std::fs::read_dir(dumps) else { return };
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
