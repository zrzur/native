//! "Stream Deck wants to control your calls": asked once for each controller.

use gpui::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Window,
};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use super::Controls;
use crate::ui::modals::frame::{self, Action, ActionVariant, Frame, Size};
use crate::ui::{arg, tf};

pub struct Ask {
    controls: Entity<Controls>,
    conn: u64,
    name: String,
    /// The box closes itself once, then it is only on its way out
    done: bool,
}

pub fn open(
    controls: Entity<Controls>,
    conn: u64,
    name: String,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|cx| {
        // the controller went away or two minutes passed: nothing to answer
        cx.observe_in(&controls, window, |this: &mut Ask, controls, window, cx| {
            if !this.done && !controls.read(cx).asks(this.conn) {
                this.done = true;
                window.defer(cx, |window, cx| frame::close(window, cx));
            }
        })
        .detach();
        Ask {
            controls: controls.clone(),
            conn,
            name,
            done: false,
        }
    });
    let shown = view.clone();
    // only a button or Escape answers, never a click beside the box
    frame::open_dismissable(window, cx, Size::Sm, true, view, move |_, cx| {
        shown.update(cx, |this, cx| {
            this.done = true;
            this.tell(false, cx);
        });
    });
}

impl Ask {
    fn tell(&self, yes: bool, cx: &mut Context<Self>) {
        let conn = self.conn;
        self.controls.update(cx, |c, cx| c.answer(conn, yes, cx));
    }
}

impl Render for Ask {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let answer = |yes: bool, cx: &mut Context<Self>| {
            let weak = cx.entity().downgrade();
            move |window: &mut Window, cx: &mut App| {
                let _ = weak.update(cx, |this, cx| {
                    this.done = true;
                    this.tell(yes, cx);
                });
                frame::close(window, cx);
            }
        };
        let (no, yes) = (answer(false, cx), answer(true, cx));
        Frame::new("controller-ask")
            .title(tf("Allow {0} to control your calls?", &[arg(crate::ui::pages::applications::isolate(&self.name))]))
            .description(
                t("It can switch your microphone, your hearing and your camera on and off, open or stop screen sharing, and leave the call. It sees whether you are in a call, but not with whom, and no messages.")
                    .into_owned(),
            )
            .show_close(false)
            .action(Action::new(t("Not now").into_owned()).variant(ActionVariant::Secondary).on_click(no))
            .action(Action::new(t("Allow").into_owned()).icon(L::Keyboard).on_click(yes))
            .child(gpui::div())
    }
}
