//! Is a part of the screen what a recording of the whole screen should see?
//! Takes frames of the first screen with the capturer of a screen share
//! (WebRTC's: DXGI desktop duplication or Windows.Graphics.Capture) and says
//! for every command how much of the given rectangle has one plain colour (a
//! test window of that colour stands behind Zrzur). Only the rectangle is
//! kept. Two levels off still counts as the same colour.
//!
//!   cargo run -p zrzur-voice --example capture_hidden -- <out dir>
//!   then on stdin: <name> <x> <y> <w> <h> <rrggbb>

use std::io::BufRead as _;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use livekit::webrtc::desktop_capturer::{
    DesktopCaptureSourceType, DesktopCapturer, DesktopCapturerOptions,
};

type Frame = Option<(u32, u32, Vec<u8>)>;

fn main() -> anyhow::Result<()> {
    let out = std::path::PathBuf::from(std::env::args().nth(1).expect("out dir"));
    std::fs::create_dir_all(&out)?;
    let mut options = DesktopCapturerOptions::new(DesktopCaptureSourceType::Screen);
    options.set_include_cursor(false);
    let mut capturer = DesktopCapturer::new(options).expect("capturer");
    let source = capturer.get_source_list().into_iter().next();
    let got: Arc<Mutex<Frame>> = Arc::default();
    let g = got.clone();
    capturer.start_capture(source, move |r| {
        if let Ok(frame) = r {
            let (w, h, stride) = (frame.width() as u32, frame.height() as u32, frame.stride());
            let mut px = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h {
                px.extend_from_slice(&frame.data()[(y * stride) as usize..][..(w * 4) as usize]);
            }
            *g.lock().unwrap() = Some((w, h, px));
        }
    });
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        let a: Vec<&str> = line.split_whitespace().collect();
        let [name, x, y, w, h, colour] = a[..] else {
            continue;
        };
        let (x, y, w, h): (u32, u32, u32, u32) = (x.parse()?, y.parse()?, w.parse()?, h.parse()?);
        let c = u32::from_str_radix(colour, 16)?;
        *got.lock().unwrap() = None;
        for _ in 0..20 {
            capturer.capture_frame();
            std::thread::sleep(Duration::from_millis(20));
        }
        let Some((fw, fh, px)) = got.lock().unwrap().take() else {
            println!("{name}: no frame");
            continue;
        };
        let part = image::RgbaImage::from_fn(
            w.min(fw.saturating_sub(x)),
            h.min(fh.saturating_sub(y)),
            |i, j| {
                let at = (((y + j) * fw + x + i) * 4) as usize;
                image::Rgba([px[at + 2], px[at + 1], px[at], 255])
            },
        );
        let same = part
            .pixels()
            .filter(|p| {
                [16, 8, 0]
                    .iter()
                    .zip(&p.0)
                    .all(|(by, v)| (c >> by & 0xff).abs_diff(*v as u32) <= 2)
            })
            .count();
        println!(
            "{name}: {:.2}% plain",
            same as f64 * 100. / (part.width() * part.height()).max(1) as f64
        );
        part.save(out.join(format!("{name}.png")))?;
    }
    Ok(())
}
