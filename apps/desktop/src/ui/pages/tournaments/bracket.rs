//! (lane pages) `tournaments/Bracket.tsx`, `RoadToFinal.tsx` and
//! `MatchList.tsx`: the tree of a knockout (cards placed by
//! [`data::layout_tree`], lines between them, mirrored in right-to-left),
//! the league and group tables, the road to the final, the live strip and
//! the match list with its filters.

use std::rc::Rc;

#[allow(unused_imports)]
use gpui::StyledImage as _;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, div,
    prelude::FluentBuilder, px,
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
    mine: bool,
    empty: bool,
}

impl Detail {
    fn side(&self, m: &Value, key: &str, mine: Option<&str>) -> Side {
        let id = s(m, key);
        let r = m.get("result").filter(|r| r.is_object());
        let score = r.and_then(|r| r.get(if key == "a" { "score_a" } else { "score_b" })).and_then(Value::as_i64);
        let winner = r.and_then(|r| s(r, "winner"));
        Side {
            name: if data::is_bye(m) && id.is_none() {
                t_ctx("tournament match", "Bye").into_owned()
            } else {
                self.name(id)
            },
            seed: id.and_then(|i| self.seed(i)),
            score,
            won: id.is_some() && winner == id,
            mine: id.is_some() && id == mine,
            empty: id.is_none(),
        }
    }

