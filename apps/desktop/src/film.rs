//! Films: moving pictures that play once (a profile effect). A looping
//! picture goes through the picture cache, which decodes every frame before
//! it shows the first; for an effect of 70 frames that was a visible wait
//! after the profile had opened (Maher, 2027-01-02). A film shows its first
//! frame as soon as that one is decoded, decodes the others while it plays,
//! a few ahead, and lets each go once it was shown.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use gpui::{App, RenderImage, Window, http_client::AsyncBody};

/// Frames decoded ahead of the one on screen
const AHEAD: usize = 8;
/// The server's own limit for an effect is far below
const MAX_BYTES: u64 = 16 * 1024 * 1024;
/// A still picture, and the longest any film plays
const STILL: Duration = Duration::from_millis(4000);
const SHORTEST: Duration = Duration::from_millis(500);
const LONGEST: Duration = Duration::from_millis(60_000);

#[derive(Default)]
struct Queue {
    frames: VecDeque<(Arc<RenderImage>, Duration)>,
    /// every frame has been handed over (or the file failed)
    ended: bool,
    /// nobody watches any more: the decoder stops
    closed: bool,
}

#[derive(Default)]
struct Reel {
    queue: Mutex<Queue>,
    room: Condvar,
}

impl Reel {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Hands a frame over, waiting while enough are ready; false once closed
    fn push(&self, image: Arc<RenderImage>, delay: Duration) -> bool {
        let mut q = self.lock();
        while q.frames.len() >= AHEAD && !q.closed {
            q = self.room.wait(q).unwrap_or_else(|e| e.into_inner());
        }
        if q.closed {
            return false;
        }
        q.frames.push_back((image, delay));
        true
    }

    fn decode(&self, bytes: &[u8], fit: (u32, u32), mut first: impl FnMut()) {
        let mut told = false;
        let done = gpui::decode_frames_each(bytes, Some(fit), &mut |image, delay| {
            let go_on = self.push(image, delay);
            if !told {
                told = true;
                first();
            }
            go_on
        });
        if let Err(e) = done {
            log::debug!("film: {e:#}");
        }
        self.lock().ended = true;
    }
}

/// What to draw now
#[derive(Debug, PartialEq)]
enum Step {
    /// no frame yet
    Wait,
    /// the frame on screen stays
    Same,
    /// the next frame came on
    New,
    Over,
}

/// The place in a film: the frame on screen and when it makes way
struct Playing {
    url: String,
    reel: Arc<Reel>,
    started: Option<Instant>,
    frame: Option<Arc<RenderImage>>,
    until: Duration,
    only_one: bool,
}

impl Drop for Playing {
    fn drop(&mut self) {
        let mut q = self.reel.lock();
        q.closed = true;
        q.frames.clear();
        self.reel.room.notify_all();
    }
}

impl Playing {
    /// Moves on to the frame for `now`. A decoder that falls behind holds
    /// the film; no frame is skipped for it.
    fn step(&mut self, now: Instant) -> Step {
        let mut q = self.reel.lock();
        let mut step = Step::Same;
        loop {
            let elapsed = self
                .started
                .map_or(Duration::ZERO, |s| now.saturating_duration_since(s));
            if self.frame.is_some() && elapsed >= LONGEST {
                return Step::Over;
            }
            if self.frame.is_some() && elapsed < self.until {
                return step;
            }
            match q.frames.pop_front() {
                Some((image, delay)) => {
                    self.room_made();
                    if self.frame.is_none() {
                        self.started = Some(now);
                    } else {
                        self.only_one = false;
                    }
                    self.frame = Some(image);
                    self.until += delay;
                    step = Step::New;
                    // a film of one frame (or frames without a time) stands
                    if delay.is_zero() {
                        self.until = self.until.max(elapsed + Duration::from_millis(16));
                    }
                }
                None if q.ended => {
                    if self.frame.is_none() {
                        return Step::Over;
                    }
                    let least = if self.only_one { STILL } else { SHORTEST };
                    return if elapsed >= least { Step::Over } else { step };
                }
                None => {
                    // behind: the clock waits for the decoder
                    if let Some(s) = self.started.as_mut() {
                        *s += elapsed - self.until.min(elapsed);
                    }
                    return if self.frame.is_none() { Step::Wait } else { step };
                }
            }
        }
    }

