//! A member's roles as a picker, ported 1:1 from
//! `components/modal/modals/UserProfileRoles.tsx` (and the helpers of
//! `features/profiles/roleAccess.ts`): a search on top and every role of
//! the server under it, each with its colour and a box to tick. A tick gives
//! the role at once; there is nothing to save. Roles you may not give stay
//! in the list, greyed, with a lock (the web's tooltip reason as the title).

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window,
    div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon,
    input::{Input, InputEvent, InputState},
};
use gpui_kit_assets::IconName as L;
use serde_json::json;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::call;
use super::frame::{self, Frame, Size};
use crate::state::AppState;
use crate::ui::menus::perm;
use crate::ui::settings::parts::hrow;
use crate::ui::{arg, colors, tf};

pub struct ProfileRoles {
    state: Entity<AppState>,
    server: String,
    user: String,
    search: Entity<InputState>,
    /// roles on their way to the server: one tick at a time each
    pending: Vec<String>,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

/// `canEditRoles(member)`
fn can_edit_roles(s: &AppState, server: &str, user: &str) -> bool {
    if perm::is_owner(s, server) {
        return true;
    }
    if !perm::server(s, server, zrzur_core::permissions::Permission::AssignRoles) {
        return false;
    }
    s.store.me.as_deref() == Some(user) || perm::inferior_to_me(s, server, user)
}

/// `canGiveRole(member, role)`
fn can_give_role(s: &AppState, server: &str, role: &v0::Role) -> bool {
    if role.owner.is_some() {
        return false;
    }
    if perm::is_owner(s, server) {
        return true;
    }
    let me = s.store.me.clone().unwrap_or_default();
    (role.rank as f64) > perm::ranking(s, server, &me)
}

/// "{name}'s roles" for the member `user` of `server`.
pub fn open_user_profile_roles(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    server: &str,
    user: &str,
) -> Entity<ProfileRoles> {
    let view = cx.new(|cx| {
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("Search roles").into_owned()));
        let subs = vec![cx.subscribe_in(
            &search,
            window,
            |_: &mut ProfileRoles, _, ev: &InputEvent, _, cx| {
                if let InputEvent::Change = ev {
                    cx.notify();
                }
            },
        )];
        ProfileRoles {
            state: state.clone(),
            server: server.to_owned(),
            user: user.to_owned(),
            search,
            pending: vec![],
            error: None,
            _subs: subs,
        }
    });
    frame::open(window, cx, Size::Sm, false, view.clone());
    if can_edit_roles(state.read(cx), server, user) {
        // `autofocus`
        view.read(cx)
            .search
            .clone()
            .update(cx, |s, cx| s.focus(window, cx));
    }
    super::dev_view(cx, &view, ProfileRoles::dev);
    view
}

