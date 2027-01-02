//! The app's picture cache: a bounded LRU in front of GPUI's `img(...)`.
//!
//! Without one, GPUI keeps every picture it ever loaded (decoded BGRA plus
//! its GPU atlas copy) for the life of the app: scrolling a long chat or
//! visiting every server only grows. The main window wraps its whole tree in
//! `image_cache(...)` with this cache, so every `img(url | path | asset)`
//! below it is held here; pictures not drawn for a while are dropped (from
//! memory and from the window's atlas) once the decoded total passes the
//! budget, and load again from the network or disk if they come back.
//!
//! Pictures made in code (`img(Arc<Image>)`, `ImageSource::Render`) do not go
//! through an image cache in GPUI; they stay in its asset cache.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    App, AppContext as _, Entity, ImageCache, ImageCacheError, ImageCacheItem, RenderImage,
    Resource, WeakEntity, Window,
};

/// Decoded bytes kept before old pictures are let go (40 MB since 27.0.1,
/// when the Designs art started decoding at its shown size too: 64 MB held
/// 30 full 640 px frames of one decoration; Discord's client keeps
/// far more; a chat screen's avatars, emoji and a few attachments fit).
/// A second tier of display-size copies was tried (perf round 3): scrolling
/// a long picture channel is a sequential scan, which an LRU never serves,
/// so it only added resize work and memory. Not kept.
const BUDGET: usize = 24 * 1024 * 1024;
/// A picture drawn this recently is on screen: never evicted.
const IN_USE: Duration = Duration::from_millis(1500);

/// How long after the first, second … failure a picture is asked for again.
/// A busy server or a line gone for a moment used to leave a plate, a frame
/// or a face missing until the app was started again.
const AGAIN: [u64; 5] = [2, 6, 20, 60, 300];

/// Whether asking again can help: the server was busy or the line was gone,
/// not a picture that is missing or broken.
fn passes(error: &ImageCacheError) -> bool {
    match error {
        ImageCacheError::BadStatus { status, .. } => {
            status.is_server_error() || matches!(status.as_u16(), 408 | 425 | 429)
        }
        ImageCacheError::Other(_) | ImageCacheError::Io(_) => true,
        _ => false,
    }
}

struct Entry {
    item: ImageCacheItem,
    used: Instant,
    /// Decoded size once loaded (all frames of an animation).
    bytes: usize,
}

pub struct LruImageCache {
    items: HashMap<u64, Entry>,
    /// How often a picture failed, and whether it waits to be asked for again
    failed: HashMap<u64, (usize, bool)>,
    total: usize,
    sweep_pending: bool,
    me: WeakEntity<Self>,
}

impl LruImageCache {
    pub fn new(cx: &mut App) -> Entity<Self> {
        let cache = cx.new(|cx| LruImageCache {
            items: HashMap::new(),
            failed: HashMap::new(),
            total: 0,
            sweep_pending: false,
            me: cx.weak_entity(),
        });
        cx.observe_release(&cache, |cache, cx| {
            for (_, e) in std::mem::take(&mut cache.items) {
                if let Some(Ok(image)) = e.item.get() {
                    cx.drop_image(image, None);
                }
            }
        })
        .detach();
        cache
    }

    fn bytes_of(image: &RenderImage) -> usize {
        (0..image.frame_count())
            .map(|i| {
                let s = image.size(i);
                s.width.0.max(0) as usize * s.height.0.max(0) as usize * 4
            })
            .sum()
    }

