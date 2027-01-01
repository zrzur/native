//! (lane pages) `tournaments/MatchView.tsx`: one match. The face-off (two
//! sides, the score, who is ready), the result, "I'm ready", the dispute,
//! the reported scores, your report, the referee's decision and the
//! stream. (League time and map veto: match_extras.rs.) Evidence uploads, the match
//! rooms and commentary are not ported yet (see the report).

#[allow(unused_imports)]
use gpui::StyledImage as _;
use gpui::prelude::*;
use gpui::{
    AnyElement, AppContext, Context, Entity, FontWeight, IntoElement, ParentElement, SharedString,
    Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::input::InputState;
use gpui_component::v_flex;
use serde_json::{Value, json};
use zrzur_i18n::{t, t_ctx};

use super::super::super::home_kit::{self as kit, hrow, tok};
use super::super::super::settings::parts::{self as sp, Variant};
use super::data::{self, Fail, MAX_SCORE, TournamentCall as Tc, n, s};
use super::detail::Detail;
use super::{labels, parts};

#[derive(Default)]
pub struct MatchState {
    score_a: i64,
    score_b: i64,
    seeded: bool,
    tried: bool,
    ref_a: i64,
    ref_b: i64,
    ref_b_side: bool,
    tried_resolve: bool,
    reason: Option<Entity<InputState>>,
    stream: Option<Entity<InputState>>,
    pending: bool,
    pub(super) error: Option<Fail>,
    /// (lane tourney) the referee's decision as the log keeps it: (match, the entry once read)
    settled: Option<(String, Option<Value>)>,
    /// (lane tourney) screenshots for the report: (file id, its name), and uploads under way
    pub(super) evidence: Vec<(String, String)>,
    pub(super) uploading: usize,
}

/// `scoreProblem`
fn score_problem(best_of: i64, a: i64, b: i64) -> Option<&'static str> {
    if a < 0 || b < 0 {
        return Some("negative");
    }
    if a > MAX_SCORE || b > MAX_SCORE {
        return Some("tooMany");
    }
    if a == b {
        return Some("tie");
    }
    if best_of <= 1 {
        return None;
    }
    let need = best_of / 2 + 1;
    if a.max(b) > need || a.min(b) >= need {
        return Some("tooMany");
    }
    if a.max(b) < need {
        return Some("short");
    }
    None
}

fn problem_text(problem: &str, best_of: i64) -> String {
    match problem {
        "tie" => t("A match has a winner: the scores can't be level.").into_owned(),
        "tooMany" if best_of <= 1 => zrzur_i18n::t_args(
            "Scores go up to {MAX_SCORE}.",
            &[("MAX_SCORE", MAX_SCORE.into())],
        ),
        "tooMany" => crate::ui::tf("More games than a best of {0} has.", &[best_of.into()]),
        "short" => crate::ui::tf(
            "The winner needs {0} wins in a best of {1}.",
            &[(best_of / 2 + 1).into(), best_of.into()],
        ),
        _ => t("Scores are whole numbers, 0 or more.").into_owned(),
    }
}

impl Detail {
    fn run_match(&mut self, call: Tc, cx: &mut Context<Self>) {
        if self.mv.pending {
            return;
        }
        self.mv.pending = true;
        self.mv.error = None;
        cx.notify();
        data::call(&self.state, cx, call, |this: &mut Self, r, cx| {
            this.mv.pending = false;
            match r {
                Ok(v) if v.get("round").is_some() => {
                    let mut list = this.matches.take().unwrap_or_default();
                    data::upsert_match(&mut list, v);
                    this.matches = Some(list);
                    this.load_tournament(cx);
                    // (lane tourney) the answer leaves the reports out: read them again
                    this.load_matches(cx);
                }
                Ok(_) => this.load_matches(cx),
                Err(e) => this.mv.error = Some(e),
            }
            cx.notify();
        });
    }

    /// (lane tourney) Development: `ready` or `report:<a>-<b>` on the open match.
    pub(super) fn dev_match(&mut self, what: &str, cx: &mut Context<Self>) {
        let Some(mid) = self.match_id.clone() else {
            return;
        };
        if what == "ready" {
            self.run_match(Tc::Ready(self.tr(), mid), cx);
        } else if let Some((a, b)) = what.strip_prefix("report:").and_then(|x| x.split_once('-')) {
            let (a, b) = (a.parse::<i64>().unwrap_or(0), b.parse::<i64>().unwrap_or(0));
            let body = json!({ "score_a": a, "score_b": b, "evidence": self.evidence_ids() });
            self.run_match(
                Tc::Report {
                    t: self.tr(),
                    m: mid,
                    body,
                },
                cx,
            );
        } else if what == "comment" {
            self.run_match(Tc::CommentaryMatch(self.tr(), mid), cx);
        } else if let Some(path) = what.strip_prefix("evidence:") {
            self.add_evidence(std::path::PathBuf::from(path), cx);
        }
    }

