//! Zrzur's own audio and video player engine (no UI, no GPUI): the web's
//! `<video>`/`<audio>` element under `MediaPlayer.tsx` and `VoiceMessage.tsx`.
//!
//! One thread per player, started at the first `play()` / `preload()`:
//! Media Foundation decodes (the graphics card when there is one) and
//! scales the picture to the size it is drawn at; the sound goes to the
//! speakers through cpal and is the clock the picture follows. Paused, the
//! thread sleeps on a condition variable and the speaker stream is stopped:
//! no CPU at all. Exactly one decoded frame is held at a time
//! ([`Engine::take_frame`] moves it out).
//!
//! The API is described for the UI lanes in `native-test/inv/media-api.md`.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Weak};

use parking_lot::{Condvar, Mutex};

#[cfg(target_os = "macos")]
mod avf;
mod drive;
mod fetch;
#[cfg(target_os = "linux")]
mod gst;
#[cfg(windows)]
mod mf;
pub mod output;
#[cfg(windows)]
mod player;
mod stream;
/// (lane media) Ogg/WebM Opus read here and decoded by libopus (voice notes)
pub mod opus;
// (lane verify) the test binary links libwebrtc (and its libopus) as the app does
#[cfg(all(test, feature = "libopus"))]
use webrtc_sys as _;
#[cfg(windows)]
mod pcm;
/// (secfix) which containers and codecs reach the decoders
pub mod sniff;
/// voice notes' waveform (`readVoice`), lane msgx; (lane xplat) on every
/// system, decoding only on Windows so far (see wave.rs)
pub mod wave;

pub use fetch::{extension, set_temp_cap, set_temp_dir, temp_dir};
/// Make the shared HTTP client ahead of the first poster (off the UI thread)
pub use stream::warm_up;

