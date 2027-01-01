//! The graphics card's encoder opened, fed, resized and closed again and
//! again, as a shared window that changes its size does it. A driver that
//! still works on a picture while its encoder goes away shows here.
//!
//!   cargo run -p zrzur-voice --example encoder_stress -- <rounds>

/// Says in which program part a crash happened, and on whose thread
#[cfg(windows)]
mod crash {
    use std::ffi::c_void;

    #[repr(C)]
    struct Record {
        code: u32,
        flags: u32,
        next: *const Record,
        address: *const c_void,
    }
    #[repr(C)]
    struct Pointers {
        record: *const Record,
        context: *const c_void,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AddVectoredExceptionHandler(
            first: u32,
            handler: unsafe extern "system" fn(*const Pointers) -> i32,
        ) -> *mut c_void;
        fn GetModuleHandleExW(flags: u32, address: *const c_void, module: *mut *mut c_void) -> i32;
        fn GetModuleFileNameW(module: *mut c_void, name: *mut u16, size: u32) -> u32;
        fn GetCurrentThreadId() -> u32;
        fn RtlCaptureStackBackTrace(
            skip: u32,
            count: u32,
            out: *mut *const c_void,
            hash: *mut u32,
        ) -> u16;
    }

    /// The program part an address belongs to, and how far into it
    unsafe fn place(address: *const c_void) -> String {
        let mut module = std::ptr::null_mut();
        let mut name = [0u16; 260];
        // SAFETY: by address, without holding on to it; the name has its size
        unsafe {
            if GetModuleHandleExW(4 | 2, address, &mut module) == 0 {
                return format!("{address:?} in no loaded part");
            }
            let len = GetModuleFileNameW(module, name.as_mut_ptr(), 260) as usize;
            let name = String::from_utf16_lossy(&name[..len]);
            format!(
                "{}+{:#x}",
                name.rsplit('\\').next().unwrap_or(&name),
                address as usize - module as usize
            )
        }
    }

    unsafe extern "system" fn seen(pointers: *const Pointers) -> i32 {
        // SAFETY: Windows hands over valid pointers for the length of the call
        unsafe {
            let record = &*(*pointers).record;
            if record.code == 0xC000_0005 {
                eprintln!(
                    "CRASH in {}, thread {}",
                    place(record.address),
                    GetCurrentThreadId()
                );
                let mut stack = [std::ptr::null(); 40];
                let count =
                    RtlCaptureStackBackTrace(0, 40, stack.as_mut_ptr(), std::ptr::null_mut());
                for address in &stack[..count as usize] {
                    eprintln!("    {}", place(*address));
                }
            }
        }
        0
    }

    pub fn watch() {
        // SAFETY: the handler lives as long as the program
        unsafe {
            AddVectoredExceptionHandler(1, seen);
            eprintln!("main thread {}", GetCurrentThreadId());
        }
    }
}

#[cfg(windows)]
fn main() {
    use zrzur_voice::gpu_encode::Encoder;
    crash::watch();
    let rounds: usize = std::env::args()
        .nth(1)
        .and_then(|n| n.parse().ok())
        .unwrap_or(60);
    let sizes = [(1000u32, 800u32), (2560, 1440), (1920, 1080), (3840, 2160)];
    std::thread::spawn(move || {
        let (mut pictures, mut failed) = (0, 0);
        let mut slowest = std::time::Duration::ZERO;
        let filled = sizes.map(|(w, h)| {
            let row: Vec<u8> = (0..w).map(|i| (i * 31 % 251) as u8).collect();
            row.repeat((h * 3 / 2) as usize)
        });
        for round in 0..rounds {
            let (w, h) = sizes[round % sizes.len()];
            let picture = &filled[round % sizes.len()];
            let since = std::time::Instant::now();
            eprint!("{round} ");
            let mut encoder = match Encoder::new(w, h, 60, 8_000_000) {
                Ok(e) => e,
                Err(why) => {
                    println!("round {round}: {why}");
                    failed += 1;
                    continue;
                }
            };
            // an odd number, so some are always on their way when it closes
            for i in 0..(3 + round % 5) {
                match encoder.encode(picture, i as i64 * 16_666) {
                    Ok(p) => pictures += p.len(),
                    Err(why) => {
                        println!("round {round}: {why}");
                        failed += 1;
                    }
                }
            }
            let fed = since.elapsed();
            drop(encoder);
            let all = since.elapsed();
            slowest = slowest.max(all);
            if all > std::time::Duration::from_secs(2) {
                println!(
                    "round {round} ({w}x{h}): {fed:?} to feed, {:?} to close",
                    all - fed
                );
            }
        }
        println!(
            "{rounds} encoders, {pictures} pictures, {failed} failed, the slowest round {slowest:?}"
        );
        assert_eq!(failed, 0);
    })
    .join()
    .unwrap();
}

#[cfg(not(windows))]
fn main() {}
