//! Join requests, ported from the web's `JoinRequests.tsx`: requests to
//! join a private server. Approving makes the person a member; the server
//! checks the reviewer's permission and the applicant again.

use gpui::{
    Context, Entity, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement,
    Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_kit_assets::IconName as L;
use serde_json::Value;
use zrzur_i18n::{t, t_args};

use super::super::layout::page_stack;
use super::server_path;
use crate::state::AppState;
use crate::ui::settings::parts::{self, Variant, hrow, row};
use crate::ui::{api_call, colors};

/// One waiting request and what the server sent about its person.
#[derive(Clone)]
struct Request {
    user: String,
    username: Option<String>,
    avatar: Option<String>,
    created_ms: Option<i64>,
}

enum Load {
    Loading,
    Failed,
    Ready(Vec<Request>),
}

pub struct JoinRequests {
    state: Entity<AppState>,
    server: String,
    load: Load,
    busy: Option<String>,
}

impl JoinRequests {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // debug: `join-approve <user id>`, `join-reject <user id>`, `join-reload`
        cx.subscribe_in(
            &state,
            window,
            |this, _, ev: &crate::state::StateEvent, _, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    match cmd.name.as_str() {
                        "join-approve" => this.decide(cmd.arg.trim().to_owned(), true, cx),
                        "join-reject" => this.decide(cmd.arg.trim().to_owned(), false, cx),
                        "join-reload" => this.fetch(cx),
                        _ => {}
                    }
                }
            },
        )
        .detach();
        let mut this = Self {
            state,
            server,
            load: Load::Loading,
            busy: None,
        };
        this.fetch(cx);
        this
    }

    /// `server.fetchJoinRequests()`
    fn fetch(&mut self, cx: &mut Context<Self>) {
        let path = format!("{}/join_requests", server_path(&self.server));
        api_call(
            &self.state,
            cx,
            move |api| async move { api.get::<Value>(&path).await },
            |this: &mut Self, r, cx| {
                this.load = match r {
                    Ok(v) => {
                        let s = this.state.read(cx);
                        let users = v
                            .get("users")
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default();
                        let list = v
                            .get("requests")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                            .filter_map(|r| {
                                let user = r.get("user")?.as_str()?.to_owned();
                                let u = users.iter().find(|u| {
                                    u.get("_id").and_then(Value::as_str) == Some(user.as_str())
                                });
                                let avatar = u
                                    .and_then(|u| u.get("avatar"))
                                    .and_then(|f| {
                                        serde_json::from_value::<zrzur_core::models::File>(
                                            f.clone(),
                                        )
                                        .ok()
                                    })
                                    .and_then(|f| crate::ui::avatar::file_url(s, &f));
                                let created_ms = r
                                    .get("created_at")
                                    .and_then(Value::as_str)
                                    .and_then(|d| chrono::DateTime::parse_from_rfc3339(d).ok())
                                    .map(|d| d.timestamp_millis());
                                Some(Request {
                                    user,
                                    username: u
                                        .and_then(|u| u.get("username"))
                                        .and_then(Value::as_str)
                                        .map(str::to_owned),
                                    avatar,
                                    created_ms,
                                })
                            })
                            .collect();
                        Load::Ready(list)
                    }
                    Err(_) => Load::Failed,
                };
                cx.notify();
            },
        );
    }

    /// `decide(userId, approve)`
    fn decide(&mut self, user: String, approve: bool, cx: &mut Context<Self>) {
        if self.busy.is_some() || user.is_empty() {
            return;
        }
        self.busy = Some(user.clone());
        cx.notify();
        let path = format!(
            "{}/join_requests/{}/{}",
            server_path(&self.server),
            zrzur_core::api::seg(&user),
            if approve { "approve" } else { "reject" }
        );
        api_call(
            &self.state,
            cx,
            move |api| async move {
                api.request::<Value>(
                    reqwest::Method::POST,
                    &path,
                    None,
                    &zrzur_core::api::Extra::default(),
                )
                .await
            },
            |this: &mut Self, r, cx| {
                this.busy = None;
                if let Err(e) = r {
                    this.state.update(cx, |s, cx| s.show_error(e, cx));
                }
                // a decision someone else made first also leaves the list
                this.fetch(cx);
                cx.notify();
            },
        );
    }
}

impl Render for JoinRequests {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let mut section = parts::untitled()
            .description(t("People who asked to join this private server. They can't see anything inside until you approve them.").into_owned());
        match &self.load {
            Load::Loading => section = section.row(row("jr-loading", t("Loading requests…").into_owned()).icon(L::UserPlus)),
            Load::Failed => section = section.row(row("jr-failed", t("Requests couldn't be loaded").into_owned()).icon(L::CircleAlert).danger(true)),
            Load::Ready(list) if list.is_empty() => {
                section = section.row(
                    row("jr-empty", t("No requests waiting").into_owned())
                        .icon(L::Users)
                        .description(t("When someone opens a join link to this server, their request shows up here.").into_owned()),
                )
            }
            Load::Ready(list) => {
                let busy = self.busy.is_some();
                let now = chrono::Utc::now().timestamp_millis();
                for item in list.clone() {
                    let name = item.username.clone().unwrap_or_else(|| item.user.clone());
                    let fallback = crate::ui::avatar::initials(&name);
                    let icon = div()
                        .size(px(32.))
                        .rounded_full()
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(p.field)
                        .text_size(px(12.))
                        .text_color(p.fg_secondary)
                        .map(|d| match item.avatar.clone() {
                            Some(url) => d.child(gpui::img(SharedString::from(url)).size_full()),
                            None => d.child(fallback),
                        });
                    let asked = item
                        .created_ms
                        .map(|ms| t_args("Asked {0}", &[("0", crate::ui::pages::relative::starts_in(ms, now).into())]));
                    let page = cx.entity();
                    let page2 = cx.entity();
                    let (u1, u2) = (item.user.clone(), item.user.clone());
                    let actions = hrow()
                        .gap(px(8.))
                        .child(
                            parts::button(&p, SharedString::from(format!("jr-reject-{}", item.user)), t("Reject").into_owned(), Variant::Text)
                                .when(busy, |d| d.opacity(0.5))
                                .when(!busy, |d| d.on_click(move |_, _, cx| page.update(cx, |this, cx| this.decide(u1.clone(), false, cx)))),
                        )
                        .child(
                            parts::button(&p, SharedString::from(format!("jr-approve-{}", item.user)), t("Approve").into_owned(), Variant::Filled)
                                .when(busy, |d| d.opacity(0.5))
                                .when(!busy, |d| d.on_click(move |_, _, cx| page2.update(cx, |this, cx| this.decide(u2.clone(), true, cx)))),
                        );
                    section = section.row(
                        row(SharedString::from(format!("jr-{}", item.user)), name)
                            .icon_el(icon)
                            .when_some(asked, |r, a| r.description(a))
                            .control(actions),
                    );
                }
            }
        }
        page_stack().child(section.render(&p))
    }
}
