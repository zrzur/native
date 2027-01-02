// Modified by Zrzur (2026): changes are marked "(Zrzur)" and listed in vendor/README.md.
use crate::{
    AnyElement, AnyImageCache, App, Asset, AssetLogger, Bounds, DefiniteLength, Element, ElementId,
    Entity, GlobalElementId, Hitbox, Image, ImageCache, InspectorElementId, InteractiveElement,
    Interactivity, LayoutId, Length, ObjectFit, Pixels, RenderImage, Resource, SharedString,
    SharedUri, StyleRefinement, Styled, Task, Window, decode_gif_image_fit,
    decode_static_image_fit, decode_webp_image_fit, px,
};
use anyhow::{Result, anyhow};

use futures::{AsyncReadExt as _, Future};
use gpui_scheduler::Instant;
use gpui_util::ResultExt;
use http_client::{
    AsyncBody, HttpClient, HttpRequestExt as _, RedirectPolicy, Request,
    http::header::CONTENT_LENGTH,
};
use image::{ImageError, ImageFormat};
use std::{
    fs,
    io::{self, Read as _},
    ops::{Deref, DerefMut},
    path::{Path, PathBuf},
    str::FromStr,
    sync::Arc,
    time::Duration,
};
use thiserror::Error;

use super::{Stateful, StatefulInteractiveElement};

/// The delay before showing the loading state.
pub const LOADING_DELAY: Duration = Duration::from_millis(200);

const MAX_REMOTE_IMAGE_BYTES: u64 = 32 * 1024 * 1024; // 32 MiB

/// Covers the whole request, from sending it to reading the last byte of the body.
/// The app's `HttpClient` enforces it.
const REMOTE_IMAGE_TIMEOUT: Duration = Duration::from_secs(60);

const MAX_LOCAL_IMAGE_BYTES: u64 = 128 * 1024 * 1024; // 128 MiB

/// The error only keeps the first line of a failure response body.
const MAX_ERROR_BODY_BYTES: u64 = 1024; // 1 KiB

/// A type alias to the resource loader that the `img()` element uses.
///
/// Note: that this is only for Resources, like URLs or file paths.
/// Custom loaders, or external images will not use this asset loader
pub type ImgResourceLoader = AssetLogger<ImageAssetLoader>;

/// A source of image content.
#[derive(Clone)]
pub enum ImageSource {
    /// The image content will be loaded from some resource location
    Resource(Resource),
    /// Cached image data
    Render(Arc<RenderImage>),
    /// Cached image data
    Image(Arc<Image>),
    /// A custom loading function to use
    Custom(Arc<dyn Fn(&mut Window, &mut App) -> Option<Result<Arc<RenderImage>, ImageCacheError>>>),
}

fn is_uri(uri: &str) -> bool {
    url::Url::from_str(uri).is_ok()
}

impl From<SharedUri> for ImageSource {
    fn from(value: SharedUri) -> Self {
        Self::Resource(Resource::Uri(value))
    }
}

impl<'a> From<&'a str> for ImageSource {
    fn from(s: &'a str) -> Self {
        if is_uri(s) {
            Self::Resource(Resource::Uri(s.to_string().into()))
        } else {
            Self::Resource(Resource::Embedded(s.to_string().into()))
        }
    }
}

impl From<String> for ImageSource {
    fn from(s: String) -> Self {
        if is_uri(&s) {
            Self::Resource(Resource::Uri(s.into()))
        } else {
            Self::Resource(Resource::Embedded(s.into()))
        }
    }
}

impl From<SharedString> for ImageSource {
    fn from(s: SharedString) -> Self {
        s.as_ref().into()
    }
}

impl From<&Path> for ImageSource {
    fn from(value: &Path) -> Self {
        Self::Resource(value.to_path_buf().into())
    }
}

impl From<Arc<Path>> for ImageSource {
    fn from(value: Arc<Path>) -> Self {
        Self::Resource(value.into())
    }
}

impl From<PathBuf> for ImageSource {
    fn from(value: PathBuf) -> Self {
        Self::Resource(value.into())
    }
}

impl From<Arc<RenderImage>> for ImageSource {
    fn from(value: Arc<RenderImage>) -> Self {
        Self::Render(value)
    }
}

impl From<Arc<Image>> for ImageSource {
    fn from(value: Arc<Image>) -> Self {
        Self::Image(value)
    }
}

impl<F> From<F> for ImageSource
where
    F: Fn(&mut Window, &mut App) -> Option<Result<Arc<RenderImage>, ImageCacheError>> + 'static,
{
    fn from(value: F) -> Self {
        Self::Custom(Arc::new(value))
    }
}

/// The style of an image element.
pub struct ImageStyle {
    grayscale: bool,
    object_fit: ObjectFit,
    loading: Option<Box<dyn Fn() -> AnyElement>>,
    fallback: Option<Box<dyn Fn() -> AnyElement>>,
}

impl Default for ImageStyle {
    fn default() -> Self {
        Self {
            grayscale: false,
            object_fit: ObjectFit::Contain,
            loading: None,
            fallback: None,
        }
    }
}

/// Style an image element.
pub trait StyledImage: Sized {
    /// Get a mutable [ImageStyle] from the element.
    fn image_style(&mut self) -> &mut ImageStyle;

    /// Set the image to be displayed in grayscale.
    fn grayscale(mut self, grayscale: bool) -> Self {
        self.image_style().grayscale = grayscale;
        self
    }

    /// Set the object fit for the image.
    fn object_fit(mut self, object_fit: ObjectFit) -> Self {
        self.image_style().object_fit = object_fit;
        self
    }

    /// Set a fallback function that will be invoked to render an error view should
    /// the image fail to load.
    fn with_fallback(mut self, fallback: impl Fn() -> AnyElement + 'static) -> Self {
        self.image_style().fallback = Some(Box::new(fallback));
        self
    }

    /// Set a fallback function that will be invoked to render a view while the image
    /// is still being loaded.
    fn with_loading(mut self, loading: impl Fn() -> AnyElement + 'static) -> Self {
        self.image_style().loading = Some(Box::new(loading));
        self
    }
}