/// (lane xplat) Whether this system has a decoder behind [`Engine`]:
/// Media Foundation on Windows. Elsewhere (until GStreamer on Linux and
/// AVFoundation on macOS) every `play()` ends in [`State::Failed`]; the UI
/// then offers to open the file in the system's own player
/// (`cx.open_url(src)`) instead of "Try again".
pub const fn supported() -> bool {
    cfg!(any(windows, target_os = "linux", target_os = "macos"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Video,
    Audio,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum State {
    /// nothing fetched or decoded yet (the web's preload="none")
    Idle = 0,
    /// fetching or opening
    Loading = 1,
    Playing = 2,
    Paused = 3,
    Ended = 4,
    /// could not be fetched or played (the web's PlaybackFailure)
    Failed = 5,
}

impl State {
    fn from_u8(v: u8) -> State {
        match v {
            1 => State::Loading,
            2 => State::Playing,
            3 => State::Paused,
            4 => State::Ended,
            5 => State::Failed,
            _ => State::Idle,
        }
    }
}

/// One decoded picture, BGRA, rows packed (`width * 4` bytes each), opaque
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// What the UI asks for; the player thread takes it
pub(crate) struct Ctl {
    pub play: bool,
    pub load: bool,
    pub seek: Option<f64>,
    pub display: (u32, u32),
    pub display_changed: bool,
    pub visible: bool,
    pub visible_changed: bool,
    pub device: String,
    /// the speakers changed while open: playing sound moves there now
    pub device_changed: bool,
    pub quit: bool,
    /// load only for the first picture and the duration, then let go
    pub poster: bool,
    /// let go of the download (temp files over their cap, `make_room`)
    pub evict: bool,
}

pub(crate) struct Shared {
    pub src: String,
    pub kind: Kind,
    pub ctl: Mutex<Ctl>,
    pub cv: Condvar,
    state: AtomicU8,
    duration: AtomicU64,
    position: AtomicU64,
    buffered: AtomicU64,
    serial: AtomicU64,
    pub frame: Mutex<Option<Frame>>,
    pub natural: Mutex<Option<(u32, u32)>>,
    pub has_video: AtomicBool,
    pub queue: Arc<output::Queue>,
    /// let go of its decoders while paused (see player.rs)
    pub suspended: AtomicBool,
    /// its download's temp file, if any (eviction weighs it on disk)
    pub held: Mutex<Option<std::path::PathBuf>>,
    /// when it was last asked for something (ms since 1970), for eviction
    pub used: AtomicU64,
    /// how far its picture is from the middle of the view (px; f32 bits):
    /// posters waiting for a slot go nearest first
    pub priority: std::sync::atomic::AtomicU32,
    /// its poster's turn while it has one (a play gives it back at once)
    pub slot: Mutex<Option<Slot>>,
}

fn f(v: &AtomicU64) -> f64 {
    f64::from_bits(v.load(Ordering::Relaxed))
}

impl Shared {
    pub fn set_state(&self, s: State) {
        if self.state.swap(s as u8, Ordering::Relaxed) != s as u8 {
            self.bump();
        }
    }
    pub fn state(&self) -> State {
        State::from_u8(self.state.load(Ordering::Relaxed))
    }
    pub fn bump(&self) {
        self.serial.fetch_add(1, Ordering::Relaxed);
    }
    pub fn set_duration(&self, d: f64) {
        self.duration.store(d.to_bits(), Ordering::Relaxed);
    }
    pub fn set_position(&self, p: f64) {
        self.position.store(p.to_bits(), Ordering::Relaxed);
    }
    pub fn set_buffered(&self, b: f64) {
        self.buffered.store(b.to_bits(), Ordering::Relaxed);
    }
    pub fn duration(&self) -> f64 {
        f(&self.duration)
    }
    pub fn position(&self) -> f64 {
        f(&self.position)
    }
}

/// Owns the thread: the last [`Engine`] clone gone, it quits
struct Handle {
    shared: Arc<Shared>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.shared.ctl.lock().quit = true;
        self.shared.cv.notify_all();
        // not joined: a decode in progress ends by itself, and the UI
        // thread must never wait on it
    }
}

/// The one player playing now (the web's `voicePlayback.takeTurn`)
static CURRENT: Mutex<Option<Weak<Shared>>> = Mutex::new(None);

/// Posters open a few at a time (each is a download, a demuxer and a
/// decoder; a channel full of videos asked them all at once and each took
/// the longer), the one nearest the middle of the view first. A play never
/// waits. `ZRZUR_MEDIA_POSTER_SLOTS=n` changes the number (0: no limit).
struct Slots {
    running: usize,
    waiting: Vec<Weak<Shared>>,
}
static SLOTS: Mutex<Slots> = Mutex::new(Slots {
    running: 0,
    waiting: Vec::new(),
});
static SLOTS_CV: Condvar = Condvar::new();

fn poster_slots() -> usize {
    static N: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *N.get_or_init(|| {
        std::env::var("ZRZUR_MEDIA_POSTER_SLOTS")
            .ok()
            .and_then(|v| v.parse().ok())
            .map(|n: usize| if n == 0 { usize::MAX } else { n })
            .unwrap_or(3)
    })
}

/// A player's threads run a step above normal: a poster or a frame is
/// seen at once and waits on nothing but its own work, while a busy machine
/// (a build, a game) at normal priority otherwise stretched a 0.4 s poster
/// to 5-12 s (measured with every core busy). Browsers do the same for
/// their media threads. Windows only (Linux and macOS: the system's
/// players schedule their own threads).
pub(crate) fn raise_priority() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
        };
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
    }
}

/// A poster's turn; given back when dropped
pub(crate) struct Slot;

impl Drop for Slot {
    fn drop(&mut self) {
        SLOTS.lock().running -= 1;
        SLOTS_CV.notify_all();
    }
}