impl ProfileRoles {
    /// Development commands: `search <text>`, `tick <role>`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "search" => self
                .search
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "tick" => self.toggle(arg.to_owned(), window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn member_roles(&self, cx: &App) -> Vec<String> {
        self.state
            .read(cx)
            .store
            .member(&self.server, &self.user)
            .map(|m| m.roles.clone())
            .unwrap_or_default()
    }

    /// In edit mode every role of the server, else only the member's own
    /// (`orderedRoles.toReversed()`), filtered by the search.
    fn roles(&self, edit: bool, cx: &App) -> Vec<(String, v0::Role)> {
        let s = self.state.read(cx);
        let mut all = crate::ui::settings::server::channel::ordered_roles(s, &self.server);
        if !edit {
            let own = self.member_roles(cx);
            all.retain(|(id, _)| own.contains(id));
            all.reverse();
        }
        let q = self.search.read(cx).value().trim().to_owned();
        if q.is_empty() {
            all
        } else {
            all.into_iter()
                .filter(|(_, r)| zrzur_logic::common::arabic_fold::text_matches(Some(&r.name), &q))
                .collect()
        }
    }

    fn toggle(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending.contains(&id) {
            return;
        }
        let current = self.member_roles(cx);
        let on = !current.contains(&id);
        // `rolesWith`: drop roles the server no longer has
        let known: Vec<String> = {
            let s = self.state.read(cx);
            let sv = s.store.servers.get(&self.server);
            current
                .into_iter()
                .filter(|r| *r != id && sv.is_none_or(|sv| sv.roles.contains_key(r)))
                .collect()
        };
        let mut roles = known;
        if on {
            roles.push(id.clone());
        }
        self.error = None;
        self.pending.push(id.clone());
        cx.notify();
        let (server, user) = (self.server.clone(), self.user.clone());
        call(
            &self.state,
            window,
            cx,
            move |api| async move {
                api.edit_member_value(&server, &user, &json!({ "roles": roles }))
                    .await
            },
            move |this: &mut Self, r, _, cx| {
                this.pending.retain(|p| *p != id);
                if let Err(e) = r {
                    this.error = Some(e);
                }
                cx.notify();
            },
        );
    }

    fn row(
        &self,
        id: &str,
        role: &v0::Role,
        edit: bool,
        has: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = colors(cx);
        let can = can_give_role(self.state.read(cx), &self.server, role);
        let dot_bg = role
            .colour
            .as_deref()
            .and_then(crate::ui::chat::css_colour)
            .unwrap_or(p.fg_muted);
        let dot = div().flex_none().size(px(12.)).rounded_full().bg(dot_bg);
        let name = div().flex_1().min_w_0().truncate().child(role.name.clone());
        let base = hrow()
            .w_full()
            .min_h(px(36.))
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .rounded(px(8.))
            .text_size(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.fg_primary);
        if !edit {
            return base.child(dot).child(name).into_any_element();
        }
        let busy = self.pending.iter().any(|r| r == id);
        let hover = p.hover;
        let rid = id.to_owned();
        // whether the member has the role: a switch at the row's end, on or
        // off (Maher, 2026-12-16: the accent border read as a red box; no
        // tick box and no check mark either, docs/design/README.md). The
        // whole row flips it.
        let switch = div()
            .flex_none()
            .w(px(38.))
            .h(px(24.))
            .flex()
            .items_center()
            .when(!can, |d| d.opacity(0.5))
            .child(zrzur_ui_kit::checkbox::eased_track(
                SharedString::from(format!("role-track:{id}")),
                has,
            ));
        base.id(SharedString::from(format!("role:{id}")))
            .aria_label(SharedString::from(role.name.clone()))
            .role(gpui::Role::Switch)
            .when(!can, |d| d.text_color(p.fg_muted))
            .when(can && !busy, move |d| {
                d.cursor_pointer().hover(move |st| st.bg(hover))
            })
            .when(busy, |d| d.opacity(0.6))
            .when(can, |d| {
                d.on_click(
                    cx.listener(move |this, _, window, cx| this.toggle(rid.clone(), window, cx)),
                )
            })
            .child(dot)
            .child(name)
            .when(!can, |d| {
                d.child(
                    Icon::new(L::LockKeyhole)
                        .size(px(14.))
                        .text_color(p.fg_muted),
                )
            })
            .child(switch)
            .into_any_element()
    }
}

impl Render for ProfileRoles {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let (edit, name) = {
            let s = self.state.read(cx);
            (
                can_edit_roles(s, &self.server, &self.user),
                crate::ui::people::name_in(&s.store, &self.user, Some(&self.server)),
            )
        };
        let roles = self.roles(edit, cx);
        let has = self.member_roles(cx);
        let query = !self.search.read(cx).value().trim().is_empty();
        let rows: Vec<AnyElement> = roles
            .iter()
            .map(|(id, r)| self.row(id, r, edit, has.contains(id), cx))
            .collect();
        let empty = rows.is_empty();
        Frame::new("user-profile-roles")
            .title(tf("{0}'s roles", &[arg(name)]))
            .error(self.error.clone())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .min_w_0()
                    .when(edit, |d| {
                        d.child(
                            hrow()
                                .items_center()
                                .gap(px(8.))
                                .h(px(36.))
                                .px(px(10.))
                                .rounded(px(8.))
                                .border_1()
                                .border_color(p.border_soft)
                                .bg(p.bg_input)
                                .text_size(px(14.))
                                .child(Icon::new(L::Search).size(px(16.)).text_color(p.fg_muted))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(Input::new(&self.search).appearance(false)),
                                ),
                        )
                    })
                    .child(
                        div()
                            .id("user-profile-roles-list")
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .max_h(px(440.))
                            .overflow_y_scroll()
                            .when(empty, |d| {
                                d.child(
                                    div()
                                        .py(px(16.))
                                        .px(px(10.))
                                        .text_size(px(14.))
                                        .text_color(p.fg_muted)
                                        .text_center()
                                        .child(
                                            if query {
                                                t("No role matches.")
                                            } else {
                                                t("No roles.")
                                            }
                                            .into_owned(),
                                        ),
                                )
                            })
                            .children(rows),
                    ),
            )
    }
}
