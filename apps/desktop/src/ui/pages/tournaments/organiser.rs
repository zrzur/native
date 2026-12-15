//! (lane pages) `tournaments/Organiser.tsx`: `OrganiserTools` (the steps
//! of a tournament, approvals, the danger zone, run it again),
//! `Participants` (every entry by status, disqualify) and `TournamentLog`.
//! Referees and seeding order are not ported yet (see the report).

#[allow(unused_imports)]
use gpui::StyledImage as _;
use gpui::prelude::*;
use gpui::{AnyElement, AppContext, Context, Entity, FontWeight, IntoElement, ParentElement, SharedString, Styled, Window, div, prelude::FluentBuilder, px};
use gpui_component::input::{Input, InputState};
use gpui_component::v_flex;
use reqwest::Method;
use serde_json::{Value, json};
use zrzur_core::api::seg;
use zrzur_i18n::{t, t_ctx};

use super::super::super::home_kit::{self as kit, hrow, tok};
use super::super::super::settings::parts::{self as sp, Variant};
use super::data::{self, Fail, at, n, s};
use super::detail::Detail;
use super::{labels, parts};
use crate::state::Route;

const STATUSES: [&str; 7] = ["Registered", "CheckedIn", "Pending", "Waitlisted", "Eliminated", "Disqualified", "Withdrawn"];

#[derive(Default)]
pub struct OrgState {
    pending: bool,
    error: Option<Fail>,
    /// the participant filter ("" for all)
    filter: String,
    shown: usize,
    /// the entry being disqualified, and the reason field
    dq: Option<String>,
    reason: Option<Entity<InputState>>,
    log: Option<Vec<Value>>,
    log_more: bool,
    log_error: Option<Fail>,
}

impl Detail {
    /// (lane features, debug builds) the same as pressing an organiser step
    /// (`open|checkin|start|finish`) or "Register" / "Check in" as a player.
    pub fn dev_act(&mut self, what: &str, cx: &mut Context<Self>) {
        let base = data::one(&self.server, &self.tid);
        match what {
            "open" | "checkin" | "start" | "finish" => {
                self.run_org(Method::POST, format!("{base}/state"), Some(json!({ "to": what })), cx)
            }
            "register" => self.run_entry(
                Method::POST,
                format!("{base}/register"),
                Some(json!({ "answers": [], "accept_rules": false })),
                cx,
            ),
            "checkin-me" => self.run_entry(Method::POST, format!("{base}/checkin"), None, cx),
            _ => {}
        }
    }

    fn run_org(&mut self, method: Method, path: String, body: Option<Value>, cx: &mut Context<Self>) {
        if self.org.pending {
            return;
        }
        self.org.pending = true;
        self.org.error = None;
        self.armed = None;
        cx.notify();
        data::call(&self.state, cx, method, path, body, |this: &mut Self, r, cx| {
            this.org.pending = false;
            match r {
                Ok(v) => {
                    // a new edition opens itself
                    if v.get("format").is_some() && data::id(&v) != this.tid {
                        super::open_tournament(&this.state, &this.server, data::id(&v), cx);
                    }
                    this.org.dq = None;
                    this.load_tournament(cx);
                    this.load_matches(cx);
                    this.org.log = None;
                }
                Err(e) => this.org.error = Some(e),
            }
            cx.notify();
        });
    }

