//! `components/design/Fab.tsx`: the floating action button: at least 48
//! wide, 48 high, padding 0 16, radius `--z-radius`, the accent fill with
//! `--z-on-accent` text (14px, weight 650), `--z-shadow-md`; hover a
//! little brighter (brightness 1.06), pressed a little lower.

use std::rc::Rc;

use gpui::{
    App, ClickEvent, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, Window, prelude::FluentBuilder, px,
};

use super::{hrow, icon::icon, surface::focus_ring, tokens, weight};

#[derive(IntoElement)]
pub struct Fab {
    id: ElementId,
    icon: Option<&'static str>,
    label: Option<SharedString>,
    on_click: Option<Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
}

impl Fab {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            icon: None,
            label: None,
            on_click: None,
        }
    }
    pub fn icon(mut self, name: &'static str) -> Self {
        self.icon = Some(name);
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

impl RenderOnce for Fab {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = tokens(cx);
        // brightness(1.06) of the accent: 6% towards white is close
        let hover = crate::theme::tokens::mix(gpui::white(), t.accent_fill, 0.06);
        let focus = t.focus;
        hrow()
            .id(self.id)
            .flex_none()
            .min_w(px(48.))
            .h(px(48.))
            .px(px(16.))
            .gap(px(8.))
            .items_center()
            .justify_center()
            .rounded(px(t.radius))
            .bg(t.accent_fill)
            .text_color(t.on_accent)
            .text_size(px(14.))
            .font_weight(weight(650))
            .shadow(t.shadow_md())
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .active(|s| s.opacity(0.96))
            .tab_index(0)
            .on_mouse_down(gpui::MouseButton::Left, |_, w, _| w.prevent_default())
            .focus_visible(move |s| s.shadow(focus_ring(focus)))
            .when_some(self.icon, |d, n| d.child(icon(n, 20., t.on_accent)))
            .when_some(self.label, |d, l| d.child(l))
            .when_some(self.on_click, |d, f| {
                d.on_click(move |e, w, cx| f(e, w, cx))
            })
    }
}
