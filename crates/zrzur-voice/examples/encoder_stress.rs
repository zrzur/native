//! The graphics card's encoder opened, fed, resized and closed again and
//! again, as a shared window that changes its size does it. A driver that
//! still works on a picture while its encoder goes away shows here.
//!
//!   cargo run -p zrzur-voice --example encoder_stress -- <rounds>

#[cfg(windows)]
fn main() {
    use zrzur_voice::gpu_encode::Encoder;
    let rounds: usize = std::env::args().nth(1).and_then(|n| n.parse().ok()).unwrap_or(60);
    let sizes = [(1000u32, 800u32), (2560, 1440), (1920, 1080), (3840, 2160)];
    std::thread::spawn(move || {
        let (mut pictures, mut failed) = (0, 0);
        for round in 0..rounds {
            let (w, h) = sizes[round % sizes.len()];
            let mut encoder = match Encoder::new(w, h, 60, 8_000_000) {
                Ok(e) => e,
                Err(why) => {
                    println!("round {round}: {why}");
                    failed += 1;
                    continue;
                }
            };
            let picture: Vec<u8> = (0..(w * h * 3 / 2) as usize).map(|i| (i * 31 % 251) as u8).collect();
            // an odd number, so some are always on their way when it closes
            for i in 0..(3 + round % 5) {
                match encoder.encode(&picture, i as i64 * 16_666) {
                    Ok(p) => pictures += p.len(),
                    Err(why) => {
                        println!("round {round}: {why}");
                        failed += 1;
                    }
                }
            }
        }
        println!("{rounds} encoders, {pictures} pictures, {failed} failed");
        assert_eq!(failed, 0);
    })
    .join()
    .unwrap();
}

#[cfg(not(windows))]
fn main() {}
