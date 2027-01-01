//! `components/design/LineTabs.tsx`: text tabs with an underline. Gap 20;
//! `ruled` adds a `--z-border-soft` line under the row. Each tab is 36
//! high, 14px semibold `--z-fg-muted` (primary on hover and when
//! selected); the selected one has a 2px accent bar (radius 2 2 0 0) on
//! the rule. An optional count after the label.

use std::rc::Rc;

use gpui::{
    App, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
    relative,
};

use super::{hrow, surface::focus_ring, tokens};

#[derive(IntoElement)]
pub struct LineTabs {
    id: ElementId,
    value: SharedString,
    tabs: Vec<(SharedString, SharedString, Option<SharedString>)>,
    ruled: bool,
    on_change: Option<Rc<dyn Fn(SharedString, &mut Window, &mut App)>>,
}

impl LineTabs {
    pub fn new(id: impl Into<ElementId>, value: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            value: value.into(),
            tabs: vec![],
            ruled: false,
            on_change: None,
        }
    }
    pub fn tab(mut self, value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        self.tabs.push((value.into(), label.into(), None));
        self
    }
    /// A tab with a count after its label.
    pub fn tab_count(
        mut self,
        value: impl Into<SharedString>,
        label: impl Into<SharedString>,
        count: impl Into<SharedString>,
    ) -> Self {
        self.tabs
            .push((value.into(), label.into(), Some(count.into())));
        self
    }
    pub fn ruled(mut self) -> Self {
        self.ruled = true;
        self
    }
    pub fn on_change(mut self, f: impl Fn(SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for LineTabs {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = tokens(cx);
        let focus = t.focus;
        let n_tabs = self.tabs.len();
        hrow()
            // (lane infra) a tab list to screen readers
            .id((self.id.clone(), "tablist"))
            .role(gpui::Role::TabList)
            .gap(px(20.))
            .items_end()
            .when(self.ruled, |d| {
                d.w_full().border_b_1().border_color(t.border_soft)
            })
            .children(
                self.tabs
                    .into_iter()
                    .enumerate()
                    .map(|(i, (value, label, count))| {
                        let selected = value == self.value;
                        let f = self.on_change.clone();
                        // colour 120 ms and the underline growing from the
                        // middle (scaleX, here its width), 120 ms standard
                        let tab_id = super::sub(&self.id, i);
                        let (ht, sensor) = if selected {
                            (0., None)
                        } else {
                            let (h, s) = super::presence::hover(
                                (tab_id.clone(), "lt-hover"),
                                120,
                                super::presence::Curve::Standard,
                                window,
                                cx,
                            );
                            (h, Some(s))
                        };
                        let sel = super::presence::tween(
                            (tab_id.clone(), "lt-sel"),
                            if selected { 1. } else { 0. },
                            120,
                            super::presence::Curve::Standard,
                            window,
                            cx,
                        );
                        let colour =
                            super::presence::lerp_color(t.fg_muted, t.fg_primary, ht.max(sel));
                        let k = 0.5 * (1. - sel);
                        hrow()
                            .id(tab_id)
                            // (lane infra) a tab, its name, chosen or not
                            .role(gpui::Role::Tab)
                            .aria_label(label.clone())
                            .aria_selected(selected)
                            .aria_position_in_set(i + 1)
                            .aria_size_of_set(n_tabs)
                            .relative()
                            .h(px(36.))
                            .gap(px(6.))
                            .items_center()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colour)
                            .whitespace_nowrap()
                            .when(!selected, |d| d.cursor_pointer())
                            .tab_index(0)
                            .on_mouse_down(gpui::MouseButton::Left, |_, w, _| w.prevent_default())
                            .focus_visible(move |s| s.shadow(focus_ring(focus)))
                            .child(label)
                            .when_some(count, |d, c| {
                                d.child(
                                    div()
                                        .text_color(t.fg_muted)
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(c),
                                )
                            })
                            .when(sel > 0.01, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .left(relative(k))
                                        .right(relative(k))
                                        .bottom(px(if self.ruled { -1. } else { 0. }))
                                        .h(px(2.))
                                        .rounded_t(px(2.))
                                        .bg(t.accent),
                                )
                            })
                            .children(sensor)
                            .when_some(f.filter(|_| !selected), move |d, f| {
                                d.on_click(move |_, w, cx| f(value.clone(), w, cx))
                            })
                    }),
            )
    }
}
