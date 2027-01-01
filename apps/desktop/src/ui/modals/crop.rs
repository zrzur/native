//! The web's crop dialog: `components/modal/modals/CropProcess.tsx`
//! (`cropProcess`, `CropModal`) with `ui/components/design/ImageCropper.tsx`
//! and `ui/components/utils/cropProcessor.ts`.
//!
//! A picked picture is shown fitted into the dialog (at most 400 x 420, never
//! enlarged), dimmed outside the crop area; the area keeps the ratio (or is
//! free in "Freeform"), moves by dragging and resizes by its handles. "Crop"
//! cuts the area out of the full picture, scales it to `max_width`, encodes it
//! and hands the new file on. GIFs and animated WebPs are passed on uncropped,
//! as on the web.
//!
//! Callers keep their `PathBuf` flow: [`crop_then`] calls `done` with the path
//! of the cropped file (written to a fresh folder under the temp dir, keeping
//! the picked file's name) or with the picked path itself for an animation.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{
    App, AppContext as _, Bounds, Context, CursorStyle, Entity, FontWeight, Hsla,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement,
    Pixels, Point, Render, SharedString, Styled, Window, canvas, div, img, point,
    prelude::FluentBuilder, px, size,
};
use zrzur_i18n::t;

use super::frame::{self, Action, Frame, Size};
use crate::ui::settings::parts;
use crate::ui::{arg, colors, tf};

/// `MIN_SIZE`: px, in displayed space.
const MIN_SIZE: f32 = 32.;
/// `MAX_STAGE_HEIGHT`.
const MAX_STAGE_HEIGHT: f32 = 420.;
/// The stage's width before the picture is measured: the dialog's body
/// (`md` 440 less 2 x 20 padding).
const STAGE_WIDTH: f32 = 400.;

/// `CropProcessOptions` (plus the `maxSize` FileInput passes on).
#[derive(Clone, Debug)]
pub struct CropOptions {
    pub ratio: f32,
    pub ratio_label: SharedString,
    pub allow_mode_toggle: bool,
    pub circular_mask: bool,
    pub title: Option<SharedString>,
    pub max_width: Option<u32>,
    pub max_size: Option<u64>,
}

impl CropOptions {
    pub fn new(ratio: f32, ratio_label: impl Into<SharedString>) -> Self {
        Self {
            ratio,
            ratio_label: ratio_label.into(),
            allow_mode_toggle: true,
            circular_mask: false,
            title: None,
            max_width: None,
            max_size: None,
        }
    }
    /// `allowModeToggle: false`
    pub fn fixed(mut self) -> Self {
        self.allow_mode_toggle = false;
        self
    }
    /// `circularMask: true`
    pub fn circle(mut self) -> Self {
        self.circular_mask = true;
        self
    }
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }
    pub fn max_width(mut self, w: u32) -> Self {
        self.max_width = Some(w);
        self
    }
    /// The upload limit of the file's tag (0 = none).
    pub fn max_size(mut self, bytes: u64) -> Self {
        self.max_size = (bytes > 0).then_some(bytes);
        self
    }

    /// EmojiList: `{ ratio: 1, ratioLabel: Square, dialogTitle: Crop emoji }`
    pub fn emoji() -> Self {
        Self::new(1., t("Square").into_owned()).title(t("Crop emoji").into_owned())
    }
    /// UserProfileEditor `avatarCrop`
    pub fn avatar() -> Self {
        Self::new(1., t("Square").into_owned())
            .fixed()
            .circle()
            .title(t("Crop avatar").into_owned())
    }
    /// UserProfileEditor `bannerCrop`: 680 / 240
    pub fn profile_banner() -> Self {
        Self::new(680. / 240., t("Banner").into_owned())
            .fixed()
            .title(t("Crop banner").into_owned())
    }
    /// server Overview: the icon
    pub fn server_icon() -> Self {
        Self::new(1., t("Square").into_owned())
            .fixed()
            .title(t("Crop server icon").into_owned())
    }
    /// server Overview: the banner (16:9, at most 2560 wide; the web encodes
    /// WebP 0.92, here PNG or the source's JPEG)
    pub fn server_banner() -> Self {
        Self::new(16. / 9., t("Banner").into_owned())
            .fixed()
            .title(t("Crop server banner").into_owned())
            .max_width(2560)
    }
}

