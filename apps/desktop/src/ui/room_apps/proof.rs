//! "This address is mine": the line that proves it, as a DNS record or a
//! file, and the look for it on the person's press.

use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use gpui_component::{Icon, v_flex};
use gpui_kit_assets::IconName as L;
use zrzur_core::room_app::{RoomAppOwned, RoomAppProof};
use zrzur_i18n::{t, t_args};

use super::call;
use crate::state::AppState;
use crate::ui::colors;
use crate::ui::modals::event_parts;
use crate::ui::modals::frame::{self, Action, Frame};

pub(super) type OnOwned = Rc<dyn Fn(RoomAppOwned, &mut App)>;

pub struct Proof {
    state: Entity<AppState>,
    bot: String,
    host: String,
    proof: String,
    method: RoomAppProof,
    copied: Option<&'static str>,
    busy: bool,
    error: Option<String>,
    done: OnOwned,
}

pub(super) fn open(
    state: &Entity<AppState>,
    bot: &str,
    host: &str,
    proof: &str,
    done: OnOwned,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|_| Proof {
        state: state.clone(),
        bot: bot.to_owned(),
        host: host.to_owned(),
        proof: proof.to_owned(),
        method: RoomAppProof::Dns,
        copied: None,
        busy: false,
        error: None,
        done,
    });
    frame::open(window, cx, frame::CARD, false, view.clone());
    crate::ui::modals::dev_view(cx, &view, |this: &mut Proof, cmd, _, window, cx| {
        match cmd {
            "file" => this.method = RoomAppProof::Website,
            "check" => this.check(window, cx),
            _ => {}
        }
        cx.notify();
    });
}

impl Proof {
    fn check(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        self.error = None;
        cx.notify();
        let (bot, host, method) = (self.bot.clone(), self.host.clone(), self.method);
        call(
            &self.state.clone(),
            window,
            cx,
            move |api| async move { api.prove_room_app_host(&bot, &host, method).await },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(owned) => {
                        (this.done)(owned, cx);
                        frame::close(window, cx);
                    }
                    Err((e, _)) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// A name over a value that is copied with a press
    fn value(
        &self,
        id: &'static str,
        label: String,
        value: String,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let p = colors(cx);
        let done = self.copied == Some(id);
        let hover = crate::ui::settings::parts::field_border_hover();
        let copy = value.clone();
        event_parts::labelled(
            &p,
            label,
            false,
            // always read left to right
            gpui_component::h_flex() // ltr-ok: a code
                .id(id)
                .role(gpui::Role::Button)
                .aria_label(t("Copy").into_owned())
                .w_full()
                .min_h(px(44.))
                .px(px(14.))
                .py(px(8.))
                .gap(px(12.))
                .items_center()
                .rounded(px(crate::ui::kit::shape::field()))
                .bg(p.field)
                .border_1()
                .border_color(crate::ui::settings::parts::field_border())
                .cursor_pointer()
                .hover(move |d| d.border_color(hover))
                .on_click(cx.listener(move |this, _, _, cx| {
                    crate::ui::modals::copy(cx, copy.clone());
                    this.copied = Some(id);
                    cx.notify();
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_left()
                        .font_family(crate::ui::reading::code_font())
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .text_color(p.fg_primary)
                        .child(value),
                )
                .child(
                    Icon::new(if done { L::Check } else { L::Copy })
                        .size(px(16.))
                        .text_color(if done { p.fg_primary } else { p.fg_muted }),
                ),
        )
    }
}

impl Render for Proof {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let me = cx.entity().downgrade();
        let pick = me.clone();
        let tabs = event_parts::part_tabs(
            &p,
            "room-app-proof",
            self.method,
            vec![
                (RoomAppProof::Dns, t("A DNS TXT record").into_owned()),
                (
                    RoomAppProof::Website,
                    t("A file on the website").into_owned(),
                ),
            ],
            move |m, _, cx| {
                let _ = pick.update(cx, |this, cx| {
                    (this.method, this.error) = (m, None);
                    cx.notify();
                });
            },
        );
        let first = match self.method {
            RoomAppProof::Dns => self.value(
                "proof-name",
                t("Name of the record").into_owned(),
                format!("_zrzur-verification.{}", self.host),
                cx,
            ),
            RoomAppProof::Website => self.value(
                "proof-name",
                t("Address of the file").into_owned(),
                format!("https://{}/.well-known/zrzur-verification.txt", self.host),
                cx,
            ),
        };
        let second = self.value(
            "proof-value",
            t("What it says").into_owned(),
            self.proof.clone(),
            cx,
        );
        Frame::new("room-app-proof")
            .title(t("Is this address yours?").into_owned())
            .description(t_args(
                "Put this line at {0}. It can stay there.",
                &[("0", self.host.clone().into())],
            ))
            .show_close(false)
            .actions_at_end()
            .error(self.error.clone())
            .action(Action::cancel())
            .action(
                Action::new(t("Check now").into_owned())
                    .loading(self.busy)
                    .on_click(move |window, cx| {
                        let _ = me.update(cx, |this, cx| this.check(window, cx));
                    }),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.))
                    .child(tabs)
                    .child(first)
                    .child(second),
            )
    }
}
