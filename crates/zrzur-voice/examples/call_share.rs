//! A screen share in a real call, measured: one person shares moving pictures
//! through `screen::start` (the app's own way out), two others watch, one of
//! them comes late. Every picture carries the time it was made, so a viewer
//! knows how late it is. Half way the shared window changes its size.
//!
//!   cargo run -p zrzur-voice --example call_share -- <ws url> <file with 3 tokens> <games|text> <plain|encrypted> <width>x<height>x<fps> <seconds>
//!
//! Prints one line for each viewer and ends with 1 when one of them got no
//! picture, wrong colours, or not the new size.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use livekit::prelude::*;
use livekit::webrtc::video_frame::{I420Buffer, VideoBuffer};
use livekit::webrtc::video_stream::native::NativeVideoStream;
use zrzur_voice::colour::Matrix;
use zrzur_voice::e2ee::{CallKeys, FirstKey};
use zrzur_voice::screen::{self, Content, Got, Limit, What};

/// Cells of the strip along the top: 24 bits of time, black, white, red, green, blue
const CELLS: usize = 29;
const PATCHES: [[u8; 4]; 5] = [
    [0, 0, 0, 255],
    [255, 255, 255, 255],
    [0, 0, 255, 255],
    [0, 255, 0, 255],
    [255, 0, 0, 255],
];

/// Pictures like a game's: everything moves, with hard edges
struct Painter {
    w: usize,
    h: usize,
    long: Vec<u8>,
    out: Vec<u8>,
    n: usize,
}

impl Painter {
    fn new(w: usize, h: usize) -> Self {
        let mut long = vec![0u8; w * h * 2 * 4];
        for y in 0..h * 2 {
            for x in 0..w {
                // the lower half repeats the upper one: scrolling never jumps
                let (bx, by) = (x / 24, (y % h) / 24);
                let k = (bx * 7919 + by * 104_729) % 251;
                let p = (y * w + x) * 4;
                long[p..p + 4].copy_from_slice(&[
                    k as u8,
                    (k * 3 % 256) as u8,
                    (k * 7 % 256) as u8,
                    255,
                ]);
            }
        }
        Painter {
            w,
            h,
            long,
            out: vec![0; w * h * 4],
            n: 0,
        }
    }

    fn paint(&mut self, ms: u32) -> &[u8] {
        self.n += 1;
        let row = self.w * 4;
        let from = (self.n * 4 % self.h) * row;
        self.out
            .copy_from_slice(&self.long[from..from + self.h * row]);
        let mut strip = vec![0u8; row];
        for x in 0..self.w {
            let cell = (x * CELLS / self.w).min(CELLS - 1);
            let c = if cell < 24 {
                PATCHES[(ms >> cell & 1) as usize]
            } else {
                PATCHES[cell - 24]
            };
            strip[x * 4..x * 4 + 4].copy_from_slice(&c);
        }
        for y in 0..self.h / 16 {
            self.out[y * row..(y + 1) * row].copy_from_slice(&strip);
        }
        &self.out
    }
}

/// Y, U, V in the middle of a cell
fn cell(b: &I420Buffer, i: usize) -> [i32; 3] {
    let x = (2 * i + 1) * b.width() as usize / (2 * CELLS);
    let y = b.height() as usize / 32;
    let (sy, su, sv) = b.strides();
    let (dy, du, dv) = b.data();
    [
        dy[y * sy as usize + x] as i32,
        du[y / 2 * su as usize + x / 2] as i32,
        dv[y / 2 * sv as usize + x / 2] as i32,
    ]
}

fn time_of(b: &I420Buffer) -> u32 {
    (0..24).fold(0, |t, i| t | ((cell(b, i)[0] > 126) as u32) << i)
}

/// Limited range Y, U, V of red, green and blue
fn expected(m: Matrix) -> [[i32; 3]; 3] {
    match m {
        Matrix::Bt709 => [[63, 102, 240], [173, 42, 26], [32, 240, 118]],
        Matrix::Bt601 => [[82, 90, 240], [145, 54, 34], [41, 240, 110]],
    }
}

fn keys(on: bool) -> Option<Arc<CallKeys>> {
    on.then(|| {
        CallKeys::new(FirstKey {
            key: (0..32).collect(),
            epoch: 3,
        })
    })
}

async fn join(
    url: &str,
    token: &str,
    keys: &Option<Arc<CallKeys>>,
) -> anyhow::Result<(Room, tokio::sync::mpsc::UnboundedReceiver<RoomEvent>)> {
    // as `call.rs` joins
    let mut options = RoomOptions::default();
    options.adaptive_stream = false;
    options.dynacast = true;
    options.single_peer_connection = false;
    if let Some(k) = keys {
        #[allow(deprecated)]
        {
            options.e2ee = Some(k.options());
        }
    }
    let (room, events) = Room::connect(url, token, options).await?;
    if keys.is_some() {
        room.e2ee_manager().set_enabled(true);
    }
    Ok((room, events))
}

struct Seen {
    first_ms: u128,
    fps: f64,
    slowest_second: u32,
    middle_ms: u32,
    worst_ms: u32,
    back: u32,
    sizes: BTreeSet<(u32, u32)>,
    codec: String,
    colours: bool,
    off: i32,
}

