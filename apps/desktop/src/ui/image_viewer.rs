//! The full-window image viewer, `components/modal/modals/ImageViewer.tsx`:
//!
//! - a dark scrim (`Dialog.Scrim dark`: black at 0.88) that closes on a click;
//! - the picture (an uploaded file, an image embed or a GIF) centred, at its
//!   own size up to the window less 40 across and 144 down, on black 0.6
//!   with radius 10 and a `0 24px 64px` black 0.5 shadow;
//! - pan by dragging (a part of the picture always stays in the middle) and
//!   zoom by the wheel towards the pointer, 0.1 to 5; a double click goes
//!   close at the pointer and back; zoom out / in buttons (step e^0.3), the
//!   keys + and -, 0 for the fitted size, arrows to move;
//! - a bar floating over the top (120 high): the file's name and size at
//!   the start, the tools at the end (zoom out, zoom in, download for a
//!   file, "open in new" through the link warning for an embed or GIF, close);
//! - a right click on the picture opens the message menu for the file;
//! - it fades in from 1.1x and out again (0.3 s, `[0.17, 0.67, 0.58, 0.98]`),
//!   only fading when motion is reduced.
//!
//! The view state (zoom, pan, fade) lives here, so the callers keep only the
//! [`Viewer`] and call [`render`] (or [`render_over_dialog`] from inside a
//! dialog).
//!
//! The web opens it with `openModal`, so it stacks above whatever opened it
//! (the full profile, a message in a panel) and Escape closes it first. Here it
//! is a deferred layer: [`OVER_PAGE`] puts it over the app's own floating
//! layers (side tabs, voice bars, the profile frame), [`OVER_DIALOG`] over
//! every dialog (gpui-component draws dialog `n` at `10 + n`) and still under
//! popups (100), the server card (150), menus and tooltips (200).

use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, BoxShadow, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, ParentElement, Pixels,
    Point, ScrollWheelEvent, SharedString, StatefulInteractiveElement, Styled, StyledImage, Window,
    anchored, deferred, div, img, point, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use gpui_kit_assets::IconName as L;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::menus::message::{MenuFile, MessageMenuTarget};
use crate::ui::settings::parts::{self, hrow};

/// What is on show.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum ViewerKind {
    /// An uploaded file (`props.file`)
    #[default]
    File,
    /// An image embed (`props.embed`)
    Embed,
    /// A GIF embed (`props.gif`; the web plays its video, here the picture)
    Gif,
}

/// The image on show.
#[derive(Clone, Default)]
pub struct Viewer {
    /// The picture shown (the file server's preview, or the proxied embed).
    pub url: String,
    /// The original, opened in the browser to download (files).
    pub original: String,
    pub name: String,
    pub size: String,
    pub width: f32,
    pub height: f32,
    pub kind: ViewerKind,
    /// "Open in new": the embed's or GIF's own address.
    pub link: Option<String>,
    /// The right-click menu's file.
    pub menu: Option<MenuFile>,
    /// The channel of the message the file is in, for the menu.
    pub channel: Option<String>,
}

impl fmt::Debug for Viewer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Viewer")
            .field("url", &self.url)
            .field("name", &self.name)
            .field("kind", &self.kind)
            .finish()
    }
}

impl Viewer {
    /// `openModal({ type: "image_viewer", file })`
    pub fn file(state: &AppState, file: &v0::File, channel: Option<&str>) -> Option<Self> {
        let url = crate::ui::avatar::file_url(state, file)?;
        let (width, height) = match &file.metadata {
            v0::Metadata::Image { width, height, .. } => (*width as f32, *height as f32),
            _ => (800., 600.),
        };
        Some(Self {
            original: format!("{url}/original"),
            url,
            name: file.filename.clone(),
            size: crate::ui::composer_files::human_size(file.size.max(0) as u64),
            width,
            height,
            kind: ViewerKind::File,
            link: None,
            menu: Some(MenuFile::Attachment(file.clone())),
            channel: channel.map(str::to_owned),
        })
    }

    /// `openModal({ type: "image_viewer", embed })`: `shown` is the proxied
    /// picture, `link` the embed's own address.
    pub fn embed(
        shown: String,
        link: String,
        width: f32,
        height: f32,
        channel: Option<&str>,
    ) -> Self {
        Self {
            url: shown,
            width,
            height,
            kind: ViewerKind::Embed,
            menu: Some(MenuFile::Embed(link.clone())),
            link: Some(link),
            channel: channel.map(str::to_owned),
            ..Default::default()
        }
    }

