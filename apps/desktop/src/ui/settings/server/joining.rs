//! Joining, ported from the web's `pages.tsx` `JoiningPage`:
//! `ServerAccess.tsx` (+ `privacy.ts`), `ServerVerification.tsx`,
//! `RulesScreening.tsx`, `OnJoinSettings.tsx` (+ `onJoin.ts`) and
//! `roles/RoleQuestions.tsx` (+ `LobbyRoleQuestionsEditor.tsx`). The same
//! view serves `joining/requests` (`JoinRequests.tsx`), `discovery`
//! (`DiscoveryPage`, `shared/Discoverable.tsx`) and `insights`
//! (`insights/InsightsPage.tsx`). Also the small helpers the Features page
//! shares (`edit_server`, `saved`, `text_channels`).

#[path = "discovery.rs"]
mod discovery;
#[path = "insights.rs"]
mod insights;
#[path = "joining_onjoin.rs"]
mod onjoin;
#[path = "joining_questions.rs"]
mod questions;
#[path = "joining_requests.rs"]
mod requests;

use gpui::{
    AnyView, App, AppContext, Context, Entity, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{WindowExt as _, notification::Notification, v_flex};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_core::models as v0;
use zrzur_i18n::{t, t_ctx};

use super::layout::{self, Need, anchor, bits, have, missing, navigate, page_stack};
use crate::state::AppState;
use crate::ui::settings::parts::{self, Variant, row};
use crate::ui::{api_call, colors};

/// Invite Others (`privacy.ts` `INVITE_OTHERS`)
pub(super) const INVITE_OTHERS: u64 = 1 << 25;
/// Manage Join Requests
pub(super) const MANAGE_JOIN_REQUESTS: u64 = 1 << 42;

// ------------------------------------------------------------- shared

/// `/servers/:id`
pub(super) fn server_path(server: &str) -> String {
    format!("/servers/{}", zrzur_core::api::seg(server))
}

/// `server.edit(..)`: `PATCH /servers/:id` with a JSON body; the server it
/// answers with goes into the store at once (the socket's update follows).
pub(super) fn edit_server<V: 'static>(
    state: &Entity<AppState>,
    cx: &mut Context<V>,
    server: &str,
    body: Value,
    done: impl FnOnce(&mut V, Result<(), String>, &mut Context<V>) + 'static,
) {
    let path = server_path(server);
    let st = state.clone();
    api_call(
        state,
        cx,
        move |api| async move { api.patch::<v0::Server>(&path, &body).await },
        move |view, r, cx| {
            let r = r.map(|sv| {
                st.update(cx, |s, cx| {
                    s.store.servers.insert(sv.id.clone(), sv);
                    cx.notify();
                })
            });
            done(view, r, cx)
        },
    );
}

/// `useSaved()`: the "Saved" snackbar for a change applied on its own.
pub(super) fn saved(handle: gpui::AnyWindowHandle, cx: &mut App) {
    let _ = handle.update(cx, |_, w, cx| {
        w.push_notification(Notification::new().message(t("Saved").into_owned()), cx)
    });
}

/// The server's channels in the server's order: (id, name, voice).
/// Threads are not channels of the list.
pub(super) fn server_channels(s: &AppState, server: &str) -> Vec<(String, String, bool)> {
    let Some(sv) = s.store.servers.get(server) else {
        return vec![];
    };
    sv.channels
        .iter()
        .filter_map(|id| match s.store.channels.get(id) {
            Some(v0::Channel::TextChannel {
                name,
                voice,
                thread,
                ..
            }) if thread.is_none() => Some((id.clone(), name.clone(), voice.is_some())),
            _ => None,
        })
        .collect()
}

/// Channels that are not voice rooms (`!channel.isVoice`).
pub(super) fn text_channels(s: &AppState, server: &str) -> Vec<(String, String)> {
    server_channels(s, server)
        .into_iter()
        .filter(|c| !c.2)
        .map(|c| (c.0, c.1))
        .collect()
}

/// `channelLabel`: "#name", isolated so right-to-left text keeps the #
/// in front; a voice room has no #.
pub(super) fn channel_label(name: &str, voice: bool) -> String {
    if voice {
        format!("\u{2068}{name}\u{2069}")
    } else {
        format!("\u{2068}#{name}\u{2069}")
    }
}

