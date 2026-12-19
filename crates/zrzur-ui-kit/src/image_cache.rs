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

use gpui::{App, AppContext as _, Entity, ImageCache, ImageCacheError, ImageCacheItem, RenderImage, Resource, WeakEntity, Window};

/// Decoded bytes kept before old pictures are let go (Discord's client keeps
/// far more; a chat screen's avatars, emoji and a few attachments fit).
/// A second tier of display-size copies was tried (perf round 3): scrolling
/// a long picture channel is a sequential scan, which an LRU never serves,
/// so it only added resize work and memory. Not kept.
const BUDGET: usize = 128 * 1024 * 1024;
/// A picture drawn this recently is on screen: never evicted.
const IN_USE: Duration = Duration::from_millis(1500);

struct Entry {
    item: ImageCacheItem,
    used: Instant,
    /// Decoded size once loaded (all frames of an animation).
    bytes: usize,
}

pub struct LruImageCache {
    items: HashMap<u64, Entry>,
    total: usize,
    sweep_pending: bool,
    me: WeakEntity<Self>,
}

impl LruImageCache {
    pub fn new(cx: &mut App) -> Entity<Self> {
        let cache = cx.new(|cx| LruImageCache { items: HashMap::new(), total: 0, sweep_pending: false, me: cx.weak_entity() });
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
        log::debug!("[images] kept {} pictures, {} MB", self.items.len(), self.total / (1024 * 1024));
    }
}

impl ImageCache for LruImageCache {
    fn load(&mut self, resource: &Resource, window: &mut Window, cx: &mut App) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        let mut h = DefaultHasher::new();
        resource.hash(&mut h);
        let key = h.finish();
        let entry = self
            .items
            .entry(key)
            .or_insert_with(|| {
                crate::host::count("image cache: new picture");
                Entry { item: ImageCacheItem::new(resource, cx), used: Instant::now(), bytes: 0 }
            });
        entry.used = Instant::now();
        let result = entry.item.use_image(window);
        if entry.bytes == 0
            && let Some(Ok(image)) = &result
        {
            entry.bytes = Self::bytes_of(image).max(1);
            self.total += entry.bytes;
        }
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
    cache
}

/// `child` inside the app's cache. For rows of `list` / `uniform_list`: those
/// lay their rows out while painting, outside the window-wide
/// `image_cache(...)` scope, so a row's pictures would otherwise go to GPUI's
/// keep-forever cache.
pub fn held(child: impl gpui::IntoElement, cx: &mut App) -> gpui::AnyElement {
    use gpui::{IntoElement as _, ParentElement as _, Styled as _};
    gpui::image_cache(shared(cx)).w_full().child(child).into_any_element()
}

/// `url` with a size hint: the picture is decoded scaled down to cover a box
/// of `w` x `h` logical pixels at `scale` (the window's scale factor), never
/// at its full size (the vendored GPUI's `#zrzur-fit=`; the fragment is not
/// sent). For lists of uploaded art, a 1920 px animated banner kept at full
/// size is ~8 MB a frame. Sizes go up to the next 64 device pixels, so a
/// window resized a little keeps the same cached picture.
pub fn fit(url: &str, w: f32, h: f32, scale: f32) -> String {
    let device = |v: f32| -> u32 {
        let px = (v.max(1.) * scale.clamp(1., 4.)).ceil() as u32;
        px.div_ceil(64) * 64
    };
    let base = url.split(gpui::IMAGE_FIT_FRAGMENT).next().unwrap_or(url);
    format!("{base}{}{}x{}", gpui::IMAGE_FIT_FRAGMENT, device(w), device(h))
}

/// `held` for every row a `uniform_list` asks for.
pub fn held_rows(rows: Vec<gpui::AnyElement>, cx: &mut App) -> Vec<gpui::AnyElement> {
    rows.into_iter().map(|r| held(r, cx)).collect()
}

#[cfg(test)]
mod tests {
    use super::fit;

    #[test]
    fn fit_hint_rounds_up_to_64_device_pixels() {
        assert_eq!(fit("https://f/banners/a", 480., 100., 1.), "https://f/banners/a#zrzur-fit=512x128");
        assert_eq!(fit("https://f/banners/a", 480., 100., 1.5), "https://f/banners/a#zrzur-fit=768x192");
        // a hint already there is replaced, not stacked
        assert_eq!(fit("https://f/a#zrzur-fit=64x64", 10., 10., 1.), "https://f/a#zrzur-fit=64x64");
    }
}