/// Wait for a poster's turn. `None` when it no longer needs one (a play,
/// a quit or a load came in meanwhile).
pub(crate) fn poster_slot(shared: &Arc<Shared>) -> Option<Slot> {
    let me = Arc::downgrade(shared);
    let mut g = SLOTS.lock();
    g.waiting.push(me.clone());
    // the posters of one frame's draw come within a few ms: let them all
    // queue before the first turn is given, so the nearest goes first
    SLOTS_CV.wait_for(&mut g, std::time::Duration::from_millis(10));
    loop {
        let leave = {
            let c = shared.ctl.lock();
            c.quit || c.play || !c.poster
        };
        g.waiting.retain(|w| w.strong_count() > 0);
        let first = g
            .waiting
            .iter()
            .filter_map(Weak::upgrade)
            .min_by(|a, b| {
                let p = |s: &Shared| f32::from_bits(s.priority.load(Ordering::Relaxed));
                p(a).total_cmp(&p(b))
            })
            .is_some_and(|s| Arc::ptr_eq(&s, shared));
        if leave || (first && g.running < poster_slots()) {
            g.waiting.retain(|w| !w.ptr_eq(&me));
            SLOTS_CV.notify_all();
            if leave {
                return None;
            }
            g.running += 1;
            return Some(Slot);
        }
        SLOTS_CV.wait_for(&mut g, std::time::Duration::from_millis(50));
    }
}

/// Every player of this process (for eviction)
static ALL: Mutex<Vec<Weak<Shared>>> = Mutex::new(Vec::new());

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Before a download of `need` bytes: when the temp folder would pass its
/// cap ([`set_temp_cap`]), files of ended runs go first, then the downloads
/// of this process's idle players (not playing or loading), longest unused
/// first. They fetch again when played. Returns the bytes asked back.
pub(crate) fn make_room(need: u64) -> u64 {
    let cap = fetch::cap();
    let mut total = fetch::dir_bytes();
    log::debug!(
        "media: temp folder {} MB + {} MB, cap {} MB",
        total >> 20,
        need >> 20,
        cap >> 20
    );
    if total + need <= cap {
        return 0;
    }
    fetch::sweep_ended();
    total = fetch::dir_bytes();
    let mut idle: Vec<Arc<Shared>> = ALL
        .lock()
        .iter()
        .filter_map(Weak::upgrade)
        .filter(|s| {
            s.held.lock().is_some() && !matches!(s.state(), State::Playing | State::Loading)
        })
        .collect();
    idle.sort_by_key(|s| s.used.load(Ordering::Relaxed));
    let mut freed = 0;
    for s in idle {
        if total + need <= cap + freed {
            break;
        }
        freed += s
            .held
            .lock()
            .as_ref()
            .and_then(|p| std::fs::metadata(p).ok())
            .map_or(0, |m| m.len());
        s.ctl.lock().evict = true;
        s.cv.notify_all();
    }
    if freed > 0 {
        log::debug!(
            "media: temp files over {} MB, {} MB asked back",
            cap >> 20,
            freed >> 20
        );
    }
    freed
}

/// A player. Cheap to clone; Send + Sync.
#[derive(Clone)]
pub struct Engine {
    h: Arc<Handle>,
}

impl Engine {
    /// Nothing is fetched or decoded until [`Engine::play`] or
    /// [`Engine::preload`]. `output_device`: the speakers' name as Voice &
    /// Video lists it (empty: the system's).
    pub fn new(src: impl Into<String>, kind: Kind, output_device: &str) -> Engine {
        let shared = Arc::new(Shared {
            src: src.into(),
            kind,
            ctl: Mutex::new(Ctl {
                play: false,
                load: false,
                seek: None,
                display: (854, 480),
                display_changed: false,
                visible: true,
                visible_changed: false,
                device: output_device.to_owned(),
                device_changed: false,
                quit: false,
                poster: false,
                evict: false,
            }),
            cv: Condvar::new(),
            state: AtomicU8::new(State::Idle as u8),
            duration: AtomicU64::new(0f64.to_bits()),
            position: AtomicU64::new(0f64.to_bits()),
            buffered: AtomicU64::new(0f64.to_bits()),
            serial: AtomicU64::new(1),
            frame: Mutex::new(None),
            natural: Mutex::new(None),
            has_video: AtomicBool::new(kind == Kind::Video),
            queue: output::Queue::new(1.0),
            suspended: AtomicBool::new(false),
            held: Mutex::new(None),
            used: AtomicU64::new(now_ms()),
            priority: std::sync::atomic::AtomicU32::new(f32::MAX.to_bits()),
            slot: Mutex::new(None),
        });
        {
            let mut all = ALL.lock();
            all.retain(|w| w.strong_count() > 0);
            all.push(Arc::downgrade(&shared));
        }
        Engine {
            h: Arc::new(Handle {
                shared,
                thread: Mutex::new(None),
            }),
        }
    }