    /// Lets one picture go now (an effect that has played out), from memory
    /// and from the windows' atlases. It loads again if it is drawn again.
    pub fn forget(&mut self, resource: &Resource, window: &mut Window, cx: &mut App) {
        let mut h = DefaultHasher::new();
        resource.hash(&mut h);
        if let Some(e) = self.items.remove(&h.finish()) {
            self.total = self.total.saturating_sub(e.bytes);
            if let Some(Ok(image)) = e.item.get() {
                cx.drop_image(image, Some(window));
            }
            HELD_BYTES.store(self.total, std::sync::atomic::Ordering::Relaxed);
            HELD_COUNT.store(self.items.len(), std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// (0058 A6) The window is out of sight (minimised, in the tray): every
    /// picture goes, from memory and from the window's atlas. Those on screen
    /// load again from the disk cache when the window comes back.
    pub fn release_all(&mut self, window: &mut Window, cx: &mut App) {
        let freed = self.total;
        for (_, e) in std::mem::take(&mut self.items) {
            if let Some(Ok(image)) = e.item.get() {
                cx.drop_image(image, Some(&mut *window));
            }
        }
        self.items.shrink_to_fit();
        self.total = 0;
        HELD_BYTES.store(0, std::sync::atomic::Ordering::Relaxed);
        HELD_COUNT.store(0, std::sync::atomic::Ordering::Relaxed);
        log::debug!(
            "[images] out of sight: {} MB of pictures let go",
            freed / (1024 * 1024)
        );
    }

    /// Drops the least recently drawn pictures until the total is under the
    /// budget, never one drawn in the last `IN_USE`.
    fn sweep(&mut self, window: &mut Window, cx: &mut App) {
        self.sweep_pending = false;
        if self.total <= BUDGET {
            return;
        }
        let now = Instant::now();
        let mut old: Vec<(Instant, u64)> = self
            .items
            .iter()
            .filter(|(_, e)| now.duration_since(e.used) > IN_USE)
            .map(|(k, e)| (e.used, *k))
            .collect();
        old.sort_unstable();
        for (_, key) in old {
            if self.total <= BUDGET * 3 / 4 {
                break;
            }
            if let Some(e) = self.items.remove(&key) {
                self.total = self.total.saturating_sub(e.bytes);
                if let Some(Ok(image)) = e.item.get() {
                    cx.drop_image(image, Some(&mut *window));
                }
            }
        }
        log::debug!(
            "[images] kept {} pictures, {} MB",
            self.items.len(),
            self.total / (1024 * 1024)
        );
    }
}

impl ImageCache for LruImageCache {
    fn load(
        &mut self,
        resource: &Resource,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        let mut h = DefaultHasher::new();
        resource.hash(&mut h);
        let key = h.finish();
        let entry = self.items.entry(key).or_insert_with(|| {
            crate::host::count("image cache: new picture");
            Entry {
                item: ImageCacheItem::new(resource, cx),
                used: Instant::now(),
                bytes: 0,
            }
        });
        entry.used = Instant::now();
        let result = entry.item.use_image(window);
        if entry.bytes == 0
            && let Some(Ok(image)) = &result
        {
            entry.bytes = Self::bytes_of(image).max(1);
            self.total += entry.bytes;
            self.failed.remove(&key);
        }
        if let Some(Err(error)) = &result
            && passes(error)
        {
            let (tries, waits) = self.failed.entry(key).or_insert((0, false));
            if !*waits && let Some(after) = AGAIN.get(*tries) {
                (*tries, *waits) = (*tries + 1, true);
                let (me, view) = (self.me.clone(), window.current_view());
                // each at its own moment, up to half as long again: a list of
                // pictures refused together would crowd the server together
                let after = Duration::from_millis(after * 1000 + key % (after * 500));
                cx.spawn(async move |cx| {
                    cx.background_executor().timer(after).await;
                    let _ = cx.update(|cx| {
                        let _ = me.update(cx, |c, _| {
                            c.items.remove(&key);
                            if let Some(f) = c.failed.get_mut(&key) {
                                f.1 = false;
                            }
                        });
                        cx.notify(view);
                    });
                })
                .detach();
            }
        }
        HELD_BYTES.store(self.total, std::sync::atomic::Ordering::Relaxed);
        HELD_COUNT.store(self.items.len(), std::sync::atomic::Ordering::Relaxed);
        if self.total > BUDGET && !self.sweep_pending {
            self.sweep_pending = true;
            let me = self.me.clone();
            window.on_next_frame(move |window, cx| {
                let _ = me.update(cx, |c, cx| c.sweep(window, cx));
            });
        }
        result
    }
}

static HELD_BYTES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static HELD_COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Decoded bytes the cache holds now (the memory report).
pub fn held_bytes() -> usize {
    HELD_BYTES.load(std::sync::atomic::Ordering::Relaxed)
}

/// Pictures the cache holds now.
pub fn held_count() -> usize {
    HELD_COUNT.load(std::sync::atomic::Ordering::Relaxed)
}

struct Shared(Entity<LruImageCache>);
impl gpui::Global for Shared {}

/// The app's one cache (made on first use); the main window wraps its tree in
/// `gpui::image_cache(image_cache::shared(cx))`.
pub fn shared(cx: &mut App) -> Entity<LruImageCache> {
    if let Some(s) = cx.try_global::<Shared>() {
        return s.0.clone();
    }
    let cache = LruImageCache::new(cx);
    cx.set_global(Shared(cache.clone()));
    // windows opened from now on use it for pictures with no
    // `image_cache(...)` element around them (vendored GPUI default cache)
    cx.set_default_image_cache(cache.clone());
    cache
}

/// `child` inside the app's cache. For rows of `list` / `uniform_list`: those
/// lay their rows out while painting, outside the window-wide
/// `image_cache(...)` scope, so a row's pictures would otherwise go to GPUI's
/// keep-forever cache.
pub fn held(child: impl gpui::IntoElement, cx: &mut App) -> gpui::AnyElement {
    use gpui::{IntoElement as _, ParentElement as _, Styled as _};
    gpui::image_cache(shared(cx))
        .w_full()
        .child(child)
        .into_any_element()
}

/// `url` with a size hint: the picture is decoded scaled down to cover a box
/// of `w` x `h` logical pixels at `scale` (the window's scale factor), never
/// at its full size (the vendored GPUI's `#zrzur-fit=`; the fragment is not
/// sent). For lists of uploaded art, a 1920 px animated banner kept at full
/// size is ~8 MB a frame. Sizes go up to the next 64 device pixels, so a
/// window resized a little keeps the same cached picture.
pub fn fit(url: &str, w: f32, h: f32, scale: f32) -> String {
    // a picture of ours in the app (a default avatar) is found by its name alone
    if !url.contains("://") {
        return url.to_owned();
    }
    let device = |v: f32| -> u32 {
        let px = (v.max(1.) * scale.clamp(1., 4.)).ceil() as u32;
        px.div_ceil(64) * 64
    };
    let base = url.split(gpui::IMAGE_FIT_FRAGMENT).next().unwrap_or(url);
    format!(
        "{base}{}{}x{}",
        gpui::IMAGE_FIT_FRAGMENT,
        device(w),
        device(h)
    )
}

static SCALE_BITS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000); // 1.0

/// The main window's scale factor, kept by its render for [`fit_shown`].
pub fn set_scale(scale: f32) {
    SCALE_BITS.store(
        scale.clamp(1., 4.).to_bits(),
        std::sync::atomic::Ordering::Relaxed,
    );
}

/// [`fit`] at the main window's scale factor, for code that has no window at
/// hand (message rows, markdown, embeds).
pub fn fit_shown(url: &str, w: f32, h: f32) -> String {
    fit(
        url,
        w,
        h,
        f32::from_bits(SCALE_BITS.load(std::sync::atomic::Ordering::Relaxed)),
    )
}

/// A sized address ([`fit`], [`fit_shown`]) whose picture fades out at its own
/// edges: profile frames, whose art may have been drawn up to them.
pub fn soft(fitted: String) -> String {
    if fitted.contains(gpui::IMAGE_FIT_FRAGMENT) && !fitted.ends_with(gpui::IMAGE_SOFT_HINT) {
        fitted + gpui::IMAGE_SOFT_HINT
    } else {
        fitted
    }
}

/// `held` for every row a `uniform_list` asks for.
pub fn held_rows(rows: Vec<gpui::AnyElement>, cx: &mut App) -> Vec<gpui::AnyElement> {
    rows.into_iter().map(|r| held(r, cx)).collect()
}

#[cfg(test)]
mod tests {
    use super::{fit, passes};
    use gpui::ImageCacheError;

    #[test]
    fn a_picture_is_asked_for_again_only_when_that_can_help() {
        let status = |code: u16| ImageCacheError::BadStatus {
            uri: "http://x/y".into(),
            status: gpui::http_client::StatusCode::from_u16(code).unwrap(),
            body: String::new(),
        };
        assert!(passes(&status(500)) && passes(&status(503)) && passes(&status(429)));
        assert!(!passes(&status(404)) && !passes(&status(403)));
        assert!(!passes(&ImageCacheError::Asset("broken".into())));
    }

    #[test]
    fn a_soft_edge_is_asked_for_once_and_only_with_a_size() {
        let sized = fit("https://files.test/a", 10., 10., 1.);
        let soft = super::soft(sized.clone());
        assert_eq!(soft, format!("{sized}{}", gpui::IMAGE_SOFT_HINT));
        assert_eq!(super::soft(soft.clone()), soft);
        assert_eq!(super::soft("frame.png".into()), "frame.png");
    }

    #[test]
    fn fit_hint_rounds_up_to_64_device_pixels() {
        assert_eq!(
            fit("https://f/banners/a", 480., 100., 1.),
            "https://f/banners/a#zrzur-fit=512x128"
        );
        assert_eq!(
            fit("https://f/banners/a", 480., 100., 1.5),
            "https://f/banners/a#zrzur-fit=768x192"
        );
        // a hint already there is replaced, not stacked
        assert_eq!(
            fit("https://f/a#zrzur-fit=64x64", 10., 10., 1.),
            "https://f/a#zrzur-fit=64x64"
        );
        assert_eq!(
            fit("frame/avatars/a.webp", 10., 10., 1.),
            "frame/avatars/a.webp"
        );
    }
}
