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

use gpui::{App, AppContext as _, AsyncApp, Entity, ImageCache, ImageCacheError, ImageCacheItem, RenderImage, Resource, WeakEntity, Window};

/// Decoded bytes kept before old pictures are let go (Discord's client keeps
/// far more; a chat screen's avatars, emoji and a few attachments fit).
const BUDGET: usize = 48 * 1024 * 1024;
/// A picture drawn this recently is on screen: never evicted.
const IN_USE: Duration = Duration::from_millis(1500);
/// Pictures let go keep a copy at display size (a message picture is at most
/// 420 px a side, `fitMessageMedia`: 840 device px at 2×), so scrolling back
/// shows them at once without fetching and decoding again.
const THUMB_SIDE: u32 = 840;
const THUMB_BUDGET: usize = 16 * 1024 * 1024;

struct Entry {
    /// The load; `None` for a picture served from its kept copy.
    item: Option<ImageCacheItem>,
    /// The kept copy, when served from one.
    ready: Option<Arc<RenderImage>>,
    used: Instant,
    /// Decoded size once loaded (all frames of an animation).
    bytes: usize,
}

impl Entry {
    fn image(&self) -> Option<Arc<RenderImage>> {
        self.ready.clone().or_else(|| self.item.as_ref().and_then(|i| i.get()).and_then(Result::ok))
    }
}

pub struct LruImageCache {
    items: HashMap<u64, Entry>,
    total: usize,
    /// Display-size copies of pictures let go: (copy, bytes, last use).
    thumbs: HashMap<u64, (Arc<RenderImage>, usize, Instant)>,
    thumbs_total: usize,
    sweep_pending: bool,
    me: WeakEntity<Self>,
}

impl LruImageCache {
    pub fn new(cx: &mut App) -> Entity<Self> {
        let cache = cx.new(|cx| LruImageCache {
            items: HashMap::new(),
            total: 0,
            thumbs: HashMap::new(),
            thumbs_total: 0,
            sweep_pending: false,
            me: cx.weak_entity(),
        });
        cx.observe_release(&cache, |cache, cx| {
            for (_, e) in std::mem::take(&mut cache.items) {
                if let Some(image) = e.image() {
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

    /// A still picture at most `THUMB_SIDE` a side (BGRA stays BGRA: the
    /// resize treats the four channels alike). Animations are not kept.
    fn thumb_of(image: &RenderImage) -> Option<Arc<RenderImage>> {
        if image.frame_count() != 1 {
            return None;
        }
        let size = image.size(0);
        let (w, h) = (size.width.0.max(0) as u32, size.height.0.max(0) as u32);
        if w == 0 || h == 0 {
            return None;
        }
        let bytes = image.as_bytes(0)?;
        let buf = image::RgbaImage::from_raw(w, h, bytes.to_vec())?;
        let longest = w.max(h);
        let buf = if longest > THUMB_SIDE {
            let k = THUMB_SIDE as f32 / longest as f32;
            image::imageops::thumbnail(&buf, ((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1))
        } else {
            buf
        };
        Some(Arc::new(RenderImage::new(vec![image::Frame::new(buf)])))
    }

    fn keep_thumbs(&mut self, made: Vec<(u64, Arc<RenderImage>)>) {
        let now = Instant::now();
        for (key, t) in made {
            let bytes = Self::bytes_of(&t);
            if let Some((_, old, _)) = self.thumbs.insert(key, (t, bytes, now)) {
                self.thumbs_total = self.thumbs_total.saturating_sub(old);
            }
            self.thumbs_total += bytes;
        }
        if self.thumbs_total > THUMB_BUDGET {
            let mut old: Vec<(Instant, u64)> = self.thumbs.iter().map(|(k, v)| (v.2, *k)).collect();
            old.sort_unstable();
            for (_, key) in old {
                if self.thumbs_total <= THUMB_BUDGET * 3 / 4 {
                    break;
                }
                if let Some((_, b, _)) = self.thumbs.remove(&key) {
                    self.thumbs_total = self.thumbs_total.saturating_sub(b);
                }
            }
        }
    }

    /// Drops the least recently drawn pictures until the total is under the
    /// budget, never one drawn in the last `IN_USE`. Still pictures leave a
    /// display-size copy behind (made off the main thread).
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
        let mut to_shrink: Vec<(u64, Arc<RenderImage>)> = Vec::new();
        let mut kept_small: Vec<(u64, Arc<RenderImage>)> = Vec::new();
        for (_, key) in old {
            if self.total <= BUDGET * 3 / 4 {
                break;
            }
            if let Some(e) = self.items.remove(&key) {
                self.total = self.total.saturating_sub(e.bytes);
                let from_copy = e.ready.is_some();
                if let Some(image) = e.image() {
                    cx.drop_image(image.clone(), Some(&mut *window));
                    if from_copy {
                        kept_small.push((key, image));
                    } else if image.frame_count() == 1 {
                        to_shrink.push((key, image));
                    }
                }
            }
        }
        self.keep_thumbs(kept_small);
        if !to_shrink.is_empty() {
            let me = self.me.clone();
            cx.spawn(async move |cx: &mut AsyncApp| {
                let made = cx
                    .background_executor()
                    .spawn(async move { to_shrink.iter().filter_map(|(k, i)| Self::thumb_of(i).map(|t| (*k, t))).collect::<Vec<_>>() })
                    .await;
                let _ = me.update(cx, |c, _| c.keep_thumbs(made));
            })
            .detach();
        }
        log::debug!(
            "[images] kept {} pictures, {} MB; {} copies, {} MB",
            self.items.len(),
            self.total / (1024 * 1024),
            self.thumbs.len(),
            self.thumbs_total / (1024 * 1024)
        );
    }
}

impl ImageCache for LruImageCache {
    fn load(&mut self, resource: &Resource, window: &mut Window, cx: &mut App) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        let mut h = DefaultHasher::new();
        resource.hash(&mut h);
        let key = h.finish();
        if !self.items.contains_key(&key) {
            // back from the kept copies: no fetch, no decode
            let entry = match self.thumbs.remove(&key) {
                Some((t, b, _)) => {
                    self.thumbs_total = self.thumbs_total.saturating_sub(b);
                    self.total += b;
                    Entry { item: None, ready: Some(t), used: Instant::now(), bytes: b }
                }
                None => Entry { item: Some(ImageCacheItem::new(resource, cx)), ready: None, used: Instant::now(), bytes: 0 },
            };
            self.items.insert(key, entry);
        }
        let entry = self.items.get_mut(&key)?;
        entry.used = Instant::now();
        let result = match (&entry.ready, &entry.item) {
            (Some(t), _) => Some(Ok(t.clone())),
            (None, Some(item)) => item.use_image(window),
            (None, None) => None,
        };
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

/// `held` for every row a `uniform_list` asks for.
pub fn held_rows(rows: Vec<gpui::AnyElement>, cx: &mut App) -> Vec<gpui::AnyElement> {
    rows.into_iter().map(|r| held(r, cx)).collect()
}
