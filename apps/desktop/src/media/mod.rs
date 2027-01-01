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

pub mod download;
pub mod keys;
pub mod player;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, IntoElement, ObjectFit, ParentElement as _, Pixels, RenderImage,
    Styled as _, StyledImage as _, Window, canvas, div, img,
};
use parking_lot::Mutex;
pub use zrzur_media::{Engine, Kind, State, media_time};

/// Every engine by its source (an engine without a thread costs a few
/// hundred bytes; its thread starts at the first play)
static ENGINES: Mutex<Option<HashMap<String, Engine>>> = Mutex::new(None);
/// The speakers chosen in Voice & Video, for engines made without a context
static OUTPUT: Mutex<String> = Mutex::new(String::new());

/// When a video's engine was made by its first draw (until its poster is
/// on screen; debug timing: `media: poster on screen after`)
static FIRST_DRAW: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);

fn short(src: &str) -> &str {
    let t = src.trim_end_matches("/original");
    &t[t.len().saturating_sub(10)..]
}

/// When each source's player was last drawn (or made)
static TOUCHED: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
/// An engine not playing and not drawn this long is let go
const KEEP_UNDRAWN: Duration = Duration::from_secs(30);

/// A row of `src` was drawn now (the chat's `seen`, [`surface`]): its engine stays
pub fn touch(src: &str) {
    let mut g = TOUCHED.lock();
    let m = g.get_or_insert_with(HashMap::new);
    match m.get_mut(src) {
        Some(at) => *at = Instant::now(),
        None => {
            m.insert(src.to_owned(), Instant::now());
        }
    }
}

/// Where downloaded media goes, once: the app's data folder when that is on
/// another drive than the system's temp folder (a user who keeps the app's
/// data off the system drive), else `<temp>/zrzur-media`; capped at 512 MB
/// either way (idle players' downloads go first, `zrzur_media::set_temp_cap`).
fn init_temp_dir() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let data = crate::session::data_dir();
        let root = |p: &std::path::Path| {
            p.components()
                .next()
                .map(|c| c.as_os_str().to_ascii_lowercase())
        };
        if root(&data) != root(&std::env::temp_dir()) {
            zrzur_media::set_temp_dir(data.join("media-cache"));
        }
        zrzur_media::set_temp_cap(512 << 20);
        zrzur_media::warm_up();
        log::debug!("media: downloads in {}", zrzur_media::temp_dir().display());
    });
}

/// The engine of `src` (a URL or a local path); made on first use.
pub fn engine(src: &str, kind: Kind) -> Engine {
    init_temp_dir();
    touch(src);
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
    if let Some(m) = TOUCHED.lock().as_mut() {
        m.remove(src);
    }
}

/// Every 10 s while engines exist: an engine that is not playing or
/// loading and whose row was not drawn for [`KEEP_UNDRAWN`] (scrolled out
/// of the list's window, its channel left, its history dropped) is let go:
/// the map's engine, the chat's shared player, the GPU picture. Its thread
/// stops and its temp file goes; drawn again, it starts over with a new
/// poster. A full-screen or `media-test` player keeps its own.
fn ensure_collector(cx: &mut App) {
    if surfaces(cx).collecting {
        return;
    }
    surfaces(cx).collecting = true;
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_secs(10))
                .await;
            let more = cx.update(|cx| {
                let n = collect(KEEP_UNDRAWN, cx);
                if n > 0 {
                    log::debug!("media: {n} idle players let go");
                }
                let any = ENGINES.lock().as_ref().is_some_and(|m| !m.is_empty());
                if !any {
                    surfaces(cx).collecting = false;
                }
                any
            });
            if !more {
                break;
            }
        }
    })
    .detach();
}

/// Let go of the engines idle and not drawn for `after`; returns how many.
/// A row still on screen inside a cached view is not drawn again by
/// itself, so an engine found idle is first asked about: its view is
/// redrawn (a row on screen touches it again) and it goes only when the
/// next pass finds it still untouched.
pub fn collect(after: Duration, cx: &mut App) -> usize {
    let keep_full = surfaces(cx).fullscreen.clone();
    let keep_test = player::last_test();
    let gone: Vec<String> = {
        let engines = ENGINES.lock();
        let touched = TOUCHED.lock();
        let Some(engines) = engines.as_ref() else {
            return 0;
        };
        engines
            .iter()
            .filter(|(src, e)| {
                !matches!(e.state(), State::Playing | State::Loading)
                    && Some(src.as_str()) != keep_full.as_deref()
                    && **src != keep_test
                    && touched
                        .as_ref()
                        .and_then(|t| t.get(src.as_str()))
                        .is_none_or(|at| at.elapsed() >= after)
            })
            .map(|(src, _)| src.clone())
            .collect()
    };
    let s = surfaces(cx);
    let touched_at = |src: &str| TOUCHED.lock().as_ref().and_then(|t| t.get(src).copied());
    // asked last time and drawn since: keep
    s.asked
        .retain(|src, at| gone.contains(src) && touched_at(src).is_none_or(|t| t <= *at));
    let mut views = Vec::new();
    let mut refresh = false;
    let gone: Vec<String> = gone
        .into_iter()
        .filter(|src| {
            if s.asked.contains_key(src) {
                return true;
            }
            s.asked.insert(src.clone(), Instant::now());
            match s
                .images
                .get(src)
                .map(|p| p.seen.lock().views.clone())
                .filter(|v| !v.is_empty())
            {
                Some(v) => views.extend(v),
                None => refresh = true,
            }
            false
        })
        .collect();
    for v in views {
        cx.notify(v);
    }
    if refresh {
        cx.refresh_windows();
    }
    for src in &gone {
        surfaces(cx).asked.remove(src);
        forget(src);
        crate::ui::messages::media::forget_clip(src, cx);
        drop_surface(src, cx);
        surfaces(cx).looked.remove(src);
    }
    gone.len()
}

