//! Start-up timing: `[startup] <ms> <step>` lines in the log, measured from
//! the moment Windows created the process (so the time before `main` counts
//! too). Each step is written once. Cheap: a clock read and one log line.

use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

static START: OnceLock<(Instant, Duration)> = OnceLock::new();
static SEEN: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);

/// First thing in `main`.
pub fn begin() {
    let (_, before_main) = *START.get_or_init(|| (Instant::now(), since_process_created()));
    log::warn!("[startup] {:>6} ms process created -> main", before_main.as_millis());
}

/// Writes `step` with the time since the process was created (once).
pub fn mark(step: &'static str) {
    let Some((t0, before_main)) = START.get() else { return };
    if let Ok(mut seen) = SEEN.lock()
        && !seen.get_or_insert_with(HashSet::new).insert(step)
    {
        return;
    }
    log::warn!("[startup] {:>6} ms {step}", (t0.elapsed() + *before_main).as_millis());
}

#[cfg(windows)]
fn since_process_created() -> Duration {
    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct FileTime(u32, u32);
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn GetProcessTimes(p: *mut std::ffi::c_void, c: *mut FileTime, e: *mut FileTime, k: *mut FileTime, u: *mut FileTime) -> i32;
        fn GetSystemTimeAsFileTime(t: *mut FileTime);
    }
    let ticks = |f: FileTime| (f.1 as u64) << 32 | f.0 as u64;
    let (mut c, mut e, mut k, mut u, mut now) = (FileTime::default(), FileTime::default(), FileTime::default(), FileTime::default(), FileTime::default());
    unsafe {
        if GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u) == 0 {
            return Duration::ZERO;
        }
        GetSystemTimeAsFileTime(&mut now);
    }
    // FILETIME counts 100 ns
    Duration::from_nanos(ticks(now).saturating_sub(ticks(c)) * 100)
}

#[cfg(not(windows))]
fn since_process_created() -> Duration {
    Duration::ZERO
}