async fn watch(
    url: String,
    token: String,
    encrypted: bool,
    start: Instant,
    until: Instant,
) -> anyhow::Result<Seen> {
    let keys = keys(encrypted);
    let joined = Instant::now();
    let (room, mut events) = join(&url, &token, &keys).await?;
    let (track, codec) = loop {
        match tokio::time::timeout_at(until.into(), events.recv()).await? {
            Some(RoomEvent::TrackSubscribed {
                track: RemoteTrack::Video(t),
                publication,
                ..
            }) => break (t, publication.mime_type()),
            Some(_) => {}
            None => anyhow::bail!("the call ended"),
        }
    };
    tokio::spawn(async move { while events.recv().await.is_some() {} });
    let mut stream = NativeVideoStream::new(track.rtc_track());
    let matrix = Matrix::of_codec(&codec);
    let (mut first, mut late, mut seconds, mut sizes) =
        (None, Vec::new(), Vec::new(), BTreeSet::new());
    let (mut last, mut back, mut off) = (0u32, 0u32, 0i32);
    while let Ok(Some(frame)) = tokio::time::timeout_at(until.into(), stream.next()).await {
        let b = frame.buffer.to_i420();
        let t = time_of(&b);
        let now = start.elapsed().as_millis() as u32;
        let f = *first.get_or_insert(Instant::now());
        // the first moments are the connection getting up to speed
        let at = f.elapsed().as_secs() as usize;
        if at >= 3 {
            late.push(now.saturating_sub(t));
            for (i, want) in expected(matrix).iter().enumerate() {
                let is = cell(&b, 26 + i);
                off = off.max(
                    is.iter()
                        .zip(want)
                        .map(|(a, b)| (a - b).abs())
                        .max()
                        .unwrap_or(0),
                );
            }
        }
        // the same picture again keeps the rate up when nothing moved
        back += (t < last) as u32;
        last = t;
        if seconds.len() <= at {
            seconds.resize(at + 1, 0u32);
        }
        seconds[at] += 1;
        sizes.insert((b.width(), b.height()));
    }
    let first = first.ok_or_else(|| anyhow::anyhow!("no picture came"))?;
    room.close().await?;
    late.sort_unstable();
    // the last second is cut off
    seconds.pop();
    let steady = seconds.get(3..).unwrap_or_default();
    Ok(Seen {
        first_ms: (first - joined).as_millis(),
        fps: steady.iter().sum::<u32>() as f64 / steady.len().max(1) as f64,
        slowest_second: steady.iter().copied().min().unwrap_or(0),
        middle_ms: late.get(late.len() / 2).copied().unwrap_or(0),
        worst_ms: late.last().copied().unwrap_or(0),
        back,
        sizes,
        codec,
        colours: off <= 14,
        off,
    })
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let a: Vec<String> = std::env::args().collect();
    let tokens: Vec<String> = std::fs::read_to_string(&a[2])?
        .lines()
        .map(str::to_owned)
        .collect();
    let content = if a[3] == "text" {
        Content::Detail
    } else {
        Content::Motion
    };
    let encrypted = a[4] == "encrypted";
    let size: Vec<u32> = a[5]
        .split('x')
        .map(|n| n.parse().expect("1920x1080x60"))
        .collect();
    let limit = Limit {
        width: size[0],
        height: size[1],
        fps: size[2],
    };
    let seconds: u64 = a[6].parse()?;

    let sender_keys = keys(encrypted);
    let (room, mut events) = join(&a[1], &tokens[0], &sender_keys).await?;
    let start = Instant::now();
    let until = start + Duration::from_secs(seconds);
    tokio::spawn(async move { while events.recv().await.is_some() {} });
    let early = tokio::spawn(watch(
        a[1].clone(),
        tokens[1].clone(),
        encrypted,
        start,
        until,
    ));
    let late = {
        let (url, token) = (a[1].clone(), tokens[2].clone());
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(4)).await;
            watch(url, token, encrypted, start, until).await
        })
    };

    let (mut big, mut small) = (
        Painter::new(limit.width as usize, limit.height as usize),
        Painter::new(1000, 800),
    );
    let half = Duration::from_secs(seconds / 2);
    let pictures: screen::Pictures = Box::new(move |give| {
        let p = if start.elapsed() < half {
            &mut big
        } else {
            &mut small
        };
        let (w, h) = (p.w as u32, p.h as u32);
        give(p.paint(start.elapsed().as_millis() as u32), w * 4, w, h);
        Got::New
    });
    let share = screen::start(&room, What::Activity(pictures), limit, content, None).await?;
    if let Some(k) = &sender_keys {
        k.send_with_current(&room);
    }
    println!("sharing {} for {}, {}", limit.name(), a[3], a[4]);
    let mut good = true;
    for (name, seen) in [("from the start", early.await?), ("came late", late.await?)] {
        match seen {
            Ok(s) => {
                let both = s.sizes.iter().any(|z| *z == (1000, 800)) && s.sizes.len() > 1;
                good &= s.colours && both;
                println!(
                    "{name}: {} · first picture {} ms · {:.1} fps, slowest second {} · {} ms late, at worst {} · {} back in time · colours {} ({}) · sizes {:?}",
                    s.codec,
                    s.first_ms,
                    s.fps,
                    s.slowest_second,
                    s.middle_ms,
                    s.worst_ms,
                    s.back,
                    if s.colours { "right" } else { "WRONG" },
                    s.off,
                    s.sizes
                );
            }
            Err(e) => {
                good = false;
                println!("{name}: {e:#}");
            }
        }
    }
    share.end(&room).await;
    room.close().await?;
    std::process::exit(!good as i32)
}