    /// `OrganiserTools`
    pub(super) fn render_organiser(&mut self, tv: &Value, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let this = cx.entity().downgrade();
        let status = data::status(tv).to_owned();
        let base = data::one(&self.server, &self.tid);
        let steps = data::next_steps(tv);
        let checkin = n(tv, "checkin_minutes") > 0;
        let mut stages: Vec<(&str, String)> = vec![("Draft", t("Draft").into_owned()), ("Registration", t("Registration").into_owned())];
        if checkin {
            stages.push(("CheckIn", t("Check-in").into_owned()));
        }
        stages.push(("Running", t_ctx("tournament step", "Playing").into_owned()));
        stages.push(("Finished", t_ctx("tournament list", "Finished").into_owned()));
        let now = stages.iter().position(|(st, _)| *st == status);
        let mut row = hrow().flex_wrap().gap(px(8.)).items_center();
        for (i, (_, label)) in stages.iter().enumerate() {
            let state = if status == "Finished" {
                "done"
            } else {
                match now {
                    None => "todo",
                    Some(x) if i < x => "done",
                    Some(x) if i == x => "now",
                    _ => "todo",
                }
            };
            let fg = match state {
                "done" => tok::success(),
                "now" => tok::accent(),
                _ => tok::fg_muted(),
            };
            row = row.child(
                hrow()
                    .gap(px(6.))
                    .items_center()
                    .child(
                        div()
                            .size(px(22.))
                            .rounded_full()
                            .border_1()
                            .border_color(fg)
                            .when(state == "now", |d| d.bg(tok::accent()))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.))
                            .text_color(if state == "now" { gpui::white() } else { fg })
                            .map(|d| {
                                if state == "done" {
                                    d.child(kit::icon("check", 14., fg))
                                } else {
                                    d.child(labels::number(i as i64 + 1))
                                }
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(if state == "todo" { tok::fg_muted() } else { tok::fg_primary() })
                            .child(label.clone()),
                    ),
            );
        }
        let edit = (!matches!(status.as_str(), "Finished" | "Cancelled")).then(|| {
            let st = self.state.clone();
            let route = Route::ServerTournaments {
                server: self.server.clone(),
                path: vec![self.tid.clone(), "edit".into()],
            };
            sp::button(&p, "tournament-edit", t("Edit").into_owned(), Variant::Tonal).on_click(move |_, _, cx| {
                let route = route.clone();
                st.update(cx, |s, cx| s.navigate(route, cx));
            })
        });
        let mut tools = parts::boxed()
            .child(
                hrow()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_1().child(parts::box_head(t("Run the tournament").into_owned())))
                    .children(edit),
            )
            .child(row);
        if steps.iter().any(|x| *x != "cancel") {
            tools = tools.child(parts::note(
                t("Each step also happens by itself at its time. Take it now by hand if you need to.").into_owned(),
            ));
        }
        let mut actions = hrow().flex_wrap().gap(px(8.));
        for to in steps.iter().filter(|x| **x != "cancel") {
            let label = match *to {
                "open" => t("Open registration"),
                "checkin" => t("Open check-in"),
                "start" => t("Start the tournament"),
                _ => t("Finish the tournament"),
            };
            let this = this.clone();
            let path = format!("{base}/state");
            let to = to.to_string();
            actions = actions.child(
                sp::button(&p, SharedString::from(format!("step-{to}")), label.into_owned(), Variant::Filled).on_click(move |_, _, cx| {
                    let (path, to) = (path.clone(), to.clone());
                    let _ = this.update(cx, |v, cx| v.run_org(Method::POST, path, Some(json!({ "to": to })), cx));
                }),
            );
        }
        tools = tools.child(actions);
        if steps.contains(&"start") {
            tools = tools.child(parts::note(
                t("Starting drops entries that didn't check in, fills free places from the waitlist and draws the bracket.").into_owned(),
            ));
        }
        let over = matches!(status.as_str(), "Finished" | "Cancelled");
        if over {
            if let Some(next) = s(tv, "next_edition").map(str::to_owned) {
                let st = self.state.clone();
                let server = self.server.clone();
                tools = tools.child(
                    hrow()
                        .gap(px(8.))
                        .items_center()
                        .child(parts::note(t("The next edition is already made.").into_owned()))
                        .child(
                            sp::button(&p, "open-next", t("Open it").into_owned(), Variant::Text)
                                .on_click(move |_, _, cx| super::open_tournament(&st, &server, &next, cx)),
                        ),
                );
            } else {
                // the new edition starts a week after this one, as the web's default
                let starts = at(tv, "starts_at").unwrap_or(self.now).max(self.now) + 7 * 86_400_000;
                let iso = chrono::DateTime::from_timestamp_millis(starts)
                    .map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
                    .unwrap_or_default();
                let this = this.clone();
                let path = format!("{base}/clone");
                tools = tools
                    .child(parts::note(
                        t("Run it again: a new draft with the same settings, rules and questions. Entries and results don't carry over.").into_owned(),
                    ))
                    .child(parts::fact(t("The new edition starts").into_owned(), labels::when(Some(starts), true)))
                    .child(div().child(
                        sp::button(&p, "run-again", t("Run again").into_owned(), Variant::Tonal).on_click(move |_, _, cx| {
                            let (path, iso) = (path.clone(), iso.clone());
                            let _ = this.update(cx, |v, cx| v.run_org(Method::POST, path, Some(json!({ "starts_at": iso })), cx));
                        }),
                    ));
            }
        }
        if let Some(e) = self.org.error.clone() {
            tools = tools.child(parts::problem().child(parts::error_line(&self.state, &e, Some(self.server.clone()))));
        }
        let mut col = v_flex().w_full().gap(px(16.)).child(tools);

