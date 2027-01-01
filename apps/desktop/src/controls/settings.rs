//! Settings › Keyboard shortcuts: Stream Deck and other controllers.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, Entity, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Window, div,
};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use super::Controls;
use crate::ui::colors;
use crate::ui::settings::parts::{Variant, row, row_button, section, toggle};

pub struct Rows {
    controls: Option<Entity<Controls>>,
}

impl Rows {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let controls = super::get(cx);
        if let Some(c) = &controls {
            cx.observe(c, |_, _, cx| cx.notify()).detach();
        }
        Self { controls }
    }
}

impl Render for Rows {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(controls) = self.controls.clone() else {
            return div();
        };
        let p = colors(cx);
        let (on, no_port, allowed) = {
            let c = controls.read(cx);
            (c.saved.on, c.no_port, c.saved.allowed.clone())
        };
        let flip = {
            let controls = controls.clone();
            move |cx: &mut gpui::App| controls.update(cx, |c, cx| c.set_on(!on, cx))
        };
        let flip2 = flip.clone();
        let mut out = section(t("Stream Deck and other controllers")).row(
            row("controls-on", t("Control calls from outside the window"))
                .icon(L::Keyboard)
                .description(if no_port {
                    t("Another program on this computer uses the connection. Close it, then switch this on again.")
                } else {
                    t("For Stream Deck, StreamController and similar. A new controller asks you first.")
                })
                .on_click(move |_, cx| flip(cx))
                .control(toggle(&p, "controls-on-t", on, move |_, _, cx| flip2(cx))),
        );
        if on {
            for a in allowed {
                let (controls, hash) = (controls.clone(), a.hash.clone());
                let id = |what: &str| {
                    SharedString::from(format!(
                        "controls-{what}-{}",
                        &a.hash[..12.min(a.hash.len())]
                    ))
                };
                out = out.row(
                    row(id("row"), crate::ui::pages::applications::isolate(&a.name)).control(
                        row_button(&p, id("b"), t("Remove"), Variant::Tonal).on_click(
                            move |_, _, cx| controls.update(cx, |c, cx| c.forget(&hash, cx)),
                        ),
                    ),
                );
            }
        }
        div().when(true, |d| d.child(out.render(&p)))
    }
}