type Done = Rc<dyn Fn(PathBuf, &mut Window, &mut App)>;

/// `cropProcess(options)(files, resolve, maxSize)`: a GIF or an animated
/// WebP goes straight to `done`; anything else opens the crop dialog, whose
/// "Crop" calls `done` with the cropped file. Cancel calls nothing.
pub fn crop_then(
    path: PathBuf,
    options: CropOptions,
    window: &mut Window,
    cx: &mut App,
    done: impl Fn(PathBuf, &mut Window, &mut App) + 'static,
) {
    if is_animation(&path) {
        done(path, window, cx);
        return;
    }
    open(path, options, window, cx, Rc::new(done));
}

/// The crop dialog on screen, if one is: a new crop replaces it, never
/// stacks over it (the dialog holds the only strong handle, so this is
/// gone once it closes).
struct OpenCrop(gpui::WeakEntity<CropModal>);
impl gpui::Global for OpenCrop {}

fn open(
    path: PathBuf,
    options: CropOptions,
    window: &mut Window,
    cx: &mut App,
    done: Done,
) -> Entity<CropModal> {
    let natural = image::image_dimensions(&path)
        .ok()
        .filter(|(w, h)| *w > 0 && *h > 0);
    if cx
        .try_global::<OpenCrop>()
        .is_some_and(|o| o.0.upgrade().is_some())
    {
        // a crop dialog is modal: when one is open it is the top dialog
        frame::close(window, cx);
    }
    let view = cx.new(|_| CropModal::new(path, options, natural, done));
    cx.set_global(OpenCrop(view.downgrade()));
    frame::open(window, cx, Size::Md, false, view.clone());
    // `dlg crop` presses "Crop", `dlg move <dx> <dy>` moves the area
    let target = view.downgrade();
    super::set_dev_target(cx, move |cmd, arg, window, cx| {
        let _ = target.update(cx, |this, cx| match cmd {
            "crop" => this.confirm(window, cx),
            "move" => {
                let mut it = arg.split_whitespace().filter_map(|n| n.parse::<f32>().ok());
                let (dx, dy) = (it.next().unwrap_or(0.), it.next().unwrap_or(0.));
                let r = this.rect;
                this.rect = this.clamp(Rect {
                    x: r.x + dx,
                    y: r.y + dy,
                    ..r
                });
                cx.notify();
            }
            _ => {}
        });
    });
    view
}

/// `file.type === "image/gif"`, or `isAnimatedWebP(file)`: the `VP8X`
/// header with its animation flag.
fn is_animation(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 21];
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let n = f.read(&mut head).unwrap_or(0);
    let head = &head[..n];
    if head.starts_with(b"GIF8") {
        return true;
    }
    head.len() >= 21
        && &head[0..4] == b"RIFF"
        && &head[8..12] == b"WEBP"
        && &head[12..16] == b"VP8X"
        && head[20] & 0x02 != 0
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

/// `CropMode`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Ratio,
    Freeform,
}

/// `HandleId`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Handle {
    N,
    S,
    E,
    W,
    Ne,
    Nw,
    Se,
    Sw,
    Rad,
}

