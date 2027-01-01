//! `components/design/CategoryButton.tsx`: a settings row button. Gap 12,
//! at least 48 high, padding 11 14, radius `--z-shape-card`, the card
//! border, `--z-card-bg` and lift; hover (when it links) `--z-box-selected`;
//! disabled 55%. The icon slot is 20 (24 with an icon) in
//! `--z-icon-neutral` (`--z-icon-active` when filled); the text 14/20
//! medium with a 13/18 muted description; the action at the end (24, in
//! `--z-icon-muted`): chevron (caret-right 18, mirrored), collapse
//! (caret-down), external (arrow-square-out), copy. Variants tertiary (no
//! border or fill, radius 6, at least 40) and tertiary-alt
//! (`--z-box-selected` with the active icon). `category_group` joins rows
//! in one box with a hairline between them.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, InteractiveElement, IntoElement,
    ParentElement, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::v_flex;

use super::{
    hrow,
    icon::icon,
    start,
    surface::{focus_ring, panel},
    tokens,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CategoryAction {
    #[default]
    None,
    Chevron,
    Collapse,
    External,
    Copy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CategoryVariant {
    #[default]
    Normal,
    Tertiary,
    TertiaryAlt,
}

#[derive(IntoElement)]
pub struct CategoryButton {
    id: ElementId,
    label: SharedString,
    description: Option<SharedString>,
    icon: Option<&'static str>,
    leading: Option<AnyElement>,
    action: CategoryAction,
    trailing: Option<AnyElement>,
    variant: CategoryVariant,
    filled: bool,
    disabled: bool,
    grouped: bool,
    on_click: Option<Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
}

impl CategoryButton {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            description: None,
            icon: None,
            leading: None,
            action: CategoryAction::None,
            trailing: None,
            variant: CategoryVariant::Normal,
            filled: false,
            disabled: false,
            grouped: false,
            on_click: None,
        }
    }
    pub fn description(mut self, d: impl Into<SharedString>) -> Self {
        self.description = Some(d.into());
        self
    }
    pub fn icon(mut self, name: &'static str) -> Self {
        self.icon = Some(name);
        self
    }
    /// Any leading element in the icon slot.
    pub fn leading(mut self, e: impl IntoElement) -> Self {
        self.leading = Some(e.into_any_element());
        self
    }
    pub fn action(mut self, a: CategoryAction) -> Self {
        self.action = a;
        self
    }
    /// Something before the action (a value, a toggle).
    pub fn trailing(mut self, e: impl IntoElement) -> Self {
        self.trailing = Some(e.into_any_element());
        self
    }
    pub fn variant(mut self, v: CategoryVariant) -> Self {
        self.variant = v;
        self
    }
    /// The icon in the active colour.
    pub fn filled(mut self) -> Self {
        self.filled = true;
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    /// Inside `category_group`: no own border, radius or lift.
    pub fn grouped(mut self) -> Self {
        self.grouped = true;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for CategoryButton {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = tokens(cx);
        let rtl = super::rtl();
        let enabled = !self.disabled;
        let links = self.on_click.is_some() && enabled;
        let hover = t.box_selected;
        let focus = t.focus;
        let icon_color = if self.filled || self.variant == CategoryVariant::TertiaryAlt {
            t.icon_active
        } else {
            t.icon_neutral
        };
        let action = match self.action {
            CategoryAction::None => None,
            CategoryAction::Chevron => Some((if rtl { "caret-left" } else { "caret-right" }, 18.)),
            CategoryAction::Collapse => Some(("caret-down", 18.)),
            CategoryAction::External => Some(("arrow-square-out", 18.)),
            CategoryAction::Copy => Some(("copy", 18.)),
        };
        let has_icon = self.icon.is_some() || self.leading.is_some();
        hrow()
            .id(self.id)
            .w_full()
            .gap(px(12.))
            .items_center()
            .map(|d| match self.variant {
                CategoryVariant::Normal if self.grouped => d.min_h(px(48.)).py(px(11.)).px(px(14.)),
                CategoryVariant::Normal => d
                    .min_h(px(48.))
                    .py(px(11.))
                    .px(px(14.))
                    .rounded(px(t.shape_card()))
                    .border_1()
                    .border_color(t.card_border)
                    .bg(t.card_bg)
                    .shadow(t.card_lift()),
                CategoryVariant::Tertiary => {
                    d.min_h(px(40.)).py(px(8.)).px(px(10.)).rounded(px(6.))
                }
                CategoryVariant::TertiaryAlt => d
                    .min_h(px(40.))
                    .py(px(8.))
                    .px(px(10.))
                    .rounded(px(6.))
                    .bg(t.box_selected),
            })
            .when(links, move |d| {
                d.cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .tab_index(0)
                    .on_mouse_down(gpui::MouseButton::Left, |_, w, _| w.prevent_default())
                    .focus_visible(move |s| s.shadow(focus_ring(focus)))
            })
            .when(!enabled, |d| d.opacity(0.55).cursor_not_allowed())
            .when(has_icon, |d| {
                d.child(
                    div()
                        .flex_none()
                        .size(px(24.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when_some(self.icon, |d, n| d.child(icon(n, 20., icon_color)))
                        .children(self.leading),
                )
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        start(div())
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.fg_primary)
                            .child(self.label),
                    )
                    .when_some(self.description, |d, s| {
                        d.child(
                            start(div())
                                .text_size(px(13.))
                                .line_height(px(18.))
                                .text_color(t.fg_muted)
                                .child(crate::dir_text::says(s)),
                        )
                    }),
            )
            .children(self.trailing)
            .when_some(action, |d, (n, s)| {
                d.child(
                    div()
                        .flex_none()
                        .size(px(24.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(n, s, t.icon_muted)),
                )
            })
            .when_some(self.on_click.filter(|_| enabled), |d, f| {
                d.on_click(move |e, w, cx| f(e, w, cx))
            })
    }
}

/// `CategoryButton.Group`: rows in one box with a hairline between them
/// (pass rows built with `.grouped()`).
pub fn category_group(rows: Vec<AnyElement>, cx: &App) -> gpui::Div {
    let t = tokens(cx);
    let line = t.border_subtle;
    panel(cx).children(rows.into_iter().enumerate().map(move |(i, r)| {
        div()
            .w_full()
            .when(i > 0, |d| d.border_t_1().border_color(line))
            .child(r)
    }))
}