    fn s(&self) -> &Shared {
        &self.h.shared
    }

    fn used(&self) {
        self.s().used.store(now_ms(), Ordering::Relaxed);
    }

    fn ensure_thread(&self) {
        let mut t = self.h.thread.lock();
        if t.is_none() {
            let shared = self.h.shared.clone();
            *t = std::thread::Builder::new()
                .name("media".into())
                .spawn(move || {
                    raise_priority();
                    #[cfg(windows)]
                    player::run(&shared);
                    #[cfg(target_os = "linux")]
                    gst::run(&shared);
                    #[cfg(target_os = "macos")]
                    avf::run(&shared);
                    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
                    shared.set_state(State::Failed);
                })
                .ok();
        }
    }

    fn change(&self, f: impl FnOnce(&mut Ctl)) {
        f(&mut self.s().ctl.lock());
        self.s().cv.notify_all();
    }

    /// Fetch and open now (duration, size, first picture), decode nothing more
    pub fn preload(&self) {
        self.used();
        if self.state() == State::Idle {
            self.s().set_state(State::Loading);
        }
        self.change(|c| {
            c.load = true;
            c.poster = false;
        });
        self.ensure_thread();
    }

    /// The web's `preload="metadata"`: the duration and the first picture
    /// (decoded at the display size, in software), then the player lets go
    /// of everything but that picture. A URL is fetched only as far as
    /// needed (its header and first samples). Nothing when already loaded.
    pub fn poster(&self) {
        self.used();
        if self.state() != State::Idle {
            return;
        }
        self.change(|c| {
            c.load = true;
            c.poster = true;
        });
        self.ensure_thread();
    }

    /// How far the picture is from the middle of the view (px): waiting
    /// posters open nearest first
    pub fn set_priority(&self, distance: f32) {
        self.s()
            .priority
            .store(distance.max(0.0).to_bits(), Ordering::Relaxed);
    }

    /// Play; after a failure it loads again (the web's "Try again"); at
    /// the end it starts over. Pauses any other player.
    pub fn play(&self) {
        self.used();
        {
            let mut cur = CURRENT.lock();
            if let Some(other) = cur.as_ref().and_then(Weak::upgrade)
                && !Arc::ptr_eq(&other, &self.h.shared)
            {
                other.ctl.lock().play = false;
                other.cv.notify_all();
            }
            *cur = Some(Arc::downgrade(&self.h.shared));
        }
        // a poster being made turns into the play: its turn goes to the next
        drop(self.s().slot.lock().take());
        match self.state() {
            State::Failed | State::Idle => self.s().set_state(State::Loading),
            State::Ended => self.change(|c| c.seek = Some(0.0)),
            _ => {}
        }
        self.change(|c| {
            c.load = true;
            c.play = true;
            c.poster = false;
        });
        self.ensure_thread();
    }

    pub fn pause(&self) {
        self.change(|c| c.play = false);
    }

    pub fn toggle(&self) {
        if self.s().ctl.lock().play && self.state() != State::Ended && self.state() != State::Failed
        {
            self.pause();
        } else {
            self.play();
        }
    }

    /// Whether play was asked (the web's `!media.paused`)
    pub fn wants_play(&self) -> bool {
        self.s().ctl.lock().play
    }

