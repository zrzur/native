//! (lane pages) `tournaments/EntryPanel.tsx` (`EntryAction`, `EntryPanel`)
//! and `TournamentExtras.tsx` `MvpPanel`: your place in a tournament. The
//! button beside the name (register, check in, withdraw), the box under the
//! hero (questions, team name, the rules, invitations, your team and its
//! substitutes, your match) and the vote for the most valuable player.

use crate::ui::side::Side as _;
use std::collections::HashMap;

#[allow(unused_imports)]
use gpui::StyledImage as _;
use gpui::{
    AnyElement, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::input::InputState;
use gpui_component::v_flex;
use serde_json::{Value, json};
use zrzur_i18n::{t, t_args, t_ctx};

use super::super::super::home_kit::{self as kit, hrow, tok};
use super::super::super::modals::events::MemberPicker;
use super::super::super::settings::parts::{self as sp, Variant};
use super::data::{self, TournamentCall as Tc, TournamentRef, at, n, s, strs};
use super::detail::Detail;
use super::{labels, parts};

const ANSWER_MAX: usize = 100;
const SUBSTITUTES: usize = 2;

/// What the entry box keeps between frames: its fields and pickers.
#[derive(Default)]
pub struct EntryForm {
    team_name: Option<Entity<InputState>>,
    answers: HashMap<String, Entity<InputState>>,
    accepted: bool,
    invite_rules: HashMap<String, bool>,
    /// the picker and the people it leaves out (made again when they change)
    invite: Option<(Entity<MemberPicker>, Vec<String>)>,
    substitute: Option<(Entity<MemberPicker>, Vec<String>)>,
    swap_out: String,
    swap_in: String,
}

impl Detail {
    fn input(&self, window: &mut Window, cx: &mut Context<Self>, max: usize) -> Entity<InputState> {
        {
            let _ = max;
            cx.new(|cx| InputState::new(window, cx))
        }
    }

    fn typed(input: &Option<Entity<InputState>>, cx: &gpui::App) -> String {
        input
            .as_ref()
            .map(|i| i.read(cx).value().to_string())
            .unwrap_or_default()
    }

    /// `EntryAction`: the one button beside the name, and a quiet line.
    pub(super) fn render_entry_action(&mut self, tv: &Value, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let this = cx.entity().downgrade();
        let me = self.me(cx);
        let status = data::status(tv).to_owned();
        let solo = n(tv, "team_size") <= 1;
        let open = data::registration_open(tv, self.now);
        let window = data::check_in_window(tv);
        let entry = self.entry(cx);
        let participants =
            data::with_inviting_team(self.parts_list(), self.view.entry.as_ref(), me.as_deref());
        let captain = entry
            .as_ref()
            .is_some_and(|e| s(e, "captain") == me.as_deref());
        let leads = solo || captain;
        let standing_by = data::substitute_for(&participants, me.as_deref()).is_some();
        let quick =
            solo && data::list(tv, "questions").is_empty() && !data::b(tv, "rules_acceptance");
        let checked_in = entry.as_ref().is_some_and(|e| {
            s(e, "status") == Some("CheckedIn") || at(e, "checked_in_at").is_some()
        });
        let e_status = entry
            .as_ref()
            .and_then(|e| s(e, "status"))
            .unwrap_or_default()
            .to_owned();
        let can_check_in = entry.is_some()
            && leads
            && status == "CheckIn"
            && matches!(e_status.as_str(), "Registered" | "Waitlisted")
            && !checked_in;
        let can_withdraw = entry.is_some()
            && leads
            && matches!(status.as_str(), "Registration" | "CheckIn" | "Draft")
            && !matches!(
                e_status.as_str(),
                "Withdrawn" | "Disqualified" | "Eliminated"
            );
        let position = data::waitlist_position(&participants, entry.as_ref());

        let line: Option<String> = match &entry {
            None => {
                if standing_by || open {
                    None
                } else if status == "Draft" {
                    Some(crate::ui::tf(
                        "Registration opens {0}.",
                        &[labels::when(at(tv, "registration_opens_at"), false).into()],
                    ))
                } else if matches!(status.as_str(), "Registration" | "CheckIn") {
                    Some(t("Registration is closed.").into_owned())
                } else {
                    None
                }
            }
            Some(_) => {
                if let (true, Some((_, closes))) = (can_check_in, window) {
                    Some(crate::ui::tf(
                        "Closes in {0}",
                        &[labels::countdown(closes - self.now).into()],
                    ))
                } else if e_status == "Pending" && solo {
                    Some(t("Your entry waits for an organiser's approval.").into_owned())
                } else if let Some(pos) = position {
                    Some(crate::ui::tf(
                        "You're number {0} on the waitlist. If a place frees up, you move up by yourself.",
                        &[(pos as i64).into()],
                    ))
                } else if let Some((opens, _)) =
                    window.filter(|(o, _)| !checked_in && status == "Registration" && *o > self.now)
                {
                    Some(crate::ui::tf(
                        "Check-in opens in {0}.",
                        &[labels::countdown(opens - self.now).into()],
                    ))
                } else {
                    None
                }
            }
        };
        let shows = status != "Cancelled"
            && (entry.is_some() || (!standing_by && (open || line.is_some())));
        if !shows {
            return div().into_any_element();
        }
        let base = self.tr();
        let mut row = hrow()
            .flex_wrap()
            .map(crate::ui::kit::justify_row_end)
            .items_center()
            .gap(px(8.));
        if entry.is_none() && open {
            let this = this.clone();
            let base = base.clone();
            row = row.child(
                sp::button(
                    &p,
                    "register",
                    if solo {
                        t("Register")
                    } else {
                        t("Register a team")
                    }
                    .into_owned(),
                    Variant::Filled,
                )
                .h(px(40.))
                .when(!self.pending, |b| {
                    b.on_click(move |_, _, cx| {
                        let base = base.clone();
                        let _ = this.update(cx, |v, cx| {
                            if quick {
                                v.run_entry(
                                    Tc::Register(
                                        base,
                                        json!({ "answers": [], "accept_rules": false }),
                                    ),
                                    cx,
                                );
                            } else {
                                // the form is in the box below: the box shows it already
                                v.form_hint = true;
                                cx.notify();
                            }
                        });
                    })
                }),
            );
        } else if can_check_in {
            let this = this.clone();
            let base = base.clone();
            row = row.child(
                sp::button(
                    &p,
                    "checkin-button",
                    t("Check in").into_owned(),
                    Variant::Filled,
                )
                .h(px(40.))
                .when(!self.pending, |b| {
                    b.on_click(move |_, _, cx| {
                        let base = base.clone();
                        let _ = this.update(cx, |v, cx| v.run_entry(Tc::CheckIn(base), cx));
                    })
                }),
            );
        } else if let Some(e) = &entry {
            let (label, tone) = labels::entry_status(e, tv, true);
            row = row.child(
                parts::tone_chip(tone, label)
                    .min_h(px(32.))
                    .text_size(px(13.)),
            );
        }
        if can_withdraw && !can_check_in {
            let armed = self.armed.as_deref() == Some("withdraw");
            let this = this.clone();
            let base = base.clone();
            row = row.child(
                parts::confirm_button(
                    &p,
                    "withdraw",
                    if solo {
                        t_ctx("tournament entry", "Withdraw")
                    } else {
                        t("Withdraw the team")
                    }
                    .into_owned(),
                    armed,
                    false,
                    move |_, cx| {
                        let base = base.clone();
                        let _ = this.update(cx, |v, cx| {
                            if v.armed.as_deref() == Some("withdraw") {
                                v.run_entry(Tc::Withdraw(base), cx);
                            } else {
                                v.arm("withdraw", cx);
                            }
                        });
                    },
                )
                .h(px(40.)),
            );
        }
        v_flex()
            .flex_none()
            .max_w(px(320.))
            .items_end()
            .gap(px(6.))
            .child(row)
            .when_some(line, |d, l| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .text_color(tok::fg_secondary())
                        .child(l),
                )
            })
            .when_some(
                self.entry_error.clone().filter(|_| entry.is_none() || true),
                |d, e| {
                    d.child(parts::problem().child(parts::error_line(
                        &self.state,
                        &e,
                        Some(self.server.clone()),
                    )))
                },
            )
            .into_any_element()
    }

    /// `EntryPanel`: the "You" box.
    pub(super) fn render_entry_panel(
        &mut self,
        tv: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let p = crate::ui::colors(cx);
        let this = cx.entity().downgrade();
        let me = self.me(cx);
        let status = data::status(tv).to_owned();
        let solo = n(tv, "team_size") <= 1;
        let team_size = n(tv, "team_size");
        let open = data::registration_open(tv, self.now);
        let participants =
            data::with_inviting_team(self.parts_list(), self.view.entry.as_ref(), me.as_deref());
        let entry = self.entry(cx);
        let captain = entry
            .as_ref()
            .is_some_and(|e| s(e, "captain") == me.as_deref());
        let standing_by = data::substitute_for(&participants, me.as_deref()).cloned();
        let questions: Vec<Value> = data::list(tv, "questions").into_iter().cloned().collect();
        let rules_acceptance = data::b(tv, "rules_acceptance");
        let quick = solo && questions.is_empty() && !rules_acceptance;
        let mut invitations: Vec<(Value, bool)> = vec![];
        if open {
            invitations.extend(
                data::invites_for(&participants, me.as_deref())
                    .into_iter()
                    .map(|x| (x.clone(), false)),
            );
        }
        if !matches!(status.as_str(), "Finished" | "Cancelled") {
            invitations.extend(
                data::substitute_invites_for(&participants, me.as_deref())
                    .into_iter()
                    .map(|x| (x.clone(), true)),
            );
        }
        let current =
            data::current_match_of(self.match_list(), entry.as_ref().map(data::id)).cloned();
        let shown = standing_by.is_some()
            || !invitations.is_empty()
            || (entry.is_none() && open && !quick)
            || entry.as_ref().is_some_and(|e| {
                !solo || s(e, "status") == Some("Disqualified") || current.is_some()
            });
        if !shown {
            return None;
        }
        let base = self.tr();
        let pending = self.pending;
        let mut boxed = parts::boxed().child(
            hrow()
                .items_center()
                .gap(px(8.))
                .child(parts::box_head(t("You").into_owned()))
                .when(entry.is_none() && standing_by.is_some(), |d| {
                    d.child(parts::tone_chip(
                        labels::Tone::Success,
                        t_ctx("tournament entry", "Substitute").into_owned(),
                    ))
                }),
        );

        if entry.is_none() {
            if let Some(team) = &standing_by {
                boxed = boxed.child(parts::note(kit::plain(&t_args(
                    "You're a substitute for <0>{0}</0>. The captain can swap you in between matches.",
                    &[("0", s(team, "name").unwrap_or_default().into())],
                ))));
            } else {
                if open && !quick {
                    // the registration form
                    for q in &questions {
                        let qid = s(q, "id").unwrap_or_default().to_owned();
                        if !self.form.answers.contains_key(&qid) {
                            let input = self.input(window, cx, ANSWER_MAX);
                            self.form.answers.insert(qid.clone(), input);
                        }
                        let label = s(q, "label").unwrap_or_default().to_owned();
                        let label = if data::b(q, "required") {
                            label
                        } else {
                            crate::ui::tf("{0} (optional)", &[label.into()])
                        };
                        boxed = boxed.child(field(
                            label,
                            crate::ui::kit::TextField::new(
                                gpui::SharedString::from(format!("entry-q-{qid}")),
                                &self.form.answers[&qid],
                            )
                            .into_any_element(),
                        ));
                    }
                    if !solo {
                        if self.form.team_name.is_none() {
                            self.form.team_name = Some(self.input(window, cx, 32));
                        }
                        let input = self.form.team_name.clone().unwrap();
                        boxed = boxed.child(field(
                            t("Team name").into_owned(),
                            crate::ui::kit::TextField::new("entry-team-name", &input)
                                .into_any_element(),
                        ));
                    }
                    if rules_acceptance {
                        let this = this.clone();
                        boxed = boxed.child(super::super::super::modals::kit::checkbox(
                            "accept-rules",
                            self.form.accepted,
                            false,
                            t("I have read the rules and accept them.").into_owned(),
                            cx,
                            move |on, _, cx| {
                                let _ = this.update(cx, |v, cx| {
                                    v.form.accepted = on;
                                    cx.notify();
                                });
                            },
                        ));
                    }
                    let values: HashMap<String, String> = self
                        .form
                        .answers
                        .iter()
                        .map(|(k, i)| (k.clone(), i.read(cx).value().to_string()))
                        .collect();
                    let team_name = Self::typed(&self.form.team_name, cx).trim().to_owned();
                    let unanswered = questions.iter().any(|q| {
                        data::b(q, "required")
                            && values
                                .get(s(q, "id").unwrap_or_default())
                                .is_none_or(|v| v.trim().is_empty())
                    });
                    let missing = (rules_acceptance && !self.form.accepted) || unanswered;
                    let why = if unanswered {
                        Some(t("Answer the required questions to register."))
                    } else if !solo && team_name.is_empty() {
                        Some(t("Name your team to register."))
                    } else if rules_acceptance && !self.form.accepted {
                        Some(t("Accept the rules to register."))
                    } else {
                        None
                    };
                    let disabled = pending || missing || (!solo && team_name.is_empty());
                    let answers: Vec<Value> = questions
                        .iter()
                        .filter_map(|q| {
                            let qid = s(q, "id").unwrap_or_default();
                            let v: String = values
                                .get(qid)
                                .map(|v| v.trim().chars().take(ANSWER_MAX).collect())
                                .unwrap_or_default();
                            (!v.is_empty()).then(|| json!({ "question": qid, "value": v }))
                        })
                        .collect();
                    let mut body =
                        json!({ "answers": answers, "accept_rules": self.form.accepted });
                    if !solo {
                        body["team_name"] = json!(team_name);
                    }
                    let this2 = this.clone();
                    let base2 = base.clone();
                    let button = if solo {
                        sp::button(
                            &p,
                            "entry-register",
                            t("Register").into_owned(),
                            Variant::Filled,
                        )
                    } else {
                        sp::icon_button(
                            &p,
                            "entry-register",
                            gpui_kit_assets::IconName::Users,
                            t("Create team and register").into_owned(),
                            Variant::Filled,
                        )
                    }
                    .when(disabled, |b| b.opacity(0.5))
                    .when(!disabled, |b| {
                        b.on_click(move |_, _, cx| {
                            let body = body.clone();
                            let base = base2.clone();
                            let _ =
                                this2.update(cx, |v, cx| v.run_entry(Tc::Register(base, body), cx));
                        })
                    });
                    let closes = labels::when(at(tv, "registration_closes_at"), false);
                    boxed = boxed.child(
                        hrow()
                            .flex_wrap()
                            .items_center()
                            .gap(px(12.))
                            .child(button)
                            .child(parts::note(why.map(|w| w.into_owned()).unwrap_or_else(
                                || crate::ui::tf("Registration closes {0}.", &[closes.into()]),
                            ))),
                    );
                    if tv
                        .get("eligibility")
                        .is_some_and(|e| data::b(e, "approval_required"))
                    {
                        boxed = boxed.child(parts::note(
                            t("An organiser approves each entry.").into_owned(),
                        ));
                    }
                }
                // teams that want you
                for (team, substitute) in invitations {
                    let tid = data::id(&team).to_owned();
                    let name = s(&team, "name").unwrap_or_default().to_owned();
                    let text = if substitute {
                        t_args(
                            "<0>{0}</0> asked you to be one of their substitutes.",
                            &[("0", name.into())],
                        )
                    } else {
                        t_args(
                            "<0>{0}</0> invited you to their team.",
                            &[("0", name.into())],
                        )
                    };
                    let ok = !rules_acceptance
                        || self.form.invite_rules.get(&tid).copied().unwrap_or(false);
                    let (a, b2, c) = (this.clone(), this.clone(), this.clone());
                    let (base_a, base_b) = (base.clone(), base.clone());
                    let (tid_a, tid_b, tid_c) = (tid.clone(), tid.clone(), tid.clone());
                    let me2 = me.clone().unwrap_or_default();
                    let accepted = self.form.invite_rules.get(&tid).copied().unwrap_or(false);
                    boxed = boxed.child(
                        v_flex()
                            .gap(px(8.))
                            .p(px(12.))
                            .rounded(px(12.))
                            .bg(tok::fg_primary().opacity(0.04))
                            .child(
                                hrow()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(kit::icon("users-three", 16., tok::fg_secondary()))
                                    .child(kit::plain(&text)),
                            )
                            .when(rules_acceptance, |d| {
                                d.child(super::super::super::modals::kit::checkbox(
                                    SharedString::from(format!("invite-rules-{tid}")),
                                    accepted,
                                    false,
                                    t("I have read the rules and accept them.").into_owned(),
                                    cx,
                                    move |on, _, cx| {
                                        let tid = tid_c.clone();
                                        let _ = c.update(cx, |v, cx| {
                                            v.form.invite_rules.insert(tid, on);
                                            cx.notify();
                                        });
                                    },
                                ))
                            })
                            .child(
                                hrow()
                                    .gap(px(8.))
                                    .child(
                                        sp::button(
                                            &p,
                                            SharedString::from(format!("invite-accept-{tid}")),
                                            if substitute {
                                                t("Become a substitute")
                                            } else {
                                                t("Join the team")
                                            }
                                            .into_owned(),
                                            Variant::Filled,
                                        )
                                        .when(!ok || pending, |b| b.opacity(0.5))
                                        .when(
                                            ok && !pending,
                                            |b| {
                                                b.on_click(move |_, _, cx| {
                                                    let tref = base_a.clone();
                                                    let _ = a.update(cx, |v, cx| {
                                                        let rules = v
                                                            .form
                                                            .invite_rules
                                                            .get(&tid_a)
                                                            .copied()
                                                            .unwrap_or(false);
                                                        v.run_entry(
                                                            Tc::AcceptInvite {
                                                                t: tref,
                                                                team: tid_a.clone(),
                                                                rules,
                                                            },
                                                            cx,
                                                        )
                                                    });
                                                })
                                            },
                                        ),
                                    )
                                    .child(
                                        sp::button(
                                            &p,
                                            SharedString::from(format!("invite-decline-{tid}")),
                                            t("Decline").into_owned(),
                                            Variant::Text,
                                        )
                                        .on_click(
                                            move |_, _, cx| {
                                                let (tref, team, user) =
                                                    (base_b.clone(), tid_b.clone(), me2.clone());
                                                let call = if substitute {
                                                    Tc::DropSubstitute {
                                                        t: tref,
                                                        team,
                                                        user,
                                                    }
                                                } else {
                                                    Tc::DropInvite {
                                                        t: tref,
                                                        team,
                                                        user,
                                                    }
                                                };
                                                let _ =
                                                    b2.update(cx, |v, cx| v.run_entry(call, cx));
                                            },
                                        ),
                                    ),
                            ),
                    );
                }
            }
        }

        if let Some(e) = &entry {
            let eid = data::id(e).to_owned();
            let e_status = s(e, "status").unwrap_or_default().to_owned();
            if !solo {
                let members = strs(e, "members");
                let invited = strs(e, "invited");
                let mut team = v_flex().gap(px(6.)).child(
                    kit::auto_dir(s(e, "name").unwrap_or_default()).font_weight(FontWeight::BOLD),
                );
                for m in &members {
                    let name = self.user_name(m, cx);
                    team = team.child(
                        hrow()
                            .gap(px(8.))
                            .items_center()
                            .child(kit::auto_dir(&name))
                            .when(Some(m.as_str()) == s(e, "captain"), |d| {
                                d.child(parts::chip(
                                    None,
                                    tok::fg_muted(),
                                    tok::fg_secondary(),
                                    t("Captain").into_owned(),
                                ))
                            }),
                    );
                }
                for m in &invited {
                    let name = self.user_name(m, cx);
                    let this = this.clone();
                    let path = Tc::DropInvite {
                        t: base.clone(),
                        team: eid.clone(),
                        user: m.clone(),
                    };
                    team = team.child(
                        hrow()
                            .gap(px(8.))
                            .items_center()
                            .child(kit::auto_dir(&name))
                            .child(parts::chip(
                                None,
                                tok::fg_muted(),
                                tok::fg_secondary(),
                                t("Invited").into_owned(),
                            ))
                            .when(captain, |d| {
                                d.child(
                                    sp::button(
                                        &p,
                                        SharedString::from(format!("withdraw-invite-{m}")),
                                        t("Withdraw").into_owned(),
                                        Variant::Text,
                                    )
                                    .on_click(
                                        move |_, _, cx| {
                                            let path = path.clone();
                                            let _ = this.update(cx, |v, cx| v.run_entry(path, cx));
                                        },
                                    ),
                                )
                            }),
                    );
                }
                let mut count = crate::ui::tf(
                    "{0} of {1, plural, one {# player} other {# players}}",
                    &[(members.len() as i64).into(), team_size.into()],
                );
                if (members.len() as i64) < team_size && e_status == "Pending" {
                    count = format!(
                        "{count} \u{b7} {}",
                        t("The team gets its place once it is complete.")
                    );
                }
                team = team.child(parts::note(count));

                // substitutes
                let subs = strs(e, "substitutes");
                let sub_invites = strs(e, "invited_substitutes");
                let seats = subs.len() + sub_invites.len();
                let subs_open = !matches!(status.as_str(), "Finished" | "Cancelled");
                if subs_open && (seats > 0 || captain) {
                    team = team.child(div().mt(px(8.)).font_weight(FontWeight::SEMIBOLD).child(
                        crate::ui::dir_text::says_line(crate::ui::tf(
                            "Substitutes ({0} of {1})",
                            &[(seats as i64).into(), (SUBSTITUTES as i64).into()],
                        )),
                    ));
                    if seats == 0 {
                        team = team.child(parts::note(
                            t("Name up to two substitutes. You can swap one in for a player between matches.").into_owned(),
                        ));
                    }
                    for (sub, invited) in subs
                        .iter()
                        .map(|x| (x, false))
                        .chain(sub_invites.iter().map(|x| (x, true)))
                    {
                        let name = self.user_name(sub, cx);
                        let this = this.clone();
                        let path = Tc::DropSubstitute {
                            t: base.clone(),
                            team: eid.clone(),
                            user: sub.clone(),
                        };
                        team = team.child(
                            hrow()
                                .gap(px(8.))
                                .items_center()
                                .child(kit::auto_dir(&name))
                                .when(invited, |d| {
                                    d.child(parts::chip(
                                        None,
                                        tok::fg_muted(),
                                        tok::fg_secondary(),
                                        t("Invited").into_owned(),
                                    ))
                                })
                                .when(captain, |d| {
                                    d.child(
                                        sp::button(
                                            &p,
                                            SharedString::from(format!("sub-remove-{sub}")),
                                            if invited {
                                                t("Withdraw").into_owned()
                                            } else {
                                                "\u{d7}".to_owned()
                                            },
                                            Variant::Text,
                                        )
                                        .on_click(
                                            move |_, _, cx| {
                                                let path = path.clone();
                                                let _ =
                                                    this.update(cx, |v, cx| v.run_entry(path, cx));
                                            },
                                        ),
                                    )
                                }),
                        );
                    }
                    if captain && seats < SUBSTITUTES {
                        let mut exclude = members.clone();
                        exclude.extend(invited.iter().cloned());
                        exclude.extend(subs.iter().cloned());
                        exclude.extend(sub_invites.iter().cloned());
                        let picker = self.picker(true, exclude, &eid, window, cx);
                        team = team.child(picker);
                    }
                    // a swap between matches
                    let outs: Vec<String> = members
                        .iter()
                        .filter(|m| Some(m.as_str()) != s(e, "captain"))
                        .cloned()
                        .collect();
                    if captain && !subs.is_empty() && !outs.is_empty() {
                        team = team.child(self.render_swap(&outs, &subs, &base, &eid, cx));
                    }
                }
                if captain && data::registration_open(tv, self.now) {
                    let can_invite = (members.len() as i64) < team_size && invited.len() < 10;
                    if can_invite {
                        let mut exclude = members.clone();
                        exclude.extend(invited.iter().cloned());
                        team = team.child(self.picker(false, exclude, &eid, window, cx));
                    }
                }
                boxed = boxed.child(team);
            }
            if let Some(pos) = data::waitlist_position(&participants, Some(e)) {
                boxed = boxed.child(parts::note(crate::ui::tf(
                    "You're number {0} on the waitlist. If a place frees up, you move up by yourself.",
                    &[(pos as i64).into()],
                )));
            }
            if e_status == "Disqualified" {
                boxed = boxed.child(
                    parts::problem()
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .child(t("Disqualified").into_owned()),
                        )
                        .when_some(s(e, "dq_reason").map(str::to_owned), |d, r| {
                            d.child(kit::auto_dir(&r))
                        }),
                );
            }
            if !solo
                && !captain
                && status == "CheckIn"
                && e_status != "CheckedIn"
                && at(e, "checked_in_at").is_none()
            {
                boxed = boxed.child(parts::note(
                    t("Your captain checks the team in.").into_owned(),
                ));
            }
            if let Some(m) = current {
                let mid = data::id(&m).to_owned();
                let other = if s(&m, "a") == Some(eid.as_str()) {
                    s(&m, "b")
                } else {
                    s(&m, "a")
                };
                let opponent = other
                    .and_then(|o| participants.iter().find(|x| data::id(x) == o))
                    .and_then(|x| s(x, "name"))
                    .map(str::to_owned);
                let text = match s(&m, "status") {
                    Some("Disputed") => t("Your match is disputed: a referee decides."),
                    Some("Pending") => t("Your next match waits for its other side."),
                    _ => t("Your match is ready. Open it to play and report the score."),
                };
                let open_m = self.opener();
                let st = self.state.read(cx);
                // `Current`: accent edge and an 8 % accent wash (14 % on hover); a
                // disputed match is a plain box, a waiting one a quiet one
                let box_solid = tok::box_bg();
                let (edge, wash, over) = match s(&m, "status") {
                    Some("Disputed") => (tok::card_border(), box_solid, box_solid),
                    Some("Pending") => (tok::border_strong(), box_solid, box_solid),
                    _ => (
                        tok::accent(),
                        crate::ui::frame::mix(tok::accent(), box_solid, 0.08),
                        crate::ui::frame::mix(tok::accent(), box_solid, 0.14),
                    ),
                };
                boxed = boxed.child(
                    hrow()
                        .id("entry-current")
                        .items_center()
                        .gap(px(12.))
                        .p(px(12.))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(edge)
                        .bg(wash)
                        .hover(move |d| d.bg(over))
                        .text_size(px(14.))
                        .cursor_pointer()
                        .on_click(move |_, _, cx| open_m(&mid, cx))
                        .child(parts::game_art(st, tv, 40., 8.))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(text.into_owned()),
                                )
                                .when_some(opponent, |d, o| {
                                    d.child(
                                        div()
                                            .text_size(px(13.))
                                            .text_color(tok::fg_secondary())
                                            .child(kit::plain(&t_args(
                                                "Against <0>{0}</0>",
                                                &[("0", o.into())],
                                            ))),
                                    )
                                }),
                        )
                        .child(kit::icon("caret-right", 18., tok::fg_secondary())),
                );
            }
            // a member who is not the captain may leave
            let can_withdraw = matches!(status.as_str(), "Registration" | "CheckIn" | "Draft")
                && !matches!(
                    e_status.as_str(),
                    "Withdrawn" | "Disqualified" | "Eliminated"
                );
            if !solo && !captain && can_withdraw {
                let armed = self.armed.as_deref() == Some("team-leave");
                let this = this.clone();
                let path = Tc::LeaveTeam {
                    t: base.clone(),
                    team: eid.clone(),
                };
                boxed = boxed.child(div().child(parts::confirm_button(
                    &p,
                    "team-leave",
                    t("Leave the team").into_owned(),
                    armed,
                    false,
                    move |_, cx| {
                        let path = path.clone();
                        let _ = this.update(cx, |v, cx| {
                            if v.armed.as_deref() == Some("team-leave") {
                                v.run_entry(path, cx);
                            } else {
                                v.arm("team-leave", cx);
                            }
                        });
                    },
                )));
            }
        }
        if let Some(e) = self.entry_error.clone() {
            boxed = boxed.child(parts::problem().child(parts::error_line(
                &self.state,
                &e,
                Some(self.server.clone()),
            )));
        }
        Some(boxed.into_any_element())
    }

    /// A member picker that invites a player (or a substitute) when one is chosen.
    fn picker(
        &mut self,
        substitute: bool,
        exclude: Vec<String>,
        entry: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let slot = if substitute {
            &self.form.substitute
        } else {
            &self.form.invite
        };
        let picker = match slot.as_ref().filter(|(_, ex)| *ex == exclude) {
            Some((p, _)) => p.clone(),
            None => {
                let kept = exclude.clone();
                let state = self.state.clone();
                let server = self.server.clone();
                let label = if substitute {
                    t("Add a substitute")
                } else {
                    t("Invite a player")
                }
                .into_owned();
                let p = cx.new(|cx| {
                    MemberPicker::new(window, cx, &state, &server, label, vec![], 1, exclude)
                });
                let base = self.tr();
                let entry = entry.to_owned();
                cx.observe(&p, move |this: &mut Self, p, cx| {
                    let chosen = p.read(cx).value.first().cloned();
                    if let Some(user) = chosen {
                        p.update(cx, |pk, _| pk.value.clear());
                        let (tref, team) = (base.clone(), entry.clone());
                        let call = if substitute {
                            Tc::AddSubstitute {
                                t: tref,
                                team,
                                user,
                            }
                        } else {
                            Tc::Invite {
                                t: tref,
                                team,
                                user,
                            }
                        };
                        this.run_entry(call, cx);
                    }
                })
                .detach();
                if substitute {
                    self.form.substitute = Some((p.clone(), kept));
                } else {
                    self.form.invite = Some((p.clone(), kept));
                }
                p
            }
        };
        picker.into_any_element()
    }

    /// The swap of a substitute for a player.
    fn render_swap(
        &mut self,
        outs: &[String],
        subs: &[String],
        base: &TournamentRef,
        entry: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = crate::ui::colors(cx);
        let this = cx.entity().downgrade();
        let pick = |id: String,
                    value: String,
                    label: String,
                    options: Vec<(String, String)>,
                    out: bool| {
            let this = this.clone();
            sp::select(
                &p,
                id,
                if value.is_empty() {
                    label.clone()
                } else {
                    options
                        .iter()
                        .find(|o| o.0 == value)
                        .map(|o| o.1.clone())
                        .unwrap_or(label.clone())
                },
                180.,
                move |mut menu, _, _| {
                    for (v, name) in options.clone() {
                        let this = this.clone();
                        menu = menu.item(
                            crate::ui::kit::select::SelectItem::new(name.clone()).on_click(
                                move |_, _, cx| {
                                    let v = v.clone();
                                    let _ = this.update(cx, |d, cx| {
                                        if out {
                                            d.form.swap_out = v;
                                        } else {
                                            d.form.swap_in = v;
                                        }
                                        cx.notify();
                                    });
                                },
                            ),
                        );
                    }
                    menu
                },
            )
        };
        let out_opts: Vec<(String, String)> = outs
            .iter()
            .map(|m| (m.clone(), self.user_name(m, cx)))
            .collect();
        let in_opts: Vec<(String, String)> = subs
            .iter()
            .map(|m| (m.clone(), self.user_name(m, cx)))
            .collect();
        let ok = outs.contains(&self.form.swap_out)
            && subs.contains(&self.form.swap_in)
            && !self.pending;
        let body = json!({ "out": self.form.swap_out, "in": self.form.swap_in });
        let path = Tc::Swap {
            t: base.clone(),
            team: entry.to_owned(),
            body,
        };
        let this2 = this.clone();
        hrow()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(pick(
                "swap-out".into(),
                self.form.swap_out.clone(),
                t("Player out…").into_owned(),
                out_opts,
                true,
            ))
            .child(pick(
                "swap-in".into(),
                self.form.swap_in.clone(),
                t("Substitute in…").into_owned(),
                in_opts,
                false,
            ))
            .child(
                sp::button(&p, "swap", t("Swap").into_owned(), Variant::Tonal)
                    .when(!ok, |b| b.opacity(0.5))
                    .when(ok, |b| {
                        b.on_click(move |_, _, cx| {
                            let path = path.clone();
                            let _ = this2.update(cx, |v, cx| {
                                v.form.swap_out.clear();
                                v.form.swap_in.clear();
                                v.run_entry(path, cx);
                            });
                        })
                    }),
            )
            .into_any_element()
    }

    /// `MvpPanel`: the vote for the most valuable player.
    pub(super) fn render_mvp(&mut self, tv: &Value, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = crate::ui::colors(cx);
        let vote = self.mvp.clone();
        let winner = s(tv, "mvp")
            .map(str::to_owned)
            .or_else(|| vote.as_ref().and_then(|v| s(v, "mvp")).map(str::to_owned));
        if winner.is_none() && vote.is_none() {
            return None;
        }
        let me = self.me(cx);
        let open = vote.as_ref().is_some_and(|v| {
            data::status(tv) == "Finished"
                && !data::b(tv, "mvp_closed")
                && s(tv, "mvp").is_none()
                && s(v, "mvp").is_none()
                && at(v, "closes_at").is_some_and(|c| self.now < c)
        });
        let mut candidates: Vec<String> = vec![];
        for x in self.parts_list() {
            if matches!(
                s(x, "status"),
                Some("Registered" | "CheckedIn" | "Eliminated")
            ) {
                for m in strs(x, "members") {
                    if !candidates.contains(&m) {
                        candidates.push(m);
                    }
                }
            }
        }
        let voter = me.as_ref().is_some_and(|m| candidates.contains(m));
        let mut boxed = parts::boxed().child(
            hrow()
                .items_center()
                .gap(px(8.))
                .child(parts::box_head(t("Most valuable player").into_owned()))
                // (lane events) `Chip data-testid="mvp-closes"`, as the web
                .when(open, |d| {
                    d.child(parts::chip(
                        None,
                        tok::fg_muted(),
                        tok::fg_secondary(),
                        crate::ui::tf(
                            "Vote closes {0}",
                            &[
                                labels::when(vote.as_ref().and_then(|v| at(v, "closes_at")), false)
                                    .into(),
                            ],
                        ),
                    ))
                }),
        );
        if let Some(w) = &winner {
            let name = self.user_name(w, cx);
            boxed = boxed
                .child(
                    hrow()
                        .items_center()
                        .gap(px(8.))
                        .child(parts::any_icon("star", 20., parts::gold()))
                        .child(kit::auto_dir(&name).font_weight(FontWeight::BOLD)),
                )
                .child(parts::note(
                    t("Voted MVP by the players. It's on their profile.").into_owned(),
                ));
            if !open {
                boxed = boxed.child(parts::note(t("The vote is closed.").into_owned()));
            }
            return Some(boxed.into_any_element());
        }
        let counts: Vec<Value> = vote
            .as_ref()
            .map(|v| data::list(v, "counts").into_iter().cloned().collect())
            .unwrap_or_default();
        let mut leaders = counts.clone();
        leaders.sort_by_key(|r| -n(r, "votes"));
        leaders.truncate(5);
        let total: i64 = counts.iter().map(|r| n(r, "votes")).sum();
        let mine = vote.as_ref().and_then(|v| s(v, "mine")).map(str::to_owned);
        for r in &leaders {
            let user = s(r, "user").unwrap_or_default().to_owned();
            let name = self.user_name(&user, cx);
            let share = n(r, "votes") as f32 / total.max(1) as f32;
            // `Tally`: name (up to 10rem) / bar on the input colour, the accent
            // share / the count; 13 px, 6 apart
            boxed = boxed.child(
                hrow()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(13.))
                    .when(mine.as_deref() == Some(user.as_str()), |d| {
                        d.font_weight(FontWeight(650.))
                    })
                    .child(
                        kit::auto_dir(&name)
                            .flex_none()
                            .max_w(px(160.))
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap(),
                    )
                    .child(
                        div()
                            .from_start()
                            .flex_1()
                            .h(px(6.))
                            .rounded(px(999.))
                            .bg(tok::bg_input())
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(gpui::relative(share))
                                    .rounded(px(999.))
                                    .bg(tok::accent()),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::BOLD)
                            .child(labels::number(n(r, "votes"))),
                    ),
            );
        }
        if open {
            if !voter {
                boxed = boxed.child(parts::note(
                    t("Players of this tournament vote.").into_owned(),
                ));
            } else if let Some(m) = &mine {
                let name = self.user_name(m, cx);
                boxed = boxed.child(parts::note(kit::plain(&t_args(
                    "You voted for <0>{0}</0>. A vote can't be changed.",
                    &[("0", name.into())],
                ))));
            } else {
                // `Choices`: a grid of 200 px+ cells (four in the box), each on the
                // input colour, the name then an xs "Vote"
                let mut cells: Vec<AnyElement> = vec![];
                for c in candidates
                    .iter()
                    .filter(|c| Some(c.as_str()) != me.as_deref())
                    .take(12)
                {
                    let name = self.user_name(c, cx);
                    let this = cx.entity().downgrade();
                    let tr = self.tr();
                    let user = c.clone();
                    cells.push(
                        hrow()
                            .flex_1()
                            .flex_basis(px(0.))
                            .min_w_0()
                            .gap(px(8.))
                            .items_center()
                            .px(px(8.))
                            .py(px(6.))
                            .rounded(px(8.))
                            .bg(tok::bg_input())
                            .text_size(px(13.))
                            .child(
                                kit::auto_name(&name)
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap(),
                            )
                            .child(
                                sp::button(
                                    &p,
                                    SharedString::from(format!("mvp-vote-{c}")),
                                    t("Vote").into_owned(),
                                    Variant::Tonal,
                                )
                                .on_click(move |_, _, cx| {
                                    let call = Tc::VoteMvp(tr.clone(), user.clone());
                                    let _ = this.update(cx, |v, cx| {
                                        data::call(&v.state, cx, call, |v: &mut Self, r, cx| {
                                            match r {
                                                Ok(x) => v.mvp = Some(x),
                                                Err(e) => v.entry_error = Some(e),
                                            }
                                            cx.notify();
                                        });
                                    });
                                }),
                            )
                            .into_any_element(),
                    );
                }
                let mut grid = v_flex().gap(px(6.));
                let mut cells = cells.into_iter().peekable();
                while cells.peek().is_some() {
                    let mut row = hrow().w_full().gap(px(6.));
                    for _ in 0..4 {
                        row = row.child(match cells.next() {
                            Some(c) => c,
                            None => div().flex_1().flex_basis(px(0.)).into_any_element(),
                        });
                    }
                    grid = grid.child(row);
                }
                boxed = boxed.child(grid);
            }
        }
        Some(boxed.into_any_element())
    }
}

/// A labelled field.
fn field(label: String, input: AnyElement) -> gpui::Div {
    v_flex()
        .gap(px(6.))
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_secondary())
                .child(label),
        )
        .child(input)
}
