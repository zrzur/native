//! The full-window image viewer (the web's `modal/modals/ImageViewer.tsx`):
//! a dark scrim, the picture fitted to the window, the file's name and size
//! top left, download (open the original) and close top right. Escape or a
//! click on the scrim closes it.

use gpui::{
    AnyElement, App, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, ObjectFit, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Window, anchored, deferred, div, img, point, px,
};
use gpui_component::{
    Icon, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use crate::theme::Palette;

/// The image on show.
#[derive(Clone, Debug)]
pub struct Viewer {
    /// The picture shown (the file server's preview).
    pub url: String,
    /// The original, opened in the browser to download.
    pub original: String,
    pub name: String,
    pub size: String,
    pub width: f32,
    pub height: f32,
}

pub fn render(
    viewer: &Viewer,
    focus: &FocusHandle,
    p: &Palette,
    window: &Window,
    on_close: impl Fn(&mut Window, &mut App) + Clone + 'static,
) -> AnyElement {
    let size = window.viewport_size();
    let (vw, vh) = (f32::from(size.width), f32::from(size.height));
    // fit inside the window, below the bar, never larger than the file
    let room_w = (vw - 40.).max(40.);
    let room_h = (vh - 140.).max(40.);
    let scale = (room_w / viewer.width.max(1.)).min(room_h / viewer.height.max(1.)).min(1.);
    let (w, h) = ((viewer.width * scale).max(40.), (viewer.height * scale).max(40.));
    let original = viewer.original.clone();
    let (close1, close2, close3) = (on_close.clone(), on_close.clone(), on_close);

    let card = |child: AnyElement| {
        h_flex().px_3().py_2().gap_1().rounded(px(10.)).bg(p.boxed).border_1().border_color(p.float_border).child(child)
    };

    deferred(
        anchored().position(point(px(0.), px(0.))).child(
            v_flex()
                .id("image-viewer")
                .track_focus(focus)
                .w(px(vw))
                .h(px(vh))
                .bg(gpui::black().opacity(0.85))
                .occlude()
                .on_key_down(move |ev: &KeyDownEvent, window, cx| {
                    if ev.keystroke.key == "escape" {
                        close1(window, cx);
                    }
                })
                .on_click(move |_, window, cx| close2(window, cx))
                .child(
                    h_flex()
                        .w_full()
                        .flex_none()
                        .justify_between()
                        .px_5()
                        .pt_4()
                        .child(
                            div().id("image-viewer-info").on_click(|_, _, cx| cx.stop_propagation()).child(card(
                                v_flex()
                                    .max_w(px(420.))
                                    .child(div().truncate().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).text_color(p.fg_primary).child(viewer.name.clone()))
                                    .child(div().text_xs().text_color(p.fg_muted).child(viewer.size.clone()))
                                    .into_any_element(),
                            )),
                        )
                        .child(
                            div().id("image-viewer-tools").on_click(|_, _, cx| cx.stop_propagation()).child(card(
                                h_flex()
                                    .gap_1()
                                    .child(
                                        Button::new("image-viewer-download")
                                            .ghost()
                                            .small()
                                            .icon(Icon::new(L::Download))
                                            .tooltip(t("Download").into_owned())
                                            .on_click(move |_, window, cx| super::link_open::open_file_link(&original, window, cx)),
                                    )
                                    .child(
                                        Button::new("image-viewer-close")
                                            .ghost()
                                            .small()
                                            .icon(Icon::new(L::X))
                                            .tooltip(t("Close").into_owned())
                                            .on_click(move |_, window, cx| close3(window, cx)),
                                    )
                                    .into_any_element(),
                            )),
                        ),
                )
                .child(
                    div().flex_1().flex().items_center().justify_center().child(
                        div()
                            .id("image-viewer-picture")
                            .on_click(|_, _, cx| cx.stop_propagation())
                            .child(img(SharedString::from(viewer.url.clone())).w(px(w)).h(px(h)).object_fit(ObjectFit::Contain)),
                    ),
                ),
        ),
    )
    .with_priority(2)
    .into_any_element()
}
