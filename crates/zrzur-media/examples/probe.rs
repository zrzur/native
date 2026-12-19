//! Play files headless and print what happens:
//!   cargo run -p zrzur-media --features probe --example probe -- <file-or-url>... [--secs N] [--size WxH]
//! Env: PROBE_WAVE=1 (waveform and length only), PROBE_DEVICES=1 (list the
//! speakers as Voice & Video names them), PROBE_DEVICE=<name> (play there),
//! PROBE_ALL=1 (every poster at once), PROBE_KEEP, PROBE_CAP_MB, PROBE_DEBUG
use std::time::{Duration, Instant};
use zrzur_media::{Engine, Kind, State};

fn main() {
    env_logger_lite();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(mb) = std::env::var("PROBE_CAP_MB")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
    {
        zrzur_media::set_temp_cap(mb << 20);
    }
    if std::env::var_os("PROBE_DEVICES").is_some() {
        use cpal::traits::{DeviceTrait, HostTrait};
        for d in cpal::default_host().output_devices().into_iter().flatten() {
            if let (Ok(desc), Ok(id)) = (d.description(), d.id()) {
                println!("speakers: {:?} (id {:?})", desc.name(), id.id());
            }
        }
        return;
    }
    if std::env::var_os("PROBE_WAVE").is_some() {
        for f in args.iter().filter(|a| !a.starts_with("--")) {
            let t0 = Instant::now();
            match zrzur_media::wave::read_voice(f, 40) {
                Ok((bars, secs)) => {
                    let line: String = bars
                        .iter()
                        .map(|b| [' ', '.', ':', '|', '#'][((b * 4.0).round() as usize).min(4)])
                        .collect();
                    println!(
                        "{}: {secs:.2} s, {} bars [{line}] in {:?}",
                        &f[f.len().saturating_sub(12)..],
                        bars.len(),
                        t0.elapsed()
                    );
                }
                Err(e) => println!("{f}: {e:#}"),
            }
        }
        return;
    }
    let device = std::env::var("PROBE_DEVICE").unwrap_or_default();
    if let Ok(to) = std::env::var("PROBE_SWITCH") {
        // play, move the sound to other speakers mid-way, keep playing
        let e = Engine::new(args[0].clone(), Kind::Audio, &device);
        e.set_volume(0.05);
        e.play();
        for step in 0..12 {
            std::thread::sleep(Duration::from_millis(250));
            if step == 5 {
                e.set_output_device(&to);
                println!("   speakers -> {to:?}");
            }
            println!("   {:?} pos {:.2}", e.state(), e.position());
        }
        return;
    }
    let keep = std::env::var_os("PROBE_KEEP").is_some();
    let mut kept = Vec::new();
    let mut secs = 3.0;
    let mut size = (640u32, 360u32);
    let mut files = Vec::new();
    let mut poster = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--poster" => poster = true,
            "--secs" => secs = it.next().unwrap().parse().unwrap(),
            "--size" => {
                let s = it.next().unwrap();
                let (w, h) = s.split_once('x').unwrap();
                size = (w.parse().unwrap(), h.parse().unwrap());
            }
            _ => files.push(a.clone()),
        }
    }
    if std::env::var_os("PROBE_ALL").is_some() {
        // a channel of videos drawn at once: every poster asked together,
        // the later ones nearer the middle of the view
        let t0 = Instant::now();
        let es: Vec<Engine> = files
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let e = Engine::new(f.clone(), Kind::Video, "");
                e.set_display_size(size.0, size.1);
                e.set_priority((files.len() - i) as f32 * 100.0);
                e.poster();
                e
            })
            .collect();
        let mut at: Vec<Option<Duration>> = vec![None; es.len()];
        while t0.elapsed() < Duration::from_secs(30) && at.iter().any(Option::is_none) {
            std::thread::sleep(Duration::from_millis(5));
            for (i, e) in es.iter().enumerate() {
                if at[i].is_none() && e.take_frame().is_some() {
                    at[i] = Some(t0.elapsed());
                }
            }
        }
        for (f, t) in files.iter().zip(&at) {
            println!(
                "{}: first picture after {:?}",
                &f[f.len().saturating_sub(12)..],
                t
            );
        }
        return;
    }
    for f in files {
        let e = Engine::new(f.clone(), Kind::Video, &device);
        e.set_display_size(size.0, size.1);
        e.set_volume(0.05);
        let t0 = Instant::now();
        if poster {
            // the chat's first draw: first picture and duration, then let go
            e.poster();
            let mut got = None;
            while t0.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_millis(5));
                if let Some(fr) = e.take_frame() {
                    let mean = fr.bgra.iter().map(|&b| b as u64).sum::<u64>()
                        / fr.bgra.len().max(1) as u64;
                    got = Some((fr.width, fr.height, t0.elapsed(), mean));
                }
                if got.is_some() && e.state() != State::Loading {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(1500));
            println!(
                "{f}: poster {:?}, state {:?}, dur {:.2}, buffered {:.3}",
                got,
                e.state(),
                e.duration(),
                e.buffered()
            );
            println!(
                "   temp folder: {} files",
                std::fs::read_dir(zrzur_media::temp_dir())
                    .map(|r| r.count())
                    .unwrap_or(0)
            );
            if keep {
                kept.push(e);
                continue;
            }
            drop(e);
            // the player thread lets go of its download (and temp file)
            std::thread::sleep(Duration::from_millis(400));
            continue;
        }
        e.play();
        let mut frames = 0;
        let mut first = None;
        let mut last_size = (0, 0);
        while t0.elapsed().as_secs_f64() < secs {
            std::thread::sleep(Duration::from_millis(5));
            if let Some(fr) = e.take_frame() {
                frames += 1;
                last_size = (fr.width, fr.height);
                if first.is_none() || frames % 30 == 0 {
                    let mean = fr.bgra.iter().map(|&b| b as u64).sum::<u64>()
                        / fr.bgra.len().max(1) as u64;
                    eprintln!("   frame {frames} mean {mean}");
                }
                first.get_or_insert(t0.elapsed());
            }
            if matches!(e.state(), State::Failed | State::Ended) {
                break;
            }
        }
        println!(
            "{f}: state {:?}, dur {:.2}, pos {:.2}, buffered {:.3}, video {:?} -> frames {frames} at {:?}, first after {:?}",
            e.state(),
            e.duration(),
            e.position(),
            e.buffered(),
            e.video_size(),
            last_size,
            first
        );
        // seek and pause check
        if e.state() == State::Playing {
            e.seek(e.duration() / 2.0);
            std::thread::sleep(Duration::from_millis(500));
            println!("   after seek to half: pos {:.2}", e.position());
            e.pause();
            std::thread::sleep(Duration::from_millis(300));
            let p = e.position();
            std::thread::sleep(Duration::from_millis(500));
            println!(
                "   paused: {:?} pos {:.2} -> {:.2}",
                e.state(),
                p,
                e.position()
            );
            if let Ok(h) = std::env::var("PROBE_HOLD") {
                std::thread::sleep(Duration::from_secs(h.parse().unwrap_or(10)));
                let before = e.position();
                e.play();
                let t = Instant::now();
                let mut n = 0;
                while t.elapsed() < Duration::from_secs(2) {
                    std::thread::sleep(Duration::from_millis(5));
                    if e.take_frame().is_some() {
                        n += 1;
                    }
                }
                println!(
                    "   resumed: {:?} pos {:.2} -> {:.2}, {n} frames in 2 s",
                    e.state(),
                    before,
                    e.position()
                );
            }
        }
        drop(e);
        std::thread::sleep(Duration::from_millis(400));
    }
}

static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

fn env_logger_lite() {
    struct L;
    impl log::Log for L {
        fn enabled(&self, m: &log::Metadata) -> bool {
            m.level()
                <= if std::env::var_os("PROBE_DEBUG").is_some() {
                    log::Level::Debug
                } else {
                    log::Level::Info
                }
        }
        fn log(&self, r: &log::Record) {
            if self.enabled(r.metadata()) {
                eprintln!(
                    "[{} {:?}] {}",
                    r.level(),
                    START.get_or_init(Instant::now).elapsed(),
                    r.args()
                );
            }
        }
        fn flush(&self) {}
    }
    let _ = log::set_logger(&L);
    START.get_or_init(Instant::now);
    log::set_max_level(log::LevelFilter::Debug);
}
