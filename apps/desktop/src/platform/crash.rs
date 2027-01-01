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

/// (release 27, B8) Is there a crash log to send?
pub fn has_log() -> bool {
    std::fs::metadata(log_path()).is_ok_and(|m| m.len() > 0)
}

/// (release 27, B8) The crash log as a bug report (`POST /bugs/`, the
/// report form's own channel, `ui/settings/bug_report.rs`): the end of
/// `crash.log`, the app version and the system. Only `crash.log` goes, never
/// the minidumps (they can hold private things of that session). Built
/// only when the person clicks "Send log"; `None` without a log.
pub fn report() -> Option<serde_json::Value> {
    let log = std::fs::read_to_string(log_path()).ok()?;
    report_from(&log, &os_version())
}

/// The report's limits are the server's (`DataBugReport`): title 120,
/// description 4000, device 120, app version 32 characters
const REPORT_TAIL: usize = 3400;

fn report_from(log: &str, os: &str) -> Option<serde_json::Value> {
    let log = log.trim();
    if log.is_empty() {
        return None;
    }
    let version = super::identity::VERSION;
    let arch = std::env::consts::ARCH;
    let description = format!(
        "Crash log sent from the desktop app (the person clicked \"Send log\").\nApp: Zrzur desktop {version}\nSystem: {os} {arch}\n\n{}",
        tail(log, REPORT_TAIL)
    );
    Some(serde_json::json!({
        "kind": "bug",
        "title": clip(&format!("Crash report: Zrzur desktop {version}"), 120),
        "description": clip(&description, 4000),
        "platform": platform(),
        "device": clip(&format!("Zrzur desktop, {os} {arch}"), 120),
        "app_version": clip(version, 32),
        "attachments": [],
    }))
}

/// The last `max` characters, from the start of a line
fn tail(text: &str, max: usize) -> &str {
    let count = text.chars().count();
    if count <= max {
        return text;
    }
    let (at, _) = text.char_indices().nth(count - max).unwrap_or((0, ' '));
    let rest = &text[at..];
    match rest.find('\n') {
        Some(nl) if nl + 1 < rest.len() => &rest[nl + 1..],
        _ => rest,
    }
}

fn clip(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// `currentPlatform` (as the bug report form)
fn platform() -> &'static str {
    if cfg!(windows) {
        "desktop-windows"
    } else if cfg!(target_os = "macos") {
        "desktop-macos"
    } else if cfg!(target_os = "linux") {
        "desktop-linux"
    } else {
        "other"
    }
}

/// "Windows 10.0.26100 (24H2)": the build and release from the registry
#[cfg(windows)]
fn os_version() -> String {
    use super::identity::wide;
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let read = |name: &str| -> Option<String> {
        let mut buf = vec![0u16; 128];
        let mut len = (buf.len() * 2) as u32;
        let ok = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                wide("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion").as_ptr(),
                wide(name).as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr() as *mut _,
                &mut len,
            )
        } == 0;
        ok.then(|| String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]))
            .filter(|s| !s.is_empty())
    };
    let build = read("CurrentBuildNumber").unwrap_or_default();
    match read("DisplayVersion") {
        Some(release) => format!("Windows 10.0.{build} ({release})"),
        None => format!("Windows 10.0.{build}"),
    }
}

#[cfg(not(windows))]
fn os_version() -> String {
    std::env::consts::OS.to_owned()
}

#[cfg(test)]
mod report_tests {
    use super::*;

    #[test]
    fn no_log_no_report() {
        assert!(report_from("", "Windows").is_none());
        assert!(report_from("  \n ", "Windows").is_none());
    }

    #[test]
    fn report_fits_the_server_limits() {
        let line = "2026-12-19T10:00:00Z zrzur 27.0.0 windows x86_64: panic in thread 'main' at src/x.rs:1: (text left out)\n";
        let log = line.repeat(200);
        let r = report_from(&log, "Windows 10.0.26100 (24H2)").unwrap();
        assert_eq!(r["kind"], "bug");
        assert!(r["title"].as_str().unwrap().chars().count() <= 120);
        let d = r["description"].as_str().unwrap();
        assert!((10..=4000).contains(&d.chars().count()));
        assert!(d.contains("Windows 10.0.26100 (24H2)"));
        // the end of the log, cut at a line start
        assert!(d.ends_with("(text left out)"));
        assert!(d.contains("\n\n2026-12-19T10:00:00Z"));
        assert!(r["device"].as_str().unwrap().chars().count() <= 120);
        assert!(r["app_version"].as_str().unwrap().chars().count() <= 32);
        assert!(r["platform"].as_str().unwrap().len() <= 32);
        assert_eq!(r["attachments"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn tail_keeps_whole_lines() {
        assert_eq!(tail("abc", 10), "abc");
        assert_eq!(tail("one\ntwo\nthree", 7), "three");
        assert_eq!(tail("ééé\nzzz", 5), "zzz");
    }
}

fn write(info: &std::panic::PanicHookInfo<'_>) {
    let _ = std::fs::write(marker(), b"");
    let path = log_path();
    let fresh = std::fs::metadata(&path)
        .map(|m| m.len() > MAX_BYTES)
        .unwrap_or(false);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(!fresh)
        .write(true)
        .truncate(fresh)
        .open(&path);
    let Ok(mut file) = file else { return };
    let when = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ");
    let thread = std::thread::current();
    let thread = thread.name().unwrap_or("unnamed");
    let place = info
        .location()
        .map(|l| format!("{}:{}", l.file(), l.line()))
        .unwrap_or_else(|| "unknown".into());
    let text = info
        .payload()
        .downcast_ref::<&'static str>()
        .copied()
        .map(str::to_owned)
        .or_else(|| {
            info.payload()
                .downcast_ref::<String>()
                .filter(|t| is_code_only(t))
                .cloned()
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
    for line in trace
        .lines()
        .filter(|l| l.trim_start().starts_with(|c: char| c.is_ascii_digit()))
        .take(40)
    {
        let _ = writeln!(file, "    {}", line.trim());
    }
}

/// A panic text that carries only names from the code: GPUI's "cannot
/// update <type> while it is already being updated" (a type name)
fn is_code_only(text: &str) -> bool {
    let Some(rest) = text
        .strip_prefix("cannot update ")
        .or_else(|| text.strip_prefix("cannot read "))
    else {
        return false;
    };
    let Some(ty) = rest.strip_suffix(" while it is already being updated") else {
        return false;
    };
    ty.chars()
        .all(|c| c.is_ascii_alphanumeric() || "_:<>, ".contains(c))
}

#[cfg(test)]
mod code_only_tests {
    #[test]
    fn keeps_only_gpui_type_names() {
        assert!(super::is_code_only(
            "cannot update zrzur::voice::VoiceState while it is already being updated"
        ));
        assert!(!super::is_code_only(
            "cannot update hello world! while it is already being updated"
        ));
        assert!(!super::is_code_only(
            "index out of bounds: the len is 3 but the index is 5"
        ));
    }
}