    /// `openModal({ type: "image_viewer", gif })`
    pub fn gif(
        shown: String,
        link: String,
        width: f32,
        height: f32,
        channel: Option<&str>,
    ) -> Self {
        Self {
            kind: ViewerKind::Gif,
            ..Self::embed(shown, link, width, height, channel)
        }
    }
}

/// The viewer's layer when it opens from the page (the chat): above the
/// app's floating layers (1 to 4), under any dialog it opens itself (the link
/// warning at 10).
pub const OVER_PAGE: usize = 9;
/// The viewer's layer when it opens from inside a dialog (the full profile):
/// above every dialog, under gpui-component's popups (`POPUP_PRIORITY`, 100).
pub const OVER_DIALOG: usize = 95;

// ------------------------------------------------------------ view state

const MIN_SCALE: f32 = 0.1;
const MAX_SCALE: f32 = 5.;
/// Panzoom's `step`: a button press zooms by e^0.3
const STEP: f32 = 0.3;
/// How close a double click goes
const CLOSE_UP: f32 = 2.5;
/// An arrow key moves the picture this far
const NUDGE: f32 = 60.;
const FADE: Duration = Duration::from_millis(300);

struct Pz {
    key: String,
    scale: f32,
    /// pan, in window pixels
    x: f32,
    y: f32,
    /// the picture's size at scale 1, as last drawn
    base: (f32, f32),
    /// where a drag started: the pointer and the pan then
    drag: Option<(Point<Pixels>, f32, f32)>,
    /// the pointer moved during the last drag (its click does not close)
    moved: bool,
    opened: Instant,
    closing: Option<Instant>,
}

impl Pz {
    fn new(key: &str) -> Self {
        Self {
            key: key.to_owned(),
            scale: 1.,
            x: 0.,
            y: 0.,
            base: (0., 0.),
            drag: None,
            moved: false,
            opened: Instant::now(),
            closing: None,
        }
    }
}

thread_local! {
    static PZ: RefCell<Pz> = RefCell::new(Pz::new(""));
}

fn with_pz<R>(f: impl FnOnce(&mut Pz) -> R) -> R {
    PZ.with(|p| f(&mut p.borrow_mut()))
}

/// The pan along one axis that keeps the window's middle on the picture
fn held(pan: f32, drawn: f32) -> f32 {
    let far = (drawn / 2.).max(0.);
    pan.clamp(-far, far)
}

/// Zoom by `factor` with the point `at` (from the window's middle) staying
/// where it is: the new scale and pan
fn zoomed(
    scale: f32,
    pan: (f32, f32),
    base: (f32, f32),
    factor: f32,
    at: (f32, f32),
) -> (f32, (f32, f32)) {
    let new = (scale * factor).clamp(MIN_SCALE, MAX_SCALE);
    let k = new / scale;
    let along = |pan: f32, at: f32, base: f32| held(at - (at - pan) * k, base * new);
    (
        new,
        (along(pan.0, at.0, base.0), along(pan.1, at.1, base.1)),
    )
}

/// `at` from the window's middle; the middle itself for buttons and keys
fn from_middle(at: Point<Pixels>, window: &Window) -> (f32, f32) {
    let size = window.viewport_size();
    (
        f32::from(at.x) - f32::from(size.width) / 2.,
        f32::from(at.y) - f32::from(size.height) / 2.,
    )
}

fn zoom_at(factor: f32, at: (f32, f32), window: &mut Window) {
    with_pz(|p| {
        let (scale, (x, y)) = zoomed(p.scale, (p.x, p.y), p.base, factor, at);
        (p.scale, p.x, p.y) = (scale, x, y);
    });
    window.refresh();
}

fn zoom_by(factor: f32, window: &mut Window) {
    zoom_at(factor, (0., 0.), window);
}

/// Back to the fitted size, in the middle
fn fit_again(window: &mut Window) {
    with_pz(|p| (p.scale, p.x, p.y) = (1., 0., 0.));
    window.refresh();
}

fn nudge(dx: f32, dy: f32, window: &mut Window) {
    with_pz(|p| {
        p.x = held(p.x + dx, p.base.0 * p.scale);
        p.y = held(p.y + dy, p.base.1 * p.scale);
    });
    window.refresh();
}