/// A serialised enum value as its name (`"Open"`, `"Low"` …).
pub(super) fn name_of<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

// ------------------------------------------------------------- the page

/// The page for `joining`, `joining/requests`, `discovery` and `insights`.
pub struct JoiningPage {
    inner: AnyView,
    /// (lane setx) Discovery: the Verified Server section under it
    verified: Option<AnyView>,
}

impl JoiningPage {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        page: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let verified: Option<AnyView> = (page == "discovery").then(|| {
            let (state, server) = (state.clone(), server.clone());
            cx.new(|cx| super::verified_server::VerifiedServer::new(state, server, cx)).into()
        });
        let inner: AnyView = match page.as_str() {
            "joining/requests" => cx
                .new(|cx| requests::JoinRequests::new(state, server, window, cx))
                .into(),
            "discovery" => cx
                .new(|cx| discovery::DiscoveryPage::new(state, server, window, cx))
                .into(),
            "insights" => cx
                .new(|cx| insights::InsightsPage::new(state, server, window, cx))
                .into(),
            _ => cx.new(|cx| Joining::new(state, server, window, cx)).into(),
        };
        Self { inner, verified }
    }
}

impl Render for JoiningPage {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        gpui_component::v_flex().w_full().gap(px(32.)).child(self.inner.clone()).children(self.verified.clone())
    }
}

/// `JoiningPage`: who can get in, what they need before they can talk,
/// the rules they accept, and the roles, welcome and questions they get.
struct Joining {
    state: Entity<AppState>,
    server: String,
    on_join: Entity<onjoin::OnJoinSettings>,
    questions: Entity<questions::RoleQuestions>,
    access_pending: bool,
    access_error: Option<String>,
    level_pending: bool,
    level_error: Option<String>,
    rules_pending: bool,
    rules_error: Option<String>,
}

/// How open each access mode is (`OPENNESS`)
fn openness(access: &str) -> u8 {
    match access {
        "Locked" => 0,
        "Approval" => 1,
        _ => 2,
    }
}