        // entries waiting for approval
        let waiting = data::awaiting_approval(tv, self.parts_list());
        if !waiting.is_empty() {
            let mut b = parts::boxed().child(parts::box_head(crate::ui::tf(
                "{0, plural, one {Waiting for approval (#)} other {Waiting for approval (#)}}",
                &[(waiting.len() as i64).into()],
            )));
            for e in waiting {
                let eid = data::id(&e).to_owned();
                let (a, r) = (this.clone(), this.clone());
                let pa = format!("{base}/participants/{}/approve", seg(&eid));
                let pr = format!("{base}/participants/{}/reject", seg(&eid));
                let mut line = kit::auto_dir(s(&e, "name").unwrap_or_default())
                    .flex_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .into_any_element();
                if n(tv, "team_size") > 1 {
                    line = v_flex()
                        .flex_1()
                        .child(line)
                        .child(parts::note(crate::ui::tf(
                            "{0} of {1, plural, one {# player} other {# players}}",
                            &[(data::strs(&e, "members").len() as i64).into(), n(tv, "team_size").into()],
                        )))
                        .into_any_element();
                }
                b = b.child(
                    hrow()
                        .gap(px(8.))
                        .items_center()
                        .child(line)
                        .child(
                            sp::button(&p, SharedString::from(format!("approve-{eid}")), t("Approve").into_owned(), Variant::Filled).on_click(
                                move |_, _, cx| {
                                    let pa = pa.clone();
                                    let _ = a.update(cx, |v, cx| v.run_org(Method::POST, pa, None, cx));
                                },
                            ),
                        )
                        .child(
                            sp::button(&p, SharedString::from(format!("reject-{eid}")), t("Reject").into_owned(), Variant::Text).on_click(move |_, _, cx| {
                                let pr = pr.clone();
                                let _ = r.update(cx, |v, cx| v.run_org(Method::POST, pr, Some(json!({})), cx));
                            }),
                        ),
                );
            }
            col = col.child(b);
        }

