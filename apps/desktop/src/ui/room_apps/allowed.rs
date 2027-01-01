//! Settings, Connected apps: the activities of bots this person opened, what
//! each may know, and taking it back. Nothing is drawn while there are none.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, Entity, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window,
    div, px,
};
use gpui_component::v_flex;
use zrzur_core::room_app::RoomAppAllowed;
use zrzur_i18n::t;

use super::{call, made_by, permission_name};
use crate::state::AppState;
use crate::ui::settings::parts::{self, Variant, row};
use crate::ui::{avatar, colors, dir_text};

pub struct AllowedActivities {
    state: Entity<AppState>,
    /// `None`: not asked yet
    list: Option<Vec<RoomAppAllowed>>,
    asked: bool,
    /// being taken back
    busy: Option<String>,
    error: Option<String>,
}

impl AllowedActivities {
    pub fn new(state: Entity<AppState>) -> Self {
        Self {
            state,
            list: None,
            asked: false,
            busy: None,
            error: None,
        }
    }

    fn load(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.asked = true;
        #[cfg(debug_assertions)]
        if super::dev::on() {
            self.list = Some(super::dev::allowed());
            return;
        }
        call(
            &self.state.clone(),
            window,
            cx,
            |api| async move { api.allowed_room_apps().await },
            |this: &mut Self, r, _, cx| {
                match r {
                    Ok(l) => this.list = Some(RoomAppAllowed::by_app(l)),
                    Err((e, _)) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn take_back(&mut self, app: String, window: &Window, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        self.error = None;
        cx.notify();
        #[cfg(debug_assertions)]
        if super::dev::on() {
            return self.gone(&app);
        }
        self.busy = Some(app.clone());
        let id = app.clone();
        call(
            &self.state.clone(),
            window,
            cx,
            move |api| async move { api.take_back_room_app(&id).await },
            move |this: &mut Self, r, _, cx| {
                this.busy = None;
                match r {
                    Ok(()) => {
                        if let Some(account) = this.state.read(cx).open_account_key() {
                            crate::ui::activity::cache::forget_app(&account, &app);
                        }
                        this.gone(&app)
                    }
                    Err((e, _)) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn gone(&mut self, app: &str) {
        self.list
            .iter_mut()
            .for_each(|l| l.retain(|a| a.app_id != app));
    }
}

/// What it may know, in one line
fn knows(a: &RoomAppAllowed) -> String {
    let mut all = vec![t("Your name and picture").into_owned()];
    // who they are on Zrzur, for its own server
    if a.signed_in.iter().any(|s| s == "identify") {
        all.push(t("Signed in with your Zrzur account").into_owned());
    }
    if a.signed_in.iter().any(|s| s == "servers.read") {
        all.push(t("The list of your servers").into_owned());
    }
    all.extend(a.allowed.iter().map(|p| permission_name(*p)));
    all.join(" · ")
}

impl Render for AllowedActivities {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.asked {
            self.load(window, cx);
        }
        let p = colors(cx);
        let page = v_flex().w_full();
        let none = self.list.as_ref().is_none_or(Vec::is_empty);
        if none && self.error.is_none() {
            return page;
        }
        let mut sec = parts::section(t("Activities").into_owned())
            .description(t("Taking it back closes the activity where you have it open and signs you out of it. You are asked again the next time."));
        if let Some(e) = &self.error {
            sec = sec.row(row("room-apps-allowed-error", e.clone()));
        }
        let s = self.state.read(cx);
        for a in self.list.iter().flatten() {
            let (me, id) = (cx.entity().downgrade(), a.app_id.clone());
            let busy = self.busy.is_some();
            let button = parts::button(
                &p,
                SharedString::from(format!("room-apps-back-{id}")),
                t("Take back"),
                Variant::Outlined,
            )
            .when(busy, |b| b.opacity(0.5));
            let button =
                gpui::StatefulInteractiveElement::on_click(button, move |_, window, cx| {
                    let _ = me.update(cx, |this, cx| this.take_back(id.clone(), window, cx));
                });
            let name = if a.name.is_empty() {
                t("Unknown").into_owned()
            } else {
                a.name.clone()
            };
            sec = sec.row(
                row(
                    SharedString::from(format!("room-apps-allowed-{}", a.app_id)),
                    name,
                )
                .icon_el(avatar::avatar(
                    avatar::user_avatar(s, &a.app_id, None),
                    36.,
                    &p,
                    None,
                ))
                .description_el(
                    v_flex()
                        .gap(px(4.))
                        .when(!a.developer.is_empty(), |d| {
                            d.child(div().child(dir_text::says_line(made_by(&a.developer))))
                        })
                        .child(div().child(dir_text::says(knows(a)))),
                )
                .control(button),
            );
        }
        page.child(sec.render(&p))
    }
}