impl StyledImage for Img {
    fn image_style(&mut self) -> &mut ImageStyle {
        &mut self.style
    }
}

impl StyledImage for Stateful<Img> {
    fn image_style(&mut self) -> &mut ImageStyle {
        &mut self.element.style
    }
}

/// An image element.
pub struct Img {
    interactivity: Interactivity,
    source: ImageSource,
    style: ImageStyle,
    image_cache: Option<AnyImageCache>,
}

/// Create a new image element.
#[track_caller]
pub fn img(source: impl Into<ImageSource>) -> Img {
    Img {
        interactivity: Interactivity::new(),
        source: source.into(),
        style: ImageStyle::default(),
        image_cache: None,
    }
}

impl Img {
    /// A list of all format extensions currently supported by this img element
    pub fn extensions() -> &'static [&'static str] {
        // This is the list in [image::ImageFormat::from_extension] + `svg`
        &[
            "avif", "jpg", "jpeg", "png", "gif", "webp", "tif", "tiff", "tga", "dds", "bmp", "ico",
            "hdr", "exr", "pbm", "pam", "ppm", "pgm", "ff", "farbfeld", "qoi", "svg",
        ]
    }

    /// Sets the image cache for the current node.
    ///
    /// If the `image_cache` is not explicitly provided, the function will determine the image cache by:
    ///
    /// 1. Checking if any ancestor node of the current node contains an `ImageCacheElement`, If such a node exists, the image cache specified by that ancestor will be used.
    /// 2. If no ancestor node contains an `ImageCacheElement`, the global image cache will be used as a fallback.
    ///
    /// This mechanism provides a flexible way to manage image caching, allowing precise control when needed,
    /// while ensuring a default behavior when no cache is explicitly specified.
    #[inline]
    pub fn image_cache<I: ImageCache>(self, image_cache: &Entity<I>) -> Self {
        Self {
            image_cache: Some(image_cache.clone().into()),
            ..self
        }
    }
}

impl Deref for Stateful<Img> {
    type Target = Img;

    fn deref(&self) -> &Self::Target {
        &self.element
    }
}

impl DerefMut for Stateful<Img> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.element
    }
}

/// The image state between frames
struct ImgState {
    frame_index: usize,
    last_frame_time: Option<Instant>,
    started_loading: Option<(Instant, Task<()>)>,
}

/// The image layout state between frames
pub struct ImgLayoutState {
    frame_index: usize,
    replacement: Option<AnyElement>,
}

impl Element for Img {
    type RequestLayoutState = ImgLayoutState;
    type PrepaintState = Option<Hitbox>;

    fn id(&self) -> Option<ElementId> {
        self.interactivity.element_id.clone()
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        self.interactivity.source_location()
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut layout_state = ImgLayoutState {
            frame_index: 0,
            replacement: None,
        };

        window.with_optional_element_state(global_id, |state, window| {
            let mut state = state.map(|state| {
                state.unwrap_or(ImgState {
                    frame_index: 0,
                    last_frame_time: None,
                    started_loading: None,
                })
            });

            let mut frame_index = state.as_ref().map(|state| state.frame_index).unwrap_or(0);

            let layout_id = self.interactivity.request_layout(
                global_id,
                inspector_id,
                window,
                cx,
                |mut style, window, cx| {
                    let mut replacement_id = None;

                    match self.source.use_data(
                        self.image_cache
                            .clone()
                            .or_else(|| window.current_image_cache()),
                        window,
                        cx,
                    ) {
                        Some(Ok(data)) => {
                            let frame_count = data.frame_count();
                            let max_frame_index = frame_count.saturating_sub(1);

                            if let Some(state) = &mut state {
                                state.frame_index = state.frame_index.min(max_frame_index);
                                if frame_count > 1 && !cx.reduce_motion() {
                                    // (Zrzur) while the window is on screen, as a browser
                                    // plays a GIF: upstream stopped every animation as
                                    // soon as another window had the focus, and the
                                    // designs stood still beside the window in use
                                    if window.is_visible() {
                                        let current_time = Instant::now();
                                        if let Some(last_frame_time) = state.last_frame_time {
                                            // (Zrzur) as many frames as the time that went by:
                                            // one frame per draw played a 60 fps effect at
                                            // half speed whenever the window drew 30 times a
                                            // second (Maher 2026-12-20: "effects too slow")
                                            let (index, left) = advance_frames(
                                                state.frame_index,
                                                current_time - last_frame_time,
                                                frame_count,
                                                |i| Duration::from(data.delay(i)),
                                            );
                                            state.frame_index = index;
                                            state.last_frame_time = Some(current_time - left);
                                        } else {
                                            state.last_frame_time = Some(current_time);
                                        }
                                    } else {
                                        state.last_frame_time = None;
                                    }
                                } else {
                                    state.last_frame_time = None;
                                }
                                state.started_loading = None;
                                frame_index = state.frame_index;
                            } else if frame_count > 1 && !cx.reduce_motion() {
                                // (Zrzur) an `img` with no id keeps no frame of its own:
                                // it stood on its first frame for ever (decorations,
                                // plates, the Designs page's previews). It plays on one
                                // clock shared by all such pictures, at each frame's time.
                                frame_index = frame_on_shared_clock(&data);
                            }

                            let image_size = data.render_size(frame_index);

                            if style.aspect_ratio.is_none() {
                                style.aspect_ratio = Some(image_size.width / image_size.height);
                            }

                            if let Length::Auto = style.size.width {
                                style.size.width = match style.size.height {
                                    Length::Definite(DefiniteLength::Absolute(abs_length)) => {
                                        let height_px = abs_length.to_pixels(window.rem_size());
                                        Length::Definite(
                                            px(image_size.width.0 * height_px.0
                                                / image_size.height.0)
                                            .into(),
                                        )
                                    }
                                    _ => Length::Definite(image_size.width.into()),
                                };
                            }

                            if let Length::Auto = style.size.height {
                                style.size.height = match style.size.width {
                                    Length::Definite(DefiniteLength::Absolute(abs_length)) => {
                                        let width_px = abs_length.to_pixels(window.rem_size());
                                        Length::Definite(
                                            px(image_size.height.0 * width_px.0
                                                / image_size.width.0)
                                            .into(),
                                        )
                                    }
                                    _ => Length::Definite(image_size.height.into()),
                                };
                            }

                            if data.frame_count() > 1
                                && window.is_visible()
                                && !cx.reduce_motion()
                            {
                                window.request_animation_frame();
                            }
                        }
                        Some(_err) => {
                            if let Some(fallback) = self.style.fallback.as_ref() {
                                let mut element = fallback();
                                replacement_id = Some(element.request_layout(window, cx));
                                layout_state.replacement = Some(element);
                            }
                            if let Some(state) = &mut state {
                                state.started_loading = None;
                            }
                        }
                        None => {
                            if let Some(state) = &mut state {
                                if let Some((started_loading, _)) = state.started_loading {
                                    if started_loading.elapsed() > LOADING_DELAY
                                        && let Some(loading) = self.style.loading.as_ref()
                                    {
                                        let mut element = loading();
                                        replacement_id = Some(element.request_layout(window, cx));
                                        layout_state.replacement = Some(element);
                                    }
                                } else {
                                    let current_view = window.current_view();
                                    let task = window.spawn(cx, async move |cx| {
                                        cx.background_executor().timer(LOADING_DELAY).await;
                                        cx.update(move |_, cx| {
                                            cx.notify(current_view);
                                        })
                                        .ok();
                                    });
                                    state.started_loading = Some((Instant::now(), task));
                                }
                            } else if let Some(loading) = self.style.loading.as_ref() {
                                // (Zrzur) an `img` with no id keeps no clock for the
                                // delay above: its loading view never showed, so a still
                                // that starts to move was gone until its file came in.
                                // It is shown at once.
                                let mut element = loading();
                                replacement_id = Some(element.request_layout(window, cx));
                                layout_state.replacement = Some(element);
                            }
                        }
                    }

                    window.request_layout(style, replacement_id, cx)
                },
            );

            layout_state.frame_index = frame_index;

            ((layout_id, layout_state), state)
        })
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.interactivity.prepaint(
            global_id,
            inspector_id,
            bounds,
            bounds.size,
            window,
            cx,
            |_, _, hitbox, window, cx| {
                if let Some(replacement) = &mut request_layout.replacement {
                    replacement.prepaint(window, cx);
                }

                hitbox
            },
        )
    }