fn capitalised(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

impl Joining {
    fn new(
        state: Entity<AppState>,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        let on_join =
            cx.new(|cx| onjoin::OnJoinSettings::new(state.clone(), server.clone(), window, cx));
        let questions =
            cx.new(|cx| questions::RoleQuestions::new(state.clone(), server.clone(), window, cx));
        // debug: `join-access open|approval|locked`, `join-level none|low|medium|high`,
        // `join-rules`, `join-invites`
        cx.subscribe_in(
            &state,
            window,
            |this, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    let arg = capitalised(&cmd.arg.trim().to_lowercase());
                    match cmd.name.as_str() {
                        "join-access" => this.choose_access(arg, window, cx),
                        "join-level" => this.choose_level(arg, window, cx),
                        "join-rules" => this.toggle_rules(window, cx),
                        "join-invites" => {
                            let on = this.members_can_invite(cx);
                            this.set_invites(!on, window, cx)
                        }
                        _ => {}
                    }
                }
            },
        )
        .detach();
        Self {
            state,
            server,
            on_join,
            questions,
            access_pending: false,
            access_error: None,
            level_pending: false,
            level_error: None,
            rules_pending: false,
            rules_error: None,
        }
    }

    fn access(&self, cx: &App) -> String {
        self.state
            .read(cx)
            .store
            .servers
            .get(&self.server)
            .and_then(|sv| sv.access.as_ref())
            .map(name_of)
            .unwrap_or_else(|| "Open".into())
    }

    fn members_can_invite(&self, cx: &App) -> bool {
        let d = self
            .state
            .read(cx)
            .store
            .servers
            .get(&self.server)
            .map(|sv| sv.default_permissions as u64)
            .unwrap_or(0);
        d & INVITE_OTHERS == INVITE_OTHERS
    }

    /// `apply(next)`
    fn apply_access(&mut self, next: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.access_pending || next == self.access(cx) {
            return;
        }
        self.access_pending = true;
        self.access_error = None;
        cx.notify();
        let handle = window.window_handle();
        let server = self.server.clone();
        edit_server(
            &self.state,
            cx,
            &server,
            json!({ "access": next }),
            move |this: &mut Self, r, cx| {
                this.access_pending = false;
                match r {
                    Ok(()) => saved(handle, cx),
                    Err(e) => this.access_error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// `choose(next)`: a change that lets more people in asks first.
    fn choose_access(&mut self, next: String, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.access(cx);
        if !have(self.state.read(cx), &self.server, bits::MANAGE_SERVER)
            || next == now
            || !["Open", "Approval", "Locked"].contains(&next.as_str())
        {
            return;
        }
        if openness(&next) <= openness(&now) {
            return self.apply_access(next, window, cx);
        }
        let text = if next == "Open" {
            t(
                "Anyone with a join link will join right away, without approval. Requests that are still waiting stay in Join requests.",
            )
        } else {
            t("People with a join link can send requests again, including the custom link.")
        };
        let page = cx.entity().downgrade();
        layout::confirm(
            window,
            cx,
            t("Let more people in?").into_owned(),
            text.into_owned(),
            t("Change access").into_owned(),
            false,
            move |_, w, cx| {
                w.close_dialog(cx);
                let next = next.clone();
                let _ = page.update(cx, |this, cx| this.apply_access(next, w, cx));
            },
        );
    }

    /// `setInvites(allowed)`: only the invite bit of the default permissions.
    fn set_invites(&mut self, allowed: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.access_pending || allowed == self.members_can_invite(cx) {
            return;
        }
        let s = self.state.read(cx);
        if !have(s, &self.server, bits::MANAGE_PERMISSIONS) {
            return;
        }
        let d = s
            .store
            .servers
            .get(&self.server)
            .map(|sv| sv.default_permissions as u64)
            .unwrap_or(0);
        let next = if allowed {
            d | INVITE_OTHERS
        } else {
            d & !INVITE_OTHERS
        };
        self.access_pending = true;
        self.access_error = None;
        cx.notify();
        let handle = window.window_handle();
        let server = self.server.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.set_default_permissions(&server, next).await },
            move |this: &mut Self, r, cx| {
                this.access_pending = false;
                match r {
                    Ok(sv) => {
                        this.state.update(cx, |s, cx| {
                            s.store.servers.insert(sv.id.clone(), sv);
                            cx.notify();
                        });
                        saved(handle, cx);
                    }
                    Err(e) => this.access_error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn level(&self, cx: &App) -> String {
        self.state
            .read(cx)
            .store
            .servers
            .get(&self.server)
            .and_then(|sv| sv.verification_level.as_ref())
            .map(name_of)
            .unwrap_or_else(|| "None".into())
    }

    /// `ServerVerification` `choose(level)`
    fn choose_level(&mut self, level: String, window: &mut Window, cx: &mut Context<Self>) {
        if !have(self.state.read(cx), &self.server, bits::MANAGE_SERVER)
            || self.level_pending
            || level == self.level(cx)
            || !["None", "Low", "Medium", "High"].contains(&level.as_str())
        {
            return;
        }
        self.level_pending = true;
        self.level_error = None;
        cx.notify();
        let handle = window.window_handle();
        let server = self.server.clone();
        edit_server(
            &self.state,
            cx,
            &server,
            json!({ "verification_level": level }),
            move |this: &mut Self, r, cx| {
                this.level_pending = false;
                match r {
                    Ok(()) => saved(handle, cx),
                    Err(e) => this.level_error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// `RulesScreening` `toggle()`
    fn toggle_rules(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        let Some(sv) = s.store.servers.get(&self.server) else {
            return;
        };
        if !have(s, &self.server, bits::MANAGE_SERVER)
            || self.rules_pending
            || sv.rules_channel.is_none()
        {
            return;
        }
        let enabled = sv.rules_screening_since.is_some();
        self.rules_pending = true;
        self.rules_error = None;
        cx.notify();
        let handle = window.window_handle();
        let server = self.server.clone();
        edit_server(
            &self.state,
            cx,
            &server,
            json!({ "rules_screening": !enabled }),
            move |this: &mut Self, r, cx| {
                this.rules_pending = false;
                match r {
                    Ok(()) => saved(handle, cx),
                    Err(e) => this.rules_error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

/// An error line in a section (the `warning-circle` row).
pub(super) fn error_row(id: &str, e: String) -> parts::Row {
    row(SharedString::from(id.to_owned()), e).icon(L::CircleAlert)
}

impl Render for Joining {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let page = cx.entity();
        let s = self.state.read(cx);
        let server = self.server.clone();
        let Some(sv) = s.store.servers.get(&server) else {
            return page_stack();
        };
        let can_manage = have(s, &server, bits::MANAGE_SERVER);
        let can_perms = have(s, &server, bits::MANAGE_PERMISSIONS);
        let can_requests = have(s, &server, MANAGE_JOIN_REQUESTS);
        let can_roles = have(s, &server, bits::MANAGE_ROLE);
        let needs = missing(s, &server, Need::ManageServer);
        let access = sv
            .access
            .as_ref()
            .map(name_of)
            .unwrap_or_else(|| "Open".into());
        let level = sv
            .verification_level
            .as_ref()
            .map(name_of)
            .unwrap_or_else(|| "None".into());
        let can_invite = (sv.default_permissions as u64) & INVITE_OTHERS == INVITE_OTHERS;
        let discoverable = sv.discoverable;
        let has_rules = sv.rules_channel.is_some();
        let screening = sv.rules_screening_since.is_some();

        // ------------------------------------------------ Who can join
        let ap = page.clone();
        let choices = parts::choices(
            &p,
            "join-access",
            t("How people join").into_owned(),
            &access,
            vec![
                (
                    "Open".to_owned(),
                    t("Public").into_owned().into(),
                    t("Anyone with an invite joins right away.")
                        .into_owned()
                        .into(),
                ),
                (
                    "Approval".to_owned(),
                    t("Private").into_owned().into(),
                    t("People ask to join, and someone you allow lets them in.")
                        .into_owned()
                        .into(),
                ),
                (
                    "Locked".to_owned(),
                    t("Locked").into_owned().into(),
                    t("Only invites from people allowed to invite. No requests.")
                        .into_owned()
                        .into(),
                ),
            ],
            move |v, w, cx| ap.update(cx, |this, cx| this.choose_access(v, w, cx)),
        );
        let busy = self.access_pending;
        let (ip, it) = (page.clone(), page.clone());
        let mut invites = parts::section(t("Invites").into_owned()).row(
            row("join-invite", t("Members can invite").into_owned())
                .icon(L::UserPlus)
                .description(if can_invite {
                    t("Every member can share an invite link.").into_owned()
                } else {
                    t("Only roles with Invite others can share invites.").into_owned()
                })
                .disabled(busy || !can_perms)
                .when(can_perms && !busy, |r| {
                    r.on_click(move |w, cx| {
                        ip.update(cx, |this, cx| this.set_invites(!can_invite, w, cx))
                    })
                })
                .control(parts::toggle(
                    &p,
                    "join-invite-t",
                    can_invite,
                    move |on, w, cx| it.update(cx, |this, cx| this.set_invites(on, w, cx)),
                )),
        );
        if access == "Approval" && can_requests {
            let (st, sid) = (self.state.clone(), server.clone());
            invites = invites.row(
                row("join-requests", t("Join requests").into_owned())
                    .icon(L::Inbox)
                    .description(t("Review who asked to join.").into_owned())
                    .navigational()
                    .on_click(move |_, cx| navigate(&st, &sid, "joining/requests", cx)),
            );
        }
        let discover_line = if access != "Open" {
            t("Only public servers can be listed.")
        } else if discoverable {
            t("Listed on Discover.")
        } else {
            t("Not listed.")
        };
        let (st, sid) = (self.state.clone(), server.clone());
        invites = invites.row(
            row(
                "join-discover",
                t_ctx("server-settings", "Discover").into_owned(),
            )
            .icon(L::Compass)
            .description(discover_line.into_owned())
            .when(can_manage && access == "Open", |r| {
                r.control(
                    parts::button(
                        &p,
                        "join-discover-open",
                        t("Open").into_owned(),
                        Variant::Tonal,
                    )
                    .on_click(move |_, _, cx| navigate(&st, &sid, "discovery", cx)),
                )
            }),
        );
        if let Some(e) = self.access_error.clone() {
            invites = invites.row(error_row("join-access-error", e));
        }
        let who = v_flex()
            .w_full()
            .gap(px(32.))
            .child(choices)
            .child(invites.render(&p));

        // ------------------------------------------------ Verification
        let lp = page.clone();
        let verification = v_flex()
            .w_full()
            .gap(px(16.))
            .child(parts::choices(
                &p,
                "join-level",
                t("Level").into_owned(),
                &level,
                vec![
                    (
                        "None".to_owned(),
                        t("None").into_owned().into(),
                        t("New members can talk right away.").into_owned().into(),
                    ),
                    (
                        "Low".to_owned(),
                        t("Low").into_owned().into(),
                        t("A verified email address.").into_owned().into(),
                    ),
                    (
                        "Medium".to_owned(),
                        t("Medium").into_owned().into(),
                        t("A verified email, and an account older than 5 minutes.")
                            .into_owned()
                            .into(),
                    ),
                    (
                        "High".to_owned(),
                        t("High").into_owned().into(),
                        t("All of the above, and 10 minutes in this server.")
                            .into_owned()
                            .into(),
                    ),
                ],
                move |v, w, cx| lp.update(cx, |this, cx| this.choose_level(v, w, cx)),
            ))
            .child(parts::note(
                &p,
                t("Members with any role, bots and the owner are exempt.").into_owned(),
            ))
            .when_some(self.level_error.clone(), |d, e| {
                d.child(layout::error_text(&p, e))
            });

        // ------------------------------------------------ Rules to accept
        let rules_busy = self.rules_pending;
        let mut rules_row =
            row("join-rules", t("New members accept the rules").into_owned()).icon(L::SquareCheck);
        if !has_rules {
            rules_row = rules_row.description(t("Needs a rules channel first.").into_owned());
        } else if !screening {
            rules_row = rules_row.description(t("New members can write right away.").into_owned());
        }
        if has_rules {
            let (rp, rt) = (page.clone(), page.clone());
            rules_row = rules_row
                .disabled(!can_manage || rules_busy)
                .when(can_manage && !rules_busy, |r| {
                    r.on_click(move |w, cx| rp.update(cx, |this, cx| this.toggle_rules(w, cx)))
                })
                .control(parts::toggle(
                    &p,
                    "join-rules-t",
                    screening,
                    move |_, w, cx| rt.update(cx, |this, cx| this.toggle_rules(w, cx)),
                ));
        } else {
            let (st, sid) = (self.state.clone(), server.clone());
            rules_row = rules_row.control(
                parts::button(
                    &p,
                    "join-rules-pick",
                    t("Choose a rules channel").into_owned(),
                    Variant::Tonal,
                )
                .on_click(move |_, _, cx| navigate(&st, &sid, "features", cx)),
            );
        }
        let mut rules = parts::untitled().row(rules_row);
        if let Some(e) = self.rules_error.clone() {
            rules = rules.row(error_row("join-rules-error", e));
        }

        page_stack()
            .child(anchor(
                &p,
                "join-mode",
                Some(t("Who can join").into_owned().into()),
                None,
                needs,
                who,
            ))
            .child(anchor(
                &p,
                "verification",
                Some(t_ctx("server-settings", "Verification").into_owned().into()),
                Some(
                    t("What new members need before they can talk.")
                        .into_owned()
                        .into(),
                ),
                needs,
                verification,
            ))
            .child(anchor(
                &p,
                "rules",
                Some(t("Rules to accept").into_owned().into()),
                None,
                needs,
                rules.render(&p),
            ))
            .child(anchor(
                &p,
                "on-join",
                Some(t("When someone joins").into_owned().into()),
                None,
                if can_roles { None } else { needs },
                self.on_join.clone(),
            ))
            .child(anchor(
                &p,
                "questions",
                Some(t("Welcome questions").into_owned().into()),
                Some(
                    t("Let new members pick their interests and get roles.")
                        .into_owned()
                        .into(),
                ),
                needs,
                self.questions.clone(),
            ))
    }
}
