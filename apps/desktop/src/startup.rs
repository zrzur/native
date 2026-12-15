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
    log::warn!("[startup] {:>6} ms {:>6.1} MB {step}", (t0.elapsed() + *before_main).as_millis(), private_mb());
}

/// The process's private bytes (commit), to see which start-up step costs memory.
#[cfg(windows)]
pub fn private_mb() -> f64 {
    #[repr(C)]
    #[derive(Default)]
    struct Counters {
        cb: u32,
        page_faults: u32,
        peak_ws: usize,
        ws: usize,
        quota_peak_paged: usize,
        quota_paged: usize,
        quota_peak_nonpaged: usize,
        quota_nonpaged: usize,
        pagefile: usize,
        peak_pagefile: usize,
        private: usize,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn K32GetProcessMemoryInfo(p: *mut std::ffi::c_void, c: *mut Counters, cb: u32) -> i32;
    }
    let mut c = Counters { cb: std::mem::size_of::<Counters>() as u32, ..Default::default() };
    if unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) } == 0 {
        return 0.0;
    }
    c.private as f64 / (1024.0 * 1024.0)
}

#[cfg(not(windows))]
pub fn private_mb() -> f64 {
    0.0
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


/// Root renders (every window draw renders the root view): counted always,
/// logged every 10 s as `[perf] renders` when `ZRZUR_PERF_RENDERS` is set.
static RENDERS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn count_render() {
    RENDERS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

pub fn log_renders(cx: &mut gpui::App) {
    if std::env::var_os("ZRZUR_PERF_RENDERS").is_none() {
        return;
    }
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let mut last = 0;
        loop {
            cx.background_executor().timer(Duration::from_secs(10)).await;
            let now = RENDERS.load(std::sync::atomic::Ordering::Relaxed);
            log::warn!("[perf] {} main-window renders in 10 s", now - last);
            last = now;
        }
    })
    .detach();
}
