//! `components/design/LineTabs.tsx`: text tabs with an underline. Gap 20;
//! `ruled` adds a `--z-border-soft` line under the row. Each tab is 36
//! high, 14px semibold `--z-fg-muted` (primary on hover and when
//! selected); the selected one has a 2px accent bar (radius 2 2 0 0) on
//! the rule. An optional count after the label.

use std::rc::Rc;

use gpui::{
    App, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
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
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = tokens(cx);
        let focus = t.focus;
        hrow()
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
                        let hover = t.fg_primary;
                        let f = self.on_change.clone();
                        hrow()
                            .id(super::sub(&self.id, i))
                            .relative()
                            .h(px(36.))
                            .gap(px(6.))
                            .items_center()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if selected { t.fg_primary } else { t.fg_muted })
                            .whitespace_nowrap()
                            .when(!selected, move |d| {
                                d.cursor_pointer().hover(move |s| s.text_color(hover))
                            })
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
                            .when(selected, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .left_0()
                                        .right_0()
                                        .bottom(px(if self.ruled { -1. } else { 0. }))
                                        .h(px(2.))
                                        .rounded_t(px(2.))
                                        .bg(t.accent),
                                )
                            })
                            .when_some(f.filter(|_| !selected), move |d, f| {
                                d.on_click(move |_, w, cx| f(value.clone(), w, cx))
                            })
                    }),
            )
    }
}
