//! `utils/files/FileDropAnywhereCollector.tsx`: while files are dragged over
//! the conversation the screen dims (black 80 %) and a stack of file icons
//! says "Drop a file" / "Drop # files". The drop itself stays the chat's own
//! `on_drop` (it adds the files to the message box).
//!
//! The overlay is always in the tree, invisible and click-through; GPUI's
//! `drag_over` turns it visible while external paths hover it, and
//! `on_drag_move` keeps the count of the dragged files.

use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, ExternalPaths, InteractiveElement, IntoElement,
    ParentElement, Styled, div, px,
};
use gpui_component::{h_flex, v_flex};

use crate::ui::menus::icons;
use crate::ui::tf;

#[derive(Default)]
struct Dragged(usize);
impl gpui::Global for Dragged {}

fn kind_icon(path: &std::path::Path) -> &'static str {
    let ty = crate::ui::composer_files::content_type(&path.to_string_lossy());
    if ty.starts_with("text/") {
        "file-text"
    } else if ty.starts_with("image/") {
        "image"
    } else if ty.starts_with("video/") {
        "video-camera"
    } else {
        "file"
    }
}

#[derive(Default)]
struct Icons(Vec<&'static str>);
impl gpui::Global for Icons {}

/// The overlay, as the last child of the conversation's root (which must
/// be `relative`).
pub fn overlay(cx: &App) -> AnyElement {
    let count = cx.try_global::<Dragged>().map(|d| d.0).unwrap_or(1).max(1);
    let kinds: Vec<&'static str> = cx
        .try_global::<Icons>()
        .map(|i| i.0.clone())
        .unwrap_or_default();
    let n = kinds.len().max(1);
    // `PreviewStack`: the icons fanned out, 80 px across in all
    let stack =
        h_flex()
            .relative()
            .h(px(64.))
            .w(px(64.))
            .children(kinds.iter().take(5).enumerate().map(|(i, k)| {
                // ltr-ok: absolutely placed fan, symmetric
                let shift = i as f32 * (80. / n as f32) - (n as f32 - 1.) * (40. / n as f32);
                div()
                    .absolute()
                    .left(px(shift))
                    .top_0()
                    .child(icons::filled(k, 64., gpui::white()))
            }));
    let stack = if kinds.is_empty() {
        crate::ui::kit::hrow().child(icons::filled("file", 64., gpui::white()))
    } else {
        stack
    };
    let text = tf(
        "{0, plural, one {Drop a file} other {Drop # files}}",
        &[(count as u64).into()],
    );
    let reduced = crate::ui::kit::motion::reduced(cx);
    let label = div()
        .mt(px(48.))
        .whitespace_nowrap()
        .text_color(gpui::white())
        .child(text);
    let label: AnyElement = if reduced {
        label.into_any_element()
    } else {
        label
            .with_animation(
                "drop-text",
                Animation::new(Duration::from_millis(200)),
                |d, t| d.opacity(t),
            )
            .into_any_element()
    };
    div()
        .id("file-drop-anywhere")
        .absolute()
        .inset_0()
        .opacity(0.)
        .drag_over::<ExternalPaths>(|style, _, _, _| {
            style.opacity(1.).bg(gpui::black().opacity(0.8))
        })
        .on_drag_move::<ExternalPaths>(|ev, _, cx| {
            let paths = ev.drag(cx).paths().to_vec();
            let kinds: Vec<&'static str> = paths.iter().map(|p| kind_icon(p)).collect();
            if cx.try_global::<Dragged>().map(|d| d.0) != Some(paths.len()) {
                cx.set_global(Dragged(paths.len()));
                cx.set_global(Icons(kinds));
                cx.refresh_windows();
            }
        })
        .child(
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .child(stack)
                .child(label),
        )
        .into_any_element()
}