    /// − n + : a score typed with two buttons.
    fn stepper(
        &self,
        id: &str,
        value: i64,
        max: i64,
        set: impl Fn(&mut MatchState, i64) + Clone + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = crate::ui::colors(cx);
        let this = cx.entity().downgrade();
        let button = |key: &str, label: &str, next: i64| {
            let this = this.clone();
            let set = set.clone();
            sp::button(
                &p,
                SharedString::from(format!("{id}-{key}")),
                label.to_owned(),
                Variant::Tonal,
            )
            .on_click(move |_, _, cx| {
                let set = set.clone();
                let _ = this.update(cx, |v, cx| {
                    set(&mut v.mv, next.clamp(0, max));
                    cx.notify();
                });
            })
        };
        hrow()
            .items_center()
            .gap(px(6.))
            .child(button("minus", "\u{2212}", value - 1))
            .child(
                div()
                    .w(px(40.))
                    .text_size(px(22.))
                    .font_weight(FontWeight::BOLD)
                    .flex()
                    .justify_center()
                    .child(value.to_string()),
            )
            .child(button("plus", "+", value + 1))
            .into_any_element()
    }

    pub(super) fn render_match_view(
        &mut self,
        tv: &Value,
        m: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = crate::ui::colors(cx);
        let this = cx.entity().downgrade();
        let me = self.me(cx);
        let entry = self.entry(cx);
        let (mt, mid) = (self.tr(), data::id(m).to_owned());
        let status = s(m, "status").unwrap_or_default().to_owned();
        let best_of = n(m, "best_of").max(1);
        let my_side = entry
            .as_ref()
            .filter(|e| s(e, "captain") == me.as_deref())
            .and_then(|e| {
                let id = data::id(e);
                if s(m, "a") == Some(id) {
                    Some("a")
                } else if s(m, "b") == Some(id) {
                    Some("b")
                } else {
                    None
                }
            });
        let referee = self.referee(cx) || self.organiser(cx);
        let ready = |slot: &str| data::b(m, if slot == "a" { "ready_a" } else { "ready_b" });
        let report = |slot: &str| {
            m.get("reports")
                .and_then(|r| r.get(slot))
                .filter(|r| r.is_object())
                .cloned()
        };
        let result = m.get("result").filter(|r| r.is_object()).cloned();
        let playing = matches!(status.as_str(), "Ready" | "Running" | "Disputed");
        let team = n(tv, "team_size") > 1;
        if let Some(side) = my_side
            && !self.mv.seeded
            && let Some(r) = report(side)
        {
            self.mv.score_a = n(&r, "score_a");
            self.mv.score_b = n(&r, "score_b");
            self.mv.seeded = true;
        }

        // the face-off
        let side_view = |slot: &str, this: &Self| {
            let id = s(m, slot);
            let won = result
                .as_ref()
                .is_some_and(|r| s(r, "winner") == id && id.is_some());
            v_flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(6.))
                .child(
                    // (lane pagesx) `entryPictureUrl`: the player's avatar, the team's logo
                    super::super::tournament_bits::entry_picture(
                        this.state.read(cx),
                        id.and_then(|i| this.parts_list().iter().find(|p| data::id(p) == i)),
                        n(tv, "team_size"),
                        56.,
                        &p,
                    ),
                )
                .child(
                    kit::auto_dir(&this.name(id))
                        .text_size(px(16.))
                        .font_weight(FontWeight::BOLD),
                )
                .when(won, |d| {
                    d.child(parts::tone_chip(
                        labels::Tone::Champion,
                        t("Winner").into_owned(),
                    ))
                })
                .when(playing && id.is_some(), |d| {
                    d.child(parts::tone_chip(
                        if ready(slot) {
                            labels::Tone::Success
                        } else {
                            labels::Tone::Quiet
                        },
                        if ready(slot) {
                            t("Ready")
                        } else {
                            t("Not ready yet")
                        }
                        .into_owned(),
                    ))
                })
        };
        let middle = v_flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .when(status == "Running", |d| {
                d.child(parts::live_badge(
                    t_ctx("tournament status", "Live").into_owned(),
                    false,
                ))
            })
            .child(match &result {
                Some(r) => div()
                    .text_size(px(32.))
                    .font_weight(FontWeight::BOLD)
                    .child(format!("{} \u{2013} {}", n(r, "score_a"), n(r, "score_b"))),
                None => div()
                    .text_size(px(18.))
                    .text_color(tok::fg_muted())
                    .child(t_ctx("tournament match", "vs").into_owned()),
            })
            .child(div().text_size(px(12.)).text_color(tok::fg_muted()).child(
                crate::ui::dir_text::says_line(crate::ui::tf("Best of {0}", &[best_of.into()])),
            ))
            .child(parts::tone_chip(
                labels::Tone::Quiet,
                labels::match_status(&status),
            ));
        let mut col = v_flex().w_full().gap(px(16.));
        let mut face = parts::boxed().child(
            hrow()
                .items_start()
                .gap(px(16.))
                .child(side_view("a", self))
                .child(middle)
                .child(side_view("b", self)),
        );
        if let Some(r) = &result {
            let (hi, lo) = (
                n(r, "score_a").max(n(r, "score_b")),
                n(r, "score_a").min(n(r, "score_b")),
            );
            face = face.child(parts::note(format!(
                "{} {}",
                crate::ui::tf(
                    "{0} won {1}\u{2013}{2}.",
                    &[self.name(s(r, "winner")).into(), hi.into(), lo.into()]
                ),
                labels::decided(s(r, "decided").unwrap_or_default())
            )));
        }
        // (lane tourney) `settled`: who decided it and why, for referees and organisers
        let decided_by_ref = result.as_ref().and_then(|r| s(r, "decided")) == Some("Referee");
        if decided_by_ref && (self.referee(cx) || self.organiser(cx)) {
            if self.mv.settled.as_ref().map(|(id, _)| id.as_str()) != Some(mid.as_str()) {
                self.mv.settled = Some((mid.clone(), None));
                let want = mid.clone();
                data::call(
                    &self.state,
                    cx,
                    Tc::Log {
                        t: self.tr(),
                        before: None,
                        limit: data::LOG_PAGE,
                    },
                    move |v: &mut Self, r, cx| {
                        if let Ok(list) = r {
                            let item = data::list_of(&list, "log")
                                .into_iter()
                                .filter(|x| {
                                    s(x, "action") == Some("Resolve")
                                        && s(x, "target") == Some(want.as_str())
                                })
                                .last();
                            if v.mv.settled.as_ref().map(|(id, _)| id.as_str())
                                == Some(want.as_str())
                            {
                                v.mv.settled = Some((want, item));
                                cx.notify();
                            }
                        }
                    },
                );
            }
            if let Some((_, Some(item))) = self.mv.settled.clone() {
                let who = s(&item, "actor")
                    .map(|u| self.user_name(u, cx))
                    .unwrap_or_default();
                let when = labels::when(data::at(&item, "at"), false);
                let reason = s(&item, "reason")
                    .filter(|r| !r.is_empty())
                    .map(str::to_owned);
                face = face.child(
                    hrow()
                        .items_start()
                        .gap(px(10.))
                        .py(px(10.))
                        .px(px(12.))
                        .rounded(px(12.))
                        .border_1()
                        .border_color(tok::border_subtle())
                        .bg(tok::fg_primary().opacity(0.025))
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .text_color(tok::fg_secondary())
                        .child(div().mt(px(2.)).child(parts::any_icon(
                            "gavel",
                            16.,
                            tok::icon_neutral(),
                        )))
                        .child(
                            v_flex()
                                .min_w_0()
                                .gap(px(2.))
                                .child(crate::ui::dir_text::says(kit::plain(&zrzur_i18n::t_args(
                                    "Settled by <0>{0}</0>, {1}",
                                    &[("0", who.into()), ("1", when.into())],
                                ))))
                                .when_some(reason, |d, r| {
                                    d.child(div().text_color(tok::fg_primary()).child(
                                        crate::ui::dir_text::says(format!("\u{201c}{r}\u{201d}")),
                                    ))
                                }),
                        ),
                );
            }
        }
        if data::part_of(m).kind == data::Kind::GrandFinal && data::status(tv) == "Finished" {
            face = face.child(parts::note(
                t("The grand final decided the champion.").into_owned(),
            ));
        }
        if s(tv, "room_category").is_some()
            && s(m, "text_channel").is_none()
            && s(m, "voice_channel").is_none()
            && matches!(status.as_str(), "Ready" | "Running")
        {
            face = face.child(parts::note(
                t("This match plays without its own rooms: only so many matches can have them at once.").into_owned(),
            ));
        }
        // its rooms and its stream
        let mut links = hrow().flex_wrap().gap(px(8.));
        for (key, label) in [
            ("text_channel", t("Match chat")),
            ("voice_channel", t("Match voice")),
        ] {
            if let Some(ch) = s(m, key)
                .map(str::to_owned)
                .filter(|c| self.state.read(cx).store.channels.contains_key(c))
            {
                let st = self.state.clone();
                let server = self.server.clone();
                links = links.child(
                    sp::button(
                        &p,
                        SharedString::from(format!("room-{key}")),
                        label.into_owned(),
                        Variant::Tonal,
                    )
                    .on_click(move |_, _, cx| {
                        let route = crate::state::Route::Channel {
                            server: server.clone(),
                            channel: ch.clone(),
                        };
                        st.update(cx, |s, cx| s.navigate(route, cx));
                    }),
                );
            }
        }
        if let Some(url) = s(m, "stream_url")
            .filter(|u| u.starts_with("https://"))
            .map(str::to_owned)
        {
            links = links.child(
                sp::button(
                    &p,
                    "watch-stream",
                    t("Watch the stream").into_owned(),
                    Variant::Tonal,
                )
                .on_click(move |_, window, cx| {
                    crate::ui::interactions::open_link(&url, window, cx);
                }),
            );
        }
        // (lane tourney) point the commentary room at this match (organiser or commentator)
        let commentary = tv
            .get("commentary")
            .filter(|c| c.get("enabled").and_then(Value::as_bool) == Some(true));
        let commentator = commentary.is_some_and(|c| {
            self.me(cx)
                .is_some_and(|me| data::strs(c, "commentators").contains(&me))
        });
        if let Some(c) = commentary
            && (commentator || self.organiser(cx))
            && s(c, "match") != Some(mid.as_str())
            && matches!(status.as_str(), "Ready" | "Running" | "Disputed")
        {
            let this = this.clone();
            let call = Tc::CommentaryMatch(mt.clone(), mid.clone());
            links = links.child(
                sp::button(
                    &p,
                    "commentary-point",
                    t("Comment on this match").into_owned(),
                    Variant::Tonal,
                )
                .on_click(move |_, _, cx| {
                    let call = call.clone();
                    let _ = this.update(cx, |v, cx| v.run_match(call, cx));
                }),
            );
        }
        face = face.child(links);
        col = col.child(face);

