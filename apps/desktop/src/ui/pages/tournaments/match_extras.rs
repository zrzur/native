//! (lane pagesx) `tournaments/MatchExtras.tsx`: two boxes of a match page.
//! `SchedulePanel`: league and group play, when the match is played (a
//! captain proposes a time inside the round's days, the other agrees; an
//! organiser or referee sets it). `VetoPanel`: the map veto before a match
//! (captains ban in turn, side A first, then pick a map per game; the last
//! map left is the decider). Rules from `tournamentRules.ts`.

use crate::ui::side::Side as _;
use chrono::{DateTime, Local, TimeZone, Utc};
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_i18n::t;

use super::super::super::home_kit::{self as kit, hrow, tok};
use super::super::super::settings::parts::{self as sp, Variant};
use super::data::{self, Fail, Kind, TournamentCall as Tc, n, s};
use super::detail::Detail;
use super::{labels, parts};
use crate::ui::modals::events::{DateFieldProps, DatePick, date_time_field};
use crate::ui::{arg, tf};

/// What the two boxes keep between draws (one match at a time).
#[derive(Default)]
pub struct Extras {
    match_id: Option<String>,
    pending: bool,
    veto_error: Option<Fail>,
    schedule_error: Option<Fail>,
    at: Option<DateTime<Local>>,
    at_pick: Option<DatePick>,
    /// the page's scroll (development: `tournament-scroll <px>`)
    pub(super) scroll: gpui::ScrollHandle,
    /// the gateway's match news taken so far (`apply_news`)
    news: Option<u64>,
}

/// `vetoRemaining`
fn veto_remaining(veto: &Value, m: &Value) -> Vec<String> {
    let used: Vec<&str> = data::list(m, "veto")
        .iter()
        .filter_map(|st| s(st, "map"))
        .collect();
    data::strs(veto, "maps")
        .into_iter()
        .filter(|map| !used.contains(&map.as_str()))
        .collect()
}

/// `seriesMaps`: the maps in play order (picks, then the decider).
fn series_maps(m: &Value) -> Vec<String> {
    data::list(m, "veto")
        .iter()
        .filter(|st| s(st, "action") != Some("Ban"))
        .filter_map(|st| s(st, "map").map(str::to_owned))
        .collect()
}

/// `vetoTurn`: whose turn and what they do; None once the veto is over.
fn veto_turn(veto: &Value, m: &Value) -> Option<(&'static str, &'static str)> {
    let steps = data::list(m, "veto").len() as i64;
    if series_maps(m).len() as i64 >= n(m, "best_of") || veto_remaining(veto, m).is_empty() {
        return None;
    }
    Some((
        if steps % 2 == 0 { "a" } else { "b" },
        if steps < n(veto, "bans") {
            "Ban"
        } else {
            "Pick"
        },
    ))
}

/// `schedulable`: league and group matches get a time agreed.
fn schedulable(tv: &Value, m: &Value) -> bool {
    n(tv, "round_days") > 0 && matches!(data::part_of(m).kind, Kind::League | Kind::Group)
}

/// `roundWindow`: the days a round is played in.
fn round_window(tv: &Value, round: i64, ready_at: Option<i64>) -> Option<(i64, i64)> {
    let days = n(tv, "round_days");
    if days <= 0 {
        return None;
    }
    let days = days * 24 * 60 * 60_000;
    let from = data::at(tv, "starts_at").unwrap_or(0) + days * (round.max(1) - 1);
    Some(match ready_at {
        None => (from, from + days),
        Some(opened) => (from.max(opened), (from + days).max(opened + days)),
    })
}

fn local(ms: i64) -> DateTime<Local> {
    Local
        .timestamp_millis_opt(ms)
        .single()
        .unwrap_or_else(Local::now)
}