impl Handle {
    fn left(self) -> bool {
        matches!(self, Handle::W | Handle::Nw | Handle::Sw)
    }
    fn right(self) -> bool {
        matches!(self, Handle::E | Handle::Ne | Handle::Se | Handle::Rad)
    }
    fn top(self) -> bool {
        matches!(self, Handle::N | Handle::Ne | Handle::Nw | Handle::Rad)
    }
    fn bottom(self) -> bool {
        matches!(self, Handle::S | Handle::Se | Handle::Sw)
    }
    fn cursor(self) -> CursorStyle {
        match self {
            Handle::N | Handle::S => CursorStyle::ResizeUpDown,
            Handle::E | Handle::W => CursorStyle::ResizeLeftRight,
            Handle::Ne | Handle::Sw => CursorStyle::ResizeUpRightDownLeft,
            Handle::Nw | Handle::Se => CursorStyle::ResizeUpLeftDownRight,
            Handle::Rad => CursorStyle::Arrow,
        }
    }
    /// The handle's centre in the crop box.
    fn centre(self, r: Rect) -> (f32, f32) {
        match self {
            Handle::N => (r.w / 2., 0.),
            Handle::S => (r.w / 2., r.h),
            Handle::E => (r.w, r.h / 2.),
            Handle::W => (0., r.h / 2.),
            Handle::Ne => (r.w, 0.),
            Handle::Nw => (0., 0.),
            Handle::Se => (r.w, r.h),
            Handle::Sw => (0., r.h),
            // `calc(50% + cos(45deg) * 50%)` from the left, the same up
            Handle::Rad => {
                let c = std::f32::consts::FRAC_1_SQRT_2;
                (r.w / 2. + c * r.w / 2., r.h / 2. - c * r.h / 2.)
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Move,
    Resize(Handle),
}

#[derive(Clone, Copy, Debug)]
struct Drag {
    kind: Kind,
    start: Point<Pixels>,
    start_rect: Rect,
}

/// Why "Crop" failed (`CropSizeError` or anything else).
#[derive(Debug)]
enum CropError {
    TooLarge(u64),
    Failed,
}

pub struct CropModal {
    path: PathBuf,
    options: CropOptions,
    /// the picture's natural size; `None`: it could not be read
    natural: Option<(u32, u32)>,
    display: (f32, f32),
    rect: Rect,
    mode: Mode,
    drag: Option<Drag>,
    size_error: Option<u64>,
    hard_error: Option<String>,
    busy: bool,
    done: Done,
}

impl CropModal {
    fn new(path: PathBuf, options: CropOptions, natural: Option<(u32, u32)>, done: Done) -> Self {
        let mut this = Self {
            path,
            options,
            natural,
            display: (0., 0.),
            rect: Rect::default(),
            mode: Mode::Ratio,
            drag: None,
            size_error: None,
            hard_error: None,
            busy: false,
            done,
        };
        // `handleImgLoad`: fit into the stage, never enlarge
        if let Some((nw, nh)) = natural {
            let (nw, nh) = (nw as f32, nh as f32);
            let scale = (STAGE_WIDTH / nw).min(MAX_STAGE_HEIGHT / nh).min(1.);
            this.display = (nw * scale, nh * scale);
            this.rect = this.initial_rect();
        }
        this
    }

    fn ratio(&self) -> f32 {
        if self.options.ratio > 0. {
            self.options.ratio
        } else {
            1.
        }
    }

    fn circle(&self) -> bool {
        self.options.circular_mask && self.mode != Mode::Freeform
    }

    /// `initialRectFor`
    fn initial_rect(&self) -> Rect {
        let (w, h) = self.display;
        if self.mode == Mode::Ratio {
            let r = self.ratio();
            let (mut cw, mut ch) = (w, w / r);
            if ch > h {
                ch = h;
                cw = h * r;
            }
            return Rect {
                x: (w - cw) / 2.,
                y: (h - ch) / 2.,
                w: cw,
                h: ch,
            };
        }
        Rect { x: 0., y: 0., w, h }
    }

    /// `clampRect`
    fn clamp(&self, r: Rect) -> Rect {
        let (bw, bh) = self.display;
        let Rect {
            mut x,
            mut y,
            mut w,
            mut h,
        } = r;
        if self.mode == Mode::Ratio {
            let rv = self.ratio();
            let max_w = bw.min(bh * rv);
            let min_w = MIN_SIZE.min(bw).min(bh * rv);
            w = w.min(max_w).max(min_w);
            h = w / rv;
        } else {
            w = w.min(bw).max(MIN_SIZE.min(bw));
            h = h.min(bh).max(MIN_SIZE.min(bh));
        }
        x = x.min(bw - w).max(0.);
        y = y.min(bh - h).max(0.);
        Rect { x, y, w, h }
    }

    /// `resizeRect`
    fn resize(&self, start: Rect, handle: Handle, dx: f32, dy: f32) -> Rect {
        let (bw, bh) = self.display;
        let Rect { x, y, w, h } = start;
        let is_ratio = self.mode == Mode::Ratio;
        let r = self.ratio();
        let (left, right, top, bottom) =
            (handle.left(), handle.right(), handle.top(), handle.bottom());
        let (mut nx, mut ny, mut nw, mut nh) = (x, y, w, h);
        if left {
            nx = x + dx;
            nw = w - dx;
        } else if right {
            nw = w + dx;
        }
        if top {
            ny = y + dy;
            nh = h - dy;
        } else if bottom {
            nh = h + dy;
        }
        if is_ratio {
            let by_w = left || right;
            let by_h = top || bottom;
            if by_w && !by_h {
                nh = nw / r;
                if top {
                    ny = y + h - nh;
                }
            } else if by_h && !by_w {
                nw = nh * r;
                if left {
                    nx = x + w - nw;
                }
            } else {
                if dx.abs() > dy.abs() * r {
                    nh = nw / r;
                } else {
                    nw = nh * r;
                }
                if top {
                    ny = y + h - nh;
                }
                if left {
                    nx = x + w - nw;
                }
            }
        }
        nw = nw.max(MIN_SIZE);
        nh = if is_ratio { nw / r } else { nh }.max(MIN_SIZE);
        nx = nx.min(bw - nw).max(0.);
        ny = ny.min(bh - nh).max(0.);
        Rect {
            x: nx,
            y: ny,
            w: nw,
            h: nh,
        }
    }

    fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        // the web's ButtonGroup only changes the mode; the next drag clamps
        // the area to it. Start the new mode from its own area instead of a
        // box of the wrong shape.
        if self.display.0 > 0. {
            self.rect = self.initial_rect();
        }
        cx.notify();
    }

    fn start_drag(&mut self, kind: Kind, at: Point<Pixels>, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.drag = Some(Drag {
            kind,
            start: at,
            start_rect: self.rect,
        });
        cx.notify();
    }

    /// `onPointerMove`
    fn drag_to(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(d) = self.drag else { return };
        if ev.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            cx.notify();
            return;
        }
        let dx = f32::from(ev.position.x - d.start.x);
        let dy = f32::from(ev.position.y - d.start.y);
        let next = match d.kind {
            Kind::Move => {
                let r = d.start_rect;
                self.clamp(Rect {
                    x: r.x + dx,
                    y: r.y + dy,
                    ..r
                })
            }
            Kind::Resize(h) => self.clamp(self.resize(d.start_rect, h, dx, dy)),
        };
        if next != self.rect {
            self.rect = next;
            cx.notify();
        }
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            cx.notify();
        }
    }