        // the danger zone
        if steps.contains(&"cancel") {
            let armed = self.armed.as_deref() == Some("cancel-tournament");
            let this = this.clone();
            let path = format!("{base}/state");
            col = col.child(
                parts::boxed()
                    .child(parts::box_head(t("Danger zone").into_owned()))
                    .child(parts::note(t("Cancelling ends the tournament for everyone. It can't be undone.").into_owned()))
                    .child(div().child(parts::confirm_button(
                        &p,
                        "cancel-tournament",
                        t("Cancel the tournament").into_owned(),
                        armed,
                        true,
                        move |_, cx| {
                            let path = path.clone();
                            let _ = this.update(cx, |v, cx| {
                                if v.armed.as_deref() == Some("cancel-tournament") {
                                    v.run_org(Method::POST, path, Some(json!({ "to": "cancel" })), cx);
                                } else {
                                    v.arm("cancel-tournament", cx);
                                }
                            });
                        },
                    ))),
            );
        }
        col.into_any_element()
    }

    /// `Participants`
    pub(super) fn render_participants(&mut self, tv: &Value, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let this = cx.entity().downgrade();
        let can_rule = self.organiser(cx) || self.referee(cx);
        let all = self.parts_list().to_vec();
        let count = |st: &str| all.iter().filter(|x| s(x, "status") == Some(st)).count();
        let present: Vec<&str> = STATUSES.iter().copied().filter(|st| count(st) > 0).collect();
        let filter = self.org.filter.clone();
        let mut col = v_flex().w_full().gap(px(12.));
        if present.len() > 1 {
            let mut tabs = parts::tabs();
            for (key, label, c) in
                std::iter::once(("", t("All").into_owned(), all.len())).chain(present.iter().map(|st| (*st, labels::participant_status(st), count(st))))
            {
                let this = this.clone();
                let key_s = key.to_owned();
                tabs = tabs.child(
                    parts::tab(format!("entries-{key}"), format!("{label} {}", labels::number(c as i64)), filter == key, None).on_click(move |_, _, cx| {
                        let key_s = key_s.clone();
                        let _ = this.update(cx, |v, cx| {
                            v.org.filter = key_s;
                            v.org.shown = 0;
                            cx.notify();
                        });
                    }),
                );
            }
            col = col.child(tabs);
        }
        let mut list: Vec<Value> = all
            .iter()
            .filter(|x| filter.is_empty() || s(x, "status") == Some(filter.as_str()))
            .cloned()
            .collect();
        list.sort_by_key(|x| {
            (
                x.get("seed").and_then(Value::as_i64).unwrap_or(i64::MAX),
                STATUSES.iter().position(|st| Some(*st) == s(x, "status")).unwrap_or(9),
            )
        });
        if list.is_empty() {
            let hint = (data::status(tv) == "Registration").then(|| t("Entries show here as players register.").into_owned());
            return col
                .child(parts::empty_state("users", t("Nobody here yet.").into_owned(), hint, None))
                .into_any_element();
        }
        let mine = self.entry(cx).map(|e| data::id(&e).to_owned());
        let shown = if self.org.shown == 0 { 50 } else { self.org.shown };
        let over = matches!(data::status(tv), "Finished" | "Cancelled");
        let mut rows = v_flex().w_full().rounded(px(12.)).border_1().border_color(tok::card_border()).bg(tok::box_bg());
        for e in list.iter().take(shown) {
            let eid = data::id(e).to_owned();
            let name = s(e, "name").unwrap_or_default().to_owned();
            let st = s(e, "status").unwrap_or_default();
            let can_dq = can_rule && !matches!(st, "Disqualified" | "Withdrawn") && !over;
            let (label, tone) = labels::entry_status(e, tv, false);
            let this2 = this.clone();
            let id2 = eid.clone();
            rows = rows.child(
                hrow()
                    .gap(px(10.))
                    .px(px(12.))
                    .py(px(8.))
                    .items_center()
                    .border_b_1()
                    .border_color(tok::border_subtle())
                    .when(mine.as_deref() == Some(eid.as_str()), |d| d.bg(tok::accent().opacity(0.1)))
                    .child(
                        div()
                            .w(px(24.))
                            .text_color(tok::fg_muted())
                            .child(e.get("seed").and_then(Value::as_i64).map(|x| x.to_string()).unwrap_or_default()),
                    )
                    .child(
                        // (lane pagesx) `pictureOf`: the player's avatar, the team's logo
                        super::super::tournament_bits::entry_picture(self.state.read(cx), Some(e), n(tv, "team_size"), 28., &crate::ui::colors(cx)),
                    )
                    .child(
                        hrow()
                            .flex_1()
                            .min_w_0()
                            .gap(px(6.))
                            .items_center()
                            .child(kit::auto_dir(&name).font_weight(FontWeight::SEMIBOLD))
                            .when(can_rule && at(e, "rules_accepted_at").is_some(), |d| {
                                d.child(kit::icon("seal-check", 14., tok::success()))
                            }),
                    )
                    .child(parts::tone_chip(tone, label))
                    .when(can_dq, |d| {
                        d.child(
                            sp::button(&p, SharedString::from(format!("dq-{eid}")), t("Disqualify").into_owned(), Variant::Text).on_click(move |_, _, cx| {
                                let id2 = id2.clone();
                                let _ = this2.update(cx, |v, cx| {
                                    v.org.dq = Some(id2);
                                    cx.notify();
                                });
                            }),
                        )
                    }),
            );
            if self.org.dq.as_deref() == Some(eid.as_str()) {
                if self.org.reason.is_none() {
                    self.org.reason = Some(cx.new(|cx| InputState::new(window, cx)));
                }
                let input = self.org.reason.clone().unwrap();
                let reason = input.read(cx).value().trim().to_owned();
                let this3 = this.clone();
                let path = format!("{}/participants/{}/disqualify", data::one(&self.server, &self.tid), seg(&eid));
                let ok = !reason.is_empty() && !self.org.pending;
                rows = rows.child(
                    v_flex()
                        .gap(px(8.))
                        .p(px(12.))
                        .bg(tok::danger().opacity(0.06))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(tok::fg_secondary())
                                .child(t("Reason (shown to them and in the log)").into_owned()),
                        )
                        .child(Input::new(&input))
                        .child(
                            div().child(
                                sp::button(&p, "dq-confirm", crate::ui::tf("Disqualify {0}", &[name.clone().into()]), Variant::Danger)
                                    .when(!ok, |b| b.opacity(0.5))
                                    .when(ok, |b| {
                                        b.on_click(move |_, _, cx| {
                                            let (path, reason) = (path.clone(), reason.clone());
                                            let _ = this3.update(cx, |v, cx| v.run_org(Method::POST, path, Some(json!({ "reason": reason })), cx));
                                        })
                                    }),
                            ),
                        ),
                );
            }
        }
        col = col.child(rows);
        if list.len() > shown {
            let this = this.clone();
            col = col.child(div().child(
                sp::button(&p, "entries-more", t("Show more").into_owned(), Variant::Tonal).on_click(move |_, _, cx| {
                    let _ = this.update(cx, |v, cx| {
                        v.org.shown = shown + 50;
                        cx.notify();
                    });
                }),
            ));
        }
        if let Some(e) = self.org.error.clone() {
            col = col.child(parts::problem().child(parts::error_line(&self.state, &e, Some(self.server.clone()))));
        }
        col.into_any_element()
    }

    fn load_log(&mut self, before: Option<String>, cx: &mut Context<Self>) {
        let path = format!(
            "{}/log{}",
            data::one(&self.server, &self.tid),
            data::q(&[("before", before.clone()), ("limit", Some(data::LOG_PAGE.to_string()))])
        );
        data::call(&self.state, cx, Method::GET, path, None, move |this: &mut Self, r, cx| {
            match r {
                Ok(v) => {
                    let page = data::list_of(&v, "log");
                    this.org.log_more = page.len() >= data::LOG_PAGE;
                    let mut list = if before.is_some() { this.org.log.take().unwrap_or_default() } else { vec![] };
                    list.extend(page);
                    this.org.log = Some(list);
                }
                Err(e) => this.org.log_error = Some(e),
            }
            cx.notify();
        });
    }

    fn log_action(action: &str, reason: Option<&str>, target: bool) -> String {
        match action {
            "Commentary" if reason == Some("time_limit") => t("closed the commentary room: today's commentary time is used up"),
            "Commentary" if reason == Some("open") => t("opened the commentary room"),
            "Commentary" if !target => t("changed the commentary"),
            "Create" => t("created the tournament"),
            "Edit" => t("edited the tournament"),
            "Open" => t("opened registration"),
            "CheckIn" => t("opened check-in"),
            "Start" => t("started the tournament"),
            "Finish" => t("finished the tournament"),
            "Cancel" => t("cancelled the tournament"),
            "Referees" => t("changed the referees"),
            "Approve" => t("approved an entry"),
            "Reject" => t("rejected an entry"),
            "Disqualify" => t("disqualified an entry"),
            "Seeds" => t("changed the seeding"),
            "Resolve" => t("set a match result"),
            "NoShow" => t("decided a no-show"),
            "Promote" => t("moved an entry up from the waitlist"),
            "Stream" => t("set a match stream"),
            "Commentary" => t("pointed the commentary at a match"),
            "Veto" => t("banned or picked a map"),
            "Schedule" => t("set a match time"),
            "Clone" => t("made a new edition"),
            "Mvp" => t("closed the MVP vote"),
            "Substitute" => t("changed a team's substitutes"),
            other => return other.to_owned(),
        }
        .into_owned()
    }

    fn log_reason(&mut self, action: &str, text: Option<&str>, cx: &mut Context<Self>) -> Option<String> {
        let text = text.filter(|x| !x.is_empty())?;
        match action {
            "Veto" => {
                let (verb, map) = text.split_once(' ').unwrap_or((text, ""));
                matches!(verb, "Ban" | "Pick" | "Decider").then(|| format!("{}: {map}", labels::veto_action(verb)))
            }
            "Schedule" => chrono::DateTime::parse_from_rfc3339(text)
                .ok()
                .map(|d| labels::when(Some(d.timestamp_millis()), false)),
            "Substitute" => {
                let mut words = text.split(' ');
                match (words.next(), words.next()) {
                    (Some("joined"), Some(u)) => Some(crate::ui::tf("{0} joined as a substitute", &[self.user_name(u, cx).into()])),
                    (Some("invite"), Some(u)) => Some(crate::ui::tf("invited {0} as a substitute", &[self.user_name(u, cx).into()])),
                    (Some("remove"), Some(u)) => Some(crate::ui::tf("removed the substitute {0}", &[self.user_name(u, cx).into()])),
                    _ => text.split_once(" for ").map(|(a, b)| {
                        let (a, b) = (self.user_name(a, cx), self.user_name(b, cx));
                        crate::ui::tf("{0} came in for {1}", &[a.into(), b.into()])
                    }),
                }
            }
            "CheckIn" => (text == "late").then(|| t("It opened late, so the start moved back to leave the whole check-in time.").into_owned()),
            "NoShow" => match text {
                "both_absent" => Some(t("Neither side showed up.").into_owned()),
                "no_result" => Some(t("No result came within three hours of the start, so a referee decides.").into_owned()),
                _ => None,
            },
            "Edit" => (text == "repeat_weekly_level").then(|| t("It stopped repeating weekly: the server's level no longer includes it.").into_owned()),
            "Clone" => (text == "repeat_weekly").then(|| t("Made by the weekly repeat.").into_owned()),
            "Commentary" | "Mvp" => None,
            _ => Some(format!("\u{201c}{text}\u{201d}")),
        }
    }

    /// `TournamentLog`
    pub(super) fn render_log(&mut self, _tv: &Value, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        if self.org.log.is_none() && self.org.log_error.is_none() {
            self.org.log = Some(vec![]);
            self.org.log_more = false;
            self.load_log(None, cx);
        }
        let mut col = parts::boxed().child(parts::box_head(t("Log").into_owned()));
        if let Some(e) = self.org.log_error.clone() {
            col = col.child(parts::problem().child(parts::error_line(&self.state, &e, Some(self.server.clone()))));
        }
        let log = self.org.log.clone().unwrap_or_default();
        if log.is_empty() {
            return col
                .child(parts::empty_state(
                    "note-pencil",
                    t("Nothing has been decided yet.").into_owned(),
                    Some(t("Steps, rulings and disqualifications are written here.").into_owned()),
                    None,
                ))
                .into_any_element();
        }
        for e in &log {
            let action = s(e, "action").unwrap_or_default();
            let who = match s(e, "actor") {
                Some(u) => self.user_name(u, cx),
                None => t("Zrzur (on schedule)").into_owned(),
            };
            let target = s(e, "target").and_then(|x| {
                self.parts_list()
                    .iter()
                    .find(|p| data::id(p) == x)
                    .and_then(|p| s(p, "name"))
                    .map(str::to_owned)
                    .or_else(|| {
                        self.match_list()
                            .iter()
                            .find(|m| data::id(m) == x)
                            .map(|m| format!("{} \u{2013} {}", self.name(s(m, "a")), self.name(s(m, "b"))))
                    })
            });
            let reason = self.log_reason(action, s(e, "reason"), cx);
            col = col.child(
                hrow()
                    .gap(px(12.))
                    .py(px(6.))
                    .items_start()
                    .border_b_1()
                    .border_color(tok::border_subtle())
                    .child(
                        div()
                            .w(px(150.))
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(tok::fg_muted())
                            .child(labels::when(at(e, "at"), false)),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                hrow()
                                    .flex_wrap()
                                    .gap(px(4.))
                                    .child(kit::auto_dir(&who).font_weight(FontWeight::BOLD))
                                    .child(div().child(Self::log_action(action, s(e, "reason"), s(e, "target").is_some())))
                                    .when_some(target, |d, x| {
                                        d.child(div().text_color(tok::fg_secondary()).child("\u{b7}")).child(kit::auto_dir(&x))
                                    }),
                            )
                            .when_some(reason, |d, r| d.child(kit::auto_dir(&r).text_size(px(12.)).text_color(tok::fg_secondary()))),
                    ),
            );
        }
        if self.org.log_more {
            let this = cx.entity().downgrade();
            let last = log.last().map(|x| data::id(x).to_owned());
            col = col.child(div().child(
                sp::button(&p, "log-more", t("Show older entries").into_owned(), Variant::Tonal).on_click(move |_, _, cx| {
                    let last = last.clone();
                    let _ = this.update(cx, |v, cx| v.load_log(last, cx));
                }),
            ));
        }
        col.into_any_element()
    }
}