    /// Jump to `secs` (clamped to 0..duration); paused, the picture there
    /// is shown.
    pub fn seek(&self, secs: f64) {
        self.used();
        let d = self.duration();
        let t = if d > 0.0 {
            secs.clamp(0.0, d)
        } else {
            secs.max(0.0)
        };
        self.s().set_position(t);
        // a suspended player opens again to show the picture there
        let wake = self.s().suspended.load(Ordering::Relaxed);
        self.change(|c| {
            c.seek = Some(t);
            c.load |= wake;
        });
        self.s().bump();
    }

    pub fn set_volume(&self, v: f32) {
        self.s()
            .queue
            .volume
            .store(v.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
        self.s().bump();
    }

    pub fn set_muted(&self, m: bool) {
        self.s().queue.muted.store(m, Ordering::Relaxed);
        self.s().bump();
    }

    pub fn volume(&self) -> f32 {
        f32::from_bits(self.s().queue.volume.load(Ordering::Relaxed))
    }

    pub fn muted(&self) -> bool {
        self.s().queue.muted.load(Ordering::Relaxed)
    }

    /// Seconds; 0 while unknown
    pub fn duration(&self) -> f64 {
        self.s().duration()
    }

    /// Seconds
    pub fn position(&self) -> f64 {
        self.s().position()
    }

    /// 0..1 of the file fetched (a local file: 1 once opened)
    pub fn buffered(&self) -> f64 {
        f(&self.s().buffered)
    }

    pub fn state(&self) -> State {
        self.s().state()
    }

    /// Whether the file has a picture (known once opened; before that, the
    /// kind given)
    pub fn has_video(&self) -> bool {
        self.s().has_video.load(Ordering::Relaxed)
    }

    /// The picture's natural size, once opened
    pub fn video_size(&self) -> Option<(u32, u32)> {
        *self.s().natural.lock()
    }

    /// The size the picture is drawn at, in device pixels: frames come out
    /// at most this size (shape kept), never larger.
    pub fn set_display_size(&self, w: u32, h: u32) {
        let mut c = self.s().ctl.lock();
        // small jitters of layout do not re-open the pipeline
        let (ow, oh) = c.display;
        if (ow as i64 - w as i64).abs() < 8 && (oh as i64 - h as i64).abs() < 8 {
            return;
        }
        c.display = (w.max(2), h.max(2));
        c.display_changed = true;
        drop(c);
        self.s().cv.notify_all();
    }

    /// Off screen the picture is not decoded (the sound goes on, as in the
    /// web); back on screen it lines up with the sound again.
    pub fn set_visible(&self, on: bool) {
        let mut c = self.s().ctl.lock();
        if c.visible != on {
            c.visible = on;
            c.visible_changed = true;
            drop(c);
            self.s().cv.notify_all();
        }
    }

    /// The speakers (Voice & Video's name; empty: the system's default).
    /// A playing file moves there at once, at the same place.
    pub fn set_output_device(&self, name: &str) {
        let mut c = self.s().ctl.lock();
        if c.device != name {
            c.device = name.to_owned();
            c.device_changed = true;
            drop(c);
            self.s().cv.notify_all();
        }
    }

    /// Changes with every new frame and state change
    pub fn serial(&self) -> u64 {
        self.s().serial.load(Ordering::Relaxed)
    }

    /// The newest frame, moved out (one frame buffer exists at a time)
    pub fn take_frame(&self) -> Option<Frame> {
        self.s().frame.lock().take()
    }
}

/// The web's `mediaTime()`: "m:ss", "0:00" for anything not a time
pub fn media_time(value: f64) -> String {
    if !value.is_finite() || value < 0.0 {
        return "0:00".into();
    }
    let s = value.floor() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_time_as_the_web() {
        assert_eq!(media_time(0.0), "0:00");
        assert_eq!(media_time(5.9), "0:05");
        assert_eq!(media_time(65.0), "1:05");
        assert_eq!(media_time(3725.0), "62:05");
        assert_eq!(media_time(f64::NAN), "0:00");
        assert_eq!(media_time(-1.0), "0:00");
    }
}