    fn paint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout_state: &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let source = self.source.clone();
        self.interactivity.paint(
            global_id,
            inspector_id,
            bounds,
            hitbox.as_ref(),
            window,
            cx,
            |style, window, cx| {
                if let Some(Ok(data)) = source.use_data(
                    self.image_cache
                        .clone()
                        .or_else(|| window.current_image_cache()),
                    window,
                    cx,
                ) {
                    if data.frame_count() == 0 {
                        return;
                    }
                    let new_bounds = self
                        .style
                        .object_fit
                        .get_bounds(bounds, data.size(layout_state.frame_index));
                    let corner_radii = style.corner_radii.to_pixels(window.rem_size());
                    window
                        .paint_image(
                            bounds,
                            new_bounds,
                            corner_radii,
                            data,
                            layout_state.frame_index,
                            self.style.grayscale,
                        )
                        .log_err();
                } else if let Some(replacement) = &mut layout_state.replacement {
                    replacement.paint(window, cx);
                }
            },
        )
    }
}

impl Styled for Img {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.interactivity.base_style
    }
}

impl InteractiveElement for Img {
    fn interactivity(&mut self) -> &mut Interactivity {
        &mut self.interactivity
    }
}

impl StatefulInteractiveElement for Img {}

impl ImageSource {
    pub(crate) fn use_data(
        &self,
        cache: Option<AnyImageCache>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        match self {
            ImageSource::Resource(resource) => {
                if let Some(cache) = cache {
                    cache.load(resource, window, cx)
                } else {
                    window.use_asset::<ImgResourceLoader>(resource, cx)
                }
            }
            ImageSource::Custom(loading_fn) => loading_fn(window, cx),
            ImageSource::Render(data) => Some(Ok(data.to_owned())),
            ImageSource::Image(data) => {
                let result = window.use_asset::<AssetLogger<ImageDecoder>>(data, cx);
                if let Some(Ok(image)) = &result {
                    code_images::used(data, image, window, cx);
                }
                result
            }
        }
    }

    pub(crate) fn get_data(
        &self,
        cache: Option<AnyImageCache>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        match self {
            ImageSource::Resource(resource) => {
                if let Some(cache) = cache {
                    cache.load(resource, window, cx)
                } else {
                    window.get_asset::<ImgResourceLoader>(resource, cx)
                }
            }
            ImageSource::Custom(loading_fn) => loading_fn(window, cx),
            ImageSource::Render(data) => Some(Ok(data.to_owned())),
            ImageSource::Image(data) => window.get_asset::<AssetLogger<ImageDecoder>>(data, cx),
        }
    }

    /// Remove this image source from the asset system
    pub fn remove_asset(&self, cx: &mut App) {
        match self {
            ImageSource::Resource(resource) => {
                cx.remove_asset::<ImgResourceLoader>(resource);
            }
            ImageSource::Custom(_) | ImageSource::Render(_) => {}
            ImageSource::Image(data) => cx.remove_asset::<AssetLogger<ImageDecoder>>(data),
        }
    }

    /// Check whether this image source is present in the asset system (loading
    /// or loaded), without fetching it.
    #[cfg(any(test, feature = "test-support"))]
    pub fn is_asset_cached(&self, cx: &App) -> bool {
        match self {
            ImageSource::Resource(resource) => cx.has_asset::<ImgResourceLoader>(resource),
            ImageSource::Custom(_) | ImageSource::Render(_) => false,
            ImageSource::Image(data) => cx.has_asset::<AssetLogger<ImageDecoder>>(data),
        }
    }
}

