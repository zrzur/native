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
    let text = info.payload().downcast_ref::<&'static str>().copied().map(str::to_owned).or_else(|| {
        info.payload().downcast_ref::<String>().filter(|t| is_code_only(t)).cloned()
    });
    let text = text.unwrap_or_else(|| "(text left out)".to_owned());
    let _ = writeln!(
        file,
        "{when} zrzur {} {} {}: panic in thread '{thread}' at {place}: {text}",
        super::identity::VERSION,
        std::env::consts::OS,
        std::env::consts::ARCH,
    );
    // where in the code it came from: function names only, never text the
    // person typed or received (a GPUI double update names no data)
    let trace = std::backtrace::Backtrace::force_capture().to_string();
    for line in trace.lines().filter(|l| l.trim_start().starts_with(|c: char| c.is_ascii_digit())).take(40) {
        let _ = writeln!(file, "    {}", line.trim());
    }
}

/// A panic text that carries only names from the code: GPUI's "cannot
/// update <type> while it is already being updated" (a type name)
fn is_code_only(text: &str) -> bool {
    let Some(rest) = text.strip_prefix("cannot update ").or_else(|| text.strip_prefix("cannot read ")) else { return false };
    let Some(ty) = rest.strip_suffix(" while it is already being updated") else { return false };
    ty.chars().all(|c| c.is_ascii_alphanumeric() || "_:<>, ".contains(c))
}

#[cfg(test)]
mod code_only_tests {
    #[test]
    fn keeps_only_gpui_type_names() {
        assert!(super::is_code_only("cannot update zrzur::voice::VoiceState while it is already being updated"));
        assert!(!super::is_code_only("cannot update hello world! while it is already being updated"));
        assert!(!super::is_code_only("index out of bounds: the len is 3 but the index is 5"));
    }
}
