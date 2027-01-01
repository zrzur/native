//! (lane pages) `tournaments/Bracket.tsx`, `RoadToFinal.tsx` and
//! `MatchList.tsx`: the tree of a knockout (cards placed by
//! [`data::layout_tree`], lines between them, mirrored in right-to-left),
//! the league and group tables, the road to the final, the live strip and
//! the match list with its filters.

use std::rc::Rc;

#[allow(unused_imports)]
use gpui::StyledImage as _;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_i18n::{t, t_ctx};

use super::super::super::home_kit::{hrow, tok};
use super::data::{self, CARD, CARD_H, Kind, n, s};
use super::detail::{Detail, MatchFilter};
use super::{labels, parts};

type Open = Rc<dyn Fn(&str, &mut gpui::App)>;

/// What a match card shows of one side.
struct Side {
    name: String,
    seed: Option<i64>,
    score: Option<i64>,
    won: bool,
    lost: bool,
    mine: bool,
    empty: bool,
}

impl Detail {
    fn side(&self, m: &Value, key: &str, mine: Option<&str>) -> Side {
        let id = s(m, key);
        // a bye is no match: no score, the one side goes on
        let bye = m.get("result").and_then(|r| s(r, "decided")) == Some("Bye");
        let r = m.get("result").filter(|r| r.is_object() && !bye);
        let score = r
            .and_then(|r| r.get(if key == "a" { "score_a" } else { "score_b" }))
            .and_then(Value::as_i64);
        let winner = r.and_then(|r| s(r, "winner"));
        Side {
            name: match id {
                Some(_) => self.name(id),
                None if s(m, "status") == Some("Done") => {
                    t_ctx("tournament match", "Bye").into_owned()
                }
                None => t("To be decided").into_owned(),
            },
            seed: id.and_then(|i| self.seed(i)),
            score,
            won: r.is_some() && id.is_some() && winner == id,
            lost: r.is_some() && id.is_some() && winner != id,
            mine: id.is_some() && id == mine,
            empty: id.is_none(),
        }
    }