    fn room_made(&self) {
        self.reel.room.notify_all();
    }
}

enum State {
    Idle,
    On(Playing),
    /// played out; nothing is held
    Done(String),
}

/// One play of one film, kept by whoever shows it
pub struct FilmPlay(RefCell<State>);

impl Default for FilmPlay {
    fn default() -> Self {
        Self(RefCell::new(State::Idle))
    }
}

impl FilmPlay {
    /// From the start again
    pub fn replay(&self) {
        *self.0.borrow_mut() = State::Idle;
    }

    /// The frame of `url` to draw now, if any; asks for the next draw while
    /// it plays. `fit`: device pixels the picture covers.
    pub fn frame(
        &self,
        url: &str,
        fit: (u32, u32),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Arc<RenderImage>> {
        let mut state = self.0.borrow_mut();
        let same = match &*state {
            State::Idle => false,
            State::On(p) => p.url == url,
            State::Done(u) => u == url,
        };
        if !same {
            *state = State::On(Playing {
                url: url.to_owned(),
                reel: open(url, fit, window, cx),
                started: None,
                frame: None,
                until: Duration::ZERO,
                only_one: true,
            });
        }
        let State::On(playing) = &mut *state else {
            return None;
        };
        let before = playing.frame.clone();
        let step = playing.step(Instant::now());
        if let Some(old) = before.filter(|_| matches!(step, Step::New | Step::Over)) {
            // shown: it leaves the graphics card as well
            cx.drop_image(old, Some(window));
        }
        match step {
            // the first frame asks for a draw itself
            Step::Wait => None,
            Step::Over => {
                *state = State::Done(url.to_owned());
                None
            }
            Step::Same | Step::New => {
                window.request_animation_frame();
                playing.frame.clone()
            }
        }
    }
}

/// Fetches the file (from the disk when it was seen or warmed before) and
/// decodes it on a thread of its own
fn open(url: &str, fit: (u32, u32), window: &mut Window, cx: &mut App) -> Arc<Reel> {
    let reel = Arc::new(Reel::default());
    let (tell, told) = futures::channel::oneshot::channel::<()>();
    window
        .spawn(cx, async move |cx| {
            if told.await.is_ok() {
                let _ = cx.update(|window, _| window.refresh());
            }
        })
        .detach();
    let client = cx.http_client();
    let (url, out) = (url.to_owned(), reel.clone());
    cx.background_executor()
        .spawn(async move {
            let bytes = match url.strip_prefix("file:") {
                Some(path) => std::fs::read(path).map_err(anyhow::Error::from),
                None => fetch(client, &url).await,
            };
            let bytes = match bytes {
                Ok(b) => b,
                Err(e) => {
                    log::debug!("film: {e:#}");
                    out.lock().ended = true;
                    return;
                }
            };
            let end = out.clone();
            let mut tell = Some(tell);
            let thread = std::thread::Builder::new()
                .name("film".into())
                .spawn(move || {
                    out.decode(&bytes, fit, || {
                        if let Some(t) = tell.take() {
                            let _ = t.send(());
                        }
                    })
                });
            if thread.is_err() {
                end.lock().ended = true;
            }
        })
        .detach();
    reel
}

async fn fetch(
    client: Arc<dyn gpui::http_client::HttpClient>,
    url: &str,
) -> anyhow::Result<Vec<u8>> {
    use futures::AsyncReadExt as _;
    let mut res = client.get(url, AsyncBody::empty(), true).await?;
    anyhow::ensure!(res.status().is_success(), "status {}", res.status());
    let mut bytes = Vec::new();
    res.body_mut().take(MAX_BYTES).read_to_end(&mut bytes).await?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gif(frames: u32, ms: u32) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut enc = image::codecs::gif::GifEncoder::new(&mut out);
            for i in 0..frames {
                let b = image::RgbaImage::from_pixel(8, 8, image::Rgba([(i * 8) as u8, 9, 9, 255]));
                enc.encode_frame(image::Frame::from_parts(
                    b,
                    0,
                    0,
                    image::Delay::from_numer_denom_ms(ms, 1),
                ))
                .unwrap();
            }
        }
        out
    }

    fn playing(reel: Arc<Reel>) -> Playing {
        Playing {
            url: "x".into(),
            reel,
            started: None,
            frame: None,
            until: Duration::ZERO,
            only_one: true,
        }
    }

    #[test]
    fn plays_once_in_its_own_time() {
        let reel = Arc::new(Reel::default());
        reel.decode(&gif(6, 100), (64, 64), || ());
        let mut p = playing(reel);
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);
        assert_eq!(p.step(at(0)), Step::New);
        assert_eq!(p.step(at(60)), Step::Same);
        assert_eq!(p.step(at(110)), Step::New);
        assert_eq!(p.step(at(590)), Step::New);
        assert_eq!(p.step(at(610)), Step::Over);
    }

    #[test]
    fn shows_the_first_frame_before_the_last_is_decoded() {
        let reel = Arc::new(Reel::default());
        let (out, bytes) = (reel.clone(), gif(30, 50));
        let thread = std::thread::spawn(move || out.decode(&bytes, (64, 64), || ()));
        while reel.lock().frames.len() < AHEAD {
            std::thread::yield_now();
        }
        // the decoder waits, it does not run ahead and fill the memory
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(reel.lock().frames.len(), AHEAD);
        assert!(!reel.lock().ended);
        let mut p = playing(reel);
        assert_eq!(p.step(Instant::now()), Step::New);
        // closing the profile ends the thread
        drop(p);
        thread.join().unwrap();
    }

    #[test]
    fn a_slow_decoder_holds_the_film() {
        let reel = Arc::new(Reel::default());
        let image = gpui::decode_image_bytes(&gif(1, 50), None).unwrap();
        let mut p = playing(reel.clone());
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);
        assert_eq!(p.step(at(0)), Step::Wait);
        reel.push(image.clone(), Duration::from_millis(50));
        assert_eq!(p.step(at(10)), Step::New);
        // 200 ms without a new frame: the old one stands
        assert_eq!(p.step(at(210)), Step::Same);
        reel.push(image.clone(), Duration::from_millis(50));
        assert_eq!(p.step(at(211)), Step::New);
        assert_eq!(p.step(at(240)), Step::Same);
    }

    #[test]
    fn a_broken_file_is_over_at_once() {
        let reel = Arc::new(Reel::default());
        reel.decode(b"not a picture", (64, 64), || ());
        assert_eq!(playing(reel).step(Instant::now()), Step::Over);
    }

    /// `ZRZUR_FILM=<file> cargo test … film_times -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn film_times() {
        let bytes = std::fs::read(std::env::var("ZRZUR_FILM").unwrap()).unwrap();
        let fit = Some((384, 704));
        let t = Instant::now();
        let all = gpui::decode_image_bytes(&bytes, fit).unwrap();
        println!("whole picture, {} frames: {:?}", all.frame_count(), t.elapsed());
        let (t, mut n) = (Instant::now(), 0);
        gpui::decode_frames_each(&bytes, fit, &mut |_, _| {
            n += 1;
            if n == 1 {
                println!("first frame: {:?}", t.elapsed());
            }
            true
        })
        .unwrap();
        println!("{n} frames one by one: {:?}", t.elapsed());
    }
}