/// (Zrzur) Pictures made in code (img(Arc<Image>): the app's SVG icons,
/// drawings, previews) are decoded into GPUI's asset store, which never let
/// one go: every new drawing (a theme, a hover state, the Designs page's sky
/// at each count of lit birds, 6 MB each) stayed decoded, and in the GPU
/// atlas, for the life of the app. This keeps a budget over them: once the
/// decoded total passes it, those not drawn for a while (and not claimed with
/// Image::claim_asset) are removed from the store and the atlases. One drawn
/// again is decoded again.
pub(crate) mod code_images {
    use super::{AssetLogger, ImageDecoder};
    use crate::{App, Global, Image, RenderImage, Window};
    use gpui_util::collections::FxHashMap;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    /// Decoded bytes of code-made pictures kept before old ones are let go
    const BUDGET: usize = 12 * 1024 * 1024;
    /// One drawn this recently is on screen
    const IN_USE: Duration = Duration::from_millis(2000);
    /// A big one (the Designs sky, 6 MB) not drawn for this long goes even
    /// under the budget: leaving a page gives its drawings back
    const BIG: usize = 1024 * 1024;
    const STALE: Duration = Duration::from_secs(10);
    /// How often the big ones are looked at while other pictures are drawn
    const LOOK_EVERY: Duration = Duration::from_secs(5);

    struct Entry {
        source: Arc<Image>,
        image: Arc<RenderImage>,
        used: Instant,
        bytes: usize,
    }

    #[derive(Default)]
    struct CodeImages {
        items: FxHashMap<u64, Entry>,
        total: usize,
        sweep_pending: bool,
        looked: Option<Instant>,
    }

    impl Global for CodeImages {}

    fn bytes_of(image: &RenderImage) -> usize {
        (0..image.frame_count())
            .map(|i| {
                let s = image.size(i);
                s.width.0.max(0) as usize * s.height.0.max(0) as usize * 4
            })
            .sum::<usize>()
            .max(1)
    }

    pub(super) static HELD: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    pub(crate) fn used(source: &Arc<Image>, image: &Arc<RenderImage>, window: &mut Window, cx: &mut App) {
        let now = Instant::now();
        let this = cx.default_global::<CodeImages>();
        match this.items.get_mut(&source.id) {
            Some(e) if e.image.id == image.id => e.used = now,
            _ => {
                let bytes = bytes_of(image);
                if let Some(old) = this.items.insert(source.id, Entry { source: source.clone(), image: image.clone(), used: now, bytes }) {
                    this.total = this.total.saturating_sub(old.bytes);
                }
                this.total += bytes;
            }
        }
        HELD.store(this.total, std::sync::atomic::Ordering::Relaxed);
        let look = this.looked.is_none_or(|t| now.duration_since(t) > LOOK_EVERY);
        if look {
            this.looked = Some(now);
        }
        let stale_big = look && this.items.values().any(|e| e.bytes >= BIG && now.duration_since(e.used) > STALE);
        if (this.total > BUDGET || stale_big) && !this.sweep_pending {
            this.sweep_pending = true;
            window.on_next_frame(|window, cx| sweep(window, cx));
        }
    }

    fn sweep(window: &mut Window, cx: &mut App) {
        let now = Instant::now();
        let claimed: Vec<u64> = cx
            .try_global::<crate::platform::ImageAssetClaims>()
            .map(|c| c.0.keys().copied().collect())
            .unwrap_or_default();
        let this = cx.default_global::<CodeImages>();
        this.sweep_pending = false;
        let mut old: Vec<(Instant, u64)> = this
            .items
            .iter()
            .filter(|(k, e)| now.duration_since(e.used) > IN_USE && !claimed.contains(k))
            .map(|(k, e)| (e.used, *k))
            .collect();
        old.sort_unstable();
        let mut gone = Vec::new();
        for (used, key) in old {
            let big_and_stale = this.items.get(&key).is_some_and(|e| e.bytes >= BIG) && now.duration_since(used) > STALE;
            if this.total <= BUDGET * 3 / 4 && !big_and_stale {
                continue;
            }
            if let Some(e) = this.items.remove(&key) {
                this.total = this.total.saturating_sub(e.bytes);
                gone.push(e);
            }
        }
        HELD.store(this.total, std::sync::atomic::Ordering::Relaxed);
        for e in gone {
            cx.remove_asset::<AssetLogger<ImageDecoder>>(&e.source);
            cx.drop_image(e.image, Some(&mut *window));
        }
    }
}

/// (Zrzur) Decoded bytes of pictures made in code held now (memory report)
pub fn code_images_held_bytes() -> usize {
    code_images::HELD.load(std::sync::atomic::Ordering::Relaxed)
}

#[derive(Clone)]
enum ImageDecoder {}

impl Asset for ImageDecoder {
    type Source = Arc<Image>;
    type Output = Result<Arc<RenderImage>, ImageCacheError>;

    fn load(
        source: Self::Source,
        cx: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        let renderer = cx.svg_renderer();
        async move { source.to_image_data(renderer).map_err(Into::into) }
    }
}

/// An image loader for the GPUI asset system
#[derive(Clone)]
pub enum ImageAssetLoader {}

impl Asset for ImageAssetLoader {
    type Source = Resource;
    type Output = Result<Arc<RenderImage>, ImageCacheError>;

