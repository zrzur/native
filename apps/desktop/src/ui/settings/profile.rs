//! Profile → Edit profile, ported from the web's
//! `settings/user/profile/UserProfileEditor.tsx` (`Layout`, `Sections`:
//! About, Username, Images, Look; the save bar) beside the profile preview
//! card. Display name, pronouns and the status text save via `edit_me`.

use gpui::{StatefulInteractiveElement, 
    AppContext, ClickEvent, Context, Entity, FontWeight, IntoElement, ParentElement, Render, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::{
    input::{Input, InputState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::parts::{self, Variant, hrow, row, section, text};
use crate::state::AppState;
use crate::ui::avatar::{avatar, presence_of, user_avatar};
use crate::ui::{api_call, colors};

pub struct ProfilePage {
    state: Entity<AppState>,
    display_name: Entity<InputState>,
    pronouns: Entity<InputState>,
    status: Entity<InputState>,
    busy: bool,
    message: Option<(String, bool)>,
}

impl ProfilePage {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (name, pronouns, status) = {
            let s = state.read(cx);
            let me = s.store.me();
            (
                me.and_then(|u| u.display_name.clone()).unwrap_or_default(),
                me.and_then(|u| u.pronouns.clone()).unwrap_or_default(),
                me.and_then(|u| u.status.as_ref()).and_then(|st| st.text.clone()).unwrap_or_default(),
            )
        };
        let display_name = cx.new(|cx| InputState::new(window, cx).default_value(name).placeholder(t("Display name").into_owned()));
        let pronouns = cx.new(|cx| InputState::new(window, cx).default_value(pronouns).placeholder(t("Pronouns").into_owned()));
        let status = cx.new(|cx| InputState::new(window, cx).default_value(status).placeholder(t("Add status text").into_owned()));
        for input in [&display_name, &pronouns, &status] {
            cx.observe(input, |_, _, cx| cx.notify()).detach();
        }
        Self { state, display_name, pronouns, status, busy: false, message: None }
    }

    fn save(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        let name = self.display_name.read(cx).value().trim().to_owned();
        let pronouns = self.pronouns.read(cx).value().trim().to_owned();
        let status = self.status.read(cx).value().trim().to_owned();
        let presence = self.state.read(cx).store.me().and_then(|u| u.status.as_ref()).and_then(|s| s.presence.clone());
        let mut remove = vec![];
        if name.is_empty() {
            remove.push("DisplayName");
        }
        if pronouns.is_empty() {
            remove.push("Pronouns");
        }
        if status.is_empty() {
            remove.push("StatusText");
        }
        let mut body = serde_json::json!({ "remove": remove });
        if !name.is_empty() {
            body["display_name"] = name.into();
        }
        if !pronouns.is_empty() {
            body["pronouns"] = pronouns.into();
        }
        if !status.is_empty() {
            body["status"] = serde_json::json!({ "text": status, "presence": presence });
        }
        let data: v0::DataEditUser = match serde_json::from_value(body) {
            Ok(d) => d,
            Err(e) => {
                self.message = Some((e.to_string(), true));
                cx.notify();
                return;
            }
        };
        self.busy = true;
        cx.notify();
        api_call(&self.state, cx, move |api| async move { api.edit_me(&data).await }, |this: &mut Self, r, cx| {
            this.busy = false;
            this.message = Some(match r {
                Ok(user) => {
                    this.state.update(cx, |s, cx| {
                        s.store.upsert_user(user);
                        cx.notify();
                    });
                    (t("Saved").into_owned(), false)
                }
                Err(e) => (e, true),
            });
            cx.notify();
        });
    }
}

impl Render for ProfilePage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let s = self.state.read(cx);
        let me = s.store.me();
        let handle = me.map(|u| format!("{}#{}", u.username, u.discriminator)).unwrap_or_default();
        let typed = self.display_name.read(cx).value().to_string();
        let shown = if typed.trim().is_empty() { me.map(|u| u.username.clone()).unwrap_or_default() } else { typed };
        let status = self.status.read(cx).value().to_string();
        let pronouns = self.pronouns.read(cx).value().to_string();
        let my_avatar = me.and_then(|u| user_avatar(s, &u.id, None));
        let presence = presence_of(&p, me);

        // `FormPanel`: the fields in a card, 16 padding, gap 16
        let field = |label: String, input: &Entity<InputState>| {
            v_flex().gap(px(6.)).child(text(label, 13., 18., FontWeight::SEMIBOLD, p.fg_secondary)).child(Input::new(input))
        };
        let about = section(t("About")).child(
            v_flex()
                .p(px(16.))
                .gap(px(16.))
                .child(field(t("Display name").into_owned(), &self.display_name))
                .child(field(t("Pronouns").into_owned(), &self.pronouns))
                .child(field(t("Custom status").into_owned(), &self.status)),
        );
        let st = self.state.clone();
        let username = parts::untitled().row(
            row("pf-username", t("Username"))
                .icon(L::AtSign)
                .description(crate::ui::tf("{0}. Change it in My Account.", &[crate::ui::arg(handle.clone())]))
                .navigational()
                .on_click(move |_, cx| st.update(cx, |s, cx| s.open_settings(crate::state::SettingsTarget::User("account".into()), cx))),
        );
        // `MediaRow`: avatar and banner slots
        let images = section(t("Images")).child(
            hrow()
                .p(px(16.))
                .gap(px(16.))
                .items_center()
                .child(avatar(my_avatar.clone(), 72., &p, None))
                .child(v_flex().flex_1().gap(px(2.)).child(text(t("Avatar"), 14., 20., FontWeight::SEMIBOLD, p.fg_primary)).child(text(t("Change avatar"), 13., 18., FontWeight::NORMAL, p.fg_muted)))
                .child(div().w(px(1.)).h(px(56.)).bg(parts::border_subtle()))
                .child(div().w(px(96.)).h(px(40.)).rounded(px(8.)).bg(gpui::rgb(0x261323)))
                .child(v_flex().flex_1().gap(px(2.)).child(text(t("Banner"), 14., 20., FontWeight::SEMIBOLD, p.fg_primary)).child(text(t("A GIF or animated WebP plays."), 13., 18., FontWeight::NORMAL, p.fg_muted))),
        );
        let look = section(t("Look"))
            .row(row("pf-decoration", t("Avatar decoration")).icon(L::CircleUser).navigational())
            .row(row("pf-namestyle", t("Name style")).icon(L::CaseSensitive).navigational())
            .row(row("pf-nameplate", t("Nameplate")).icon(L::IdCard).navigational())
            .row(row("pf-effect", t("Profile effect")).icon(L::Sparkles).navigational())
            .row(row("pf-frame", t("Profile frame")).icon(L::ScanFace).navigational());

        // the save bar
        let save_bar = hrow()
            .items_center()
            .gap(px(12.))
            .child(div().flex_1().child(match &self.message {
                Some((m, err)) => text(m.clone(), 13., 18., FontWeight::MEDIUM, if *err { p.error } else { p.success }),
                None => text(t("Unsaved changes"), 13., 18., FontWeight::MEDIUM, p.fg_muted),
            }))
            .child(
                parts::button(&p, "save-profile", if self.busy { t("Saving…") } else { t("Save changes") }, Variant::Filled)
                    .h(px(36.))
                    .on_click(cx.listener(Self::save)),
            );

        let column = v_flex()
            .w(px(422.))
            .flex_none()
            .gap(px(32.))
            .child(about.render(&p))
            .child(username.render(&p))
            .child(images.render(&p))
            .child(look.render(&p))
            .child(save_bar);

        // the profile preview card
        let preview = v_flex()
            .w(px(340.))
            .flex_none()
            .rounded(px(16.))
            .overflow_hidden()
            .border_1()
            .border_color(parts::card_border())
            .bg(p.card)
            .child(div().h(px(120.)).bg(gpui::linear_gradient(180., gpui::linear_color_stop(gpui::rgb(0x591A3B), 0.), gpui::linear_color_stop(gpui::rgb(0x261323), 1.))))
            .child(
                v_flex()
                    .px(px(16.))
                    .pb(px(16.))
                    .gap(px(4.))
                    .child(div().mt(px(-40.)).child(div().p(px(4.)).rounded_full().bg(p.card).child(avatar(my_avatar, 80., &p, Some(presence)))))
                    .child(text(shown, 20., 26., FontWeight::SEMIBOLD, p.header_primary))
                    .child(
                        hrow()
                            .gap(px(6.))
                            .child(text(handle, 14., 20., FontWeight::NORMAL, p.fg_secondary))
                            .when(!pronouns.trim().is_empty(), |d| d.child(text("·", 14., 20., FontWeight::NORMAL, p.fg_muted)).child(text(pronouns, 14., 20., FontWeight::NORMAL, p.fg_secondary))),
                    )
                    .when(!status.trim().is_empty(), |d| d.child(div().pt(px(8.)).child(text(status, 14., 20., FontWeight::NORMAL, p.fg_primary)))),
            );
        let aside = v_flex().gap(px(8.)).child(text(t("Profile preview"), 13., 20., FontWeight::SEMIBOLD, p.fg_secondary).px(px(2.))).child(preview);

        hrow().items_start().gap(px(32.)).child(column).child(aside)
    }
}
