//! A crash log in the data folder (`crash.log`), without user data: the
//! version, the time, the thread and where in the code it stopped. The
//! panic's text is kept only when it is a fixed text from the code (a
//! formatted one can carry message text, names or addresses).

use std::io::Write as _;

/// The log stays small: past this size it starts over
const MAX_BYTES: u64 = 64 * 1024;

pub fn install() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        write(info);
        previous(info);
    }));
}

/// (lane parity) Left by a crash; the next start offers the crash log
/// (parity/crash_notice.rs) and removes it
pub fn marker() -> std::path::PathBuf {
    crate::session::data_dir().join("crash.pending")
}

/// The crash log
pub fn log_path() -> std::path::PathBuf {
    crate::session::data_dir().join("crash.log")
}

fn write(info: &std::panic::PanicHookInfo<'_>) {
    let _ = std::fs::write(marker(), b"");
    let path = log_path();
    let fresh = std::fs::metadata(&path).map(|m| m.len() > MAX_BYTES).unwrap_or(false);
    let file = std::fs::OpenOptions::new().create(true).append(!fresh).write(true).truncate(fresh).open(&path);
    let Ok(mut file) = file else { return };
    let when = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ");
    let thread = std::thread::current();
    let thread = thread.name().unwrap_or("unnamed");
    let place = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_else(|| "unknown".into());
    let text = info.payload().downcast_ref::<&'static str>().copied().unwrap_or("(text left out)");
    let _ = writeln!(
        file,
        "{when} zrzur {} {} {}: panic in thread '{thread}' at {place}: {text}",
        super::identity::VERSION,
        std::env::consts::OS,
        std::env::consts::ARCH,
    );
}