    fn load(
        source: Self::Source,
        cx: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        let client = cx.http_client();
        // TODO: Can we make SVGs always rescale?
        // let scale_factor = cx.scale_factor();
        let svg_renderer = cx.svg_renderer();
        let asset_source = cx.asset_source().clone();
        async move {
            let soft = is_soft(&source);
            let (source, fit) = split_fit(source);
            let bytes = match source.clone() {
                Resource::Path(path) => read_local_image(&path, MAX_LOCAL_IMAGE_BYTES)?,
                Resource::Uri(uri) => {
                    fetch_remote_image(client, &uri, MAX_REMOTE_IMAGE_BYTES).await?
                }
                Resource::Embedded(path) => {
                    let data = asset_source.load(&path).ok().flatten();
                    if let Some(data) = data {
                        data.to_vec()
                    } else {
                        return Err(ImageCacheError::Asset(
                            format!("Embedded resource not found: {}", path).into(),
                        ));
                    }
                }
            };

            if let Ok(format) = image::guess_format(&bytes) {
                let mut data = match format {
                    ImageFormat::Gif => decode_gif_image_fit(&bytes, fit)?,
                    ImageFormat::WebP => decode_webp_image_fit(&bytes, fit)?,
                    // (Zrzur) an APNG plays
                    ImageFormat::Png => crate::platform::decode_png_image_fit(&bytes, fit)?,
                    _ => decode_static_image_fit(&bytes, format, fit)?,
                };

                if soft {
                    for frame in data.iter_mut() {
                        soften_edges(frame.buffer_mut());
                    }
                }
                Ok(Arc::new(RenderImage::new(data)))
            } else {
                svg_renderer
                    .render_single_frame(&bytes, 1.0)
                    .map_err(Into::into)
            }
        }
    }
}

/// (Zrzur) The fragment a picture's address may end with: `#zrzur-fit=<w>x<h>`
/// (device pixels the drawn picture covers). The loader decodes it scaled down
/// to that size and fetches the address without the fragment. The fragment
/// stays in the resource, so each size is cached on its own.
pub const IMAGE_FIT_FRAGMENT: &str = "#zrzur-fit=";

/// (Zrzur) After the size of [`IMAGE_FIT_FRAGMENT`]: the picture fades out
/// towards its own edges, so art drawn up to them does not end in a straight cut.
pub const IMAGE_SOFT_HINT: &str = "~soft";

fn is_soft(source: &Resource) -> bool {
    match source {
        Resource::Uri(uri) => uri.as_ref().ends_with(IMAGE_SOFT_HINT),
        Resource::Path(path) => path.to_str().is_some_and(|p| p.ends_with(IMAGE_SOFT_HINT)),
        Resource::Embedded(_) => false,
    }
}

/// The fade of [`IMAGE_SOFT_HINT`] and the rounding of its corners, as shares
/// of the picture's width.
const SOFT_EDGE: f32 = 0.0325;
const SOFT_CORNER: f32 = 0.125;

fn soften_edges(image: &mut image::RgbaImage) {
    let (w, h) = image.dimensions();
    let edge = (w as f32 * SOFT_EDGE).max(1.);
    let corner = (w as f32 * SOFT_CORNER).max(edge);
    // how far inside the nearest side a pixel lies
    let side = |at: u32, of: u32| at.min(of - 1 - at) as f32 + 0.5;
    for (y, row) in image.rows_mut().enumerate() {
        let down = side(y as u32, h);
        for (x, pixel) in row.enumerate() {
            let across = side(x as u32, w);
            let inside = if down < corner && across < corner {
                corner - (corner - across).hypot(corner - down)
            } else {
                down.min(across)
            };
            if inside < edge {
                // eased, so that no line shows where the fade ends
                let t = (inside / edge).max(0.);
                let keep = t * t * (3. - 2. * t);
                pixel.0[3] = (pixel.0[3] as f32 * keep).round() as u8;
            }
        }
    }
}

fn split_fit(source: Resource) -> (Resource, crate::ImageFit) {
    if let Resource::Uri(uri) = &source
        && let Some((base, hint)) = uri.as_ref().rsplit_once(IMAGE_FIT_FRAGMENT)
        && let Some((w, h)) = hint.trim_end_matches(IMAGE_SOFT_HINT).split_once('x')
        && let (Ok(w), Ok(h)) = (w.parse::<u32>(), h.parse::<u32>())
    {
        return (Resource::Uri(SharedUri::from(base.to_owned())), Some((w, h)));
    }
    // (Zrzur) a file of the person's own the same way
    if let Resource::Path(path) = &source
        && let Some((base, hint)) = path.to_str().and_then(|p| p.rsplit_once(IMAGE_FIT_FRAGMENT))
        && let Some((w, h)) = hint.trim_end_matches(IMAGE_SOFT_HINT).split_once('x')
        && let (Ok(w), Ok(h)) = (w.parse::<u32>(), h.parse::<u32>())
    {
        return (Resource::Path(Path::new(base).into()), Some((w, h)));
    }
    (source, None)
}

fn read_local_image(path: &Path, max_bytes: u64) -> Result<Vec<u8>, ImageCacheError> {
    let too_large = || {
        io::Error::new(
            io::ErrorKind::FileTooLarge,
            format!(
                "image file {} exceeds the limit of {max_bytes} bytes",
                path.display()
            ),
        )
    };

    // Opening a named pipe can block forever, so check the file type first.
    let metadata = fs::metadata(path)?;
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("image path {} is not a regular file", path.display()),
        )
        .into());
    }
    if metadata.len() > max_bytes {
        return Err(too_large().into());
    }

    // The file can grow after the metadata check, so cap the read too.
    let file = fs::File::open(path)?;
    let bytes = read_at_most(file, max_bytes, metadata.len() as usize)?.ok_or_else(too_large)?;
    Ok(bytes)
}

/// Returns `None` if `reader` holds more than `max_bytes`. Reads at most one byte past the limit.
fn read_at_most(
    reader: impl io::Read,
    max_bytes: u64,
    capacity: usize,
) -> io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::with_capacity(capacity);
    reader.take(max_bytes + 1).read_to_end(&mut bytes)?;
    Ok((bytes.len() as u64 <= max_bytes).then_some(bytes))
}