/// The speakers chosen in Voice & Video: for new engines, and every engine
/// made already (a playing one moves its sound there at once)
fn sync_output(cx: &App) {
    if let Some(v) = crate::voice::get(cx) {
        let name = v.read(cx).settings().output.clone();
        let mut o = OUTPUT.lock();
        if *o != name {
            *o = name.clone();
            drop(o);
            let engines: Vec<Engine> = ENGINES
                .lock()
                .as_ref()
                .map(|m| m.values().cloned().collect())
                .unwrap_or_default();
            for e in engines {
                e.set_output_device(&name);
            }
            log::debug!("media: speakers now {name:?}");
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
    /// the idle-engine collector runs
    collecting: bool,
    /// engines found idle: when their view was asked to draw again
    asked: HashMap<String, Instant>,
    /// a source shown in its fullscreen window: the inline view of it
    /// reports no size
    fullscreen: Option<String>,
    /// (lane media) the fullscreen player's window: its surface reports
    /// the size and visibility even when the system does not call the
    /// window full screen
    fullscreen_window: Option<gpui::AnyWindowHandle>,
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
    /// (lane media) every view that drew it lately, newest last (the chat
    /// row and its fullscreen window draw the same file: both are told of
    /// a new frame; one view only left the fullscreen player frozen)
    views: Vec<gpui::EntityId>,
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
            views: Vec::new(),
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
            if let Some(at) = FIRST_DRAW.lock().as_mut().and_then(|m| m.remove(src)) {
                log::debug!(
                    "media: poster on screen after {} ms ({})",
                    at.elapsed().as_millis(),
                    short(src)
                );
            }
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
    surface_round(src, gpui::px(0.), window, cx)
}

/// [`surface`] with round corners: a frame does not cut its children round
pub fn surface_round(src: &str, radius: Pixels, window: &mut Window, cx: &mut App) -> AnyElement {
    // drawn before any play: the engine is made here and shows the poster
    // (first picture, duration) once its size is known
    let e = peek(src).unwrap_or_else(|| {
        FIRST_DRAW
            .lock()
            .get_or_insert_with(HashMap::new)
            .insert(src.to_owned(), Instant::now());
        engine(src, Kind::Video)
    });
    touch(src);
    let (image, seen) = refresh_image(src, &e, window, cx);
    ensure_pump(cx);
    ensure_collector(cx);
    let report = cx
        .try_global::<Surfaces>()
        .and_then(|s| s.fullscreen.as_deref())
        != Some(src)
        || window.is_fullscreen()
        || cx
            .try_global::<Surfaces>()
            .and_then(|s| s.fullscreen_window)
            == Some(window.window_handle());
    let e2 = e.clone();
    div()
        .relative()
        .size_full()
        .children(image.map(|i| {
            img(i)
                .absolute()
                .inset_0()
                .size_full()
                .rounded(radius)
                .object_fit(ObjectFit::Contain)
        }))
        .child(
            canvas(
                move |bounds: Bounds<Pixels>, window, _| {
                    let mask = window.content_mask().bounds;
                    let visible = mask.intersects(&bounds);
                    // nearest the middle of the view: its poster first
                    let dy = f32::from(bounds.center().y - mask.center().y).abs();
                    let near = visible || dy < f32::from(mask.size.height);
                    {
                        let mut s = seen.lock();
                        s.at = Instant::now();
                        let v = window.current_view();
                        if s.views.last() != Some(&v) {
                            s.views.retain(|x| *x != v);
                            s.views.push(v);
                            if s.views.len() > 4 {
                                s.views.remove(0);
                            }
                        }
                    }
                    if report {
                        let s = window.scale_factor();
                        let w = (f32::from(bounds.size.width) * s).round() as u32;
                        let h = (f32::from(bounds.size.height) * s).round() as u32;
                        if w > 1 && h > 1 {
                            e2.set_display_size(w, h);
                            // the web's preload="metadata": first picture and
                            // duration, then the engine lets go (Idle only)
                            if near && e2.state() == State::Idle {
                                e2.set_priority(dy);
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
        let mut last_sync = Instant::now();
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
                // speakers changed in Voice & Video while playing
                if last_sync.elapsed() >= Duration::from_millis(250) {
                    last_sync = Instant::now();
                    sync_output(cx);
                }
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
                        match pic
                            .map(|p| p.seen.lock().views.clone())
                            .filter(|v| !v.is_empty())
                        {
                            Some(v) => views.extend(v),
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
                            match s
                                .images
                                .get(src)
                                .map(|p| p.seen.lock().views.clone())
                                .filter(|v| !v.is_empty())
                            {
                                Some(v) => views.extend(v),
                                None => redraw = true,
                            }
                        }
                    }
                }
                for (src, e) in &engines {
                    s.looked.insert(src.clone(), e.serial());
                }
                if redraw {
                    crate::startup::count("media pump: refresh_windows");
                    cx.refresh_windows();
                }
                let mut once = Vec::with_capacity(views.len());
                views.retain(|v| {
                    let fresh = !once.contains(v);
                    once.push(*v);
                    fresh
                });
                for v in &views {
                    crate::startup::count("media pump: view notify");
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
    ensure_collector(cx);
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
    let s = surfaces(cx);
    if src.is_none() {
        s.fullscreen_window = None;
    }
    s.fullscreen = src;
}

/// (lane media) The fullscreen player draws in `window`
fn set_fullscreen_window(window: &Window, cx: &mut App) {
    let h = window.window_handle();
    let s = surfaces(cx);
    if s.fullscreen_window != Some(h) {
        s.fullscreen_window = Some(h);
    }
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