    /// `MatchBox`: both sides in rows, the score in its own cell at the
    /// end, the winner bold with the score cell in the accent, the state's
    /// flag on the top edge. `width` None: in the flow (the list of rounds),
    /// each side a 44 px row.
    pub(super) fn match_card(
        &self,
        m: &Value,
        open: Open,
        width: Option<f32>,
        cx: &gpui::App,
    ) -> AnyElement {
        let mine = self.entry(cx).map(|e| data::id(&e).to_owned());
        let a = self.side(m, "a", mine.as_deref());
        let b = self.side(m, "b", mine.as_deref());
        let status = s(m, "status").unwrap_or_default().to_owned();
        let bye = m.get("result").and_then(|r| s(r, "decided")) == Some("Bye");
        let id = data::id(m).to_owned();
        let rtl = crate::ui::is_rtl();
        let flow = width.is_none();
        let r = 12.;
        let line = move |x: Side, first: bool| {
            let mut cell = div()
                .flex_none()
                .min_w(px(34.))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .border_color(tok::border_subtle())
                .when(rtl, |d| d.border_r_1())
                .when(!rtl, |d| d.border_l_1())
                .text_color(if x.won {
                    tok::accent_text()
                } else {
                    tok::fg_secondary()
                })
                .font_weight(if x.won {
                    FontWeight::EXTRA_BOLD
                } else {
                    FontWeight::SEMIBOLD
                })
                .bg(if x.won {
                    tok::accent().opacity(0.12)
                } else {
                    tok::fg_primary().opacity(0.04)
                });
            // the card is not clipped (the flag sits on its edge): the end cells round their own corners
            cell = match (first, rtl) {
                (true, false) => cell.rounded_tr(px(r - 1.)),
                (true, true) => cell.rounded_tl(px(r - 1.)),
                (false, false) => cell.rounded_br(px(r - 1.)),
                (false, true) => cell.rounded_bl(px(r - 1.)),
            };
            hrow()
                .relative()
                // a fixed height, so the score cell can fill it (h_full needs a definite parent)
                .when(flow, |d| d.flex_none().h(px(44.)))
                .when(!flow, |d| d.flex_1().min_h_0())
                .items_center()
                .text_size(px(13.))
                .text_color(if x.won {
                    tok::fg_primary()
                } else if x.lost || x.empty {
                    tok::fg_muted()
                } else {
                    tok::fg_secondary()
                })
                .when(x.won, |d| d.font_weight(FontWeight::SEMIBOLD))
                .when(x.empty, |d| d.italic())
                .when(!first, |d| {
                    d.border_t_1().border_color(tok::border_subtle())
                })
                .when(x.mine, |d| {
                    // `inset 3px 0 0 var(--z-accent)` on the start edge
                    // inside the card's rounded corner, as the web's inset
                    // shadow: the row's start border on an overlay with the
                    // card's corner (a 3 px strip's own radius is clamped to
                    // 1.5 px by GPUI, so it stood square in the curve)
                    d.child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left_0()
                            .right_0()
                            .border_color(tok::accent())
                            .when(rtl, |d| d.border_r(px(3.)))
                            .when(!rtl, |d| d.border_l(px(3.)))
                            .map(|d| match (first, rtl) {
                                (true, false) => d.rounded_tl(px(r - 1.)),
                                (true, true) => d.rounded_tr(px(r - 1.)),
                                (false, false) => d.rounded_bl(px(r - 1.)),
                                (false, true) => d.rounded_br(px(r - 1.)),
                            }),
                    )
                })
                .when_some(x.seed, |d, seed| {
                    d.child(
                        div()
                            .flex_none()
                            .min_w(px(14.))
                            .when(rtl, |d| d.mr(px(10.)))
                            .when(!rtl, |d| d.ml(px(10.)))
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_center()
                            .text_color(tok::fg_muted())
                            .child(seed.to_string()),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .px(px(10.))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(crate::ui::dir_text::auto_one(x.name)),
                )
                .when_some(x.score, |d, v| d.child(cell.child(v.to_string())))
        };
        let clickable = s(m, "a").is_some() || s(m, "b").is_some();
        let border = match status.as_str() {
            "Ready" => tok::accent(),
            "Running" => parts::live_red().opacity(0.85),
            _ => tok::card_border(),
        };
        let flag = match status.as_str() {
            "Running" => Some(
                parts::live_badge(t_ctx("tournament status", "Live").into_owned(), true)
                    .into_any_element(),
            ),
            "Disputed" => Some(
                hrow()
                    .min_h(px(18.))
                    .pl(px(5.))
                    .pr(px(7.))
                    .gap(px(4.))
                    .items_center()
                    .rounded(px(4.))
                    .bg(tok::warning().opacity(0.2))
                    .text_size(px(11.))
                    .text_color(tok::fg_primary())
                    .child(super::super::super::home_kit::icon(
                        "warning",
                        12.,
                        tok::warning(),
                    ))
                    .child(labels::match_status("Disputed"))
                    .into_any_element(),
            ),
            _ => None,
        };
        v_flex()
            .id(SharedString::from(format!("match-card-{id}")))
            .relative()
            .when_some(width, |d, w| d.w(px(w)).h(px(CARD_H)))
            .when(flow, |d| d.w_full())
            .justify_center()
            .rounded(px(r))
            .border_1()
            .when(bye, |d| d.border_dashed().border_color(tok::card_border()))
            .when(!bye, |d| {
                d.bg(tok::box_bg()).border_color(border).shadow_sm()
            })
            .when(clickable, |d| {
                d.cursor_pointer()
                    .hover(|d| {
                        d.bg(tok::card_bg_hover())
                            .border_color(tok::border_strong())
                    })
                    .on_click(move |_, _, cx| open(&id, cx))
            })
            .child(line(a, true))
            .child(line(b, false))
            .when_some(flag, |d, f| {
                d.child(
                    div()
                        .absolute()
                        .top(px(-9.))
                        .when(rtl, |d| d.left(px(10.)))
                        .when(!rtl, |d| d.right(px(10.)))
                        .child(f),
                )
            })
            .into_any_element()
    }

    /// `Tree`: one knockout part, columns of match cards joined by elbows
    /// (`M x1 y1 H mid V y2 H x2`, 1.5 px, the way a winner went on
    /// brighter). Narrower than the tree and under 640 px: the list of
    /// rounds instead (`stacks`). `heads` None: no round titles (the road).
    fn tree(
        &self,
        rounds: &[Vec<Value>],
        heads: Option<(&Value, Kind)>,
        cx: &gpui::App,
    ) -> AnyElement {
        let tree = data::layout_tree(rounds);
        let rtl = crate::ui::is_rtl();
        let x_of = |x: f32, w: f32| if rtl { tree.width - x - w } else { x };
        let open = self.opener();
        let columns = rounds.len();
        let head_of = |c: usize, kind: Kind| -> String {
            match kind {
                Kind::GrandFinal => labels::part(data::Part { kind, index: 0 }),
                Kind::Losers => labels::round(data::RoundName::Round(c as i64 + 1)),
                _ => labels::round(data::round_name(c, columns)),
            }
        };
        // a final played longer than the rest says so under its title
        let longer = |c: usize, tv: &Value, kind: Kind| -> Option<i64> {
            let bo = tv.get("best_of")?;
            let fin = bo.get("final").and_then(Value::as_i64)?;
            let last = c + 1 == columns
                && (kind == Kind::GrandFinal
                    || (kind == Kind::Winners && s(tv, "format") == Some("SingleElimination")));
            (last && fin > 0 && Some(fin) != bo.get("default").and_then(Value::as_i64))
                .then_some(fin)
        };
        let title = |c: usize, tv: &Value, kind: Kind| {
            hrow()
                .gap(px(6.))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_muted())
                .child(head_of(c, kind))
                // `small::before { content: "· " }`: the dot stays on the reading start of the note
                .when_some(longer(c, tv, kind), |d, n| {
                    d.child(
                        hrow()
                            .gap(px(4.))
                            .font_weight(FontWeight::MEDIUM)
                            .child("\u{b7}")
                            .child(crate::ui::tf("Best of {0}", &[n.into()])),
                    )
                })
        };
        let room = self.bracket_w.get();
        if let Some((tv, kind)) = heads
            && room > 0.
            && room < 640.
            && tree.width > room
        {
            // `Rounds`: the list of rounds, each card full width
            let mut list = v_flex().w_full().gap(px(16.));
            for (c, round) in rounds.iter().enumerate() {
                let mut r = v_flex().gap(px(8.)).child(title(c, tv, kind));
                for m in round {
                    r = r.child(self.match_card(m, open.clone(), None, cx));
                }
                list = list.child(r);
            }
            return list.into_any_element();
        }
        let top = if heads.is_some() { 28. } else { 0. };
        let mut canvas = div().relative().w(px(tree.width)).h(px(tree.height + top));
        if let Some((tv, kind)) = heads {
            for c in 0..columns {
                let x = c as f32 * (CARD + data::GAP_X);
                canvas = canvas.child(
                    div()
                        .absolute()
                        .left(px(x_of(x, CARD)))
                        .top(px(0.))
                        .w(px(CARD))
                        .child(title(c, tv, kind)),
                );
            }
        }
        let done: std::collections::HashSet<&str> = rounds
            .iter()
            .flatten()
            .filter(|m| s(m, "status") == Some("Done"))
            .map(data::id)
            .collect();
        const W: f32 = 1.5;
        for e in &tree.edges {
            let line = if done.contains(e.from.as_str()) {
                tok::fg_secondary()
            } else {
                tok::border_strong()
            };
            let mid = ((e.x1 + e.x2) / 2.).round();
            let (y1, y2) = (e.y1 + top - W / 2., e.y2 + top - W / 2.);
            canvas = canvas
                .child(
                    div()
                        .absolute()
                        .left(px(x_of(e.x1, mid - e.x1)))
                        .top(px(y1))
                        .w(px(mid - e.x1))
                        .h(px(W))
                        .bg(line),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(x_of(mid - W / 2., W)))
                        .top(px(y1.min(y2)))
                        .w(px(W))
                        .h(px((y2 - y1).abs() + W))
                        .bg(line),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(x_of(mid, e.x2 - mid)))
                        .top(px(y2))
                        .w(px(e.x2 - mid))
                        .h(px(W))
                        .bg(line),
                );
        }
        for node in &tree.nodes {
            canvas = canvas.child(
                div()
                    .absolute()
                    .left(px(x_of(node.x, CARD)))
                    .top(px(node.y + top))
                    .child(self.match_card(&node.m, open.clone(), Some(CARD), cx)),
            );
        }
        div()
            .id(SharedString::from(format!(
                "tree-{}",
                rounds
                    .first()
                    .and_then(|r| r.first())
                    .map(data::id)
                    .unwrap_or("x")
            )))
            .w_full()
            .overflow_x_scroll()
            // room for the flags on the top edge of the first cards
            .pt(px(10.))
            .pb(px(8.))
            .child(canvas)
            .into_any_element()
    }

    /// `Bracket`
    pub(super) fn render_bracket(&mut self, tv: &Value, cx: &mut Context<Self>) -> AnyElement {
        let format = s(tv, "format").unwrap_or_default().to_owned();
        let matches = self.match_list().to_vec();
        if matches.is_empty() {
            let cancelled = data::status(tv) == "Cancelled";
            let groups = matches!(format.as_str(), "RoundRobin" | "GroupsKnockout");
            return parts::empty_state(
                "trophy",
                if cancelled {
                    t("Cancelled before the bracket was drawn.")
                } else if groups {
                    t("No table yet")
                } else {
                    t("No bracket yet")
                }
                .into_owned(),
                (!cancelled).then(|| {
                    if groups {
                        t("The groups are drawn when the tournament starts.")
                    } else {
                        t("The bracket is drawn when the tournament starts.")
                    }
                    .into_owned()
                }),
                None,
            )
            .into_any_element();
        }
        let mut col = v_flex().w_full().gap(px(24.));
        for section in data::sections(&matches) {
            let all: Vec<Value> = section.rounds.iter().flatten().cloned().collect();
            let done = all
                .iter()
                .filter(|m| s(m, "status") == Some("Done"))
                .count() as i64;
            let table = matches!(section.part.kind, Kind::League | Kind::Group);
            // a single knockout's one part needs no title; a table says how far it is
            let titled = !(format == "SingleElimination" && section.part.kind == Kind::Winners);
            let head = hrow()
                .items_center()
                .gap(px(12.))
                .child(
                    div()
                        .text_size(px(16.))
                        .font_weight(FontWeight::BOLD)
                        .child(labels::part(section.part)),
                )
                .when(table, |d| {
                    d.child(parts::note(crate::ui::tf(
                        "{0} of {1, plural, one {# match played} other {# matches played}}",
                        &[done.into(), (all.len() as i64).into()],
                    )))
                });
            let body = match section.part.kind {
                Kind::League | Kind::Group => {
                    self.table(tv, &all, section.part.kind == Kind::Group, cx)
                }
                _ => self.tree(&section.rounds, Some((tv, section.part.kind)), cx),
            };
            col = col.child(
                v_flex()
                    .gap(px(12.))
                    .when(titled, |d| d.child(head))
                    .child(body),
            );
        }
        // the part's own width decides between the tree and the list of rounds
        let cell = self.bracket_w.clone();
        col.relative()
            .child(
                gpui::canvas(
                    move |b, window, cx| {
                        let w = f32::from(b.size.width);
                        let old = cell.replace(w);
                        if (old - w).abs() > 0.5 && (old < 640. || w < 640.) {
                            crate::ui::kit::remeasure::redraw(window, cx);
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .into_any_element()
    }

    /// `Table`: the standings of a league or a group.
    fn table(&self, tv: &Value, matches: &[Value], group: bool, cx: &gpui::App) -> AnyElement {
        let rows = data::standings(matches, |p| self.name(Some(p)));
        if rows.is_empty() {
            return parts::empty_state("squares-four", t("No table yet").into_owned(), None, None)
                .into_any_element();
        }
        let advance = tv.get("groups").map(|g| n(g, "advance")).filter(|a| *a > 0);
        let mine = self.entry(cx).map(|e| data::id(&e).to_owned());
        let cell = |w: f32, text: String| div().w(px(w)).flex_none().text_size(px(13.)).child(text);
        let head = hrow()
            .gap(px(8.))
            .px(px(12.))
            .py(px(8.))
            .text_color(tok::fg_muted())
            .text_size(px(12.))
            .child(div().w(px(24.)).child("#"))
            .child(div().flex_1().child(t("Participant").into_owned()))
            .child(cell(28., t_ctx("standings: played", "P").into_owned()))
            .child(cell(28., t_ctx("standings: won", "W").into_owned()))
            .child(cell(28., t_ctx("standings: lost", "L").into_owned()))
            .child(cell(
                44.,
                t_ctx("standings: difference", "+/\u{2212}").into_owned(),
            ))
            .child(cell(
                84.,
                t_ctx("standings: recent results", "Form").into_owned(),
            ));
        let mut table = v_flex()
            .w_full()
            .rounded(px(12.))
            .border_1()
            .border_color(tok::card_border())
            .bg(tok::box_bg())
            .child(head);
        for r in rows {
            let through = group && advance.is_some_and(|a| (r.rank as i64) <= a);
            let me = mine.as_deref() == Some(r.participant.as_str());
            let mut form = hrow().w(px(84.)).flex_none().gap(px(3.)).items_center();
            for w in r.form.iter().rev().take(5).rev() {
                // `Form`: an 8 px dot per result, won in the success colour, lost in the error colour
                form = form.child(div().size(px(8.)).rounded(px(999.)).bg(if *w {
                    tok::success()
                } else {
                    tok::danger()
                }));
            }
            table = table.child(
                hrow()
                    .gap(px(8.))
                    .px(px(12.))
                    .py(px(8.))
                    .items_center()
                    .border_t_1()
                    .border_color(tok::border_subtle())
                    .when(me, |d| d.bg(tok::accent().opacity(0.1)))
                    .child(
                        div()
                            .w(px(24.))
                            .text_color(if through {
                                tok::success()
                            } else {
                                tok::fg_muted()
                            })
                            .child(r.rank.to_string()),
                    )
                    .child(
                        hrow()
                            .flex_1()
                            .min_w_0()
                            .gap(px(6.))
                            .items_center()
                            .child(
                                div()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(self.name(Some(&r.participant))),
                            )
                            .when(through, |d| {
                                d.child(parts::chip(
                                    None,
                                    tok::success(),
                                    tok::success(),
                                    t("Goes on to the knockout").into_owned(),
                                ))
                            }),
                    )
                    .child(cell(28., r.played.to_string()))
                    .child(cell(28., r.won.to_string()))
                    .child(cell(28., r.lost.to_string()))
                    .child(cell(44., data::signed(r.diff)))
                    .child(form),
            );
        }
        v_flex()
            .gap(px(8.))
            .child(table)
            .when_some(advance.filter(|_| group), |d, a| {
                d.child(parts::note(crate::ui::tf(
                    "The top {0} of each group go on to the knockout.",
                    &[a.into()],
                )))
            })
            .into_any_element()
    }

    /// `RoadToFinal`: the knockout drawn from both sides towards the middle,
    /// where the final stands under the medallion (the game's art in an
    /// accent ring, or once it is played the champion's picture in a gold
    /// one) with "Who lifts it?" or the champion's name. Each half's rounds
    /// are columns of pairs joined towards the middle; in Arabic the whole
    /// road mirrors, as the web's. GPUI has no CSS zoom: past its least width
    /// the board scrolls. The web's trophy badge on the medallion (a cup in
    /// a gold disc) is left out: no icon tiles (Maher, 2026-12-15).
    pub(super) fn render_road(&mut self, tv: &Value, cx: &mut Context<Self>) -> AnyElement {
        let Some(road) = data::road_of(self.match_list()) else {
            return parts::empty_state(
                "trophy",
                t("No bracket yet").into_owned(),
                Some(t("The bracket is drawn when the tournament starts.").into_owned()),
                None,
            )
            .into_any_element();
        };
        const CARD_MIN: f32 = 156.;
        const MIDDLE_MIN: f32 = 190.;
        const GAP: f32 = 18.;
        const MEDAL: f32 = 92.;
        let rtl = crate::ui::is_rtl();
        let open = self.opener();
        let rounds = road.left.len();
        let columns = rounds + 1;
        let mine = self.entry(cx).map(|e| data::id(&e).to_owned());
        let team_size = n(tv, "team_size").max(1);
        let palette = crate::ui::colors(cx);
        let entries: Vec<Value> = self.parts_list().to_vec();
        let st = self.state.read(cx);
        let picture = |id: Option<&str>, size: f32| -> AnyElement {
            let entry = id.and_then(|i| entries.iter().find(|e| data::id(e) == i));
            crate::ui::pages::tournament_bits::entry_picture(st, entry, team_size, size, &palette)
        };
        let line_c = crate::ui::frame::mix(tok::accent(), tok::border_strong(), 0.55);
        let duel = |m: &Value, fin: bool| -> AnyElement {
            let bye = m.get("result").and_then(|r| s(r, "decided")) == Some("Bye");
            let result = m.get("result").filter(|r| r.is_object() && !bye);
            let status = s(m, "status").unwrap_or_default();
            let id = data::id(m).to_owned();
            let open = open.clone();
            let mut card = v_flex()
                .id(SharedString::from(format!("road-{id}")))
                .relative()
                .w_full()
                .min_w_0()
                .rounded(px(10.))
                .overflow_hidden()
                .bg(tok::box_bg())
                .border_1()
                .border_color(if fin {
                    parts::gold().opacity(0.6)
                } else if status == "Running" {
                    tok::danger().opacity(0.7)
                } else {
                    tok::card_border()
                })
                .shadow_md()
                .cursor_pointer()
                .hover(|d| d.border_color(tok::accent().opacity(0.6)))
                .on_click(move |_, _, cx| open(&id, cx));
            for (k, slot) in ["a", "b"].into_iter().enumerate() {
                let sid = s(m, slot);
                let name = match sid {
                    Some(_) => self.name(sid),
                    None if status == "Done" => t_ctx("tournament match", "Bye").into_owned(),
                    None => t("To be decided").into_owned(),
                };
                let score = result
                    .and_then(|r| r.get(if slot == "a" { "score_a" } else { "score_b" }))
                    .and_then(Value::as_i64);
                let winner = result.and_then(|r| s(r, "winner"));
                let won = if bye {
                    sid.is_some()
                } else {
                    result.is_some() && sid.is_some() && winner == sid
                };
                let lost = result.is_some() && sid.is_some() && winner != sid && !bye;
                let me = sid.is_some() && sid == mine.as_deref();
                let pic = match sid {
                    Some(i) => picture(Some(i), if fin { 26. } else { 22. }),
                    None => {
                        let z = if fin { 26. } else { 22. };
                        div()
                            .size(px(z))
                            .flex_none()
                            .rounded_full()
                            .border_1()
                            .border_dashed()
                            .border_color(tok::border_strong())
                            .into_any_element()
                    }
                };
                card = card.child(
                    hrow()
                        .relative()
                        .items_stretch()
                        .min_h(px(if fin { 40. } else { 32. }))
                        .text_size(px(if fin { 14. } else { 13. }))
                        .font_weight(if won {
                            FontWeight::EXTRA_BOLD
                        } else {
                            FontWeight::SEMIBOLD
                        })
                        .text_color(if lost || sid.is_none() {
                            tok::fg_muted()
                        } else {
                            tok::fg_primary()
                        })
                        .when(k == 1, |d| {
                            d.border_t_1().border_color(tok::border_subtle())
                        })
                        // the winner's fill and start bar take the card's
                        // corners (GPUI clips to a rectangle, not the curve)
                        .when(won, |d| {
                            let edge = div()
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .left_0()
                                .right_0()
                                .border_color(tok::accent())
                                .when(rtl, |d| d.border_r(px(3.)))
                                .when(!rtl, |d| d.border_l(px(3.)));
                            let d = d.bg(tok::accent().opacity(0.18));
                            if k == 0 {
                                d.rounded_t(px(9.)).child(edge.rounded_t(px(9.)))
                            } else {
                                d.rounded_b(px(9.)).child(edge.rounded_b(px(9.)))
                            }
                        })
                        .child(
                            hrow()
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .gap(px(8.))
                                .when(rtl, |d| d.pr(px(6.)))
                                .when(!rtl, |d| d.pl(px(6.)))
                                .child(pic)
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .when(me, |d| {
                                            d.underline()
                                                .text_decoration_2()
                                                .text_decoration_color(parts::gold())
                                        })
                                        .child(crate::ui::dir_text::auto_one(name)),
                                ),
                        )
                        .child(
                            div()
                                .flex_none()
                                .w(px(28.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(14.))
                                .font_weight(FontWeight::EXTRA_BOLD)
                                .bg(if won {
                                    tok::accent()
                                } else {
                                    tok::fg_primary().opacity(0.06)
                                })
                                // the score cell sits in the card's end corner
                                .map(|d| match (k == 0, rtl) {
                                    (true, false) => d.rounded_tr(px(9.)),
                                    (true, true) => d.rounded_tl(px(9.)),
                                    (false, false) => d.rounded_br(px(9.)),
                                    (false, true) => d.rounded_bl(px(9.)),
                                })
                                .when(won, |d| d.text_color(gpui::white()))
                                .child(
                                    score
                                        .map(|v| v.to_string())
                                        .unwrap_or_else(|| "\u{2013}".into()),
                                ),
                        ),
                );
            }
            if status == "Running" {
                card = card.child(
                    div()
                        .absolute()
                        .top(px(4.))
                        .when(rtl, |d| d.left(px(36.)))
                        .when(!rtl, |d| d.right(px(36.)))
                        .child(parts::live_badge(
                            t_ctx("tournament status", "Live").into_owned(),
                            true,
                        )),
                );
            }
            card.into_any_element()
        };
        let head = |c: usize| {
            div()
                .mb(px(10.))
                .text_center()
                .text_size(px(12.))
                .line_height(px(16.))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(tok::fg_muted())
                .child(labels::round(data::round_name(c, columns)).to_uppercase())
        };
        // which physical edge of a half's column faces the middle
        let half = |rounds_of: &[Vec<Value>], left: bool| -> Vec<AnyElement> {
            let toward_right = left != rtl;
            let mut cols: Vec<AnyElement> = rounds_of
                .iter()
                .enumerate()
                .map(|(c, round)| {
                    let pairs: Vec<Vec<Value>> = if round.len() > 1 {
                        round.chunks(2).map(|p| p.to_vec()).collect()
                    } else {
                        vec![round.clone()]
                    };
                    let mut list = v_flex().flex_1();
                    for pair in pairs {
                        let single = pair.len() == 1;
                        let mut pr = v_flex().relative().flex_1();
                        for m in &pair {
                            let mut slot = hrow()
                                .relative()
                                .flex_1()
                                .items_center()
                                .py(px(6.))
                                .child(duel(m, false));
                            if !single {
                                // from the card to the upright
                                slot = slot.child(
                                    div()
                                        .absolute()
                                        .top(gpui::relative(0.5))
                                        .h(px(2.))
                                        .w(px(GAP / 2.))
                                        .bg(line_c)
                                        .when(toward_right, |d| d.right(px(-GAP / 2.)))
                                        .when(!toward_right, |d| d.left(px(-GAP / 2.))),
                                );
                            }
                            pr = pr.child(slot);
                        }
                        if !single {
                            // the upright joining the two
                            pr = pr.child(
                                div()
                                    .absolute()
                                    .top(gpui::relative(0.25))
                                    .bottom(gpui::relative(0.25))
                                    .w(px(2.))
                                    .rounded(px(2.))
                                    .bg(line_c)
                                    .when(toward_right, |d| d.right(px(-GAP / 2. - 1.)))
                                    .when(!toward_right, |d| d.left(px(-GAP / 2. - 1.))),
                            );
                        }
                        // on towards the next round (a lone match runs straight to the middle)
                        let w = if single { GAP } else { GAP / 2. };
                        pr = pr.child(
                            div()
                                .absolute()
                                .top(gpui::relative(0.5))
                                .h(px(2.))
                                .w(px(w))
                                .bg(line_c)
                                .when(toward_right, |d| d.right(px(-GAP)))
                                .when(!toward_right, |d| d.left(px(-GAP))),
                        );
                        list = list.child(pr);
                    }
                    v_flex()
                        .flex_1()
                        .flex_basis(px(0.))
                        .min_w(px(CARD_MIN))
                        .child(head(c))
                        .child(list)
                        .into_any_element()
                })
                .collect();
            // the right side reads from the outside in too: its first round last
            if !left {
                cols.reverse();
            }
            cols
        };
        let champion = if s(&road.final_match, "status") == Some("Done") {
            road.final_match
                .get("result")
                .and_then(|r| s(r, "winner"))
                .map(str::to_owned)
        } else {
            s(tv, "champion").map(str::to_owned)
        };
        let ring = if champion.is_some() {
            parts::gold()
        } else {
            tok::accent()
        };
        let art = match champion.as_deref() {
            Some(id) => picture(Some(id), MEDAL - 12.),
            None => parts::game_art(st, tv, MEDAL - 12., (MEDAL - 12.) / 2.),
        };
        let medallion = div()
            .flex_none()
            .size(px(MEDAL + 12.))
            .rounded_full()
            .bg(ring.opacity(0.14))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .size(px(MEDAL))
                    .rounded_full()
                    .bg(ring)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .size(px(MEDAL - 6.))
                            .rounded_full()
                            .bg(tok::box_bg())
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(art),
                    ),
            );
        let crowned = match champion.as_deref() {
            Some(id) => v_flex()
                .items_center()
                .gap(px(2.))
                .max_w_full()
                .child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(parts::gold())
                        .child(t("Champion").to_uppercase()),
                )
                .child(
                    div()
                        .max_w_full()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(px(22.))
                        .line_height(px(28.))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .child(crate::ui::dir_text::auto_one(self.name(Some(id)))),
                ),
            None => v_flex()
                .items_center()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(parts::gold())
                        .child(labels::round(data::RoundName::Final).to_uppercase()),
                )
                .child(
                    div()
                        .text_size(px(16.))
                        .line_height(px(22.))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(tok::fg_secondary())
                        .child(t("Who lifts it?").into_owned()),
                ),
        };
        let middle = v_flex()
            .flex_1()
            .flex_basis(px(0.))
            .min_w(px(MIDDLE_MIN))
            .items_center()
            .justify_center()
            .gap(px(10.))
            .py(px(8.))
            .child(medallion)
            .child(crowned)
            .child(
                div()
                    .w_full()
                    .max_w(px(260.))
                    .child(duel(&road.final_match, true)),
            );
        let board = hrow()
            .items_stretch()
            .gap_x(px(GAP))
            .min_w(px(rounds as f32 * 2. * (CARD_MIN + GAP) + MIDDLE_MIN))
            .children(half(&road.left, true))
            .child(middle)
            .children(half(&road.right, false));
        div()
            .w_full()
            .flex_none()
            .rounded(px(16.))
            .border_1()
            .border_color(tok::border_subtle())
            .bg(tok::box_bg())
            .overflow_hidden()
            .child(
                div()
                    .id("road")
                    .w_full()
                    .overflow_x_scroll()
                    .pt(px(20.))
                    .px(px(12.))
                    .pb(px(24.))
                    .child(board),
            )
            .into_any_element()
    }

    /// `LiveNow`: the matches being played, in the hero.
    pub(super) fn render_live_now(&self, _tv: &Value, cx: &gpui::App) -> Option<AnyElement> {
        let live: Vec<&Value> = self
            .match_list()
            .iter()
            .filter(|m| s(m, "status") == Some("Running"))
            .collect();
        if live.is_empty() {
            return None;
        }
        let open = self.opener();
        let mut row = hrow().flex_wrap().gap(px(10.)).pt(px(10.));
        for m in live.into_iter().take(6) {
            row = row.child(self.match_card(m, open.clone(), Some(CARD), cx));
        }
        Some(
            v_flex()
                .px(px(20.))
                .gap(px(8.))
                .child(
                    hrow()
                        .items_center()
                        .gap(px(8.))
                        .child(parts::live_badge(t("Live now").into_owned(), false)),
                )
                .child(row)
                .into_any_element(),
        )
    }

    /// `MatchGroups`: every match by round, with filters. (lane events) Ported
    /// 1:1: the filters are Discover's pill chips with their counts (a live
    /// dot), each round a box with its head ("Best of N · x of y matches
    /// played") and the matches as scoreboard lines (`MatchLine`). Round
    /// names come from all matches, so a filter never renames a round.
    pub(super) fn render_match_groups(
        &mut self,
        _tv: &Value,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let this = cx.entity().downgrade();
        let mine = self.entry(cx).map(|e| data::id(&e).to_owned());
        let filter = self.match_filter;
        let real: Vec<Value> = self
            .match_list()
            .iter()
            .filter(|m| !data::is_bye(m))
            .cloned()
            .collect();
        let test = |m: &Value, f: MatchFilter| match f {
            MatchFilter::All => true,
            MatchFilter::Live => s(m, "status") == Some("Running"),
            MatchFilter::Open => matches!(s(m, "status"), Some("Pending" | "Ready" | "Disputed")),
            MatchFilter::Done => s(m, "status") == Some("Done"),
            MatchFilter::Mine => {
                mine.is_some() && (s(m, "a") == mine.as_deref() || s(m, "b") == mine.as_deref())
            }
        };
        let count = |f: MatchFilter| real.iter().filter(|m| test(m, f)).count();
        let mut choices = vec![
            (MatchFilter::All, t_ctx("tournament matches", "All")),
            (MatchFilter::Live, t_ctx("tournament status", "Live")),
            (MatchFilter::Open, t_ctx("tournament matches", "To play")),
            (MatchFilter::Done, t_ctx("tournament matches", "Played")),
        ];
        if mine.is_some() {
            choices.push((MatchFilter::Mine, t_ctx("tournament matches", "Mine")));
        }
        // `Filters`
        let mut filters = hrow().flex_wrap().gap(px(8.));
        for (f, label) in choices {
            let this = this.clone();
            let on = filter == f;
            let n_of = count(f);
            filters = filters.child(
                hrow()
                    .id(SharedString::from(format!("match-filter-{f:?}")))
                    .items_center()
                    .gap(px(8.))
                    .h(px(32.))
                    .px(px(14.))
                    .rounded(px(999.))
                    .border_1()
                    .border_color(if on {
                        gpui::transparent_black()
                    } else {
                        tok::border_subtle()
                    })
                    .when(on, |d| d.bg(tok::nav_selected()))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if on {
                        tok::fg_primary()
                    } else {
                        tok::fg_secondary()
                    })
                    .cursor_pointer()
                    .hover(|d| d.bg(tok::nav_hover()).text_color(tok::fg_primary()))
                    .when(f == MatchFilter::Live && n_of > 0, |d| {
                        d.child(
                            div()
                                .flex_none()
                                .size(px(8.))
                                .rounded_full()
                                .bg(tok::danger()),
                        )
                    })
                    .child(label.into_owned())
                    .when(f != MatchFilter::All, |d| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tok::fg_muted())
                                .child(labels::number(n_of as i64)),
                        )
                    })
                    .on_click(move |_, _, cx| {
                        let _ = this.update(cx, |v, cx| {
                            v.match_filter = f;
                            cx.notify();
                        });
                    }),
            );
        }
        let open = self.opener();
        let mut col = v_flex().w_full().min_w_0().gap(px(16.)).child(filters);
        if !real.iter().any(|m| test(m, filter)) {
            let text = if filter == MatchFilter::Live {
                t("No match is being played right now")
            } else {
                t("No matches here")
            };
            return col
                .child(parts::empty_state(
                    "calendar",
                    text.into_owned(),
                    None,
                    None,
                ))
                .into_any_element();
        }
        for section in data::sections(&real) {
            let columns = section.rounds.len();
            for (i, round) in section.rounds.iter().enumerate() {
                let Some(first) = round.first() else { continue };
                let shown: Vec<&Value> = round.iter().filter(|m| test(m, filter)).collect();
                if shown.is_empty() {
                    continue;
                }
                let name = match section.part.kind {
                    Kind::League | Kind::Group => {
                        labels::round(data::RoundName::Round(n(first, "round")))
                    }
                    _ => labels::round(data::round_name(i, columns)),
                };
                let head = if matches!(section.part.kind, Kind::Winners) {
                    name
                } else {
                    format!("{} \u{b7} {name}", labels::part(section.part))
                };
                let done = round
                    .iter()
                    .filter(|m| s(m, "status") == Some("Done"))
                    .count() as i64;
                let meta = format!(
                    "{} \u{b7} {}",
                    crate::ui::tf("Best of {0}", &[n(first, "best_of").into()]),
                    crate::ui::tf(
                        "{0} of {1, plural, one {# match played} other {# matches played}}",
                        &[labels::number(done).into(), (round.len() as i64).into()]
                    )
                );
                // `Group` + `GroupHead`
                let mut group = v_flex()
                    .w_full()
                    .overflow_hidden()
                    .rounded(px(crate::ui::kit::shape::card()))
                    .bg(tok::box_bg())
                    .border_1()
                    .border_color(tok::card_border())
                    .shadow(super::super::super::home_kit::card_lift())
                    .child(
                        hrow()
                            .items_end()
                            .justify_between()
                            .gap(px(12.))
                            .pt(px(14.))
                            .px(px(16.))
                            .pb(px(10.))
                            .child(
                                super::super::super::home_kit::auto_dir(&head)
                                    .min_w_0()
                                    .text_size(px(15.))
                                    .line_height(px(20.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(tok::fg_primary()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .whitespace_nowrap()
                                    .text_size(px(12.))
                                    .text_color(tok::fg_muted())
                                    .child(meta),
                            ),
                    );
                for m in shown {
                    group = group.child(self.match_line(m, mine.as_deref(), open.clone()));
                }
                col = col.child(group);
            }
        }
        col.into_any_element()
    }

    /// `MatchLine`: one match as a scoreboard line: side A (reading towards
    /// the score), the score cells or "vs", side B, the state, a caret.
    fn match_line(&self, m: &Value, mine: Option<&str>, open: Open) -> AnyElement {
        let status = s(m, "status").unwrap_or_default().to_owned();
        let r = m.get("result").filter(|r| r.is_object());
        let decided = r.and_then(|r| s(r, "decided")).map(str::to_owned);
        let undecided = matches!(
            status.as_str(),
            "Pending" | "Ready" | "Running" | "Disputed"
        );
        let is_mine = mine.is_some() && (s(m, "a") == mine || s(m, "b") == mine);
        let rtl = crate::ui::is_rtl();
        let side = |key: &str| {
            let id = s(m, key);
            let name = self.name(id);
            let winner = r.and_then(|r| s(r, "winner"));
            let won = r.is_some() && id.is_some() && winner == id;
            let lost = r.is_some() && id.is_some() && winner != id;
            let color = if id.is_none() {
                tok::fg_muted()
            } else if won || undecided {
                tok::fg_primary()
            } else if lost {
                tok::fg_muted()
            } else {
                tok::fg_secondary()
            };
            let pic = div()
                .flex_none()
                .size(px(28.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(tok::fg_primary().opacity(0.09))
                .text_color(tok::fg_secondary())
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .when(lost, |d| d.opacity(0.6))
                .child(match id {
                    Some(_) => data::initials(&name).into_any_element(),
                    None => {
                        parts::any_icon("question", 14., tok::fg_secondary()).into_any_element()
                    }
                });
            let label = super::super::super::home_kit::auto_dir(&name)
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .font_weight(if won {
                    FontWeight::BOLD
                } else if id.is_none() {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::SEMIBOLD
                })
                .when(id.is_none(), |d| d.italic());
            let seed = id.and_then(|i| self.seed(i)).map(|sd| {
                div()
                    .flex_none()
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tok::fg_muted())
                    .child(sd.to_string())
            });
            // side A reads towards the score: its picture next to the score
            let row = hrow()
                .flex_1()
                .flex_basis(px(0.))
                .min_w_0()
                .items_center()
                .gap(px(10.))
                .text_color(color);
            if key == "a" {
                crate::ui::kit::justify_row_end(row)
                    .children(seed)
                    .child(label)
                    .child(pic)
            } else {
                row.child(pic).child(label).children(seed)
            }
        };
        let score_cell = |v: Option<i64>, won: bool| {
            div()
                .min_w(px(28.))
                .h(px(28.))
                .px(px(4.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .bg(if won {
                    tok::accent().opacity(0.14)
                } else {
                    tok::fg_primary().opacity(0.06)
                })
                .text_color(if won {
                    tok::accent_text()
                } else {
                    tok::fg_secondary()
                })
                .text_size(px(14.))
                .font_weight(FontWeight::BOLD)
                .child(v.map(|x| x.to_string()).unwrap_or_default())
        };
        let winner = r.and_then(|r| s(r, "winner"));
        let score = hrow()
            .flex_none()
            .w(px(76.))
            .items_center()
            .justify_center()
            .gap(px(4.));
        let score = match r {
            Some(res) if decided.as_deref() != Some("Bye") => score
                .child(score_cell(
                    res.get("score_a").and_then(Value::as_i64),
                    winner.is_some() && winner == s(m, "a"),
                ))
                .child(div().text_color(tok::fg_muted()).child(":"))
                .child(score_cell(
                    res.get("score_b").and_then(Value::as_i64),
                    winner.is_some() && winner == s(m, "b"),
                )),
            _ => score.child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(tok::fg_muted())
                    .child(t_ctx("tournament match", "vs").to_uppercase()),
            ),
        };
        let state: Option<AnyElement> = match status.as_str() {
            "Running" => Some(
                parts::live_badge(t_ctx("tournament status", "Live").into_owned(), true)
                    .into_any_element(),
            ),
            "Disputed" => Some(
                parts::chip(
                    Some("warning"),
                    tok::warning(),
                    tok::warning(),
                    labels::match_status("Disputed"),
                )
                .into_any_element(),
            ),
            "Ready" => Some(
                parts::chip(
                    Some("hand-waving"),
                    tok::accent(),
                    tok::fg_primary(),
                    labels::match_status("Ready"),
                )
                .into_any_element(),
            ),
            "Pending" => Some(
                parts::tone_chip(labels::Tone::Quiet, labels::match_status("Pending"))
                    .into_any_element(),
            ),
            _ => match decided.as_deref() {
                Some("NoShow") => Some(
                    parts::tone_chip(labels::Tone::Quiet, labels::decided("NoShow"))
                        .into_any_element(),
                ),
                Some("Referee") => Some(
                    parts::chip(
                        Some("gavel"),
                        tok::fg_muted(),
                        tok::fg_muted(),
                        labels::match_status("Done"),
                    )
                    .into_any_element(),
                ),
                _ => None,
            },
        };
        let id = data::id(m).to_owned();
        hrow()
            .id(SharedString::from(format!("match-row-{id}")))
            .w_full()
            .min_h(px(56.))
            .px(px(16.))
            .gap(px(12.))
            .items_center()
            .border_t_1()
            .border_color(tok::border_subtle())
            .text_size(px(14.))
            .cursor_pointer()
            .hover(|d| d.bg(tok::nav_hover()))
            // your own match: a bar of the accent on its start edge
            .when(is_mine, |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .w(px(3.))
                        .bg(tok::accent())
                        .when(rtl, |d| d.right_0())
                        .when(!rtl, |d| d.left_0()),
                )
            })
            .relative()
            .child(side("a"))
            .child(score)
            .child(side("b"))
            .child(
                hrow()
                    .flex_none()
                    .w(px(112.))
                    .map(crate::ui::kit::justify_row_end)
                    .min_w_0()
                    .children(state),
            )
            .child(div().flex_none().w(px(16.)).flex().justify_center().child(
                super::super::super::home_kit::icon("caret-right", 16., tok::fg_muted()),
            ))
            .on_click(move |_, _, cx| open(&id, cx))
            .into_any_element()
    }
}
