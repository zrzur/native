//! The app's own audio and video player, GPUI side (lane "media").
//!
//! The engine is `crates/zrzur-media` (Media Foundation, hardware decoding,
//! frames at display size, sound through cpal; API in
//! `native-test/inv/media-api.md`). Here:
//!
//! - [`engine`]: one engine per file URL, shared by every view of it (the
//!   chat row, the fullscreen window), created without a context.
//! - [`surface`]: the picture of a file as an element. It turns the
//!   engine's newest frame into one GPUI image (the previous one leaves the
//!   GPU atlas at once), tells the engine the size it is drawn at (frames
//!   are decoded at that size, never larger) and whether it is on screen.
//! - a frame pump that redraws only while something plays, and only when a
//!   new frame or a new second arrived; paused, nothing runs.
//! - `impl Playback for Engine`: the swap point of the message players
//!   (`ui/messages/media.rs`, lane msgx).
//! - [`player`]: a minimal player element with the web's controls, for
//!   `media-test <url-or-path>`.

pub mod player;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _,
    Pixels, RenderImage, Styled as _, StyledImage as _, Window, canvas, div, img,
};
use parking_lot::Mutex;
pub use zrzur_media::{Engine, Kind, State, media_time};

/// Every engine by its source (an engine without a thread costs a few
/// hundred bytes; its thread starts at the first play)
static ENGINES: Mutex<Option<HashMap<String, Engine>>> = Mutex::new(None);
/// The speakers chosen in Voice & Video, for engines made without a context
static OUTPUT: Mutex<String> = Mutex::new(String::new());

/// The engine of `src` (a URL or a local path); made on first use.
pub fn engine(src: &str, kind: Kind) -> Engine {
    let mut g = ENGINES.lock();
    let map = g.get_or_insert_with(HashMap::new);
    map.entry(src.to_owned())
        .or_insert_with(|| Engine::new(src, kind, &OUTPUT.lock()))
        .clone()
}

/// The engine of `src` if one was made
pub fn peek(src: &str) -> Option<Engine> {
    ENGINES.lock().as_ref().and_then(|m| m.get(src).cloned())
}

/// Forget an engine (its thread stops and its temp file goes once no view
/// holds it any more)
pub fn forget(src: &str) {
    if let Some(m) = ENGINES.lock().as_mut() {
        m.remove(src);
    }
}

fn sync_output(cx: &App) {
    if let Some(v) = crate::voice::get(cx) {
        let name = v.read(cx).settings().output.clone();
        let mut o = OUTPUT.lock();
        if *o != name {
            *o = name;
        }
    }
}

/// The pictures on the GPU, by source, and when each was last drawn
#[derive(Default)]
struct Surfaces {
    images: HashMap<String, Picture>,
    /// the serial each engine had at the pump's last look
    looked: HashMap<String, u64>,
    pumping: bool,
    /// a source shown in its fullscreen window: the inline view of it
    /// reports no size
    fullscreen: Option<String>,
}

struct Picture {
    serial: u64,
    image: Option<Arc<RenderImage>>,
    seen: Arc<Mutex<Seen>>,
}

/// When a surface was last drawn, and by which view (only that view is
/// redrawn for a new frame, not every window)
struct Seen {
    at: Instant,
    view: Option<gpui::EntityId>,
}

impl gpui::Global for Surfaces {}

fn surfaces(cx: &mut App) -> &mut Surfaces {
    if !cx.has_global::<Surfaces>() {
        cx.set_global(Surfaces::default());
    }
    cx.global_mut::<Surfaces>()
}