impl Detail {
    /// (lane pagesx) The gateway's match changes for this tournament, applied
    /// here at once (the page also loads everything again every 20 s).
    pub(super) fn apply_news(&mut self) -> bool {
        let Some(seen) = self.extras.news else {
            // the page has just opened: what it loads is newer than the past news
            self.extras.news = Some(super::super::commentary_strip::match_news_since(u64::MAX).0);
            return false;
        };
        let (seq, news) = super::super::commentary_strip::match_news_since(seen);
        self.extras.news = Some(seq);
        let mut changed = false;
        if let Some(list) = self.matches.as_mut() {
            for m in news
                .into_iter()
                .filter(|m| data::s(m, "tournament") == Some(self.tid.as_str()))
            {
                data::upsert_match(list, m);
                changed = true;
            }
        }
        changed
    }

    /// (lane tourney) `live.ts`: a changed entry goes into the list at once;
    /// a changed tournament loads its page view again (the counts come with it).
    pub(super) fn apply_live(&mut self, cx: &mut Context<Self>) {
        let Some(seen) = self.live_seen else {
            self.live_seen = Some(super::super::commentary_strip::live_news_since(u64::MAX).0);
            return;
        };
        let (seq, news) = super::super::commentary_strip::live_news_since(seen);
        self.live_seen = Some(seq);
        let mut reload = false;
        for (kind, _, v) in news.into_iter().filter(|(_, t, _)| *t == self.tid) {
            match kind {
                "participant" => {
                    if let Some(list) = self.participants.as_mut() {
                        data::upsert(list, v);
                    }
                    // the places and the hero's counts come with the page view
                    reload = true;
                }
                _ => reload = true,
            }
        }
        if reload && !self.pending {
            self.load_tournament(cx);
        }
    }

    fn extras_for(&mut self, m: &Value) {
        let id = data::id(m).to_owned();
        if self.extras.match_id.as_deref() != Some(&id) {
            self.extras = Extras {
                match_id: Some(id),
                ..Default::default()
            };
        }
    }

    /// `useRun`: one request, its own error, the new match handed up.
    /// Development: agree to the open match's proposal (`agree`) or send a time.
    pub(super) fn dev_schedule(&mut self, what: &str, cx: &mut Context<Self>) {
        let Some(mid) = self.match_id.clone() else {
            return;
        };
        let iso = if what == "agree" {
            let m = self
                .matches
                .as_ref()
                .and_then(|l| l.iter().find(|m| data::id(m) == mid));
            let ms = m
                .and_then(|m| m.get("proposal"))
                .and_then(|p| data::at(p, "at"));
            let Some(ms) = ms else { return };
            Utc.timestamp_millis_opt(ms)
                .single()
                .map(|d| d.to_rfc3339())
                .unwrap_or_default()
        } else {
            what.to_owned()
        };
        self.run_extra(
            Tc::Schedule {
                t: self.tr(),
                m: mid,
                at: iso,
            },
            false,
            cx,
        );
    }

    fn run_extra(&mut self, call: Tc, veto: bool, cx: &mut Context<Self>) {
        if self.extras.pending {
            return;
        }
        self.extras.pending = true;
        self.extras.veto_error = None;
        self.extras.schedule_error = None;
        cx.notify();
        data::call(&self.state, cx, call, move |this: &mut Self, r, cx| {
            this.extras.pending = false;
            match r {
                Ok(v) if v.get("round").is_some() => {
                    let mut list = this.matches.take().unwrap_or_default();
                    data::upsert_match(&mut list, v);
                    this.matches = Some(list);
                }
                Ok(_) => this.load_matches(cx),
                Err(e) if veto => this.extras.veto_error = Some(e),
                Err(e) => this.extras.schedule_error = Some(e),
            }
            cx.notify();
        });
    }

    fn side_name(&self, m: &Value, slot: &str) -> String {
        self.name(s(m, slot))
    }

