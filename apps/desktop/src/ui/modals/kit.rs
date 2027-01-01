//! Form parts the dialogs of this lane need beyond the shared frame
//! (`frame.rs`, the web's `Dialog.tsx`): `Form2.Checkbox`
//! (`components/ui/components/design/Checkbox.tsx`, drawn as a switch) and
//! the `TextField` options the frame's `text_field` leaves out (password
//! with show/hide, disabled, prefix/suffix, a textarea, invalid).

use gpui::Focusable as _;
use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{input::InputState, v_flex};

use crate::ui::kit::text_field::{FieldLook, ease_focus, field_frame_still, field_input};

use crate::ui::colors;
use crate::ui::settings::parts::{self, hrow};

/// `Form2.Checkbox`: the switch (38×22 track, 16px knob) and its 14/18
/// label in `--z-fg-primary`, 10 apart; 50% when disabled.
pub fn checkbox(
    id: impl Into<ElementId>,
    checked: bool,
    disabled: bool,
    label: impl Into<SharedString>,
    cx: &App,
    on_change: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let p = colors(cx);
    let on_change = Rc::new(on_change);
    let f = on_change.clone();
    // the words first, the switch at the end: one place for the switches of
    // every box (Maher 2026-12-23)
    hrow()
        .id(id)
        .w_full()
        .min_w_0()
        .min_h(px(28.))
        .gap(px(12.))
        .items_center()
        .text_color(p.fg_primary)
        .when(disabled, |d| d.opacity(0.5))
        .when(!disabled, |d| {
            d.cursor_pointer()
                .on_click(move |_, window, cx| f(!checked, window, cx))
        })
        // (lane setx) the label takes the rest of the line and wraps (a long
        // one, like the create-bot terms, was cut off at the dialog's edge)
        .child(
            crate::ui::settings::setx_kit::start(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(14.))
                    .line_height(px(20.)),
            )
            .child(crate::ui::dir_text::says(label.into())),
        )
        // 2 px in: the keyboard's ring is not cut by the scrolling body
        .child(div().flex_none().p(px(2.)).child(parts::toggle(
            &p,
            "switch",
            checked,
            move |v, window, cx| {
                if !disabled {
                    on_change(v, window, cx)
                }
            },
        )))
}

/// The web's `TextField` with every option: label row (13 medium, counter
/// at the far end, 90% of the limit in `--z-status-warning`), then the
/// control (44 high, 14 inline padding, radius 10, `--z-field-bg`, 1px
/// `--z-field-border`, accent when focused, `--z-danger` when invalid).
pub struct Field {
    state: Entity<InputState>,
    id: ElementId,
    label: Option<SharedString>,
    max: Option<usize>,
    disabled: bool,
    masked: bool,
    prefix: Option<AnyElement>,
    suffix: Option<AnyElement>,
    invalid: bool,
    helper: Option<SharedString>,
    /// the look of a creation card
    card: bool,
    multiline: bool,
    ltr: bool,
}

pub fn field(id: impl Into<ElementId>, state: &Entity<InputState>) -> Field {
    Field {
        state: state.clone(),
        id: id.into(),
        label: None,
        max: None,
        disabled: false,
        masked: false,
        prefix: None,
        suffix: None,
        invalid: false,
        helper: None,
        multiline: false,
        // one look for the fields of every box (Maher 2026-12-23)
        card: true,
        ltr: false,
    }
}

impl Field {
    pub fn label(mut self, l: impl Into<SharedString>) -> Self {
        self.label = Some(l.into());
        self
    }
    /// `maxlength` + `counter`
    /// In a creation card (`Frame::creation`): the name is large, as every
    /// field of the card, and the count shows only when the end is near.
    pub fn card(mut self) -> Self {
        self.card = true;
        self
    }
    pub fn counter(mut self, max: usize) -> Self {
        self.max = Some(max);
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    /// `type="password"` with the show/hide eye
    pub fn password(mut self) -> Self {
        self.masked = true;
        self
    }
    pub fn prefix(mut self, e: impl IntoElement) -> Self {
        self.prefix = Some(e.into_any_element());
        self
    }
    pub fn suffix(mut self, e: impl IntoElement) -> Self {
        self.suffix = Some(e.into_any_element());
        self
    }
    pub fn invalid(mut self, on: bool) -> Self {
        self.invalid = on;
        self
    }
    pub fn helper(mut self, h: impl Into<SharedString>) -> Self {
        self.helper = Some(h.into());
        self
    }
    /// a `textarea` (at least 72 high)
    pub fn multiline(mut self) -> Self {
        self.multiline = true;
        self
    }
    /// text that is always Latin (a username): starts on the left, in the
    /// Arabic interface too
    pub fn ltr(mut self) -> Self {
        self.ltr = true;
        self
    }

    pub fn render(mut self, window: &Window, cx: &App) -> AnyElement {
        let p = colors(cx);
        let st = self.state.read(cx);
        let len = st.value().chars().count();
        let focused = st.focus_handle(cx).is_focused(window);
        if self.card && self.max.is_some_and(|max| len * 10 < max * 8) {
            self.max = None;
        }
        let card = self.card;
        let head = (self.label.is_some() || self.max.is_some()).then(|| {
            hrow()
                .w_full()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if focused {
                            p.fg_primary
                        } else {
                            p.fg_secondary
                        })
                        .when(card, |d| {
                            d.text_size(px(16.))
                                .line_height(px(20.))
                                .text_color(p.fg_primary)
                        })
                        .child(crate::ui::dir_text::says_line(
                            self.label.clone().unwrap_or_default(),
                        )),
                )
                .when_some(self.max, |d, max| {
                    d.child(
                        div()
                            .text_size(px(12.))
                            .text_color(if len * 10 >= max * 9 {
                                p.warning
                            } else {
                                p.fg_muted
                            })
                            .child(format!("{len}/{max}")),
                    )
                })
        });
        // (lane inputs) the one field look and its unpadded text box
        let mut input = field_input(&self.state, self.ltr).disabled(self.disabled);
        if self.masked {
            input = input.mask_toggle();
        }
        let look = FieldLook::focused(focused)
            .invalid(self.invalid)
            .disabled(self.disabled)
            .multiline(self.multiline);
        let frame = field_frame_still(self.id.clone(), look);
        v_flex()
            .w_full()
            .gap(px(8.))
            .when_some(head, |d, h| d.child(h))
            .child(ease_focus(
                frame
                    .when_some(self.prefix, |d, e| {
                        d.child(
                            div()
                                .flex_none()
                                .text_size(px(14.))
                                .text_color(p.fg_muted)
                                .child(e),
                        )
                    })
                    .child(div().flex_1().min_w_0().child(input))
                    .when_some(self.suffix, |d, e| {
                        d.child(
                            div()
                                .flex_none()
                                .text_size(px(14.))
                                .text_color(p.fg_muted)
                                .child(e),
                        )
                    }),
                self.id,
                look,
            ))
            .when_some(self.helper, |d, h| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(if card && self.invalid {
                            p.error
                        } else {
                            p.fg_muted
                        })
                        .child(crate::ui::dir_text::says(h)),
                )
            })
            .into_any_element()
    }
}