    /// `confirm()`: crop off the main thread; close only when it worked.
    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.display.0 <= 0. {
            return;
        }
        let Some((nw, _)) = self.natural else { return };
        let scale = nw as f32 / self.display.0;
        let r = self.rect;
        let area = Rect {
            x: r.x * scale,
            y: r.y * scale,
            w: r.w * scale,
            h: r.h * scale,
        };
        let path = self.path.clone();
        let max_width = self.options.max_width;
        let max_size = self.options.max_size;
        self.busy = true;
        self.size_error = None;
        self.hard_error = None;
        cx.notify();
        let job = cx.background_spawn(async move { crop_file(&path, area, max_width, max_size) });
        cx.spawn_in(window, async move |this, cx| {
            let result = job.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(out) => {
                        let done = this.done.clone();
                        frame::close(window, cx);
                        done(out, window, cx);
                    }
                    Err(CropError::TooLarge(max)) => this.size_error = Some(max),
                    Err(CropError::Failed) => {
                        this.hard_error =
                            Some(t("This image couldn't be cropped. Try again.").into_owned())
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

/// `cropImage`: the area (in the picture's own pixels) cut out, scaled to
/// `max_width`, encoded as the source's JPEG or else PNG, checked against
/// `max_size`, written next to nothing else under the temp dir.
fn crop_file(
    path: &Path,
    area: Rect,
    max_width: Option<u32>,
    max_size: Option<u64>,
) -> Result<PathBuf, CropError> {
    let bytes = std::fs::read(path).map_err(|_| CropError::Failed)?;
    let format = image::guess_format(&bytes).ok();
    let picture = image::load_from_memory(&bytes).map_err(|_| CropError::Failed)?;
    let (pw, ph) = (picture.width(), picture.height());
    let x = (area.x.round().max(0.) as u32).min(pw.saturating_sub(1));
    let y = (area.y.round().max(0.) as u32).min(ph.saturating_sub(1));
    let w = (area.w.round().max(1.) as u32).min(pw - x);
    let h = (area.h.round().max(1.) as u32).min(ph - y);
    let mut cut = picture.crop_imm(x, y, w, h);
    if let Some(max) = max_width
        && w > max
    {
        let s = max as f32 / w as f32;
        let nh = ((h as f32 * s).round() as u32).max(1);
        cut = cut.resize_exact(max, nh, image::imageops::FilterType::Lanczos3);
    }
    let jpeg = format == Some(image::ImageFormat::Jpeg);
    let mut out = std::io::Cursor::new(Vec::new());
    if jpeg {
        let rgb = image::DynamicImage::ImageRgb8(cut.to_rgb8());
        let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92);
        rgb.write_with_encoder(enc).map_err(|_| CropError::Failed)?;
    } else {
        cut.write_to(&mut out, image::ImageFormat::Png)
            .map_err(|_| CropError::Failed)?;
    }
    let data = out.into_inner();
    if let Some(max) = max_size
        && data.len() as u64 > max
    {
        return Err(CropError::TooLarge(max));
    }
    // the source's name (the web keeps it); PNG output gets `.png`
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "cropped".into());
    let stem: String = stem
        .chars()
        .filter(|c| !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .collect();
    let stem = if stem.trim().is_empty() {
        "cropped".to_owned()
    } else {
        stem
    };
    let name = if jpeg {
        path.file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| format!("{stem}.jpg"))
    } else {
        format!("{stem}.png")
    };
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir()
        .join("zrzur-crop")
        .join(format!("{nonce:x}"));
    std::fs::create_dir_all(&dir).map_err(|_| CropError::Failed)?;
    let file = dir.join(name);
    std::fs::write(&file, &data).map_err(|_| CropError::Failed)?;
    Ok(file)
}

fn handle_el(
    id: usize,
    h: Handle,
    r: Rect,
    primary: Hsla,
    ring: Hsla,
    cx: &mut Context<CropModal>,
) -> impl IntoElement {
    let (cx0, cy0) = h.centre(r);
    div()
        .id(("crop-handle", id))
        .absolute()
        .left(px(r.x + cx0 - 7.))
        .top(px(r.y + cy0 - 7.))
        .size(px(14.))
        .rounded_full()
        .bg(primary)
        .border_2()
        .border_color(ring)
        .cursor(h.cursor())
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.start_drag(Kind::Resize(h), ev.position, cx);
            }),
        )
}

