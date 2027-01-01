//! What the screen capturer of a share sees, without a call: takes one
//! frame of the first screen with WebRTC's own capturer (as `screen.rs`
//! does), and writes it as it came and after the share's conversion, to
//! compare with a plain screenshot taken at the same moment:
//!
//!   <out>/capture-raw.png      the capturer's bytes as they are (BGRA)
//!   <out>/capture-preview-vp9.png, -vp8.png  after the share's conversion
//!                              (I420 and back, what your own tile shows)
//!
//!   cargo run -p zrzur-voice --example capture_colours -- <out dir>

use std::sync::{Arc, Mutex};
use std::time::Duration;

use livekit::webrtc::desktop_capturer::{
    DesktopCaptureSourceType, DesktopCapturer, DesktopCapturerOptions,
};

fn main() -> anyhow::Result<()> {
    let out = std::path::PathBuf::from(std::env::args().nth(1).expect("out dir"));
    std::fs::create_dir_all(&out)?;
    let mut options = DesktopCapturerOptions::new(DesktopCaptureSourceType::Screen);
    options.set_include_cursor(false);
    let mut capturer = DesktopCapturer::new(options).expect("capturer");
    let source = capturer.get_source_list().into_iter().next();
    let got: Arc<Mutex<Option<(u32, u32, Vec<u8>)>>> = Arc::default();
    let g = got.clone();
    capturer.start_capture(source, move |r| {
        if let Ok(frame) = r {
            let (w, h, stride) = (frame.width() as u32, frame.height() as u32, frame.stride());
            let mut px = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h {
                let row = &frame.data()[(y * stride) as usize..][..(w * 4) as usize];
                px.extend_from_slice(row);
            }
            *g.lock().unwrap() = Some((w, h, px));
        }
    });
    for _ in 0..20 {
        capturer.capture_frame();
        if got.lock().unwrap().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let (w, h, bgra) = got.lock().unwrap().take().expect("no frame");
    println!("captured {w}x{h}, alpha of the first pixel {}", bgra[3]);
    let rgba =
        |b: &[u8]| -> Vec<u8> { b.chunks(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect() };
    image::RgbaImage::from_raw(w, h, rgba(&bgra))
        .unwrap()
        .save(out.join("capture-raw.png"))?;
    for (m, name) in [
        (zrzur_voice::Matrix::Bt709, "vp9"),
        (zrzur_voice::Matrix::Bt601, "vp8"),
    ] {
        let at = std::time::Instant::now();
        for _ in 0..20 {
            let _ = zrzur_voice::screen::bgra_to_i420(&bgra, w * 4, w, h, m);
        }
        println!(
            "{m:?}: {:.2} ms a frame to I420",
            at.elapsed().as_secs_f64() * 1000. / 20.
        );
        let mut i420 = zrzur_voice::screen::bgra_to_i420(&bgra, w * 4, w, h, m).expect("i420");
        let (pw, ph, back) = zrzur_voice::video::to_bgra(&mut i420, w, m);
        image::RgbaImage::from_raw(pw, ph, rgba(&back))
            .unwrap()
            .save(out.join(format!("capture-preview-{name}.png")))?;
    }
    println!("wrote {}", out.display());
    Ok(())
}