/// Debug builds: `viewer-test-cmd <factor> [x y]|fit|state`, for pictures and checks
#[cfg(debug_assertions)]
pub fn dev(what: &str, window: &mut Window) {
    if what == "state" {
        return with_pz(|p| {
            log::info!(
                "viewer-test-state scale={:.3} x={:.1} y={:.1}",
                p.scale,
                p.x,
                p.y
            )
        });
    }
    let v: Vec<f32> = what
        .split_whitespace()
        .filter_map(|x| x.parse().ok())
        .collect();
    match v[..] {
        [factor] => zoom_by(factor, window),
        [factor, x, y] => zoom_at(factor, (x, y), window),
        _ => fit_again(window),
    }
}

/// The web's motion curve.
fn ease(t: f32) -> f32 {
    crate::ui::kit::motion::cubic_bezier(0.17, 0.67, 0.58, 0.98)(t.clamp(0., 1.))
}

type Close = Rc<dyn Fn(&mut Window, &mut App)>;

/// Fades out, then closes.
fn close_animated(close: &Close, window: &mut Window, cx: &mut App) {
    let already = with_pz(|p| {
        let was = p.closing.is_some();
        p.closing.get_or_insert_with(Instant::now);
        was
    });
    if already {
        return;
    }
    window.refresh();
    let close = close.clone();
    window
        .spawn(cx, async move |cx| {
            cx.background_executor().timer(FADE).await;
            let _ = cx.update(|window, cx| {
                with_pz(|p| *p = Pz::new(""));
                close(window, cx);
            });
        })
        .detach();
}

// --------------------------------------------------------------- render

pub fn render(
    viewer: &Viewer,
    focus: &FocusHandle,
    p: &Palette,
    window: &Window,
    on_close: impl Fn(&mut Window, &mut App) + Clone + 'static,
) -> AnyElement {
    render_at(viewer, focus, p, window, OVER_PAGE, on_close)
}

/// [`render`] for a viewer opened from inside a dialog: drawn above it, as
/// the web's stacked `image_viewer` modal.
pub fn render_over_dialog(
    viewer: &Viewer,
    focus: &FocusHandle,
    p: &Palette,
    window: &Window,
    on_close: impl Fn(&mut Window, &mut App) + Clone + 'static,
) -> AnyElement {
    render_at(viewer, focus, p, window, OVER_DIALOG, on_close)
}

