//! `components/design/Menu.tsx` `MenuItem` (at least 40 high, padding 8 12,
//! gap 8, 13/20, radius `--z-shape-row`; hover `--z-float-hover`;
//! disabled 50%; a danger item in `--z-danger`), the menu sheet
//! (`menu_surface`: the floating sheet, padding 6, gap 2) and
//! `MenuButton.tsx` (a channel / sidebar row: margin 0 8, padding 0 8,
//! radius 8, medium; normal 34 high, gap 8, 15px; thin 30, gap 6, 13px;
//! attention normal / muted / active / selected, the selected one with
//! `--z-nav-selected`, semibold and a 3×16 accent bar at the start; the
//! alert badge shows when not hovered, actions on hover).

use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, Hsla, InteractiveElement, IntoElement,
    ParentElement, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px,
};

use super::{hrow, icon::icon, surface::popover, tokens};

type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A floating menu sheet (context menus, dropdowns): at least 200 wide.
pub fn menu_surface(cx: &App) -> gpui::Div {
    popover(cx).min_w(px(200.)).p(px(6.)).gap(px(2.))
}

/// A thin line between groups of menu items.
pub fn menu_divider(cx: &App) -> gpui::Div {
    div()
        .h(px(1.))
        .mx(px(6.))
        .my(px(4.))
        .bg(tokens(cx).float_divider)
}

#[derive(IntoElement)]
pub struct MenuItem {
    id: ElementId,
    label: SharedString,
    icon: Option<&'static str>,
    trailing: Option<AnyElement>,
    danger: bool,
    disabled: bool,
    selected: bool,
    on_click: Option<OnClick>,
}

impl MenuItem {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            trailing: None,
            danger: false,
            disabled: false,
            selected: false,
            on_click: None,
        }
    }
    pub fn icon(mut self, name: &'static str) -> Self {
        self.icon = Some(name);
        self
    }
    /// Something at the end (a shortcut, a check, a caret).
    pub fn trailing(mut self, e: impl IntoElement) -> Self {
        self.trailing = Some(e.into_any_element());
        self
    }
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    pub fn selected(mut self, on: bool) -> Self {
        self.selected = on;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for MenuItem {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = tokens(cx);
        let fg = if self.danger { t.danger } else { t.fg_primary };
        let ic = if self.danger { t.danger } else { t.float_icon };
        let hover = if self.danger {
            t.danger.opacity(0.12)
        } else {
            t.float_hover
        };
        let enabled = !self.disabled;
        hrow()
            .id(self.id)
            .w_full()
            .min_h(px(40.))
            .py(px(8.))
            .px(px(12.))
            .gap(px(8.))
            .items_center()
            .rounded(px(t.shape_row()))
            .text_size(px(13.))
            .line_height(px(20.))
            .text_color(fg)
            .when(self.selected, |d| d.bg(t.float_hover))
            .when(enabled, move |d| {
                d.cursor_pointer().hover(move |s| s.bg(hover))
            })
            .when(!enabled, |d| d.opacity(t.disabled_opacity))
            .when_some(self.icon, |d, n| d.child(icon(n, 18., ic)))
            .child(div().flex_1().min_w_0().truncate().child(self.label))
            .children(self.trailing)
            .when_some(self.on_click.filter(|_| enabled), |d, f| {
                d.on_click(move |e, w, cx| f(e, w, cx))
            })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MenuButtonSize {
    #[default]
    Normal,
    Thin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MenuButtonAttention {
    #[default]
    Normal,
    Muted,
    Active,
    Selected,
}

#[derive(IntoElement)]
pub struct MenuButton {
    id: ElementId,
    label: SharedString,
    icon: Option<AnyElement>,
    icon_name: Option<&'static str>,
    size: MenuButtonSize,
    attention: MenuButtonAttention,
    alert: Option<AnyElement>,
    actions: Vec<AnyElement>,
    on_click: Option<OnClick>,
}

impl MenuButton {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            icon_name: None,
            size: MenuButtonSize::Normal,
            attention: MenuButtonAttention::Normal,
            alert: None,
            actions: vec![],
            on_click: None,
        }
    }
    /// A registry icon, coloured by the row's state.
    pub fn icon(mut self, name: &'static str) -> Self {
        self.icon_name = Some(name);
        self
    }
    /// Any leading element (an avatar, a server icon).
    pub fn leading(mut self, e: impl IntoElement) -> Self {
        self.icon = Some(e.into_any_element());
        self
    }
    pub fn size(mut self, s: MenuButtonSize) -> Self {
        self.size = s;
        self
    }
    pub fn attention(mut self, a: MenuButtonAttention) -> Self {
        self.attention = a;
        self
    }
    /// The badge at the end (an `Unreads`), hidden while hovered.
    pub fn alert(mut self, e: impl IntoElement) -> Self {
        self.alert = Some(e.into_any_element());
        self
    }
    /// Buttons shown on hover.
    pub fn action(mut self, e: impl IntoElement) -> Self {
        self.actions.push(e.into_any_element());
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for MenuButton {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = tokens(cx);
        let (h, gap, font) = match self.size {
            MenuButtonSize::Normal => (t.row_height, 8., 15.),
            MenuButtonSize::Thin => (30., 6., 13.),
        };
        let selected = self.attention == MenuButtonAttention::Selected;
        let (fg, ic): (Hsla, Hsla) = match self.attention {
            MenuButtonAttention::Normal => (t.fg_secondary, t.icon_muted),
            MenuButtonAttention::Muted => (t.fg_muted, t.icon_muted),
            MenuButtonAttention::Active => (t.fg_primary, t.icon_hover),
            MenuButtonAttention::Selected => (t.fg_primary, t.icon_hover),
        };
        let (hover_bg, hover_fg, pressed) = (t.nav_hover, t.fg_primary, t.nav_selected);
        let group: SharedString = format!("kit-mb-{:?}", self.id).into();
        let rtl = super::rtl();
        let has_actions = !self.actions.is_empty();
        hrow()
            .id(self.id)
            .group(group.clone())
            .relative()
            .mx(px(8.))
            .px(px(8.))
            .h(px(h))
            .gap(px(gap))
            .items_center()
            .rounded(px(t.shape_chip()))
            .text_size(px(font))
            .font_weight(if selected {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(fg)
            .cursor_pointer()
            .when(selected, |d| d.bg(t.nav_selected))
            .when(!selected, move |d| {
                d.hover(move |s| s.bg(hover_bg).text_color(hover_fg))
                    .active(move |s| s.bg(pressed))
            })
            .when(selected, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px((h - 16.) / 2.))
                        .map(|d| {
                            if rtl {
                                d.right(px(-8.))
                            } else {
                                d.left(px(-8.))
                            }
                        })
                        .w(px(3.))
                        .h(px(16.))
                        .rounded_full()
                        .bg(t.accent),
                )
            })
            .when_some(self.icon_name, |d, n| d.child(icon(n, 20., ic)))
            .children(self.icon)
            .child(div().flex_1().min_w_0().truncate().child(self.label))
            .when_some(self.alert, |d, a| {
                d.child(
                    div()
                        .flex_none()
                        .when(has_actions, |d| {
                            d.group_hover(group.clone(), |s| s.hidden())
                        })
                        .child(a),
                )
            })
            .when(has_actions, |d| {
                d.child(
                    hrow()
                        .flex_none()
                        .gap(px(2.))
                        .hidden()
                        .group_hover(group.clone(), |s| s.flex())
                        .children(self.actions),
                )
            })
            .when_some(self.on_click, |d, f| {
                d.on_click(move |e, w, cx| f(e, w, cx))
            })
    }
}
