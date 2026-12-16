//! `components/design/List.tsx`: a column (gap 2) of items (gap 10, at
//! least 40 high, padding 8 12, radius `--z-shape-row`, or `--z-radius`
//! when `rounded`; hover `--z-nav-hover`) with optional subheaders
//! (padding 10 15 6, 11px weight 650 muted, upper case as the web's
//! `text-transform` does for Latin scripts).

use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::v_flex;

use super::{hrow, start, tokens, weight};

/// `<List>`
pub fn list() -> gpui::Div {
    v_flex().w_full().gap(px(2.))
}

/// `<ListSubheader>`
pub fn list_subheader(text: impl Into<SharedString>, cx: &App) -> gpui::Div {
    let t = tokens(cx);
    let s: SharedString = text.into();
    start(div())
        .pt(px(10.))
        .px(px(15.))
        .pb(px(6.))
        .text_size(px(11.))
        .font_weight(weight(650))
        .text_color(t.fg_muted)
        .child(SharedString::from(s.to_uppercase()))
}

#[derive(IntoElement)]
pub struct ListItem {
    id: ElementId,
    leading: Option<AnyElement>,
    content: Vec<AnyElement>,
    trailing: Option<AnyElement>,
    rounded: bool,
    selected: bool,
    on_click: Option<Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
    /// (lane infra) what a screen reader says for the row
    a11y_label: Option<SharedString>,
}

impl ListItem {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            leading: None,
            content: vec![],
            trailing: None,
            rounded: false,
            selected: false,
            on_click: None,
            a11y_label: None,
        }
    }
    pub fn leading(mut self, e: impl IntoElement) -> Self {
        self.leading = Some(e.into_any_element());
        self
    }
    pub fn child(mut self, e: impl IntoElement) -> Self {
        self.content.push(e.into_any_element());
        self
    }
    pub fn trailing(mut self, e: impl IntoElement) -> Self {
        self.trailing = Some(e.into_any_element());
        self
    }
    pub fn rounded(mut self) -> Self {
        self.rounded = true;
        self
    }
    pub fn selected(mut self, on: bool) -> Self {
        self.selected = on;
        self
    }
    /// (lane infra) The name a screen reader says for the row.
    pub fn aria_label(mut self, l: impl Into<SharedString>) -> Self {
        self.a11y_label = Some(l.into());
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for ListItem {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = tokens(cx);
        let hover = t.nav_hover;
        let clickable = self.on_click.is_some();
        hrow()
            .id(self.id)
            // (lane infra) a list row to screen readers, chosen or not
            .role(gpui::Role::ListItem)
            .when_some(self.a11y_label, |d, l| d.aria_label(l))
            .aria_selected(self.selected)
            .w_full()
            .gap(px(10.))
            .min_h(px(40.))
            .py(px(8.))
            .px(px(12.))
            .items_center()
            .rounded(px(if self.rounded {
                t.radius
            } else {
                t.shape_row()
            }))
            .text_color(t.fg_primary)
            .text_size(px(14.))
            .when(self.selected, |d| d.bg(t.nav_selected))
            .hover(move |s| s.bg(hover))
            .when(clickable, |d| d.cursor_pointer())
            .children(self.leading)
            .child(v_flex().flex_1().min_w_0().children(self.content))
            .children(self.trailing)
            .when_some(self.on_click, |d, f| {
                d.on_click(move |e, w, cx| f(e, w, cx))
            })
    }
}
