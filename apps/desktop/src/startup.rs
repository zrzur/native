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
    log::warn!(
        "[startup] {:>6} ms process created -> main",
        before_main.as_millis()
    );
}

/// Writes `step` with the time since the process was created (once).
pub fn mark(step: &'static str) {
    let Some((t0, before_main)) = START.get() else {
        return;
    };
    if let Ok(mut seen) = SEEN.lock()
        && !seen.get_or_insert_with(HashSet::new).insert(step)
    {
        return;
    }
    log::warn!(
        "[startup] {:>6} ms {:>6.1} MB {step}",
        (t0.elapsed() + *before_main).as_millis(),
        private_mb()
    );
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
    let mut c = Counters {
        cb: std::mem::size_of::<Counters>() as u32,
        ..Default::default()
    };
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
        fn GetProcessTimes(
            p: *mut std::ffi::c_void,
            c: *mut FileTime,
            e: *mut FileTime,
            k: *mut FileTime,
            u: *mut FileTime,
        ) -> i32;
        fn GetSystemTimeAsFileTime(t: *mut FileTime);
    }
    let ticks = |f: FileTime| (f.1 as u64) << 32 | f.0 as u64;
    let (mut c, mut e, mut k, mut u, mut now) = (
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
    );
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

/// Whether the render log is on (`ZRZUR_PERF_RENDERS`): the counters below
/// cost nothing when it is off.
fn perf_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("ZRZUR_PERF_RENDERS").is_some())
}

static COUNTS: Mutex<Option<std::collections::HashMap<&'static str, u64>>> = Mutex::new(None);

/// One more of `what` (a redraw request, a notify, an event), for the spike
/// log. Free when the render log is off.
pub fn count(what: &'static str) {
    if !perf_on() {
        return;
    }
    if let Ok(mut c) = COUNTS.lock() {
        *c.get_or_insert_with(Default::default)
            .entry(what)
            .or_default() += 1;
    }
}

/// Counts the notifies of `entity` as `what` (render log on only).
pub fn watch<T: 'static>(what: &'static str, entity: &gpui::Entity<T>, cx: &mut gpui::App) {
    if perf_on() {
        cx.observe(entity, move |_, _| count(what)).detach();
    }
}

/// `[perf] N main-window renders in 10 s`, and once per burst, when renders
/// stay over 10 a second for 3 s, what asked for them in those 3 s.
pub fn log_renders(cx: &mut gpui::App) {
    if !perf_on() {
        return;
    }
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let take = || COUNTS.lock().ok().and_then(|mut c| c.take()).unwrap_or_default();
        let (mut last, mut tick, mut ten) = (0u64, 0u32, 0u64);
        let mut window: std::collections::VecDeque<(u64, std::collections::HashMap<&'static str, u64>)> = Default::default();
        let (mut calm, mut logged) = (true, 0u32);
        loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let now = RENDERS.load(std::sync::atomic::Ordering::Relaxed);
            let n = now - last;
            last = now;
            window.push_back((n, take()));
            if window.len() > 3 {
                window.pop_front();
            }
            let busy = window.len() == 3 && window.iter().all(|(n, _)| *n > 10);
            if busy && calm && logged < 20 {
                calm = false;
                logged += 1;
                let mut why: std::collections::HashMap<&'static str, u64> = Default::default();
                for (_, c) in &window {
                    for (k, v) in c {
                        *why.entry(k).or_default() += v;
                    }
                }
                let mut why: Vec<_> = why.into_iter().collect();
                why.sort_by(|a, b| b.1.cmp(&a.1));
                let renders: Vec<u64> = window.iter().map(|(n, _)| *n).collect();
                let text: Vec<String> = why.iter().map(|(k, v)| format!("{k} {v}")).collect();
                log::warn!(
                    "[perf] render burst {:?}/s for 3 s; asked for in those 3 s: {} (renders not covered here: animation frames, hover, GPUI)",
                    renders,
                    if text.is_empty() { "nothing counted".to_owned() } else { text.join(", ") }
                );
            } else if window.iter().all(|(n, _)| *n <= 3) {
                calm = true;
            }
            ten += n;
            tick += 1;
            if tick == 10 {
                log::warn!("[perf] {ten} main-window renders in 10 s");
                (tick, ten) = (0, 0);
            }
        }
    })
    .detach();
}