fn render_at(
    viewer: &Viewer,
    focus: &FocusHandle,
    p: &Palette,
    window: &Window,
    priority: usize,
    on_close: impl Fn(&mut Window, &mut App) + Clone + 'static,
) -> AnyElement {
    let close: Close = Rc::new(on_close);
    // a new picture starts at its fitted size, unpanned
    let (scale, pan_x, pan_y, opened, closing) = with_pz(|pz| {
        if pz.key != viewer.url {
            *pz = Pz::new(&viewer.url);
        }
        (pz.scale, pz.x, pz.y, pz.opened, pz.closing)
    });

    // the fade: 0 hidden, 1 shown
    // (lane motion) the app's Reduce motion too, as the web's data-reduce-motion
    let still = crate::ui::kit::presence::css_still();
    let shown = match closing {
        Some(at) => 1. - ease(at.elapsed().as_secs_f32() / FADE.as_secs_f32()),
        None => ease(opened.elapsed().as_secs_f32() / FADE.as_secs_f32()),
    }
    .clamp(0., 1.);
    let moving = closing.map_or(opened.elapsed() < FADE, |at| at.elapsed() < FADE);
    if moving {
        window.request_animation_frame();
    }
    let grow = if still { 1. } else { 1. + 0.1 * (1. - shown) };

    let size = window.viewport_size();
    let (vw, vh) = (f32::from(size.width), f32::from(size.height));
    // its own size, at most the window less 40 across and 144 down
    let room_w = (vw - 40.).max(40.);
    let room_h = (vh - 144.).max(40.);
    let fit = (room_w / viewer.width.max(1.))
        .min(room_h / viewer.height.max(1.))
        .min(1.);
    let base = (
        (viewer.width * fit).max(40.),
        (viewer.height * fit).max(40.),
    );
    with_pz(|pz| pz.base = base);
    let (w, h) = (base.0 * scale * grow, base.1 * scale * grow);
    let (left, top) = ((vw - w) / 2. + pan_x, (vh - h) / 2. + pan_y);

    let (c_key, c_cancel, c_click, c_button) = (close.clone(), close.clone(), close.clone(), close);
    let surface = crate::ui::modals::frame::surface();
    let fg = p.fg_primary;
    let card = |id: &'static str| {
        hrow()
            .id(id)
            .gap(px(8.))
            .p(px(8.))
            .items_center()
            .rounded(px(16.))
            .bg(surface)
            .text_color(fg)
            .on_click(|_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    };
    let tool = |id: &'static str, icon: L| parts::toolbar_button(p, id, icon, 22.).size(px(40.));

    let info: AnyElement = if viewer.kind == ViewerKind::File {
        card("image-viewer-info")
            .child(
                v_flex()
                    .max_w(px(420.))
                    .px(px(4.))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(14.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(viewer.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(p.fg_muted)
                            .child(viewer.size.clone()),
                    ),
            )
            .into_any_element()
    } else {
        div().into_any_element()
    };

    let original = viewer.original.clone();
    let link = viewer
        .link
        .clone()
        .filter(|_| viewer.kind != ViewerKind::File);
    let tools =
        card("image-viewer-tools")
            .child(
                tool("image-viewer-zoom-out", L::ZoomOut)
                    .on_click(|_, window, _| zoom_by((-STEP).exp(), window)),
            )
            .child(
                tool("image-viewer-zoom-in", L::ZoomIn)
                    .on_click(|_, window, _| zoom_by(STEP.exp(), window)),
            )
            .when(viewer.kind == ViewerKind::File, |d| {
                d.child(
                    tool("image-viewer-download", L::Download)
                        .tooltip(crate::ui::kit::tooltip::tooltip(t("Download").into_owned()))
                        .on_click(move |_, window, cx| {
                            super::link_open::open_file_link(&original, window, cx)
                        }),
                )
            })
            .when_some(link, |d, link| {
                // `<a target="_blank">`: through the link warning like any link
                d.child(tool("image-viewer-open", L::ExternalLink).on_click(
                    move |_, window, cx| super::link_open::open_user_link(&link, &link, window, cx),
                ))
            })
            .child(
                tool("image-viewer-close", L::X)
                    .tooltip(crate::ui::kit::tooltip::tooltip(t("Close").into_owned()))
                    .on_click(move |_, window, cx| close_animated(&c_button, window, cx)),
            );

    let menu = viewer.menu.clone();
    let channel = viewer.channel.clone().unwrap_or_default();
    let picture = div()
        .id("image-viewer-picture")
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(w))
        .h(px(h))
        .rounded(px(10.))
        .bg(gpui::black().opacity(0.6))
        .shadow(vec![BoxShadow {
            color: gpui::black().opacity(0.5),
            offset: point(px(0.), px(24.)),
            blur_radius: px(64.),
            spread_radius: px(0.),
            inset: false,
        }])
        .cursor(if with_pz(|p| p.drag.is_some()) {
            gpui::CursorStyle::ClosedHand
        } else {
            gpui::CursorStyle::OpenHand
        })
        .on_click(|ev, window, cx| {
            cx.stop_propagation();
            // the end of a drag; taken here, or the next click beside the
            // picture would be thought one and not close
            let dragged = with_pz(|p| std::mem::take(&mut p.moved));
            if dragged || ev.click_count() != 2 {
                return;
            }
            if with_pz(|p| (p.scale - 1.).abs() > 0.01) {
                fit_again(window);
            } else {
                zoom_at(CLOSE_UP, from_middle(ev.position(), window), window);
            }
        })
        .on_mouse_down(MouseButton::Left, |ev: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            with_pz(|p| {
                p.drag = Some((ev.position, p.x, p.y));
                p.moved = false;
            });
        })
        .on_mouse_down(
            MouseButton::Right,
            move |ev: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                let Some(state) = super::link_open::app_state(cx) else {
                    return;
                };
                let target = MessageMenuTarget {
                    channel: channel.clone(),
                    file: menu.clone(),
                    ..Default::default()
                };
                crate::ui::menus::open_message_menu(&state, target, ev.position, window, cx);
            },
        )
        .child(
            img(SharedString::from(viewer.url.clone()))
                .size_full()
                .rounded(px(10.))
                .object_fit(ObjectFit::Contain),
        );

    deferred(
        anchored().position(point(px(0.), px(0.))).child(
            div()
                .id("image-viewer")
                .track_focus(focus)
                .relative()
                .w(px(vw))
                .h(px(vh))
                .overflow_hidden()
                .bg(gpui::black().opacity(0.88 * shown))
                .occlude()
                // Escape closes the viewer only, not what opened it: inside a
                // dialog the key is bound to the dialog's Cancel, which reaches
                // the viewer first (it holds the focus) and stops here
                .on_action(move |_: &gpui_base::actions::Cancel, window, cx| {
                    cx.stop_propagation();
                    close_animated(&c_cancel, window, cx);
                })
                .on_key_down(move |ev: &KeyDownEvent, window, cx| {
                    if ev.keystroke.key == "escape" {
                        cx.stop_propagation();
                        close_animated(&c_key, window, cx);
                        return;
                    }
                    let m = &ev.keystroke.modifiers;
                    if m.control || m.alt || m.platform {
                        return;
                    }
                    match ev.keystroke.key.as_str() {
                        "+" | "=" => zoom_by(STEP.exp(), window),
                        "-" | "_" => zoom_by((-STEP).exp(), window),
                        "0" => fit_again(window),
                        "left" => nudge(NUDGE, 0., window),
                        "right" => nudge(-NUDGE, 0., window),
                        "up" => nudge(0., NUDGE, window),
                        "down" => nudge(0., -NUDGE, window),
                        _ => return,
                    }
                    cx.stop_propagation();
                })
                .on_click(move |_, window, cx| {
                    // the end of a drag that left the picture is not a click
                    if with_pz(|p| std::mem::take(&mut p.moved)) {
                        return;
                    }
                    close_animated(&c_click, window, cx);
                })
                .on_mouse_move(|ev: &MouseMoveEvent, window, _| {
                    let changed = with_pz(|p| {
                        let Some((from, x, y)) = p.drag else {
                            return false;
                        };
                        if ev.pressed_button != Some(MouseButton::Left) {
                            p.drag = None;
                            return false;
                        }
                        let (dx, dy) = (
                            f32::from(ev.position.x - from.x),
                            f32::from(ev.position.y - from.y),
                        );
                        if dx.abs() + dy.abs() > 3. {
                            p.moved = true;
                        }
                        p.x = held(x + dx, p.base.0 * p.scale);
                        p.y = held(y + dy, p.base.1 * p.scale);
                        true
                    });
                    if changed {
                        window.refresh();
                    }
                })
                .on_mouse_up(MouseButton::Left, |_: &MouseUpEvent, _, _| {
                    with_pz(|p| p.drag = None)
                })
                .on_mouse_up_out(MouseButton::Left, |_: &MouseUpEvent, _, _| {
                    with_pz(|p| p.drag = None)
                })
                .on_scroll_wheel(|ev: &ScrollWheelEvent, window, _| {
                    // the same step at every scale (a wheel notch is three lines, so about
                    // 100 here: 1.18 times)
                    let dy = f32::from(ev.delta.pixel_delta(px(100. / 3.)).y);
                    zoom_at((dy / 600.).exp(), from_middle(ev.position, window), window);
                })
                .child(picture)
                .child(
                    hrow()
                        .absolute()
                        .top_0()
                        .left_0()
                        .w_full()
                        .h(px(120.))
                        .px(px(20.))
                        .items_center()
                        .justify_between()
                        .child(info)
                        .child(tools),
                )
                .opacity(shown),
        ),
    )
    .with_priority(priority)
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: (f32, f32) = (800., 600.);

    #[test]
    fn the_point_under_the_pointer_stays() {
        let (at, pan) = ((200., -120.), (30., 10.));
        let (scale, new) = zoomed(1., pan, BASE, 2., at);
        assert_eq!(scale, 2.);
        // the picture's own point under the pointer, before and after
        for (at, pan, new) in [(at.0, pan.0, new.0), (at.1, pan.1, new.1)] {
            assert!(((at - pan) - (at - new) / 2.).abs() < 0.001);
        }
    }

    #[test]
    fn zoom_stops_at_its_limits() {
        assert_eq!(zoomed(4., (0., 0.), BASE, 9., (50., 50.)).0, MAX_SCALE);
        assert_eq!(zoomed(0.2, (0., 0.), BASE, 0.01, (50., 50.)).0, MIN_SCALE);
    }

    #[test]
    fn the_picture_cannot_be_lost() {
        assert_eq!(held(9000., 800.), 400.);
        assert_eq!(held(-9000., 800.), -400.);
        assert_eq!(held(20., 800.), 20.);
        // far out again after a close-up at an edge
        let (_, pan) = zoomed(5., (-2000., 1500.), BASE, 0.02, (0., 0.));
        assert!(pan.0.abs() <= 40. && pan.1.abs() <= 30.);
    }
}
