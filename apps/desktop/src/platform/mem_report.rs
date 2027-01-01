//! Where the process's memory is, for the memory work (27.0.1): with
//! `ZRZUR_MEM_REPORT=1` a line of numbers is appended every 20 s to
//! `mem-report.txt` in the app's own data folder (never a path given from
//! outside: security review). Numbers only (sizes and counts), nothing of the account.
//!
//! The process heaps are walked (`HeapWalk`): bytes in use by block size,
//! bytes free inside the heaps (kept by the allocator, not given back), and
//! the biggest blocks (a decoded picture is one block of width x height x 4).
//! The walk holds each heap's lock for its length, so this is never on
//! unless asked for.

#[cfg(windows)]
pub fn start() {
    if std::env::var_os("ZRZUR_MEM_REPORT").is_none_or(|v| v != "1") {
        return;
    }
    let path = crate::session::data_dir().join("mem-report.txt");
    let _ = std::thread::Builder::new()
        .name("zrzur-mem-report".into())
        .spawn(move || {
            let started = std::time::Instant::now();
            loop {
                std::thread::sleep(std::time::Duration::from_secs(20));
                let line = format!("t={}s {}\n", started.elapsed().as_secs(), imp::report());
                use std::io::Write as _;
                if let Ok(mut f) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&path)
                {
                    let _ = f.write_all(line.as_bytes());
                }
            }
        });
}

#[cfg(not(windows))]
pub fn start() {}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::Memory::{
        GetProcessHeaps, HeapLock, HeapUnlock, HeapWalk, PROCESS_HEAP_ENTRY,
    };

    const BUSY: u16 = 0x0004;
    const REGION: u16 = 0x0001;
    const UNCOMMITTED: u16 = 0x0002;
    /// Upper bounds of the block size classes
    const CLASSES: [(usize, &str); 7] = [
        (1 << 10, "<1K"),
        (16 << 10, "<16K"),
        (256 << 10, "<256K"),
        (1 << 20, "<1M"),
        (4 << 20, "<4M"),
        (16 << 20, "<16M"),
        (usize::MAX, "16M+"),
    ];

    pub fn report() -> String {
        let mut heaps: [HANDLE; 64] = [std::ptr::null_mut(); 64];
        let n = unsafe { GetProcessHeaps(heaps.len() as u32, heaps.as_mut_ptr()) } as usize;
        let mut bytes = [0usize; CLASSES.len()];
        let mut counts = [0usize; CLASSES.len()];
        let (mut free, mut overhead) = (0usize, 0usize);
        let mut big: Vec<usize> = Vec::new();
        for &heap in heaps.iter().take(n.min(heaps.len())) {
            if unsafe { HeapLock(heap) } == 0 {
                continue;
            }
            let mut e: PROCESS_HEAP_ENTRY = unsafe { std::mem::zeroed() };
            while unsafe { HeapWalk(heap, &mut e) } != 0 {
                let size = e.cbData as usize;
                overhead += e.cbOverhead as usize;
                if e.wFlags & BUSY != 0 {
                    let class = CLASSES
                        .iter()
                        .position(|(max, _)| size < *max)
                        .unwrap_or(CLASSES.len() - 1);
                    bytes[class] += size;
                    counts[class] += 1;
                    if size >= 1 << 20 {
                        big.push(size);
                    }
                } else if e.wFlags & (REGION | UNCOMMITTED) == 0 {
                    free += size;
                }
            }
            unsafe { HeapUnlock(heap) };
        }
        big.sort_unstable_by(|a, b| b.cmp(a));
        let mb = |v: usize| v as f64 / (1024. * 1024.);
        let used: usize = bytes.iter().sum();
        let mut out = format!(
            "heaps={n} used={:.1}MB free={:.1}MB overhead={:.1}MB images={:.1}MB/{} |",
            mb(used),
            mb(free),
            mb(overhead),
            mb(crate::image_cache::held_bytes()),
            crate::image_cache::held_count(),
        );
        out.push_str(&format!(
            " code-images={:.1}MB",
            mb(gpui::code_images_held_bytes())
        ));
        for (i, (_, name)) in CLASSES.iter().enumerate() {
            out.push_str(&format!(" {name}={:.1}MB/{}", mb(bytes[i]), counts[i]));
        }
        out.push_str(" | big:");
        // the same size many times over is one line
        let mut i = 0;
        let mut shown = 0;
        while i < big.len() && shown < 14 {
            let same = big[i..].iter().take_while(|s| **s == big[i]).count();
            out.push_str(&format!(" {}x{:.2}MB", same, mb(big[i])));
            i += same;
            shown += 1;
        }
        out
    }
}