/// The dim outside the area and the thirds grid inside it, painted in one
/// pass. The web dims with `opacity(45%) brightness(45%)` over the stage
/// background: 0.2025 x picture + 0.55 x background, which is a layer of
/// 0.69 x background at 79.75 % over the picture.
fn paint_overlay(
    bounds: Bounds<Pixels>,
    r: Rect,
    display: (f32, f32),
    circle: bool,
    stage_bg: Hsla,
    window: &mut Window,
) {
    let o = bounds.origin;
    let at = |x: f32, y: f32| point(o.x + px(x), o.y + px(y));
    let (w, h) = display;
    let mut dim = stage_bg;
    dim.l *= 0.69;
    dim.a = 0.7975;
    // quads, not a path with a hole (this GPUI drew nothing for it): the
    // bands above and below the area, and per row the parts beside it
    // (rows of 1 px follow the circle; its 2 px ring hides the steps)
    let band = |x: f32, y: f32, bw: f32, bh: f32, window: &mut Window| {
        if bw > 0. && bh > 0. {
            window.paint_quad(gpui::fill(
                Bounds::new(at(x, y), gpui::size(px(bw), px(bh))),
                dim,
            ));
        }
    };
    band(0., 0., w, r.y.max(0.), window);
    band(0., r.y + r.h, w, h - (r.y + r.h), window);
    if circle {
        let (cy0, rad) = (r.y + r.h / 2., r.w / 2.);
        let rows = r.h.ceil().max(0.) as usize;
        for i in 0..rows {
            let y = r.y + i as f32;
            let mid = y + 0.5 - cy0;
            let half = (rad * rad - mid * mid).max(0.).sqrt();
            let (x0, x1) = (r.x + rad - half, r.x + rad + half);
            let rh = 1f32.min(r.y + r.h - y);
            band(0., y, x0, rh, window);
            band(x1, y, w - x1, rh, window);
        }
    } else {
        band(0., r.y, r.x, r.h, window);
        band(r.x + r.w, r.y, w - (r.x + r.w), r.h, window);
    }
    // `GridLines`: 1px rgba(255,255,255,.55) at each third, opacity .9;
    // clipped to the circle in circle mode
    let line = gpui::hsla(0., 0., 1., 0.55 * 0.9);
    for k in 1..3 {
        let f = k as f32 / 3.;
        let (vx, hy) = (r.x + r.w * f, r.y + r.h * f);
        let (mut v0, mut v1, mut h0, mut h1) = (r.y, r.y + r.h, r.x, r.x + r.w);
        if circle {
            let rad = r.w / 2.;
            let off = (r.w * f - rad).abs();
            let half = (rad * rad - off * off).max(0.).sqrt();
            (v0, v1) = (r.y + r.h / 2. - half, r.y + r.h / 2. + half);
            (h0, h1) = (r.x + r.w / 2. - half, r.x + r.w / 2. + half);
        }
        window.paint_quad(gpui::fill(
            Bounds::new(at(vx, v0), size(px(1.), px(v1 - v0))),
            line,
        ));
        window.paint_quad(gpui::fill(
            Bounds::new(at(h0, hy), size(px(h1 - h0), px(1.))),
            line,
        ));
    }
}

