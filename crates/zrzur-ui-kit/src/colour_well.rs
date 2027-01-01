//! `components/design/ColourWell.tsx`: a colour swatch that opens a colour
//! picker: 40×40 (`lg` 84×56), radius 10, the colour, 1px
//! `--z-border-strong`, the focus ring. The picker itself is the caller's
//! (the web uses the browser's colour input).

use std::rc::Rc;

use gpui::{
    App, ClickEvent, ElementId, Hsla, InteractiveElement, IntoElement, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};

use super::{surface::focus_ring, tokens, tooltip::tooltip};

#[derive(IntoElement)]
pub struct ColourWell {
    id: ElementId,
    value: Hsla,
    large: bool,
    label: Option<SharedString>,
    on_click: Option<Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
}

impl ColourWell {
    pub fn new(id: impl Into<ElementId>, value: Hsla) -> Self {
        Self {
            id: id.into(),
            value,
            large: false,
            label: None,
            on_click: None,
        }
    }
    pub fn large(mut self) -> Self {
        self.large = true;
        self
    }
    pub fn label(mut self, l: impl Into<SharedString>) -> Self {
        self.label = Some(l.into());
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for ColourWell {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = tokens(cx);
        let focus = t.focus;
        let (w, h) = if self.large { (84., 56.) } else { (40., 40.) };
        div()
            .id(self.id)
            .flex_none()
            .w(px(w))
            .h(px(h))
            .rounded(px(10.))
            .bg(self.value)
            .border_1()
            .border_color(t.border_strong)
            .cursor_pointer()
            .tab_index(0)
            .on_mouse_down(gpui::MouseButton::Left, |_, w, _| w.prevent_default())
            .focus_visible(move |s| s.shadow(focus_ring(focus)))
            .when_some(self.label, |d, l| d.tooltip(tooltip(l)))
            .when_some(self.on_click, |d, f| {
                d.on_click(move |e, w, cx| f(e, w, cx))
            })
    }
}
