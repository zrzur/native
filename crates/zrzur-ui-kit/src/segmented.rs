//! `components/design/Segmented.tsx`: a row of choices (gap 4), each 30
//! high, padding 0 12, radius 8, gap 6, 14px medium `--z-fg-secondary`;
//! hover: `--z-fg-primary` on 5% of it; checked: `--z-tab-active-bg` and
//! the primary text. An optional icon per item. Disabled 50%.

use std::rc::Rc;

use gpui::{
    App, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, Window, prelude::FluentBuilder, px,
};

use super::{hrow, icon::icon, surface::focus_ring, tokens};

#[derive(IntoElement)]
pub struct Segmented {
    id: ElementId,
    value: SharedString,
    items: Vec<(SharedString, SharedString, Option<&'static str>)>,
    disabled: bool,
    full_width: bool,
    on_change: Option<Rc<dyn Fn(SharedString, &mut Window, &mut App)>>,
}

impl Segmented {
    pub fn new(id: impl Into<ElementId>, value: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            value: value.into(),
            items: vec![],
            disabled: false,
            full_width: false,
            on_change: None,
        }
    }
    pub fn item(mut self, value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        self.items.push((value.into(), label.into(), None));
        self
    }
    pub fn item_icon(
        mut self,
        value: impl Into<SharedString>,
        label: impl Into<SharedString>,
        icon: &'static str,
    ) -> Self {
        self.items.push((value.into(), label.into(), Some(icon)));
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    /// Items share the width equally.
    pub fn full_width(mut self) -> Self {
        self.full_width = true;
        self
    }
    pub fn on_change(mut self, f: impl Fn(SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Segmented {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = tokens(cx);
        let enabled = !self.disabled;
        let focus = t.focus;
        let count = self.items.len();
        hrow()
            // (lane infra) one choice of several to screen readers
            .id((self.id.clone(), "group"))
            .role(gpui::Role::RadioGroup)
            .gap(px(4.))
            .when(self.full_width, |d| d.w_full())
            .when(!enabled, |d| d.opacity(t.disabled_opacity))
            .children(
                self.items
                    .into_iter()
                    .enumerate()
                    .map(|(i, (value, label, ic))| {
                        let checked = value == self.value;
                        let fg = if checked {
                            t.fg_primary
                        } else {
                            t.fg_secondary
                        };
                        let (hover_fg, hover_bg) = (t.fg_primary, t.fg_primary.opacity(0.05));
                        let f = self.on_change.clone();
                        hrow()
                            .id(super::sub(&self.id, i))
                            .role(gpui::Role::RadioButton) // (lane infra)
                            .aria_label(label.clone())
                            .aria_toggled(if checked {
                                gpui::Toggled::True
                            } else {
                                gpui::Toggled::False
                            })
                            .aria_position_in_set(i + 1)
                            .aria_size_of_set(count)
                            .h(px(30.))
                            .px(px(12.))
                            .gap(px(6.))
                            .items_center()
                            .justify_center()
                            .when(self.full_width, |d| d.flex_1())
                            .rounded(px(8.))
                            .text_size(px(14.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(fg)
                            .whitespace_nowrap()
                            .when(checked, |d| d.bg(t.tab_active_bg))
                            .when(enabled && !checked, move |d| {
                                d.cursor_pointer()
                                    .hover(move |s| s.text_color(hover_fg).bg(hover_bg))
                            })
                            .when(enabled, |d| {
                                d.tab_index(0)
                                    .on_mouse_down(gpui::MouseButton::Left, |_, w, _| {
                                        w.prevent_default()
                                    })
                                    .focus_visible(move |s| s.shadow(focus_ring(focus)))
                            })
                            .when_some(ic, |d, n| d.child(icon(n, 16., fg)))
                            .child(label)
                            .when_some(f.filter(|_| enabled && !checked), move |d, f| {
                                d.on_click(move |_, w, cx| f(value.clone(), w, cx))
                            })
                    }),
            )
    }
}
