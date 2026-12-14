//! Home: friends with tabs Online / All / Pending / Blocked and adding a
//! friend by username (the web's `interface/Friends`).

use gpui::{
    AppContext, ClickEvent, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use zrzur_core::models::{RelationshipStatus, User};
use zrzur_i18n::t;

use super::avatar::{avatar, presence_of, user_avatar};
use super::colors;
use crate::state::{AppState, Relation, StateEvent};
use crate::theme::sizes;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Online,
    All,
    Pending,
    Blocked,
    Add,
}

pub struct FriendsView {
    state: Entity<AppState>,
    tab: Tab,
    add: Entity<InputState>,
    _subs: Vec<Subscription>,
}

impl FriendsView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let add = cx.new(|cx| InputState::new(window, cx).placeholder(t("Username#1234").into_owned()));
        let subs = vec![cx.subscribe_in(&add, window, |this, _, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.send_request(window, cx);
            }
        })];
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&state, |this, _, ev: &StateEvent, cx| {
            if let StateEvent::Dev(d) = ev
                && d.name == "tab"
            {
                this.tab = match d.arg.as_str() {
                    "all" => Tab::All,
                    "pending" => Tab::Pending,
                    "blocked" => Tab::Blocked,
                    "add" => Tab::Add,
                    _ => Tab::Online,
                };
                cx.notify();
            }
        })
        .detach();
        Self { state, tab: Tab::Online, add, _subs: subs }
    }

    fn send_request(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.add.read(cx).value().trim().to_owned();
        if name.is_empty() {
            return;
        }
        self.state.update(cx, |s, cx| s.relation(Relation::Request, &name, cx));
        self.add.update(cx, |s, cx| s.set_value("", window, cx));
    }

    fn on_send(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.send_request(window, cx);
    }
}