    /// `VetoPanel`
    pub(super) fn render_veto(
        &mut self,
        tv: &Value,
        m: &Value,
        my_side: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let veto = tv.get("veto").filter(|v| v.is_object())?.clone();
        if s(m, "a").is_none() || s(m, "b").is_none() {
            return None;
        }
        self.extras_for(m);
        let this = cx.entity().downgrade();
        let path = (self.tr(), data::id(m).to_owned());
        let turn = veto_turn(&veto, m);
        let reports = m.get("reports");
        let open = matches!(s(m, "status"), Some("Ready" | "Running"))
            && !reports
                .and_then(|r| r.get("a"))
                .is_some_and(Value::is_object)
            && !reports
                .and_then(|r| r.get("b"))
                .is_some_and(Value::is_object);
        let my_turn = open && turn.is_some_and(|(slot, _)| Some(slot) == my_side);
        let series = series_maps(m);
        let steps = data::list(m, "veto");
        let maps = data::strs(&veto, "maps");
        let status = match turn {
            None if !series.is_empty() => {
                t("The veto is over. Maps in play order below.").into_owned()
            }
            None => t("The veto is over.").into_owned(),
            Some(_) if !open => t("The veto starts when the match is ready.").into_owned(),
            Some((slot, action)) => {
                let name = self.side_name(m, slot);
                match (Some(slot) == my_side, action) {
                    (true, "Ban") => t("Your turn: ban a map.").into_owned(),
                    (true, _) => tf(
                        "Your turn: pick the map for game {0}.",
                        &[(series.len() as i64 + 1).into()],
                    ),
                    (false, "Ban") => zrzur_i18n::t_args(
                        "Waiting for {name} to ban a map.",
                        &[("name", arg(name))],
                    ),
                    (false, _) => zrzur_i18n::t_args(
                        "Waiting for {name} to pick a map.",
                        &[("name", arg(name))],
                    ),
                }
            }
        };
        let total = (maps.len() as i64).min(n(&veto, "bans") + n(m, "best_of"));
        let head = hrow()
            .items_center()
            .gap(px(10.))
            .child(parts::box_head(t("Map veto").into_owned()))
            .child(div().flex_1())
            .child(parts::chip(
                None,
                tok::fg_muted(),
                tok::fg_secondary(),
                tf(
                    "{0} of {1} steps",
                    &[
                        arg(labels::number(steps.len() as i64)),
                        arg(labels::number(total)),
                    ],
                ),
            ));
        // `repeat(auto-fill, minmax(132px, 1fr))`: wrapped tiles 132 px and up;
        // empty fillers keep the last row's tiles as wide as the others
        let mut grid = hrow().flex_wrap().gap(px(8.)).w_full();
        for (i, map) in maps.iter().enumerate() {
            let step = steps
                .iter()
                .find(|st| s(st, "map") == Some(map.as_str()))
                .copied();
            let state = step.and_then(|st| s(st, "action")).unwrap_or("open");
            let game = series
                .iter()
                .position(|x| x == map)
                .map(|p| p as i64 + 1)
                .unwrap_or(0);
            let small: Option<AnyElement> = match step {
                Some(st) if s(st, "action") == Some("Ban") => Some(
                    hrow()
                        .items_center()
                        .gap(px(4.))
                        .child(crate::ui::menus::icons::icon(
                            "prohibit",
                            12.,
                            tok::fg_secondary(),
                        ))
                        .child(match s(st, "slot") {
                            Some(slot) => tf("Banned by {0}", &[arg(self.side_name(m, slot))]),
                            None => labels::veto_action("Ban"),
                        })
                        .into_any_element(),
                ),
                Some(st) if s(st, "action") == Some("Decider") => Some(
                    div()
                        .child(crate::ui::dir_text::says_line(tf(
                            "Game {0} · decider",
                            &[game.into()],
                        )))
                        .into_any_element(),
                ),
                Some(st) => Some(
                    div()
                        .child(crate::ui::dir_text::says_line(tf(
                            "Game {0} · {1}",
                            &[
                                game.into(),
                                arg(self.side_name(m, s(st, "slot").unwrap_or("a"))),
                            ],
                        )))
                        .into_any_element(),
                ),
                None if my_turn => Some(
                    div()
                        .child(
                            if turn.is_some_and(|(_, a)| a == "Ban") {
                                t("Ban")
                            } else {
                                t("Pick")
                            }
                            .into_owned(),
                        )
                        .into_any_element(),
                ),
                None => None,
            };
            let can = my_turn && step.is_none() && !self.extras.pending;
            let chosen = matches!(state, "Pick" | "Decider");
            let (a, map_c, path_c) = (this.clone(), map.clone(), path.clone());
            grid = grid.child(
                v_flex()
                    .id(SharedString::from(format!("veto-map-{i}")))
                    .flex_1()
                    .flex_basis(px(132.))
                    .min_w(px(132.))
                    .items_on_start()
                    .gap(px(4.))
                    .min_h(px(56.))
                    .py(px(10.))
                    .px(px(12.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(if chosen {
                        tok::accent()
                    } else {
                        tok::card_border()
                    })
                    .when(chosen, |d| d.border_2())
                    .bg(tok::bg_input())
                    .when(state == "Ban", |d| d.opacity(0.55))
                    .when(can, |d| {
                        d.cursor_pointer()
                            .hover(|d| d.border_color(tok::border_strong()))
                            .on_click(move |_, _, cx| {
                                let (map, path) = (map_c.clone(), path_c.clone());
                                let _ = a.update(cx, |v, cx| {
                                    v.run_extra(
                                        Tc::Veto {
                                            t: path.0,
                                            m: path.1,
                                            map,
                                        },
                                        true,
                                        cx,
                                    )
                                });
                            })
                    })
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight(650.))
                            .text_color(tok::fg_primary())
                            .when(state == "Ban", |d| d.line_through())
                            .child(map.clone()),
                    )
                    .when_some(small, |d, e| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(tok::fg_secondary())
                                .child(e),
                        )
                    }),
            );
        }
        for _ in 0..maps.len() {
            grid = grid.child(div().flex_1().flex_basis(px(132.)).min_w(px(132.)).h_0());
        }
        let mut b = parts::boxed()
            .gap(px(16.))
            .child(head)
            .child(parts::note(status).when(my_turn, |d| {
                d.text_color(tok::fg_primary())
                    .font_weight(FontWeight::SEMIBOLD)
            }))
            .child(grid);
        if turn.is_none() && !series.is_empty() {
            let line = series
                .iter()
                .enumerate()
                .map(|(i, map)| format!("{}. {map}", i + 1))
                .collect::<Vec<_>>()
                .join(" · ");
            b = b.child(
                kit::start(hrow())
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(13.))
                    .text_color(tok::fg_secondary())
                    .child(kit::icon("game-controller", 14., tok::fg_secondary()))
                    .child(line),
            );
        }
        if open && turn.is_some() && veto_remaining(&veto, m).len() == 1 {
            b = b.child(parts::note(
                t("The last map left becomes the decider by itself.").into_owned(),
            ));
        }
        if let Some(e) = &self.extras.veto_error {
            b = b.child(parts::problem().child(parts::error_line(
                &self.state,
                e,
                Some(self.server.clone()),
            )));
        }
        Some(b.into_any_element())
    }

    /// `SchedulePanel`
    pub(super) fn render_schedule(
        &mut self,
        tv: &Value,
        m: &Value,
        my_side: Option<&str>,
        referee: bool,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !schedulable(tv, m) {
            return None;
        }
        self.extras_for(m);
        let p = crate::ui::colors(cx);
        let this = cx.entity().downgrade();
        let path = (self.tr(), data::id(m).to_owned());
        let now = self.now;
        let window = round_window(tv, n(m, "round"), data::at(m, "ready_at"));
        let scheduled = data::at(m, "scheduled_at");
        let proposal = m.get("proposal").filter(|v| v.is_object()).cloned();
        let theirs = proposal
            .as_ref()
            .is_some_and(|pr| my_side.is_some() && s(pr, "slot") != my_side);
        let can_set = data::status(tv) == "Running"
            && s(m, "status") != Some("Done")
            && !m.get("result").is_some_and(Value::is_object)
            && (referee || my_side.is_some());
        // the first time on offer: an hour from now on the quarter, inside the round
        if self.extras.at.is_none() {
            let soon = ((now + 60 * 60_000) as f64 / (15. * 60_000.)).ceil() as i64 * 15 * 60_000;
            let start = match window {
                Some((from, _)) if soon < from => from,
                _ => soon,
            };
            self.extras.at = Some(local(start));
            self.extras.at_pick = Some(DatePick::new(self.extras.at));
        }
        let at = self.extras.at.unwrap_or_else(Local::now);
        let at_ms = at.timestamp_millis();
        let problem = if at_ms < now {
            Some(t("Pick a time that hasn't passed yet.").into_owned())
        } else if window.is_some_and(|(from, until)| at_ms < from || at_ms >= until) {
            Some(t("Pick a time inside this round's days.").into_owned())
        } else {
            None
        };

        let head = hrow()
            .items_center()
            .gap(px(10.))
            .child(parts::box_head(t("Match time").into_owned()))
            .child(div().flex_1())
            .when(scheduled.is_some(), |d| {
                d.child(parts::chip(
                    Some("check"),
                    tok::success(),
                    tok::fg_primary(),
                    t("Agreed").into_owned(),
                ))
            });
        let mut b = parts::boxed().gap(px(16.)).child(head);
        if let Some((from, until)) = window {
            b = b.child(parts::note(tf(
                "Round {0} is played between {1} and {2}.",
                &[
                    n(m, "round").into(),
                    arg(labels::when(Some(from), false)),
                    arg(labels::when(Some(until), false)),
                ],
            )));
        }
        b = b.child(match scheduled {
            None => parts::note(t("No time agreed yet.").into_owned()).into_any_element(),
            Some(ms) => kit::start(hrow())
                .items_center()
                .flex_wrap()
                .gap(px(8.))
                .text_size(px(15.))
                .child(kit::icon("calendar", 16., tok::fg_secondary()))
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .child(labels::when(Some(ms), true)),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(tok::fg_muted())
                        .child(labels::zone()),
                )
                .into_any_element(),
        });
        if let Some(pr) = &proposal {
            let pr_at = data::at(pr, "at");
            let slot = s(pr, "slot").unwrap_or("a");
            let (a, path_c) = (this.clone(), path.clone());
            b =
                b.child(
                    hrow()
                        .items_center()
                        .flex_wrap()
                        .gap_x(px(12.))
                        .gap_y(px(8.))
                        .py(px(10.))
                        .px(px(12.))
                        .rounded(px(8.))
                        .bg(tok::bg_input())
                        .text_size(px(14.))
                        .child(div().flex_1().min_w(px(200.)).child(
                            crate::ui::dir_text::says_line(tf(
                                "{0} proposed {1}.",
                                &[arg(self.side_name(m, slot)), arg(labels::when(pr_at, true))],
                            )),
                        ))
                        .when(theirs && can_set, |d| {
                            d.child(
                                sp::button(
                                    &p,
                                    "schedule-accept",
                                    t("Agree to this time").into_owned(),
                                    Variant::Filled,
                                )
                                .when(self.extras.pending, |d| d.opacity(0.5))
                                .on_click(move |_, _, cx| {
                                    let Some(ms) = pr_at else { return };
                                    let iso = Utc
                                        .timestamp_millis_opt(ms)
                                        .single()
                                        .map(|d| d.to_rfc3339())
                                        .unwrap_or_default();
                                    let path = path_c.clone();
                                    let _ = a.update(cx, |v, cx| {
                                        v.run_extra(
                                            Tc::Schedule {
                                                t: path.0,
                                                m: path.1,
                                                at: iso,
                                            },
                                            false,
                                            cx,
                                        )
                                    });
                                }),
                            )
                        })
                        .when(!theirs && Some(slot) == my_side, |d| {
                            d.child(parts::note(
                                t("Waiting for the other captain to agree.").into_owned(),
                            ))
                        }),
                );
        }
        if can_set {
            let label = if referee {
                t("Set the time")
            } else if proposal.is_some() {
                t("Or propose another time")
            } else {
                t("Propose a time")
            }
            .into_owned();
            let min = local(now.max(window.map_or(0, |w| w.0)));
            let field = date_time_field(
                &p,
                DateFieldProps {
                    id: "schedule-at",
                    label,
                    value: Some(at),
                    min: Some(min),
                    disabled: false,
                    helper: None,
                    error: None,
                    pick: self
                        .extras
                        .at_pick
                        .unwrap_or_else(|| DatePick::new(Some(at))),
                },
                this.clone(),
                |d: &mut Self| d.extras.at_pick.get_or_insert_with(|| DatePick::new(None)),
                |d: &mut Self, v, _, cx| {
                    d.extras.at = Some(v);
                    cx.notify();
                },
            );
            let blocked = self.extras.pending || problem.is_some();
            let (a, path_c) = (this.clone(), path.clone());
            let send = sp::button(
                &p,
                "schedule-send",
                if referee {
                    t("Set the time")
                } else {
                    t("Propose")
                }
                .into_owned(),
                if referee || proposal.is_none() {
                    Variant::Filled
                } else {
                    Variant::Tonal
                },
            )
            // `size="xl"`
            .h(px(44.))
            .px(px(22.))
            .flex_none()
            .when(blocked, |d| d.opacity(0.5))
            .on_click(move |_, _, cx| {
                if blocked {
                    return;
                }
                let iso = at.with_timezone(&Utc).to_rfc3339();
                let path = path_c.clone();
                let _ = a.update(cx, |v, cx| {
                    v.run_extra(
                        Tc::Schedule {
                            t: path.0,
                            m: path.1,
                            at: iso,
                        },
                        false,
                        cx,
                    )
                });
            });
            b = b.child(
                hrow()
                    .items_end()
                    .flex_wrap()
                    .gap_x(px(12.))
                    .gap_y(px(8.))
                    .child(div().flex_1().flex_basis(px(240.)).min_w_0().child(field))
                    .child(send),
            );
            if let Some(pb) = problem {
                b = b.child(parts::problem().child(pb));
            }
            b = b.child(parts::note(
                if referee {
                    t("As an organiser or referee you set the time for both sides.")
                } else {
                    t("The time is agreed when the other captain proposes the same one. Both sides are reminded 10 minutes before.")
                }
                .into_owned(),
            ));
        }
        if let Some(e) = &self.extras.schedule_error {
            b = b.child(parts::problem().child(parts::error_line(
                &self.state,
                e,
                Some(self.server.clone()),
            )));
        }
        Some(b.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn veto_turns() {
        let veto = json!({ "maps": ["A", "B", "C"], "bans": 1 });
        let m = json!({ "best_of": 1, "veto": [] });
        assert_eq!(veto_turn(&veto, &m), Some(("a", "Ban")));
        let m = json!({ "best_of": 1, "veto": [{ "map": "A", "action": "Ban", "slot": "a" }] });
        assert_eq!(veto_turn(&veto, &m), Some(("b", "Pick")));
        let m = json!({ "best_of": 1, "veto": [{ "map": "A", "action": "Ban" }, { "map": "B", "action": "Pick" }] });
        assert_eq!(veto_turn(&veto, &m), None);
        assert_eq!(series_maps(&m), vec!["B".to_owned()]);
    }
}