impl Render for CropModal {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let stage_bg = p.field;
        let primary = p.accent;
        let ring = frame::surface();
        let (dw, dh) = self.display;
        let measured = dw > 0.;
        let r = self.rect;
        let circle = self.circle();

        // `Stage`
        let mut stage = div()
            .id("crop-stage")
            .relative()
            .overflow_hidden()
            .bg(stage_bg)
            .rounded(px(12.))
            .when(measured, |d| d.w(px(dw)).h(px(dh)))
            .when(!measured, |d| d.w_full().h(px(MAX_STAGE_HEIGHT)));

        if measured {
            stage = stage
                .child(
                    img(self.path.clone())
                        .absolute()
                        .top_0()
                        .left_0()
                        .w(px(dw))
                        .h(px(dh)),
                )
                .child(
                    canvas(|_, _, _| (), {
                        let display = self.display;
                        move |bounds, _, window, _| {
                            paint_overlay(bounds, r, display, circle, stage_bg, window)
                        }
                    })
                    .absolute()
                    .top_0()
                    .left_0()
                    .w(px(dw))
                    .h(px(dh)),
                )
                // `CropBox`
                .child(
                    div()
                        .id("crop-box")
                        .absolute()
                        .left(px(r.x))
                        .top(px(r.y))
                        .w(px(r.w))
                        .h(px(r.h))
                        .border_2()
                        .border_color(primary)
                        .when(circle, |d| d.rounded_full())
                        .cursor_move()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                                this.start_drag(Kind::Move, ev.position, cx)
                            }),
                        ),
                );
            let handles: &[Handle] = match (self.mode, circle) {
                (Mode::Ratio, true) => &[Handle::Rad],
                (Mode::Ratio, false) => &[Handle::Ne, Handle::Nw, Handle::Se, Handle::Sw],
                (Mode::Freeform, _) => &[
                    Handle::N,
                    Handle::S,
                    Handle::E,
                    Handle::W,
                    Handle::Ne,
                    Handle::Nw,
                    Handle::Se,
                    Handle::Sw,
                ],
            };
            for (i, h) in handles.iter().enumerate() {
                stage = stage.child(handle_el(i, *h, r, primary, ring, cx));
            }
        } else {
            // `ErrorMessage`
            stage = stage.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(14.))
                    .text_color(p.fg_secondary)
                    .child(t("Couldn't load this image.").into_owned()),
            );
        }

        let error_text = |s: String| {
            div()
                .mt(px(8.))
                .when(measured, |d| d.max_w(px(dw)))
                .text_size(px(13.))
                .text_color(p.error)
                .child(s)
        };

        let mut body = div()
            .id("crop-body")
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| this.drag_to(ev, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.end_drag(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.end_drag(cx)),
            )
            .child(stage);

        if self.options.allow_mode_toggle {
            let me = cx.entity().downgrade();
            body = body.child(div().mt(px(16.)).child(parts::segmented(
                &p,
                "crop-mode",
                &self.mode,
                vec![
                    (Mode::Ratio, self.options.ratio_label.clone(), None),
                    // the web writes "Freeform" untranslated
                    (Mode::Freeform, SharedString::from("Freeform"), None),
                ],
                move |m, _, cx| {
                    let _ = me.update(cx, |this, cx| this.set_mode(m, cx));
                },
            )));
        }
        if let Some(max) = self.size_error {
            body = body.child(error_text(tf(
                "Cropped image is too large — try a smaller crop area (max. {0})",
                &[arg(crate::ui::composer_files::human_size(max))],
            )));
        }
        if let Some(e) = &self.hard_error {
            body = body.child(error_text(tf(
                "An error occurred while processing the image: {0}",
                &[arg(e.clone())],
            )));
        }

        let me = cx.entity().downgrade();
        let title = self
            .options
            .title
            .clone()
            .unwrap_or_else(|| t("Crop image").into_owned().into());
        Frame::new("crop-dialog")
            .title(title)
            .disabled(self.busy)
            .child(body.font_weight(FontWeight::NORMAL))
            .action(Action::cancel())
            .action(
                Action::new(t("Crop").into_owned())
                    .loading(self.busy)
                    .disabled(!measured)
                    .on_click(move |window, cx| {
                        let _ = me.update(cx, |this, cx| this.confirm(window, cx));
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn modal(ratio: f32, w: u32, h: u32) -> CropModal {
        CropModal::new(
            PathBuf::from("x.png"),
            CropOptions::new(ratio, "Square"),
            Some((w, h)),
            Rc::new(|_: PathBuf, _: &mut Window, _: &mut App| {}),
        )
    }

    #[test]
    fn fits_and_centres() {
        let m = modal(1., 800, 400);
        assert_eq!(m.display, (400., 200.));
        assert_eq!(
            m.rect,
            Rect {
                x: 100.,
                y: 0.,
                w: 200.,
                h: 200.
            }
        );
    }

    #[test]
    fn ratio_resize_keeps_ratio() {
        let m = modal(2., 400, 400);
        let r = m.clamp(m.resize(m.rect, Handle::Se, -50., 0.));
        assert!((r.w / r.h - 2.).abs() < 1e-3);
    }
}

/// `modal crop <emoji|avatar|banner|server-icon|server-banner> <path>`
/// (development): opens the dialog on a picture; the result is logged.
pub fn dev_open(
    name: &str,
    args: &[&str],
    window: &mut Window,
    cx: &mut App,
    state: &Entity<crate::state::AppState>,
) -> bool {
    // `modal chatfx-ids`: logs the servers and their channel ids (test lanes)
    if name == "chatfx-ids" {
        let s = state.read(cx);
        for (id, srv) in &s.store.servers {
            log::warn!(
                "dev ids: server {id} {:?} channels {:?}",
                srv.name,
                srv.channels
            );
        }
        return true;
    }
    if name != "crop" {
        return false;
    }
    let (kind, path) = match args {
        [kind, rest @ ..] if !rest.is_empty() => (*kind, rest.join(" ")),
        _ => return true,
    };
    let options = match kind {
        "avatar" => CropOptions::avatar(),
        "banner" => CropOptions::profile_banner(),
        "server-icon" => CropOptions::server_icon(),
        "server-banner" => CropOptions::server_banner(),
        _ => CropOptions::emoji(),
    };
    crop_then(PathBuf::from(path), options, window, cx, |out, _, _| {
        let size = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
        let dims = image::image_dimensions(&out).ok();
        log::warn!("dev crop: {} {size} bytes {dims:?}", out.display());
    });
    true
}
