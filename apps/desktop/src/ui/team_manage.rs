//! A team's Manage tab (the web's `teams/TeamManage.tsx`), for its captain
//! and co-captains: the roster with roles, Make captain and Remove; inviting
//! players; the applications to accept or refuse; the invites sent; and, for
//! the captain, disbanding the team after typing its name.
//!
//! Shown inside [`super::team_page::TeamPageView`]; every change reloads the
//! requests here and the team on the page.

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use std::collections::HashSet;

use gpui::{
    AppContext, Context, Entity, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Task, WeakEntity, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::{
    input::{InputEvent, InputState},
    v_flex,
};
use serde_json::Value;
use zrzur_core::models::{RelationshipStatus, User};
use zrzur_i18n::t;

use super::home_kit::{self as kit, hrow};
use super::modals::kit as fields;
use super::settings::parts::{self, Variant};
use super::team_page::{
    self as page, TeamPageView, box_title, boxed, can_recruit, chip, confirm_button, crest::Limits,
    empty_line, level_lock, member_of, name_of, note, number, person_picture, person_row_of,
    problem, sort_members, sub_line,
};
use super::teams::{TeamsPage, list_of, open_team, request_status, role_label};
use crate::state::AppState;

/// The most people the invite box suggests.
const MAX_CANDIDATES: usize = 8;
/// The servers whose members are searched for invites.
const MAX_SERVERS: usize = 10;

pub struct TeamManage {
    state: Entity<AppState>,
    page: WeakEntity<TeamPageView>,
    team: Value,
    members: Vec<Value>,
    role: String,
    limits: Limits,
    /// Wings that unlock the bigger team (`unlockLevel("members")`)
    lock_wings: i64,
    /// Pending applications and invites
    requests: Vec<Value>,
    error: Option<String>,
    /// The action under way (`busy`)
    busy: Option<String>,
    /// The confirm button waiting for its second press
    armed: Option<String>,
    disarm: Option<Task<()>>,
    query: Entity<InputState>,
    /// People found on the servers you share, for the last search
    found: Vec<User>,
    searching: bool,
    search: Option<Task<()>>,
    /// The application being refused, with its reason
    refusing: Option<(String, Entity<InputState>)>,
    disband: Entity<InputState>,
    _subs: Vec<Subscription>,
}

impl TeamManage {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        state: Entity<AppState>,
        team: Value,
        members: Vec<Value>,
        role: String,
        limits: Limits,
        lock_wings: i64,
        page: WeakEntity<TeamPageView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let query = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("Search your friends and people you know").into_owned())
        });
        let disband = cx.new(|cx| InputState::new(window, cx));
        let subs = vec![
            cx.subscribe_in(
                &query,
                window,
                |this: &mut Self, _, ev: &InputEvent, _, cx| {
                    if matches!(ev, InputEvent::Change) {
                        this.start_search(cx);
                    }
                },
            ),
            cx.subscribe_in(
                &disband,
                window,
                |_: &mut Self, _, _: &InputEvent, _, cx| cx.notify(),
            ),
        ];
        let mut this = Self {
            state,
            page,
            team,
            members,
            role,
            limits,
            lock_wings,
            requests: vec![],
            error: None,
            busy: None,
            armed: None,
            disarm: None,
            query,
            found: vec![],
            searching: false,
            search: None,
            refusing: None,
            disband,
            _subs: subs,
        };
        this.load_requests(cx);
        this
    }

    /// The page loaded the team again.
    pub fn update_team(
        &mut self,
        team: Value,
        members: Vec<Value>,
        role: String,
        limits: Limits,
        lock_wings: i64,
        cx: &mut Context<Self>,
    ) {
        self.team = team;
        self.members = members;
        self.role = role;
        self.limits = limits;
        self.lock_wings = lock_wings;
        cx.notify();
    }

    fn id(&self) -> String {
        kit::js(&self.team, "_id").unwrap_or_default().to_owned()
    }

    pub(crate) fn load_requests(&mut self, cx: &mut Context<Self>) {
        if !can_recruit(Some(&self.role)) {
            return;
        }
        let id = self.id();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.team_requests(&id, Some("Pending")).await },
            |this: &mut Self, r, cx| {
                match r {
                    Ok(v) => {
                        this.state.update(cx, |s, _| kit::keep_users(s, &v));
                        this.requests = list_of(&v, &["requests"]);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// `run`: one action at a time; then the requests and the team again.
    fn run<F, Fut>(&mut self, key: String, call: F, cx: &mut Context<Self>)
    where
        F: FnOnce(zrzur_core::Api) -> Fut,
        Fut: std::future::Future<Output = Result<(), zrzur_core::ApiError>> + Send + 'static,
    {
        if self.busy.is_some() {
            return;
        }
        self.busy = Some(key);
        self.error = None;
        self.armed = None;
        cx.notify();
        kit::load(&self.state, cx, call, |this: &mut Self, r, cx| {
            this.busy = None;
            match r {
                Ok(()) => {
                    this.refusing = None;
                    this.load_requests(cx);
                    let _ = this.page.update(cx, |p, cx| p.load(cx));
                }
                Err(e) => this.error = Some(e),
            }
            cx.notify();
        });
    }

    /// `ConfirmButton`: the first press arms `key` for 5 s.
    fn press(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if self.armed.as_deref() == Some(key) {
            self.armed = None;
            self.disarm = None;
            return true;
        }
        self.armed = Some(key.to_owned());
        let k = key.to_owned();
        self.disarm = Some(cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(5))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if this.armed.as_deref() == Some(k.as_str()) {
                        this.armed = None;
                        cx.notify();
                    }
                });
            },
        ));
        cx.notify();
        false
    }

    /// The servers' members matching the search, 250 ms after the last key.
    fn start_search(&mut self, cx: &mut Context<Self>) {
        let text = self.query.read(cx).value().trim().to_owned();
        self.found.clear();
        if text.is_empty() {
            self.searching = false;
            self.search = None;
            cx.notify();
            return;
        }
        self.searching = true;
        let servers: Vec<String> = self
            .state
            .read(cx)
            .store
            .servers
            .keys()
            .take(MAX_SERVERS)
            .cloned()
            .collect();
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        self.search = Some(cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(250))
                    .await;
                let asks = servers.iter().map(|s| api.query_members(s, &text));
                let answers = futures::future::join_all(asks).await;
                let mut users: Vec<User> = vec![];
                let mut seen = HashSet::new();
                for a in answers.into_iter().flatten() {
                    for u in a.users {
                        if seen.insert(u.id.clone()) {
                            users.push(u);
                        }
                    }
                }
                let _ = this.update(cx, |this, cx| {
                    this.searching = false;
                    this.found = users;
                    cx.notify();
                });
            },
        ));
        cx.notify();
    }

    /// `candidates`: friends first, never bots, members, the invited, you or the blocked.
    fn candidates(&self, cx: &gpui::App) -> Vec<User> {
        let text = self.query.read(cx).value().trim().to_owned();
        if text.is_empty() {
            return vec![];
        }
        let s = self.state.read(cx);
        let me = s.store.me.clone().unwrap_or_default();
        let members: HashSet<String> = self.members.iter().map(|m| member_of(m).0).collect();
        let invited: HashSet<String> = self
            .requests
            .iter()
            .filter(|r| kit::js(r, "kind") == Some("Invite"))
            .filter_map(|r| kit::js(r, "user").map(str::to_owned))
            .collect();
        let q = super::friends::fold(&text);
        let fits = |u: &User| {
            u.bot.is_none()
                && u.id != me
                && !members.contains(&u.id)
                && !invited.contains(&u.id)
                && !matches!(
                    u.relationship,
                    RelationshipStatus::Blocked | RelationshipStatus::BlockedOther
                )
        };
        let mut out: Vec<User> = s
            .store
            .users
            .values()
            .filter(|u| fits(u))
            .filter(|u| {
                super::friends::fold(&s.store.display_name(&u.id, None)).contains(&q)
                    || super::friends::fold(&u.username).contains(&q)
            })
            .cloned()
            .collect();
        for u in &self.found {
            // the store knows the relationship better than a search answer
            let u = s.store.users.get(&u.id).unwrap_or(u);
            if fits(u) && !out.iter().any(|o| o.id == u.id) {
                out.push(u.clone());
            }
        }
        out.sort_by_key(|u| {
            (
                !matches!(u.relationship, RelationshipStatus::Friend),
                s.store.display_name(&u.id, None).to_lowercase(),
            )
        });
        out.truncate(MAX_CANDIDATES);
        out
    }

    fn start_refuse(&mut self, request: String, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx));
        self.refusing = Some((request, input));
        cx.notify();
    }
}