async fn fetch_remote_image(
    client: Arc<dyn HttpClient>,
    uri: &SharedUri,
    max_bytes: u64,
) -> Result<Vec<u8>, ImageCacheError> {
    use anyhow::Context as _;

    let too_large = || {
        ImageCacheError::from(anyhow!(
            "image at {uri} exceeds the limit of {max_bytes} bytes"
        ))
    };

    let request = Request::get(uri.as_ref())
        .follow_redirects(RedirectPolicy::FollowAll)
        .timeout(REMOTE_IMAGE_TIMEOUT)
        .body(AsyncBody::default())
        .with_context(|| format!("building image request for {uri:?}"))?;
    let mut response = client
        .send(request)
        .await
        .with_context(|| format!("loading image asset from {uri:?}"))?;

    if !response.status().is_success() {
        let mut body = Vec::new();
        response
            .body_mut()
            .take(MAX_ERROR_BODY_BYTES)
            .read_to_end(&mut body)
            .await?;
        let mut body = String::from_utf8_lossy(&body).into_owned();
        let first_line = body.lines().next().unwrap_or("").trim_end();
        body.truncate(first_line.len());
        return Err(ImageCacheError::BadStatus {
            uri: uri.clone(),
            status: response.status(),
            body,
        });
    }

    // The header can be missing or wrong, so the capped read below still enforces the limit.
    let content_length = response
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok());
    if content_length.is_some_and(|length| length > max_bytes) {
        return Err(too_large());
    }

    let mut body = Vec::new();
    response
        .body_mut()
        .take(max_bytes + 1)
        .read_to_end(&mut body)
        .await?;
    if body.len() as u64 > max_bytes {
        return Err(too_large());
    }
    Ok(body)
}