impl Render for FriendsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let s = self.state.read(cx);
        let pending = s.store.incoming_requests().len();

        let tab = |this: &Self, id: &'static str, label: String, which: Tab, cx: &mut Context<Self>| {
            let selected = this.tab == which;
            div()
                .id(id)
                .px_2()
                .py_0p5()
                .rounded(px(6.))
                .cursor_pointer()
                .text_sm()
                .when(selected, |d| d.bg(p.selected).text_color(p.header_primary))
                .when(!selected, |d| d.text_color(p.fg_secondary).hover(|d| d.bg(p.hover)))
                .when(which == Tab::Add, |d| d.bg(p.accent.opacity(if selected { 0.3 } else { 1. })).text_color(gpui::white()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.tab = which;
                    cx.notify();
                }))
                .child(label)
        };

        let header = h_flex()
            .h(px(sizes::HEADER))
            .flex_none()
            .px_4()
            .gap_3()
            .border_b_1()
            .border_color(p.border_soft)
            .child(Icon::new(L::Users).size(px(20.)).text_color(p.fg_muted))
            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(p.header_primary).child(t("Friends").into_owned()))
            .child(div().w(px(1.)).h(px(20.)).bg(p.float_divider))
            .child(tab(self, "tab-online", t("Online").into_owned(), Tab::Online, cx))
            .child(tab(self, "tab-all", t("All").into_owned(), Tab::All, cx))
            .child(tab(
                self,
                "tab-pending",
                if pending > 0 { format!("{} ({pending})", t("Pending")) } else { t("Pending").into_owned() },
                Tab::Pending,
                cx,
            ))
            .child(tab(self, "tab-blocked", t("Blocked").into_owned(), Tab::Blocked, cx))
            .child(tab(self, "tab-add", t("Add friend").into_owned(), Tab::Add, cx));

        let s = self.state.read(cx);
        let body = if self.tab == Tab::Add {
            v_flex()
                .p_6()
                .gap_2()
                .child(div().font_weight(FontWeight::BOLD).text_color(p.header_primary).child(t("Add friend").into_owned()))
                .child(div().text_sm().text_color(p.fg_secondary).child(t("You can add friends with their username.").into_owned()))
                .child(
                    h_flex()
                        .gap_2()
                        .child(div().flex_1().child(Input::new(&self.add)))
                        .child(Button::new("send-request").primary().label(t("Send friend request").into_owned()).on_click(cx.listener(Self::on_send))),
                )
                .into_any_element()
        } else {
            let mut users: Vec<&User> = s
                .store
                .users
                .values()
                .filter(|u| match self.tab {
                    Tab::Online => u.relationship == RelationshipStatus::Friend && u.online,
                    Tab::All => u.relationship == RelationshipStatus::Friend,
                    Tab::Pending => matches!(u.relationship, RelationshipStatus::Incoming | RelationshipStatus::Outgoing),
                    Tab::Blocked => u.relationship == RelationshipStatus::Blocked,
                    Tab::Add => false,
                })
                .collect();
            users.sort_by_cached_key(|u| s.store.display_name(&u.id, None).to_lowercase());
            let count = users.len();
            let mut list = v_flex().id("friend-list").flex_1().overflow_y_scroll().px_4().py_2();
            list = list.child(div().py_2().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.fg_muted).child(format!("{} — {count}", match self.tab {
                Tab::Online => t("Online"),
                Tab::All => t("All"),
                Tab::Pending => t("Pending"),
                _ => t("Blocked"),
            }.to_uppercase())));
            for u in users {
                let id = u.id.clone();
                let name = s.store.display_name(&id, None);
                let tag = format!("{}#{}", u.username, u.discriminator);
                let st = self.state.clone();
                let mut actions = h_flex().gap_1();
                let action = |key: &str, icon: L, tip: String, rel: Option<Relation>, uid: String, st: Entity<AppState>| {
                    Button::new(SharedString::from(format!("{key}:{uid}")))
                        .ghost()
                        .small()
                        .icon(Icon::new(icon))
                        .tooltip(tip)
                        .on_click(move |_, _, cx| {
                            st.update(cx, |s, cx| match rel {
                                Some(r) => s.relation(r, &uid, cx),
                                None => s.open_dm(&uid, cx),
                            })
                        })
                };
                match u.relationship {
                    RelationshipStatus::Friend => {
                        actions = actions
                            .child(action("dm", L::MessageCircle, t("Message").into_owned(), None, id.clone(), st.clone()))
                            .child(action("remove", L::UserMinus, t("Remove friend").into_owned(), Some(Relation::Remove), id.clone(), st.clone()));
                    }
                    RelationshipStatus::Incoming => {
                        actions = actions
                            .child(action("accept", L::Check, t("Accept").into_owned(), Some(Relation::Accept), id.clone(), st.clone()))
                            .child(action("decline", L::X, t("Decline").into_owned(), Some(Relation::Remove), id.clone(), st.clone()));
                    }
                    RelationshipStatus::Outgoing => {
                        actions = actions.child(action("cancel", L::X, t("Cancel").into_owned(), Some(Relation::Remove), id.clone(), st.clone()));
                    }
                    RelationshipStatus::Blocked => {
                        actions = actions.child(action("unblock", L::Ban, t("Unblock").into_owned(), Some(Relation::Unblock), id.clone(), st.clone()));
                    }
                    _ => {}
                }
                list = list.child(
                    h_flex()
                        .id(SharedString::from(format!("friend:{id}")))
                        .h(px(62.))
                        .px_2()
                        .gap_3()
                        .border_t_1()
                        .border_color(p.border_soft)
                        .rounded(px(8.))
                        .hover(|d| d.bg(p.hover))
                        .child(avatar(user_avatar(s, &id, None), 36., &p, Some(presence_of(&p, Some(u)))))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(p.header_primary).truncate().child(name))
                                .child(div().text_xs().text_color(p.fg_muted).truncate().child(tag)),
                        )
                        .child(actions),
                );
            }
            if count == 0 {
                list = list.child(div().py_8().flex().justify_center().text_sm().text_color(p.fg_muted).child(t("No one here yet.").into_owned()));
            }
            list.into_any_element()
        };

        v_flex().size_full().bg(p.bg_chat).child(header).child(body)
    }
}