        // ready
        if let Some(side) = my_side.filter(|_| status == "Ready") {
            let mut b = parts::boxed();
            if ready(side) {
                b = b.child(parts::note(
                    t("You said you're ready. The match starts when both sides are.").into_owned(),
                ));
            } else {
                let this = this.clone();
                let path = Tc::Ready(mt.clone(), mid.clone());
                b = b
                    .child(
                        div().child(crate::ui::dir_text::says(
                            if team {
                                t("Your match is ready. Say so when your team is there.")
                            } else {
                                t("Your match is ready. Say so when you're there.")
                            }
                            .into_owned(),
                        )),
                    )
                    .child(
                        sp::button(
                            &p,
                            "match-ready",
                            if team {
                                t("We're ready")
                            } else {
                                t("I'm ready")
                            }
                            .into_owned(),
                            Variant::Filled,
                        )
                        .on_click(move |_, _, cx| {
                            let path = path.clone();
                            let _ = this.update(cx, |v, cx| v.run_match(path, cx));
                        }),
                    );
                let no_show = n(tv, "no_show_minutes");
                if no_show > 0
                    && let Some(from) = data::at(m, "ready_at")
                        .map(|r| data::at(m, "scheduled_at").map_or(r, |sc| sc.max(r)))
                {
                    let left = from + no_show * 60_000 - self.now;
                    if left > 0 {
                        b = b.child(parts::note(crate::ui::tf(
                            "A side not ready in {0} loses by no-show.",
                            &[labels::countdown(left).into()],
                        )));
                    }
                }
            }
            col = col.child(b);
        }