/// An error that can occur when interacting with the image cache.
#[derive(Debug, Error, Clone)]
pub enum ImageCacheError {
    /// Some other kind of error occurred
    #[error("error: {0}")]
    Other(#[from] Arc<anyhow::Error>),
    /// An error that occurred while reading the image from disk.
    #[error("IO error: {0}")]
    Io(Arc<std::io::Error>),
    /// An error that occurred while processing an image.
    #[error("unexpected http status for {uri}: {status}, body: {body}")]
    BadStatus {
        /// The URI of the image.
        uri: SharedUri,
        /// The HTTP status code.
        status: http_client::StatusCode,
        /// The HTTP response body.
        body: String,
    },
    /// An error that occurred while processing an asset.
    #[error("asset error: {0}")]
    Asset(SharedString),
    /// An error that occurred while processing an image.
    #[error("image error: {0}")]
    Image(Arc<ImageError>),
    /// An error that occurred while processing an SVG.
    #[error("svg error: {0}")]
    Usvg(Arc<usvg::Error>),
}

impl From<anyhow::Error> for ImageCacheError {
    fn from(value: anyhow::Error) -> Self {
        Self::Other(Arc::new(value))
    }
}

impl From<io::Error> for ImageCacheError {
    fn from(value: io::Error) -> Self {
        Self::Io(Arc::new(value))
    }
}

impl From<usvg::Error> for ImageCacheError {
    fn from(value: usvg::Error) -> Self {
        Self::Usvg(Arc::new(value))
    }
}

impl From<image::ImageError> for ImageCacheError {
    fn from(value: image::ImageError) -> Self {
        Self::Image(Arc::new(value))
    }
}

/// (Zrzur) The frame an animated picture with no element state shows now:
/// its place in its own loop on a clock that started with the app.
fn frame_on_shared_clock(data: &RenderImage) -> usize {
    static CLOCK: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let count = data.frame_count();
    let total: Duration = (0..count).map(|i| Duration::from(data.delay(i))).sum();
    if count <= 1 || total.is_zero() {
        return 0;
    }
    let elapsed = CLOCK.get_or_init(std::time::Instant::now).elapsed();
    let mut at = Duration::from_nanos((elapsed.as_nanos() % total.as_nanos()) as u64);
    for i in 0..count {
        let d = Duration::from(data.delay(i));
        if at < d {
            return i;
        }
        at -= d;
    }
    count - 1
}

/// (Zrzur) The frame to show after `elapsed` from the start of frame `index`
/// (each frame lasting `delay(i)`), and the time already spent in it. A
/// frame with no delay lasts one draw. Past a whole loop the clock starts
/// again from the frame reached (a window that was away long).
#[doc(hidden)]
pub fn advance_frames(mut index: usize, mut elapsed: Duration, frame_count: usize, delay: impl Fn(usize) -> Duration) -> (usize, Duration) {
    if frame_count <= 1 {
        return (0, Duration::ZERO);
    }
    let mut steps = 0;
    loop {
        let d = delay(index);
        if d.is_zero() {
            return ((index + 1) % frame_count, Duration::ZERO);
        }
        if elapsed < d {
            return (index, elapsed);
        }
        elapsed -= d;
        index = (index + 1) % frame_count;
        steps += 1;
        if steps >= frame_count {
            return (index, Duration::ZERO);
        }
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn animations_keep_their_own_time() {
        let ms = |n| Duration::from_millis(n);
        let d = |_| ms(16);
        // 50 ms at 16 ms a frame: three frames on, 2 ms into the fourth
        assert_eq!(super::advance_frames(0, ms(50), 10, d), (3, ms(2)));
        // wraps around the loop
        assert_eq!(super::advance_frames(9, ms(20), 10, d), (0, ms(4)));
        // away for long: no catching up past one loop
        assert_eq!(super::advance_frames(0, ms(10_000), 10, d).1, Duration::ZERO);
        // no delay: one frame a draw
        assert_eq!(super::advance_frames(2, ms(50), 10, |_| Duration::ZERO), (3, Duration::ZERO));
    }
    use super::*;
    use crate::{IntoElement, ParentElement as _, TestAppContext, canvas, div, point, px, size};
    use image::{Frame, ImageBuffer, Rgba};
    use smallvec::SmallVec;

    const TEST_IMG_ID: &str = "test-img";

    fn test_image(frame_count: usize) -> Arc<RenderImage> {
        let frame = Frame::new(ImageBuffer::from_pixel(1, 1, Rgba([0, 0, 0, 0])));
        Arc::new(RenderImage::new(SmallVec::from_iter(
            (0..frame_count).map(|_| frame.clone()),
        )))
    }

    fn test_image_with_size(width: u32, height: u32) -> Arc<RenderImage> {
        let frame = Frame::new(ImageBuffer::from_pixel(width, height, Rgba([0, 0, 0, 0])));
        Arc::new(RenderImage::new(SmallVec::from_elem(frame, 1)))
    }

    /// Overwrites the cached `frame_index` of the sibling `img` during paint.
    fn seed_frame_index(frame_index: usize) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                window.with_global_id(TEST_IMG_ID.into(), |id, window| {
                    window.with_element_state::<ImgState, _>(id, |state, _| {
                        let mut state = state.expect("img state should be initialized");
                        state.frame_index = frame_index;
                        ((), state)
                    });
                });
            },
        )
    }

    #[gpui::test]
    fn zero_frame_image_does_not_panic_on_paint(cx: &mut TestAppContext) {
        cx.add_empty_window()
            .draw(point(px(0.), px(0.)), size(px(100.), px(100.)), |_, _| {
                img(ImageSource::Render(test_image(0))).into_any_element()
            });
    }

    #[gpui::test]
    fn image_object_fit_cover_crops_to_element_bounds(cx: &mut TestAppContext) {
        let window = cx.add_empty_window();
        let image = test_image_with_size(200, 100);
        window.draw(point(px(0.), px(0.)), size(px(100.), px(100.)), |_, _| {
            img(ImageSource::Render(image.clone()))
                .size_full()
                .object_fit(ObjectFit::Fill)
                .into_any_element()
        });
        let full_tile_bounds = window.update(|window, _| {
            window
                .rendered_frame
                .scene
                .polychrome_sprites
                .last()
                .expect("fill image should paint a sprite")
                .tile
                .bounds
        });

        window.draw(point(px(10.), px(20.)), size(px(100.), px(100.)), |_, _| {
            img(ImageSource::Render(image))
                .size_full()
                .object_fit(ObjectFit::Cover)
                .into_any_element()
        });

        let (rendered_bounds, rendered_tile_bounds, scale_factor) = window.update(|window, _| {
            let sprite = window
                .rendered_frame
                .scene
                .polychrome_sprites
                .last()
                .expect("cover image should paint a sprite");
            (sprite.bounds, sprite.tile.bounds, window.scale_factor())
        });
        assert_eq!(
            rendered_bounds,
            Bounds {
                origin: point(px(10.).scale(scale_factor), px(20.).scale(scale_factor)),
                size: size(px(100.).scale(scale_factor), px(100.).scale(scale_factor)),
            }
        );
        assert_eq!(
            (
                rendered_tile_bounds.origin.x.0 - full_tile_bounds.origin.x.0,
                rendered_tile_bounds.origin.y.0 - full_tile_bounds.origin.y.0,
                rendered_tile_bounds.size.width.0,
                rendered_tile_bounds.size.height.0,
            ),
            (50, 0, 100, 100),
        );
    }

    #[gpui::test]
    fn explicit_aspect_ratio_is_not_overridden_by_intrinsic_ratio(cx: &mut TestAppContext) {
        let window = cx.add_empty_window();

        // A portrait image in a square container
        window.draw(point(px(0.), px(0.)), size(px(100.), px(100.)), |_, _| {
            div()
                .size(px(100.))
                .overflow_hidden()
                .child(
                    img(ImageSource::Render(test_image_with_size(100, 200)))
                        .size_full()
                        .aspect_square()
                        .object_fit(ObjectFit::Contain),
                )
                .into_any_element()
        });

        let (rendered_bounds, scale_factor) = window.update(|window, _| {
            let sprite = window
                .rendered_frame
                .scene
                .polychrome_sprites
                .last()
                .expect("contained image should paint a sprite");
            (sprite.bounds, window.scale_factor())
        });

        // The element stays 100x100, so the image is letterboxed horizontally
        assert_eq!(
            rendered_bounds,
            Bounds {
                origin: point(px(25.).scale(scale_factor), px(0.).scale(scale_factor)),
                size: size(px(50.).scale(scale_factor), px(100.).scale(scale_factor)),
            }
        );
    }

    #[gpui::test]
    fn image_object_fit_cover_clamps_corner_radii_to_visible_bounds(cx: &mut TestAppContext) {
        let window = cx.add_empty_window();
        window.draw(point(px(0.), px(0.)), size(px(100.), px(100.)), |_, _| {
            img(ImageSource::Render(test_image_with_size(200, 100)))
                .size_full()
                .rounded(px(100.))
                .object_fit(ObjectFit::Cover)
                .into_any_element()
        });

        let (corner_radius, expected_corner_radius) = window.update(|window, _| {
            (
                window
                    .rendered_frame
                    .scene
                    .polychrome_sprites
                    .last()
                    .map(|sprite| sprite.corner_radii.top_left),
                px(50.).scale(window.scale_factor()),
            )
        });
        assert_eq!(corner_radius, Some(expected_corner_radius));
    }

    #[gpui::test]
    fn stale_frame_index_is_clamped_when_image_changes(cx: &mut TestAppContext) {
        let window = cx.add_empty_window();

        // Assert that a cached frame_index from a previous multi-frame image
        // does not cause an out-of-bounds panic when the image is replaced
        // with one that has fewer frames.
        window.draw(point(px(0.), px(0.)), size(px(100.), px(100.)), |_, _| {
            div()
                .child(img(ImageSource::Render(test_image(5))).id(TEST_IMG_ID))
                .child(seed_frame_index(4))
                .into_any_element()
        });
        window.draw(point(px(0.), px(0.)), size(px(100.), px(100.)), |_, _| {
            img(ImageSource::Render(test_image(1)))
                .id(TEST_IMG_ID)
                .into_any_element()
        });
    }

    const CRATE_MANIFEST_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");

    fn io_error_kind(result: Result<Vec<u8>, ImageCacheError>) -> io::ErrorKind {
        match result {
            Err(ImageCacheError::Io(error)) => error.kind(),
            other => panic!("expected an IO error, got {other:?}"),
        }
    }

    #[test]
    fn local_image_within_limit_is_read() {
        let path = Path::new(CRATE_MANIFEST_PATH);
        let length = fs::metadata(path).expect("manifest should exist").len();
        let bytes = read_local_image(path, length).expect("file at the limit should be read");
        assert_eq!(bytes.len() as u64, length);
    }

    #[test]
    fn local_image_over_limit_is_rejected() {
        let path = Path::new(CRATE_MANIFEST_PATH);
        let length = fs::metadata(path).expect("manifest should exist").len();
        assert_eq!(
            io_error_kind(read_local_image(path, length - 1)),
            io::ErrorKind::FileTooLarge
        );
    }

    struct UnreadableReader;

    impl io::Read for UnreadableReader {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            panic!("reader should not be read")
        }
    }

    #[test]
    fn local_read_stops_one_byte_past_the_limit() {
        let at_limit = io::Cursor::new(vec![0; 16]);
        let bytes = read_at_most(at_limit, 16, 0).expect("read should succeed");
        assert_eq!(bytes.map(|bytes| bytes.len()), Some(16));

        let over_limit = io::Cursor::new(vec![0; 17]).chain(UnreadableReader);
        let bytes = read_at_most(over_limit, 16, 0).expect("read should succeed");
        assert!(bytes.is_none());
    }

    #[test]
    fn local_image_must_be_a_regular_file() {
        assert_eq!(
            io_error_kind(read_local_image(
                Path::new(env!("CARGO_MANIFEST_DIR")),
                MAX_LOCAL_IMAGE_BYTES
            )),
            io::ErrorKind::InvalidInput
        );

        #[cfg(unix)]
        assert_eq!(
            io_error_kind(read_local_image(
                Path::new("/dev/zero"),
                MAX_LOCAL_IMAGE_BYTES
            )),
            io::ErrorKind::InvalidInput
        );
    }

    #[cfg(not(target_family = "wasm"))]
    mod remote {
        use super::*;
        use futures::{AsyncRead, executor::block_on};
        use http_client::{FakeHttpClient, RequestTimeout, Response};
        use std::{pin::Pin, task::Poll};

        fn test_uri() -> SharedUri {
            SharedUri::from("https://example.com/image.png")
        }

        fn client_with_response(
            status: u16,
            content_length: Option<u64>,
            body: impl Fn() -> AsyncBody + Send + Sync + 'static,
        ) -> Arc<dyn HttpClient> {
            let body = Arc::new(body);
            FakeHttpClient::create(move |_| {
                let body = body.clone();
                async move {
                    let mut response = Response::builder().status(status);
                    if let Some(content_length) = content_length {
                        response = response.header(CONTENT_LENGTH, content_length);
                    }
                    Ok(response.body(body())?)
                }
            })
        }

        fn assert_too_large(result: Result<Vec<u8>, ImageCacheError>) {
            match result {
                Err(ImageCacheError::Other(error)) => {
                    assert!(error.to_string().contains("exceeds the limit"), "{error}")
                }
                other => panic!("expected a size limit error, got {other:?}"),
            }
        }

        struct UnreadableBody;

        impl AsyncRead for UnreadableBody {
            fn poll_read(
                self: Pin<&mut Self>,
                _: &mut std::task::Context<'_>,
                _: &mut [u8],
            ) -> Poll<io::Result<usize>> {
                panic!("body should not be read")
            }
        }

        /// A body that panics if read past `prefix`. A broken read cap then fails the test
        /// instead of exhausting memory.
        fn prefix_then_unreadable(prefix: Vec<u8>) -> AsyncBody {
            AsyncBody::from_reader(futures::AsyncReadExt::chain(
                futures::io::Cursor::new(prefix),
                UnreadableBody,
            ))
        }

        #[test]
        fn reading_stops_one_byte_past_the_limit() {
            let client = client_with_response(200, None, || prefix_then_unreadable(vec![0; 1025]));
            assert_too_large(block_on(fetch_remote_image(client, &test_uri(), 1024)));
        }

        #[test]
        fn body_at_limit_is_accepted() {
            let limit = 16;
            let client = client_with_response(200, None, move || {
                AsyncBody::from_reader(futures::io::Cursor::new(vec![0; limit]))
            });
            let body = block_on(fetch_remote_image(client, &test_uri(), limit as u64))
                .expect("body at the limit should be accepted");
            assert_eq!(body.len(), limit);
        }

        #[test]
        fn oversized_content_length_is_rejected_before_reading() {
            let client =
                client_with_response(200, Some(1025), || AsyncBody::from_reader(UnreadableBody));
            assert_too_large(block_on(fetch_remote_image(client, &test_uri(), 1024)));
        }

        #[test]
        fn failure_status_reports_first_line_of_body() {
            let client = client_with_response(404, None, || {
                AsyncBody::from(b"not found\nmore details".as_slice())
            });
            match block_on(fetch_remote_image(client, &test_uri(), 1024)) {
                Err(ImageCacheError::BadStatus { uri, status, body }) => {
                    assert_eq!(uri, test_uri());
                    assert_eq!(status.as_u16(), 404);
                    assert_eq!(body, "not found");
                }
                other => panic!("expected a bad status error, got {other:?}"),
            }

            let client = client_with_response(500, None, || {
                prefix_then_unreadable(vec![b'a'; MAX_ERROR_BODY_BYTES as usize])
            });
            match block_on(fetch_remote_image(client, &test_uri(), 1024)) {
                Err(ImageCacheError::BadStatus { status, body, .. }) => {
                    assert_eq!(status.as_u16(), 500);
                    assert_eq!(body.len() as u64, MAX_ERROR_BODY_BYTES);
                }
                other => panic!("expected a bad status error, got {other:?}"),
            }
        }

        #[test]
        fn remote_image_request_has_timeout() {
            let timeout = Arc::new(std::sync::Mutex::new(None));
            let client = FakeHttpClient::create({
                let timeout = timeout.clone();
                move |request| {
                    *timeout.lock().unwrap() =
                        request.extensions().get::<RequestTimeout>().cloned();
                    async {
                        Ok(Response::builder()
                            .status(200)
                            .body(AsyncBody::from(vec![0]))?)
                    }
                }
            });
            block_on(fetch_remote_image(client, &test_uri(), 1024)).unwrap();
            assert_eq!(
                *timeout.lock().unwrap(),
                Some(RequestTimeout(REMOTE_IMAGE_TIMEOUT))
            );
        }
    }
}
