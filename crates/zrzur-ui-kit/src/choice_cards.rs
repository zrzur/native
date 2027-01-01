//! `components/design/ChoiceCards.tsx`: a grid of N columns (gap 8) of
//! cards. A card: at least 64 high, padding 12 (36 at the end for the
//! mark), the box border, radius `--z-shape-card`, `--z-box-bg`; hover
//! `--z-card-bg-hover`; checked: an accent border on accent 7% over the
//! solid box. The mark (16, at 12/12 from the top end): a 1.5px ring at
//! `--z-fg` 28%; checked a 5px accent ring around an `--z-on-accent`
//! centre. Label 14/20 semibold, detail 13/18 muted; an optional leading
//! icon or picture.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::v_flex;

use super::{hrow, surface::focus_ring, tokens};
use crate::theme::tokens::mix;

pub struct Choice {
    pub value: SharedString,
    pub label: SharedString,
    pub detail: Option<SharedString>,
    pub art: Option<AnyElement>,
    pub disabled: bool,
}

impl Choice {
    pub fn new(value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            detail: None,
            art: None,
            disabled: false,
        }
    }
    pub fn detail(mut self, d: impl Into<SharedString>) -> Self {
        self.detail = Some(d.into());
        self
    }
    /// A leading icon or preview.
    pub fn art(mut self, e: impl IntoElement) -> Self {
        self.art = Some(e.into_any_element());
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
}

/// The selection mark alone.
pub fn choice_mark(checked: bool, cx: &App) -> gpui::Div {
    let t = tokens(cx);
    if checked {
        div()
            .flex_none()
            .size(px(16.))
            .rounded_full()
            .border(px(5.))
            .border_color(t.accent)
            .bg(t.on_accent)
    } else {
        div()
            .flex_none()
            .size(px(16.))
            .rounded_full()
            .border(px(1.5))
            .border_color(t.fg_primary.opacity(0.28))
    }
}

#[derive(IntoElement)]
pub struct ChoiceCards {
    id: ElementId,
    value: SharedString,
    columns: usize,
    choices: Vec<Choice>,
    on_change: Option<Rc<dyn Fn(SharedString, &mut Window, &mut App)>>,
}

impl ChoiceCards {
    pub fn new(
        id: impl Into<ElementId>,
        value: impl Into<SharedString>,
        choices: Vec<Choice>,
    ) -> Self {
        Self {
            id: id.into(),
            value: value.into(),
            columns: 2,
            choices,
            on_change: None,
        }
    }
    pub fn columns(mut self, n: usize) -> Self {
        self.columns = n.max(1);
        self
    }
    pub fn on_change(mut self, f: impl Fn(SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for ChoiceCards {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = tokens(cx);
        let cols = self.columns;
        let focus = t.focus;
        let rtl = super::rtl();
        let mut rows: Vec<Vec<AnyElement>> = vec![];
        for (i, c) in self.choices.into_iter().enumerate() {
            let checked = c.value == self.value;
            let enabled = !c.disabled;
            let hover = t.card_bg_hover;
            let f = self.on_change.clone();
            let v = c.value.clone();
            let card = hrow()
                .id(super::sub(&self.id, i))
                .relative()
                .flex_1()
                .min_w_0()
                .min_h(px(64.))
                .p(px(12.))
                .map(|d| if rtl { d.pl(px(36.)) } else { d.pr(px(36.)) })
                .gap(px(10.))
                .items_center()
                .rounded(px(t.shape_card()))
                .border_1()
                .map(|d| {
                    if checked {
                        d.border_color(t.accent)
                            .bg(mix(t.accent, t.box_solid(), 0.07))
                    } else {
                        d.border_color(t.box_border()).bg(t.box_bg())
                    }
                })
                .when(enabled && !checked, move |d| {
                    d.cursor_pointer().hover(move |s| s.bg(hover))
                })
                .when(!enabled, |d| {
                    d.opacity(t.disabled_opacity).cursor_not_allowed()
                })
                .tab_index(0)
                .on_mouse_down(gpui::MouseButton::Left, |_, w, _| w.prevent_default())
                .focus_visible(move |s| s.shadow(focus_ring(focus)))
                .children(c.art)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(14.))
                                .line_height(px(20.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.fg_primary)
                                .child(c.label),
                        )
                        .when_some(c.detail, |d, s| {
                            d.child(
                                div()
                                    .text_size(px(13.))
                                    .line_height(px(18.))
                                    .text_color(t.fg_muted)
                                    .child(s),
                            )
                        }),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(12.))
                        .map(|d| {
                            if rtl {
                                d.left(px(12.))
                            } else {
                                d.right(px(12.))
                            }
                        })
                        .child(choice_mark(checked, cx)),
                )
                .when_some(f.filter(|_| enabled && !checked), move |d, f| {
                    d.on_click(move |_, w, cx| f(v.clone(), w, cx))
                });
            if rows.last().is_none_or(|r| r.len() == cols) {
                rows.push(vec![]);
            }
            rows.last_mut().unwrap().push(card.into_any_element());
        }
        v_flex()
            .w_full()
            .gap(px(8.))
            .children(rows.into_iter().map(|mut r| {
                while r.len() < cols {
                    r.push(div().flex_1().into_any_element());
                }
                hrow().w_full().gap(px(8.)).items_stretch().children(r)
            }))
    }
}