/// Take the engine's newest frame into a GPU image if there is one
fn refresh_image(
    src: &str,
    e: &Engine,
    window: &mut Window,
    cx: &mut App,
) -> (Option<Arc<RenderImage>>, Arc<Mutex<Seen>>) {
    let serial = e.serial();
    let s = surfaces(cx);
    let pic = s.images.entry(src.to_owned()).or_insert_with(|| Picture {
        serial: 0,
        image: None,
        seen: Arc::new(Mutex::new(Seen {
            at: Instant::now(),
            view: None,
        })),
    });
    let mut old = None;
    if pic.serial != serial {
        pic.serial = serial;
        if let Some(f) = e.take_frame()
            && let Some(buf) = image::RgbaImage::from_raw(f.width, f.height, f.bgra)
        {
            // GPUI images hold BGRA: the engine's bytes go in as they are
            old = pic
                .image
                .replace(Arc::new(RenderImage::new(vec![image::Frame::new(buf)])));
        }
    }
    let out = (pic.image.clone(), pic.seen.clone());
    if let Some(old) = old {
        cx.drop_image(old, Some(window));
    }
    out
}

/// The picture of `src` filling its parent, the shape kept (`object-fit:
/// contain`); nothing while there is no frame yet.
pub fn surface(src: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    // drawn before any play: the engine is made here and shows the poster
    // (first picture, duration) once its size is known
    let e = peek(src).unwrap_or_else(|| engine(src, Kind::Video));
    let (image, seen) = refresh_image(src, &e, window, cx);
    ensure_pump(cx);
    let report = cx
        .try_global::<Surfaces>()
        .and_then(|s| s.fullscreen.as_deref())
        != Some(src)
        || window.is_fullscreen();
    let e2 = e.clone();
    div()
        .relative()
        .size_full()
        .children(image.map(|i| {
            img(i)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Contain)
        }))
        .child(
            canvas(
                move |bounds: Bounds<Pixels>, window, _| {
                    let visible = window.content_mask().bounds.intersects(&bounds);
                    *seen.lock() = Seen {
                        at: Instant::now(),
                        view: Some(window.current_view()),
                    };
                    if report {
                        let s = window.scale_factor();
                        let w = (f32::from(bounds.size.width) * s).round() as u32;
                        let h = (f32::from(bounds.size.height) * s).round() as u32;
                        if w > 1 && h > 1 {
                            e2.set_display_size(w, h);
                            // the web's preload="metadata": first picture and
                            // duration, then the engine lets go (Idle only)
                            if visible && e2.state() == State::Idle {
                                e2.poster();
                            }
                        }
                        e2.set_visible(visible);
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
        .into_any_element()
}

/// Redraw while something plays: at each new frame for a video, every
/// quarter second for the time of a sound. Stops when nothing plays.
fn ensure_pump(cx: &mut App) {
    if surfaces(cx).pumping {
        return;
    }
    surfaces(cx).pumping = true;
    cx.spawn(async move |cx| {
        let mut last_tick = Instant::now();
        let mut quiet = 0u32;
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(15))
                .await;
            let more = cx.update(|cx| {
                let engines: Vec<(String, Engine)> = ENGINES
                    .lock()
                    .as_ref()
                    .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                    .unwrap_or_default();
                let s = surfaces(cx);
                let mut redraw = false;
                let mut busy = false;
                let mut views = Vec::new();
                for (src, e) in &engines {
                    let st = e.state();
                    if matches!(st, State::Playing | State::Loading) {
                        busy = true;
                    }
                    // a new frame or state: draw once (whether or not a
                    // view of it is still on screen to take it)
                    let serial = e.serial();
                    let pic = s.images.get(src);
                    if s.looked.get(src) != Some(&serial) {
                        // a video drawn by a view: that view again (a
                        // window refresh alone skips cached views, so a
                        // poster or a paused seek would not show)
                        match pic.and_then(|p| p.seen.lock().view) {
                            Some(v) => views.push(v),
                            None => redraw = true,
                        }
                    }
                    // scrolled out of the list (not drawn any more): stop
                    // decoding its picture
                    if st == State::Playing
                        && let Some(p) = pic
                        && p.seen.lock().at.elapsed() > Duration::from_millis(500)
                    {
                        e.set_visible(false);
                    }
                }
                // the time moves: 4 times a second, the views that draw a
                // playing file (a sound has no surface: every window)
                if busy && last_tick.elapsed() >= Duration::from_millis(250) {
                    last_tick = Instant::now();
                    for (src, e) in &engines {
                        if matches!(e.state(), State::Playing | State::Loading) {
                            match s.images.get(src).and_then(|p| p.seen.lock().view) {
                                Some(v) => views.push(v),
                                None => redraw = true,
                            }
                        }
                    }
                }
                for (src, e) in &engines {
                    s.looked.insert(src.clone(), e.serial());
                }
                if redraw {
                    cx.refresh_windows();
                }
                for v in &views {
                    cx.notify(*v);
                }
                quiet = if busy || redraw || !views.is_empty() {
                    0
                } else {
                    quiet + 1
                };
                // a state change (seek while paused) can still bring a frame
                // shortly after: keep watching ~1 s
                let go = quiet < 66;
                if !go {
                    surfaces(cx).pumping = false;
                }
                go
            });
            if !more {
                break;
            }
        }
    })
    .detach();
}

/// Ask the pump to watch (after play, a seek, a toggle)
pub fn wake(cx: &mut App) {
    sync_output(cx);
    ensure_pump(cx);
}

/// Free the GPU image of `src` (a row gone for good)
pub fn drop_surface(src: &str, cx: &mut App) {
    if let Some(p) = surfaces(cx).images.remove(src)
        && let Some(img) = p.image
    {
        cx.drop_image(img, None);
    }
}

fn set_fullscreen_src(src: Option<String>, cx: &mut App) {
    surfaces(cx).fullscreen = src;
}

// ------------------------------------------------------------ msgx swap point

/// `zrzur_media::Engine` behind the message players' controls
/// (`ui/messages/media.rs::engine_for`).
impl crate::ui::messages::media::Playback for Engine {
    fn play(&self) {
        Engine::play(self)
    }
    fn pause(&self) {
        Engine::pause(self)
    }
    fn seek(&self, secs: f64) {
        Engine::seek(self, secs)
    }
    fn set_volume(&self, v: f32) {
        Engine::set_volume(self, v)
    }
    fn set_muted(&self, m: bool) {
        Engine::set_muted(self, m)
    }
    fn volume(&self) -> f32 {
        Engine::volume(self)
    }
    fn muted(&self) -> bool {
        Engine::muted(self)
    }
    fn duration(&self) -> f64 {
        Engine::duration(self)
    }
    fn position(&self) -> f64 {
        Engine::position(self)
    }
    fn state(&self) -> crate::ui::messages::media::State {
        use crate::ui::messages::media::State as S;
        match Engine::state(self) {
            State::Idle => S::Idle,
            State::Loading => S::Loading,
            State::Playing => S::Playing,
            State::Paused => S::Paused,
            State::Ended => S::Ended,
            State::Failed => S::Failed,
        }
    }
    fn toggle(&self) {
        Engine::toggle(self)
    }
}

/// The message players' engine for a file (what `engine_for` returns)
/// The engine of `src` as the chat's `Playback`, if one was made
pub fn peek_playback(src: &str) -> Option<std::rc::Rc<dyn crate::ui::messages::media::Playback>> {
    peek(src).map(|e| std::rc::Rc::new(e) as std::rc::Rc<dyn crate::ui::messages::media::Playback>)
}

pub fn playback_for(
    src: &str,
    kind: crate::ui::messages::media::Kind,
) -> std::rc::Rc<dyn crate::ui::messages::media::Playback> {
    let kind = match kind {
        crate::ui::messages::media::Kind::Video => Kind::Video,
        crate::ui::messages::media::Kind::Audio => Kind::Audio,
    };
    std::rc::Rc::new(engine(src, kind))
}