        // (lane pagesx) `MatchExtras`: league time, map veto
        if let Some(e) = self.render_schedule(tv, m, my_side, referee, window, cx) {
            col = col.child(e);
        }
        if let Some(e) = self.render_veto(tv, m, my_side, cx) {
            col = col.child(e);
        }

        // dispute
        if status == "Disputed" {
            col = col.child(
                hrow()
                    .gap(px(12.))
                    .p(px(16.))
                    .rounded(px(12.))
                    .bg(tok::warning().opacity(0.1))
                    .child(kit::icon("warning", 20., tok::warning()))
                    .child(
                        v_flex()
                            .child(div().font_weight(FontWeight::BOLD).child(
                                crate::ui::dir_text::says(t(
                                    "The reports don't match. A referee looks at both and decides.",
                                )),
                            ))
                            .when(
                                s(m, "no_show").is_some() || data::b(m, "no_show_both"),
                                |d| {
                                    d.child(
                                        div().child(
                                            t("Neither side showed up in time.").into_owned(),
                                        ),
                                    )
                                },
                            ),
                    ),
            );
        }

        // reports
        let (ra, rb) = (report("a"), report("b"));
        if ra.is_some() || rb.is_some() {
            let differ = ra.is_some()
                && rb.is_some()
                && (ra.as_ref().map(|r| (n(r, "score_a"), n(r, "score_b")))
                    != rb.as_ref().map(|r| (n(r, "score_a"), n(r, "score_b"))));
            let mut b = parts::boxed().child(
                hrow()
                    .items_center()
                    .gap(px(8.))
                    .child(parts::box_head(t("Reported scores").into_owned()))
                    .when(differ, |d| {
                        d.child(parts::tone_chip(
                            labels::Tone::Warning,
                            t("The reports differed").into_owned(),
                        ))
                    }),
            );
            // (lane tourney) `reportLine`: who won and by how much, never a bare "0–1"
            let count = ra.is_some() as u8 + rb.is_some() as u8;
            let mut shown = 0;
            for (slot, r) in [("a", ra.clone()), ("b", rb.clone())] {
                if let Some(r) = r {
                    shown += 1;
                    let (sa, sb) = (n(&r, "score_a"), n(&r, "score_b"));
                    let winner = if sa > sb { "a" } else { "b" };
                    // left to right in every language, as a score is written
                    let score = format!("\u{2066}{}\u{2013}{}\u{2069}", sa.max(sb), sa.min(sb));
                    let says = kit::plain(&zrzur_i18n::t_args(
                        "says <0>{winnerName}</0> won {score}",
                        &[
                            ("winnerName", self.name(s(m, winner)).into()),
                            ("score", score.into()),
                        ],
                    ));
                    let by = if team {
                        s(&r, "by").map(|u| self.user_name(u, cx))
                    } else {
                        None
                    };
                    let when = labels::when(data::at(&r, "at"), false);
                    let note = match by {
                        Some(u) => format!("{u} \u{b7} {when}"),
                        None => when,
                    };
                    b = b.child(
                        hrow()
                            .flex_wrap()
                            .items_baseline()
                            .gap_x(px(8.))
                            .gap_y(px(4.))
                            .py(px(8.))
                            .text_size(px(14.))
                            .when(shown < count, |d| {
                                d.border_b_1().border_color(tok::border_subtle())
                            })
                            .child(
                                kit::auto_dir(&self.name(s(m, slot))).font_weight(FontWeight::BOLD),
                            )
                            .child(crate::ui::dir_text::says(says))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(tok::fg_muted())
                                    .child(note),
                            )
                            .children(super::evidence::shots(self.state.read(cx), &r)),
                    );
                }
            }
            if (ra.is_some() as u8 + rb.is_some() as u8) == 1 && status != "Done" {
                b = b.child(parts::note(
                    t("Waiting for the other side's report. The same score from both decides the match.").into_owned(),
                ));
            }
            col = col.child(b);
        }

        // your report
        if let Some(side) =
            my_side.filter(|_| playing && s(m, "a").is_some() && s(m, "b").is_some())
        {
            let max = if best_of <= 1 {
                MAX_SCORE
            } else {
                best_of / 2 + 1
            };
            let problem = score_problem(best_of, self.mv.score_a, self.mv.score_b);
            let this2 = this.clone();
            let body = json!({ "score_a": self.mv.score_a, "score_b": self.mv.score_b, "evidence": self.evidence_ids() });
            let rpath = Tc::Report {
                t: mt.clone(),
                m: mid.clone(),
                body: body.clone(),
            };
            col = col.child(
                parts::boxed()
                    .child(parts::box_head(
                        if report(side).is_some() {
                            t("Change your report")
                        } else {
                            t("Report the score")
                        }
                        .into_owned(),
                    ))
                    .child(
                        hrow()
                            .gap(px(16.))
                            .items_center()
                            .child(kit::auto_dir(&self.name(s(m, "a"))).flex_1())
                            .child(self.stepper(
                                "score-a",
                                self.mv.score_a,
                                max,
                                |s, v| s.score_a = v,
                                cx,
                            ))
                            .child(self.stepper(
                                "score-b",
                                self.mv.score_b,
                                max,
                                |s, v| s.score_b = v,
                                cx,
                            ))
                            .child(kit::auto_dir(&self.name(s(m, "b"))).flex_1()),
                    )
                    .when_some(problem.filter(|_| self.mv.tried), |d, pr| {
                        d.child(parts::problem().child(problem_text(pr, best_of)))
                    })
                    .child(self.render_evidence_field(cx))
                    .child(
                        div().child(
                            sp::button(
                                &p,
                                "send-score",
                                t("Send the score").into_owned(),
                                Variant::Filled,
                            )
                            .on_click(move |_, _, cx| {
                                let rpath = rpath.clone();
                                let _ = this2.update(cx, |v, cx| {
                                    v.mv.tried = true;
                                    if problem.is_none() {
                                        v.run_match(rpath, cx);
                                    }
                                    cx.notify();
                                });
                            }),
                        ),
                    ),
            );
        }

        // the referee
        // not in a match you play in (the server refuses it: own_match); only while the tournament runs
        let in_this_match = entry
            .as_ref()
            .is_some_and(|e| s(m, "a") == Some(data::id(e)) || s(m, "b") == Some(data::id(e)));
        if referee
            && !in_this_match
            && s(m, "a").is_some()
            && s(m, "b").is_some()
            && data::status(tv) == "Running"
            && data::can_set_result(m, self.match_list())
        {
            if self.mv.reason.is_none() {
                self.mv.reason = Some(cx.new(|cx| InputState::new(window, cx)));
            }
            let reason_input = self.mv.reason.clone().unwrap();
            let reason = reason_input.read(cx).value().trim().to_owned();
            let (a, b) = (self.mv.ref_a, self.mv.ref_b);
            let winner_b = self.mv.ref_b_side;
            let problem = if reason.is_empty() {
                Some(t("Say why, for the log.").into_owned())
            } else if (!winner_b && a < b) || (winner_b && b < a) {
                Some(t("The winner's score is lower than the other side's.").into_owned())
            } else {
                None
            };
            let winner_id = s(m, if winner_b { "b" } else { "a" })
                .unwrap_or_default()
                .to_owned();
            let body = json!({ "score_a": a, "score_b": b, "winner": winner_id, "reason": reason });
            let rpath = Tc::Resolve {
                t: mt.clone(),
                m: mid.clone(),
                body: body.clone(),
            };
            let pick = |slot_b: bool, label: String| {
                let this = this.clone();
                sp::button(
                    &p,
                    SharedString::from(format!("ref-winner-{slot_b}")),
                    label,
                    if winner_b == slot_b {
                        Variant::Filled
                    } else {
                        Variant::Outlined
                    },
                )
                .on_click(move |_, _, cx| {
                    let _ = this.update(cx, |v, cx| {
                        v.mv.ref_b_side = slot_b;
                        cx.notify();
                    });
                })
            };
            let this3 = this.clone();
            let has_problem = problem.is_some();
            col = col.child(
                parts::boxed()
                    .child(parts::box_head(
                        if status == "Done" {
                            t("Change the result as referee")
                        } else {
                            t("Decide as referee")
                        }
                        .into_owned(),
                    ))
                    .child(parts::note(
                        t("Your decision ends any dispute and is written in the tournament's log.")
                            .into_owned(),
                    ))
                    .child(
                        hrow()
                            .gap(px(16.))
                            .items_center()
                            .child(kit::auto_dir(&self.name(s(m, "a"))).flex_1())
                            .child(self.stepper("ref-a", a, MAX_SCORE, |s, v| s.ref_a = v, cx))
                            .child(self.stepper("ref-b", b, MAX_SCORE, |s, v| s.ref_b = v, cx))
                            .child(kit::auto_dir(&self.name(s(m, "b"))).flex_1()),
                    )
                    .child(
                        hrow()
                            .gap(px(8.))
                            .items_center()
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(tok::fg_secondary())
                                    .child(t("Winner").into_owned()),
                            )
                            .child(pick(false, self.name(s(m, "a"))))
                            .child(pick(true, self.name(s(m, "b")))),
                    )
                    .child(
                        v_flex()
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(tok::fg_secondary())
                                    .child(t("Reason").into_owned()),
                            )
                            .child(crate::ui::kit::TextField::new(
                                "match-reason",
                                &reason_input,
                            )),
                    )
                    .when_some(problem.filter(|_| self.mv.tried_resolve), |d, pr| {
                        d.child(parts::problem().child(pr))
                    })
                    .child(
                        div().child(
                            sp::button(
                                &p,
                                "set-result",
                                t("Set the result").into_owned(),
                                Variant::Filled,
                            )
                            .on_click(move |_, _, cx| {
                                let rpath = rpath.clone();
                                let _ = this3.update(cx, |v, cx| {
                                    v.mv.tried_resolve = true;
                                    if !has_problem {
                                        v.run_match(rpath, cx);
                                    }
                                    cx.notify();
                                });
                            }),
                        ),
                    ),
            );
        }

        // the stream
        let in_match = entry
            .as_ref()
            .is_some_and(|e| s(m, "a") == Some(data::id(e)) || s(m, "b") == Some(data::id(e)));
        if (referee || in_match) && matches!(status.as_str(), "Ready" | "Running") {
            if self.mv.stream.is_none() {
                let start = s(m, "stream_url").unwrap_or_default().to_owned();
                self.mv.stream =
                    Some(cx.new(|cx| InputState::new(window, cx).default_value(start)));
            }
            let input = self.mv.stream.clone().unwrap();
            let url = input.read(cx).value().trim().to_owned();
            let bad = !url.is_empty()
                && !(url.to_ascii_lowercase().starts_with("https://")
                    && !url.contains(char::is_whitespace));
            let spath = (mt.clone(), mid.clone());
            let (a, b) = (this.clone(), this.clone());
            let (sa, sb) = (spath.clone(), spath);
            col = col.child(
                parts::boxed()
                    .child(parts::box_head(t("Stream").into_owned()))
                    .child(
                        v_flex()
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(tok::fg_secondary())
                                    .child(t("Stream address").into_owned()),
                            )
                            .child(crate::ui::kit::TextField::new("match-input", &input)),
                    )
                    .when(bad, |d| {
                        d.child(
                            parts::problem()
                                .child(t("A stream address starts with https://").into_owned()),
                        )
                    })
                    .child(
                        hrow()
                            .gap(px(8.))
                            .child(
                                sp::button(
                                    &p,
                                    "save-stream",
                                    t("Save stream").into_owned(),
                                    Variant::Tonal,
                                )
                                .when(
                                    !bad && !url.is_empty(),
                                    |bt| {
                                        bt.on_click(move |_, _, cx| {
                                            let (sa, url) = (sa.clone(), url.clone());
                                            let _ = a.update(cx, |v, cx| {
                                                v.run_match(
                                                    Tc::Stream {
                                                        t: sa.0,
                                                        m: sa.1,
                                                        url: Some(url),
                                                    },
                                                    cx,
                                                )
                                            });
                                        })
                                    },
                                ),
                            )
                            .when(s(m, "stream_url").is_some(), |d| {
                                d.child(
                                    sp::button(
                                        &p,
                                        "remove-stream",
                                        t("Remove stream").into_owned(),
                                        Variant::Text,
                                    )
                                    .on_click(
                                        move |_, _, cx| {
                                            let sb = sb.clone();
                                            let _ = b.update(cx, |v, cx| {
                                                v.run_match(
                                                    Tc::Stream {
                                                        t: sb.0,
                                                        m: sb.1,
                                                        url: None,
                                                    },
                                                    cx,
                                                )
                                            });
                                        },
                                    ),
                                )
                            }),
                    ),
            );
        }
        if let Some(e) = self.mv.error.clone() {
            col = col.child(parts::problem().child(parts::error_line(
                &self.state,
                &e,
                Some(self.server.clone()),
            )));
        }
        col.into_any_element()
    }
}