/// `question: answer`, without the colon after a question mark.
fn answer_line(question: &str, answer: &str) -> String {
    let q = question.trim_end();
    if q.ends_with(['?', '؟', ':', '：']) {
        format!("{q} {answer}")
    } else {
        format!("{q}: {answer}")
    }
}

impl Render for TeamManage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = super::colors(cx);
        let view = cx.entity();
        let team_id = self.id();
        let captain = self.role == "Captain";
        let recruiter = can_recruit(Some(&self.role));
        let busy = self.busy.is_some();
        let full = self.members.len() as i64 >= self.limits.members;
        let hint = self.limits.members < page::crest::top_limits().members;
        let candidates = if recruiter && !full {
            self.candidates(cx)
        } else {
            vec![]
        };
        let s = self.state.read(cx);
        let me = s.store.me.clone().unwrap_or_default();
        // canLead: a team without a home, or one whose home you own
        let can_lead = match kit::js(&self.team, "server").and_then(|h| s.store.servers.get(h)) {
            Some(home) => home.owner == me,
            None => true,
        };
        let co_captains = self
            .members
            .iter()
            .filter(|m| member_of(m).1 == "CoCaptain")
            .count() as i64;

        let mut out = v_flex().gap(px(20.));
        if let Some(e) = &self.error {
            out = out.child(problem(e));
        }

        // the roster
        let mut roster = boxed().child(
            hrow()
                .gap(px(8.))
                .items_center()
                .flex_wrap()
                .child(box_title(t("Members").into_owned()))
                .child(chip(
                    None,
                    super::tf(
                        "{0} of {1}",
                        &[
                            kit::s(number(self.members.len() as i64)),
                            kit::s(number(self.limits.members)),
                        ],
                    ),
                    None,
                )),
        );
        if hint {
            roster = roster.child(
                v_flex()
                    .gap(px(4.))
                    .child(note(format!(
                        "{} {}",
                        super::tf("Co-captains: {0} of {1}.", &[kit::s(number(co_captains)), kit::s(number(self.limits.cocaptains))]),
                        super::tf(
                            "Up to {0, plural, one {# member} other {# members}} and {1, plural, one {# co-captain} other {# co-captains}} from a higher level.",
                            &[kit::n(page::crest::top_limits().members), kit::n(page::crest::top_limits().cocaptains)],
                        )
                    )))
                    .child(level_lock(&self.state, Some(&self.team), self.lock_wings)),
            );
        }
        let mut list = v_flex();
        for m in sort_members(&self.members) {
            let (user, role, _) = member_of(&m);
            let name = name_of(s, &user);
            let self_row = user == me;
            let can_remove = role != "Captain"
                && !self_row
                && (captain || (self.role == "CoCaptain" && role == "Member"));
            let mut actions = hrow().gap(px(8.)).items_center().flex_wrap();
            if captain && !self_row {
                let v = view.clone();
                let (tid, uid) = (team_id.clone(), user.clone());
                let value = if role == "CoCaptain" {
                    role_label("CoCaptain")
                } else {
                    role_label("Member")
                };
                actions = actions.child(parts::select(
                    &p,
                    SharedString::from(format!("team-role-{user}")),
                    value,
                    140.,
                    move |mut menu, _, _| {
                        for r in ["CoCaptain", "Member"] {
                            let (v, tid, uid) = (v.clone(), tid.clone(), uid.clone());
                            menu = menu.item(SelectItem::new(role_label(r)).on_click(
                                move |_, _, cx| {
                                    let (tid, uid) = (tid.clone(), uid.clone());
                                    v.update(cx, |this, cx| {
                                        this.run(
                                            format!("role-{uid}"),
                                            move |api| async move {
                                                api.team_set_role(&tid, &uid, r).await
                                            },
                                            cx,
                                        )
                                    })
                                },
                            ));
                        }
                        menu
                    },
                ));
                if can_lead {
                    let key = format!("lead-{user}");
                    let armed = self.armed.as_deref() == Some(key.as_str());
                    let v = view.clone();
                    let (tid, uid) = (team_id.clone(), user.clone());
                    actions =
                        actions.child(
                            confirm_button(
                                &p,
                                SharedString::from(format!("team-lead-{user}")),
                                t("Make captain").into_owned(),
                                Some(super::tf(
                                    "Press again: {0} becomes captain",
                                    &[kit::s(name.clone())],
                                )),
                                armed,
                                false,
                                busy,
                            )
                            .on_click(move |_, _, cx| {
                                let (tid, uid, key) = (tid.clone(), uid.clone(), key.clone());
                                v.update(cx, |this, cx| {
                                    if this.busy.is_none() && this.press(&key, cx) {
                                        this.run(
                                            key,
                                            move |api| async move {
                                                api.team_hand_over(&tid, &uid).await
                                            },
                                            cx,
                                        )
                                    }
                                })
                            }),
                        );
                }
            }
            if can_remove {
                let key = format!("remove-{user}");
                let armed = self.armed.as_deref() == Some(key.as_str());
                let v = view.clone();
                let (tid, uid) = (team_id.clone(), user.clone());
                actions =
                    actions.child(
                        confirm_button(
                            &p,
                            SharedString::from(format!("team-remove-{user}")),
                            t("Remove").into_owned(),
                            None,
                            armed,
                            true,
                            busy,
                        )
                        .on_click(move |_, _, cx| {
                            let (tid, uid, key) = (tid.clone(), uid.clone(), key.clone());
                            v.update(cx, |this, cx| {
                                if this.busy.is_none() && this.press(&key, cx) {
                                    this.run(
                                        key,
                                        move |api| async move {
                                            api.team_remove_member(&tid, &uid).await
                                        },
                                        cx,
                                    )
                                }
                            })
                        }),
                    );
            }
            // the role under the name on every row, as the web shows it
            let subs = vec![sub_line(&role_label(&role))];
            list = list.child(person_row_of(
                &self.state,
                &user,
                person_picture(&p, s, &user, 32., cx),
                &name,
                subs,
                Some(actions.into_any_element()),
            ));
        }
        roster = roster.child(list);
        out = out.child(roster);

        if recruiter {
            // InviteBox
            let mut invite = boxed().child(box_title(t("Invite players").into_owned()));
            if full {
                invite = invite.child(
                    v_flex()
                        .gap(px(4.))
                        .child(note(t("The team is full.").into_owned()))
                        .when(hint, |d| {
                            d.child(level_lock(&self.state, Some(&self.team), self.lock_wings))
                        }),
                );
            } else {
                invite = invite.child(
                    fields::field("team-invite-search", &self.query)
                        .label(t("Name").into_owned())
                        .render(window, cx),
                );
                let typed = !self.query.read(cx).value().trim().is_empty();
                if candidates.is_empty() {
                    if typed && !self.searching {
                        invite = invite.child(note(
                            t("No one found. Only people you share a server or a chat with can be found here.").into_owned(),
                        ));
                    }
                } else {
                    let mut rows = v_flex();
                    for u in &candidates {
                        let name = name_of(s, &u.id);
                        let v = view.clone();
                        let (tid, uid) = (team_id.clone(), u.id.clone());
                        let sub = format!("@{}", u.username);
                        rows = rows.child(person_row_of(
                            &self.state,
                            &u.id,
                            person_picture(&p, s, &u.id, 32., cx),
                            &name,
                            vec![sub_line(&sub)],
                            Some(
                                parts::button(
                                    &p,
                                    SharedString::from(format!("team-invite-{}", u.id)),
                                    t("Invite").into_owned(),
                                    Variant::Tonal,
                                )
                                .when(busy, |d| d.opacity(0.5))
                                .on_click(move |_, _, cx| {
                                    let (tid, uid) = (tid.clone(), uid.clone());
                                    v.update(cx, |this, cx| {
                                        this.run(
                                            format!("invite-{uid}"),
                                            move |api| async move {
                                                api.team_invite(&tid, &uid, None).await.map(|_| ())
                                            },
                                            cx,
                                        )
                                    })
                                })
                                .into_any_element(),
                            ),
                        ));
                    }
                    invite = invite.child(rows);
                }
            }
            out = out.child(invite);

            // applications
            let applications: Vec<&Value> = self
                .requests
                .iter()
                .filter(|r| kit::js(r, "kind") == Some("Application"))
                .collect();
            let questions: Vec<String> = self
                .team
                .get("recruiting")
                .and_then(|r| r.get("questions"))
                .and_then(|q| q.as_array())
                .into_iter()
                .flatten()
                .filter_map(|q| q.as_str().map(str::to_owned))
                .collect();
            let mut apps = boxed().child(box_title(t("Applications").into_owned()));
            if applications.is_empty() {
                apps = apps.child(empty_line(t("No applications are waiting.").into_owned()));
            } else {
                let mut rows = v_flex().gap(px(4.));
                for r in applications {
                    let rid = kit::js(r, "_id").unwrap_or_default().to_owned();
                    let user = kit::js(r, "user").unwrap_or_default().to_owned();
                    let name = name_of(s, &user);
                    let mut subs = vec![];
                    if let Some(m) = kit::js(r, "message").filter(|m| !m.is_empty()) {
                        subs.push(sub_line(m));
                    }
                    for (i, a) in r
                        .get("answers")
                        .and_then(|a| a.as_array())
                        .into_iter()
                        .flatten()
                        .enumerate()
                    {
                        let q = questions
                            .get(i)
                            .cloned()
                            .unwrap_or_else(|| t("Answer").into_owned());
                        subs.push(sub_line(&answer_line(&q, a.as_str().unwrap_or_default())));
                    }
                    let refusing = self
                        .refusing
                        .as_ref()
                        .filter(|(id, _)| *id == rid)
                        .map(|(_, i)| i.clone());
                    let actions = if refusing.is_some() {
                        None
                    } else {
                        let (v1, v2) = (view.clone(), view.clone());
                        let (tid, rid1, rid2) = (team_id.clone(), rid.clone(), rid.clone());
                        Some(
                            hrow()
                                .gap(px(8.))
                                .child(
                                    parts::button(
                                        &p,
                                        SharedString::from(format!("team-accept-{rid}")),
                                        t("Accept").into_owned(),
                                        Variant::Filled,
                                    )
                                    .when(busy || full, |d| d.opacity(0.5))
                                    .on_click(
                                        move |_, _, cx| {
                                            let (tid, rid) = (tid.clone(), rid1.clone());
                                            v1.update(cx, |this, cx| {
                                                if this.members.len() as i64 >= this.limits.members
                                                {
                                                    return;
                                                }
                                                this.run(
                                                    format!("accept-{rid}"),
                                                    move |api| async move {
                                                        api.team_accept_request(&tid, &rid).await
                                                    },
                                                    cx,
                                                )
                                            })
                                        },
                                    ),
                                )
                                .child(
                                    parts::button(
                                        &p,
                                        SharedString::from(format!("team-refuse-{rid}")),
                                        t("Refuse").into_owned(),
                                        Variant::Tonal,
                                    )
                                    .when(busy, |d| d.opacity(0.5))
                                    .on_click(
                                        move |_, window, cx| {
                                            let rid = rid2.clone();
                                            v2.update(cx, |this, cx| {
                                                this.start_refuse(rid, window, cx)
                                            })
                                        },
                                    ),
                                )
                                .into_any_element(),
                        )
                    };
                    rows = rows.child(
                        person_row_of(
                            &self.state,
                            &user,
                            person_picture(&p, s, &user, 32., cx),
                            &name,
                            subs,
                            actions,
                        )
                        .items_start(),
                    );
                    if let Some(input) = refusing {
                        let (v1, v2) = (view.clone(), view.clone());
                        let (tid, rid1) = (team_id.clone(), rid.clone());
                        let reason_input = input.clone();
                        rows =
                            rows.child(
                                v_flex()
                                    .gap(px(8.))
                                    .pb(px(8.))
                                    .child(
                                        fields::field(
                                            SharedString::from(format!("team-refuse-reason-{rid}")),
                                            &input,
                                        )
                                        .label(t("Reason (optional)").into_owned())
                                        .counter(page::limits::REASON)
                                        .render(window, cx),
                                    )
                                    .child(
                                        hrow()
                                            .gap(px(8.))
                                            .child(
                                                parts::button(
                                                    &p,
                                                    SharedString::from(format!(
                                                        "team-refuse-send-{rid}"
                                                    )),
                                                    t("Refuse").into_owned(),
                                                    Variant::Danger,
                                                )
                                                .when(busy, |d| d.opacity(0.5))
                                                .on_click(move |_, _, cx| {
                                                    let reason: String = reason_input
                                                        .read(cx)
                                                        .value()
                                                        .trim()
                                                        .chars()
                                                        .take(page::limits::REASON)
                                                        .collect();
                                                    let (tid, rid) = (tid.clone(), rid1.clone());
                                                    v1.update(cx, |this, cx| {
                                                        this.run(
                                                            format!("refuse-{rid}"),
                                                            move |api| async move {
                                                                api.team_refuse_request(
                                                                    &tid,
                                                                    &rid,
                                                                    (!reason.is_empty())
                                                                        .then_some(reason.as_str()),
                                                                )
                                                                .await
                                                            },
                                                            cx,
                                                        )
                                                    })
                                                }),
                                            )
                                            .child(
                                                parts::button(
                                                    &p,
                                                    SharedString::from(format!(
                                                        "team-refuse-cancel-{rid}"
                                                    )),
                                                    t("Cancel").into_owned(),
                                                    Variant::Text,
                                                )
                                                .on_click(move |_, _, cx| {
                                                    v2.update(cx, |this, cx| {
                                                        this.refusing = None;
                                                        cx.notify();
                                                    })
                                                }),
                                            ),
                                    ),
                            );
                    }
                }
                apps = apps.child(rows);
            }
            out = out.child(apps);

            // invites sent
            let invites: Vec<&Value> = self
                .requests
                .iter()
                .filter(|r| kit::js(r, "kind") == Some("Invite"))
                .collect();
            if !invites.is_empty() {
                let mut rows = v_flex();
                for r in invites {
                    let user = kit::js(r, "user").unwrap_or_default().to_owned();
                    let status = request_status(kit::js(r, "status").unwrap_or("Pending"));
                    rows = rows.child(person_row_of(
                        &self.state,
                        &user,
                        person_picture(&p, s, &user, 32., cx),
                        &name_of(s, &user),
                        vec![sub_line(&status)],
                        None,
                    ));
                }
                out = out.child(
                    boxed()
                        .child(box_title(t("Invites sent").into_owned()))
                        .child(rows),
                );
            }
        }

        // Disband
        if captain {
            let name = kit::js(&self.team, "name").unwrap_or_default().to_owned();
            let typed = self.disband.read(cx).value().trim().to_owned();
            let ready = !name.is_empty() && typed == name.trim();
            let v = view.clone();
            let st = self.state.clone();
            let tid = team_id.clone();
            out = out.child(
                boxed()
                    .border_color(kit::tok::rgba(242, 63, 66, 0.45))
                    .child(box_title(t("Disband the team").into_owned()))
                    .child(note(
                        t("The team, its tag and its record are gone for everyone. This can't be undone.").into_owned(),
                    ))
                    .child(
                        fields::field("team-disband-name", &self.disband)
                            .label(t("Type the team's name to confirm").into_owned())
                            .render(window, cx),
                    )
                    .child(
                        div().child(
                            parts::button(&p, "team-disband", t("Disband").into_owned(), Variant::Danger)
                                .when(!ready || busy, |d| d.opacity(0.5))
                                .on_click(move |_, _, cx| {
                                    let (tid, st) = (tid.clone(), st.clone());
                                    v.update(cx, |this, cx| {
                                        let name = kit::js(&this.team, "name").unwrap_or_default().trim().to_owned();
                                        if this.busy.is_some() || this.disband.read(cx).value().trim() != name || name.is_empty() {
                                            return;
                                        }
                                        this.busy = Some("disband".into());
                                        this.error = None;
                                        cx.notify();
                                        kit::load(
                                            &this.state,
                                            cx,
                                            move |api| async move { api.team_disband(&tid, &name).await },
                                            move |this: &mut Self, r, cx| {
                                                this.busy = None;
                                                match r {
                                                    // away from the page, then the list loads without the team
                                                    Ok(()) => open_team(&st, cx, TeamsPage::List),
                                                    Err(e) => this.error = Some(e),
                                                }
                                                cx.notify();
                                            },
                                        );
                                    })
                                }),
                        ),
                    ),
            );
        }
        out
    }
}