    /// `MatchCard`: two lines, the scores, the live mark.
    pub(super) fn match_card(&self, m: &Value, open: Open, width: Option<f32>, cx: &gpui::App) -> AnyElement {
        let mine = self.entry(cx).map(|e| data::id(&e).to_owned());
        let a = self.side(m, "a", mine.as_deref());
        let b = self.side(m, "b", mine.as_deref());
        let status = s(m, "status").unwrap_or_default();
        let live = status == "Running";
        let disputed = status == "Disputed";
        let id = data::id(m).to_owned();
        let line = |x: Side| {
            hrow()
                .h(px(CARD_H / 2. - 1.))
                .px(px(10.))
                .gap(px(6.))
                .items_center()
                .when(x.mine, |d| d.bg(tok::accent().opacity(0.12)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(px(13.))
                        .when(x.won, |d| d.font_weight(FontWeight::BOLD))
                        .text_color(if x.empty { tok::fg_muted() } else { tok::fg_primary() })
                        .child(x.name),
                )
                .when_some(x.seed, |d, seed| {
                    d.child(
                        div()
                            .text_size(px(10.))
                            .text_color(tok::fg_muted())
                            .child(crate::ui::dir_text::says_line(crate::ui::tf("Seed {0}", &[seed.into()]))),
                    )
                })
                .child(
                    div()
                        .w(px(22.))
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if x.won { tok::fg_primary() } else { tok::fg_secondary() })
                        .child(x.score.map(|v| v.to_string()).unwrap_or_default()),
                )
        };
        let clickable = s(m, "a").is_some() || s(m, "b").is_some();
        v_flex()
            .id(SharedString::from(format!("match-card-{id}")))
            .relative()
            .when_some(width, |d, w| d.w(px(w)))
            .when(width.is_none(), |d| d.w_full())
            .h(px(CARD_H))
            .rounded(px(10.))
            .overflow_hidden()
            .bg(tok::box_bg())
            .border_1()
            .border_color(if live {
                parts::live_red()
            } else if disputed {
                tok::warning()
            } else {
                tok::card_border()
            })
            .when(clickable, |d| {
                d.cursor_pointer().hover(|d| d.bg(tok::card_bg_hover())).on_click(move |_, _, cx| open(&id, cx))
            })
            .child(line(a))
            .child(div().h(px(1.)).bg(tok::border_subtle()))
            .child(line(b))
            .when(live, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(-8.))
                        .right(px(8.))
                        .child(parts::live_badge(t_ctx("tournament status", "Live").into_owned(), true)),
                )
            })
            .into_any_element()
    }

    /// The tree of one knockout section.
    fn tree(&self, rounds: &[Vec<Value>], with_heads: bool, cx: &gpui::App) -> AnyElement {
        let tree = data::layout_tree(rounds);
        let rtl = crate::ui::is_rtl();
        let x_of = |x: f32, w: f32| if rtl { tree.width - x - w } else { x };
        let open = self.opener();
        let columns = rounds.len();
        let mut canvas = div().relative().w(px(tree.width)).h(px(tree.height + if with_heads { 28. } else { 0. }));
        let top = if with_heads { 28. } else { 0. };
        if with_heads {
            for c in 0..columns {
                let x = c as f32 * (CARD + data::GAP_X);
                canvas = canvas.child(
                    div()
                        .absolute()
                        .left(px(x_of(x, CARD)))
                        .top(px(0.))
                        .w(px(CARD))
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tok::fg_muted())
                        .child(labels::round(data::round_name(c, columns))),
                );
            }
        }
        // lines: across, down, across (three thin boxes)
        let line = tok::border_strong();
        for e in &tree.edges {
            let mid = (e.x1 + e.x2) / 2.;
            let (y1, y2) = (e.y1 + top, e.y2 + top);
            let (a, b) = (x_of(e.x1, mid - e.x1), x_of(mid, e.x2 - mid));
            canvas = canvas
                .child(div().absolute().left(px(a)).top(px(y1)).w(px(mid - e.x1)).h(px(1.)).bg(line))
                .child(
                    div()
                        .absolute()
                        .left(px(x_of(mid, 1.)))
                        .top(px(y1.min(y2)))
                        .w(px(1.))
                        .h(px((y2 - y1).abs() + 1.))
                        .bg(line),
                )
                .child(div().absolute().left(px(b)).top(px(y2)).w(px(e.x2 - mid)).h(px(1.)).bg(line));
        }
        for node in &tree.nodes {
            canvas = canvas.child(div().absolute().left(px(x_of(node.x, CARD))).top(px(node.y + top)).child(self.match_card(
                &node.m,
                open.clone(),
                Some(CARD),
                cx,
            )));
        }
        div()
            .id(SharedString::from(format!(
                "tree-{}",
                rounds.first().and_then(|r| r.first()).map(data::id).unwrap_or("x")
            )))
            .w_full()
            .overflow_x_scroll()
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
            let done = all.iter().filter(|m| s(m, "status") == Some("Done")).count() as i64;
            let head = hrow()
                .items_center()
                .gap(px(12.))
                .child(div().text_size(px(16.)).font_weight(FontWeight::BOLD).child(labels::part(section.part)))
                .child(parts::note(crate::ui::tf(
                    "{0} of {1, plural, one {# match played} other {# matches played}}",
                    &[done.into(), (all.len() as i64).into()],
                )));
            let body = match section.part.kind {
                Kind::League | Kind::Group => self.table(tv, &all, section.part.kind == Kind::Group, cx),
                _ => self.tree(&section.rounds, true, cx),
            };
            col = col.child(v_flex().gap(px(12.)).child(head).child(body));
        }
        col.into_any_element()
    }

    /// `Table`: the standings of a league or a group.
    fn table(&self, tv: &Value, matches: &[Value], group: bool, cx: &gpui::App) -> AnyElement {
        let rows = data::standings(matches, |p| self.name(Some(p)));
        if rows.is_empty() {
            return parts::empty_state("squares-four", t("No table yet").into_owned(), None, None).into_any_element();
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
            .child(cell(44., t_ctx("standings: difference", "+/\u{2212}").into_owned()))
            .child(cell(84., t_ctx("standings: recent results", "Form").into_owned()));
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
            let mut form = hrow().w(px(84.)).flex_none().gap(px(3.));
            for w in r.form.iter().rev().take(5).rev() {
                form = form.child(
                    div()
                        .size(px(14.))
                        .rounded(px(3.))
                        .bg(if *w { tok::success() } else { tok::danger() })
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(9.))
                        .text_color(gpui::white())
                        .child(if *w { t_ctx("standings: won", "W") } else { t_ctx("standings: lost", "L") }.into_owned()),
                );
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
                            .text_color(if through { tok::success() } else { tok::fg_muted() })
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
                                d.child(parts::chip(None, tok::success(), tok::success(), t("Goes on to the knockout").into_owned()))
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
                d.child(parts::note(crate::ui::tf("The top {0} of each group go on to the knockout.", &[a.into()])))
            })
            .into_any_element()
    }

    /// `RoadToFinal`: both halves meeting at the final.
    pub(super) fn render_road(&mut self, _tv: &Value, cx: &mut Context<Self>) -> AnyElement {
        let Some(road) = data::road_of(self.match_list()) else {
            return parts::empty_state(
                "trophy",
                t("No bracket yet").into_owned(),
                Some(t("The bracket is drawn when the tournament starts.").into_owned()),
                None,
            )
            .into_any_element();
        };
        let open = self.opener();
        hrow()
            .id("road")
            .w_full()
            .overflow_x_scroll()
            .gap(px(24.))
            .items_center()
            .child(self.tree(&road.left, false, cx))
            .child(
                v_flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .child(super::super::super::home_kit::icon("trophy", 28., parts::gold()))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(parts::gold())
                            .child(t_ctx("tournament round", "Final").into_owned()),
                    )
                    .child(self.match_card(&road.final_match, open, Some(CARD), cx)),
            )
            .child(self.tree_mirrored(&road.right, cx))
            .into_any_element()
    }

    /// The right half of the road: the same tree drawn from the other side.
    fn tree_mirrored(&self, rounds: &[Vec<Value>], cx: &gpui::App) -> AnyElement {
        let lang_rtl = crate::ui::is_rtl();
        // draw it with the opposite direction by flipping the x of each card
        let tree = data::layout_tree(rounds);
        let open = self.opener();
        let flip = |x: f32, w: f32| if lang_rtl { x } else { tree.width - x - w };
        let line = tok::border_strong();
        let mut canvas = div().relative().w(px(tree.width)).h(px(tree.height));
        for e in &tree.edges {
            let mid = (e.x1 + e.x2) / 2.;
            canvas = canvas
                .child(
                    div()
                        .absolute()
                        .left(px(flip(e.x1, mid - e.x1)))
                        .top(px(e.y1))
                        .w(px(mid - e.x1))
                        .h(px(1.))
                        .bg(line),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(flip(mid, 1.)))
                        .top(px(e.y1.min(e.y2)))
                        .w(px(1.))
                        .h(px((e.y2 - e.y1).abs() + 1.))
                        .bg(line),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(flip(mid, e.x2 - mid)))
                        .top(px(e.y2))
                        .w(px(e.x2 - mid))
                        .h(px(1.))
                        .bg(line),
                );
        }
        for node in &tree.nodes {
            canvas = canvas.child(
                div()
                    .absolute()
                    .left(px(flip(node.x, CARD)))
                    .top(px(node.y))
                    .child(self.match_card(&node.m, open.clone(), Some(CARD), cx)),
            );
        }
        canvas.into_any_element()
    }

    /// `LiveNow`: the matches being played, in the hero.
    pub(super) fn render_live_now(&self, _tv: &Value, cx: &gpui::App) -> Option<AnyElement> {
        let live: Vec<&Value> = self.match_list().iter().filter(|m| s(m, "status") == Some("Running")).collect();
        if live.is_empty() {
            return None;
        }
        let open = self.opener();
        let mut row = hrow().flex_wrap().gap(px(10.));
        for m in live.into_iter().take(6) {
            row = row.child(self.match_card(m, open.clone(), Some(CARD), cx));
        }
        Some(
            v_flex()
                .px(px(20.))
                .gap(px(8.))
                .child(hrow().items_center().gap(px(8.)).child(parts::live_badge(t("Live now").into_owned(), false)))
                .child(row)
                .into_any_element(),
        )
    }

    /// `MatchGroups`: every match by round, with filters.
    pub(super) fn render_match_groups(&mut self, _tv: &Value, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity().downgrade();
        let mine = self.entry(cx).map(|e| data::id(&e).to_owned());
        let filter = self.match_filter;
        let real: Vec<Value> = self.match_list().iter().filter(|m| !data::is_bye(m)).cloned().collect();
        let keep = |m: &Value| match filter {
            MatchFilter::All => true,
            MatchFilter::Live => s(m, "status") == Some("Running"),
            MatchFilter::Open => matches!(s(m, "status"), Some("Ready" | "Running" | "Disputed" | "Pending")),
            MatchFilter::Done => s(m, "status") == Some("Done"),
            MatchFilter::Mine => mine.is_some() && (s(m, "a") == mine.as_deref() || s(m, "b") == mine.as_deref()),
        };
        let mut tabs = parts::tabs();
        let mut choices = vec![
            (MatchFilter::All, t_ctx("tournament matches", "All")),
            (MatchFilter::Live, t_ctx("tournament status", "Live")),
            (MatchFilter::Open, t_ctx("tournament matches", "To play")),
            (MatchFilter::Done, t_ctx("tournament matches", "Played")),
        ];
        if mine.is_some() {
            choices.push((MatchFilter::Mine, t_ctx("tournament matches", "Mine")));
        }
        for (f, label) in choices {
            let this = this.clone();
            tabs = tabs.child(
                parts::tab(format!("match-filter-{f:?}"), label.into_owned(), filter == f, None).on_click(move |_, _, cx| {
                    let _ = this.update(cx, |v, cx| {
                        v.match_filter = f;
                        cx.notify();
                    });
                }),
            );
        }
        let open = self.opener();
        let mut col = v_flex().w_full().gap(px(16.)).child(tabs);
        let shown: Vec<Value> = real.into_iter().filter(|m| keep(m)).collect();
        if shown.is_empty() {
            let text = if filter == MatchFilter::Live {
                t("No match is being played right now")
            } else {
                t("No matches here")
            };
            return col
                .child(parts::empty_state("game-controller", text.into_owned(), None, None))
                .into_any_element();
        }
        for section in data::sections(&shown) {
            let columns = section.rounds.len();
            for (i, round) in section.rounds.iter().enumerate() {
                let Some(first) = round.first() else { continue };
                let name = match section.part.kind {
                    Kind::League | Kind::Group => labels::round(data::RoundName::Round(n(first, "round"))),
                    _ => labels::round(data::round_name(i, columns)),
                };
                let head = if matches!(section.part.kind, Kind::Winners) {
                    name
                } else {
                    format!("{} \u{b7} {name}", labels::part(section.part))
                };
                let mut grid = hrow().flex_wrap().gap(px(10.));
                for m in round {
                    grid = grid.child(div().w(px(260.)).child(self.match_card(m, open.clone(), None, cx)));
                }
                col = col.child(
                    v_flex()
                        .gap(px(8.))
                        .child(
                            hrow()
                                .gap(px(8.))
                                .items_center()
                                .child(div().font_weight(FontWeight::SEMIBOLD).child(head))
                                .child(parts::note(crate::ui::tf("Best of {0}", &[n(first, "best_of").into()]))),
                        )
                        .child(grid),
                );
            }
        }
        col.into_any_element()
    }
}
