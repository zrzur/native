//! (lane pagesx) `tournaments/PublicTournament.tsx`: the read-only page of
//! a public tournament (`/t/<id>`) for someone who is not in its server:
//! the game, the server, the status, the champion, the facts (dates in the
//! viewer's time zone), the bracket or the table. A member of the server is
//! sent to the tournament in the app instead. A running bracket asks again
//! every 30 s; a failed refresh keeps the last answer on screen.

use std::collections::HashMap;
use std::time::Duration;

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, StatefulInteractiveElement, Styled, WeakEntity, Window, div, img,
    prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_i18n::t;

use super::super::super::home_kit::{hrow, tok};
use super::super::super::settings::parts::{self as sp, Variant};
use super::data::{self, Fail, at, n, s};
use super::detail::Detail;
use super::{labels, parts};
use crate::state::{AppState, Route};

/// Development: show the page to a member too (`public-tournament <id> force`)
pub static FORCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `REFRESH`
const REFRESH: Duration = Duration::from_secs(30);

pub struct PublicTournament {
    state: Entity<AppState>,
    id: String,
    /// the last good answer
    last: Option<Value>,
    error: Option<Fail>,
    loading: bool,
    /// the bracket, drawn by the tournament page's own parts
    bracket: Option<Entity<Detail>>,
    calendar_error: Option<String>,
}

/// The page for one tournament; [`super::super::Pages`] keeps the one it
/// shows (27.0.1: every one ever opened was kept, reloading every 30 s).
pub fn view(state: &Entity<AppState>, id: &str, cx: &mut App) -> Entity<PublicTournament> {
    let (st, tid) = (state.clone(), id.to_owned());
    cx.new(|cx| PublicTournament::new(st, tid, cx))
}

impl PublicTournament {
    fn new(state: Entity<AppState>, id: String, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            state,
            id,
            last: None,
            error: None,
            loading: false,
            bracket: None,
            calendar_error: None,
        };
        this.load(cx);
        // a live bracket keeps up by itself
        cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                loop {
                    cx.background_executor().timer(REFRESH).await;
                    let alive = this.update(cx, |v, cx| {
                        let running = v
                            .last
                            .as_ref()
                            .is_some_and(|l| data::status(&l["tournament"]) == "Running");
                        if running && !v.loading {
                            v.load(cx);
                        }
                    });
                    if alive.is_err() {
                        break;
                    }
                }
            },
        )
        .detach();
        this
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        data::call(
            &self.state,
            cx,
            data::TournamentCall::Public(self.id.clone()),
            |this: &mut Self, r, cx| {
                this.loading = false;
                match r {
                    Ok(v) if v.get("tournament").is_some_and(Value::is_object) => {
                        this.error = None;
                        this.take(v, cx);
                    }
                    Ok(_) => {
                        this.error = Some(Fail {
                            text: String::new(),
                            kind: None,
                            level: None,
                            reason: None,
                        })
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn take(&mut self, v: Value, cx: &mut Context<Self>) {
        let tv = v["tournament"].clone();
        let server = s(&tv, "server").unwrap_or_default().to_owned();
        // a member of the server sees the whole tournament in the app
        if self.state.read(cx).store.servers.contains_key(&server)
            && !FORCE.load(std::sync::atomic::Ordering::Relaxed)
        {
            let route = Route::ServerTournaments {
                server,
                path: vec![self.id.clone()],
            };
            let st = self.state.clone();
            cx.defer(move |cx| st.update(cx, |s, cx| s.navigate(route, cx)));
            return;
        }
        let entries = data::list_of(&v, "entries");
        let matches = data::list_of(&v, "matches");
        let standings = data::list_of(&v, "standings");
        // (an archived one kept its standings, not its MVP)
        let mut bracket_tv = tv.clone();
        if let Some(o) = bracket_tv.as_object_mut() {
            o.remove("mvp");
        }
        let (st, tid) = (self.state.clone(), self.id.clone());
        self.bracket =
            Some(cx.new(|_| {
                Detail::offline(st, server, tid, bracket_tv, entries, matches, standings)
            }));
        self.last = Some(v);
    }

    /// The calendar file, saved like the app's button does.
    fn download(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        let Some(tv) = self.last.as_ref().map(|l| l["tournament"].clone()) else {
            return;
        };
        let id = self.id.clone();
        let name = s(&tv, "name").unwrap_or("tournament");
        let clean: String = name
            .chars()
            .map(|c| {
                if "\\/:*?\"<>|".contains(c) || c.is_control() {
                    ' '
                } else {
                    c
                }
            })
            .collect();
        let file = format!(
            "{}.ics",
            clean
                .split_whitespace()
                .collect::<Vec<_>>()
                .join("-")
                .chars()
                .take(60)
                .collect::<String>()
        );
        // (lane events) no save dialog: into Downloads, then opened in the
        // system's calendar app (as `Detail::download_calendar`)
        cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                let fut = async move { api.public_tournament_calendar(&id).await };
                let result = match crate::runtime::run(fut).await {
                    Ok(Ok(bytes)) => {
                        let dir = dirs::download_dir()
                            .or_else(|| dirs::home_dir().map(|h| h.join("Downloads")))
                            .unwrap_or_else(std::env::temp_dir);
                        let _ = std::fs::create_dir_all(&dir);
                        crate::media::download::place(&dir, &file)
                            .and_then(|(path, mut f)| {
                                use std::io::Write as _;
                                f.write_all(&bytes).map(|_| path)
                            })
                            .map_err(|e| e.to_string())
                    }
                    Ok(Err(e)) => Err(crate::ui::modals::error_message(&e)),
                    Err(e) => Err(e.to_string()),
                };
                let _ = this.update(cx, |v, cx| {
                    match result {
                        Ok(path) => {
                            cx.open_with_system(&path);
                            v.calendar_error = None;
                        }
                        Err(e) => v.calendar_error = Some(e),
                    }
                    cx.notify();
                });
            },
        )
        .detach();
    }

    fn facts(&self, v: &Value) -> AnyElement {
        let tv = &v["tournament"];
        let entries = data::list_of(v, "entries");
        // places taken: the waitlist is not a place
        let taken = tv
            .get("participant_count")
            .and_then(Value::as_i64)
            .unwrap_or_else(|| data::places_taken(&entries));
        let waiting = v
            .get("waitlisted")
            .and_then(Value::as_i64)
            .unwrap_or_else(|| {
                entries
                    .iter()
                    .filter(|e| s(e, "status") == Some("Waitlisted"))
                    .count() as i64
            });
        let mut places = crate::ui::tf(
            "{0} of {1}",
            &[
                crate::ui::arg(labels::number(taken)),
                crate::ui::arg(labels::number(n(tv, "max_participants"))),
            ],
        );
        if waiting > 0 {
            places = format!(
                "{places} · {}",
                crate::ui::tf(
                    "{0, plural, one {# waiting} other {# waiting}}",
                    &[waiting.into()]
                )
            );
        }
        let format = s(tv, "format").unwrap_or_default();
        let team = n(tv, "team_size");
        let bo = tv.get("best_of").cloned().unwrap_or(Value::Null);
        let (bo_default, bo_final) = (n(&bo, "default"), bo.get("final").and_then(Value::as_i64));
        let small = |text: String| {
            div()
                .text_size(px(12.))
                .text_color(tok::fg_muted())
                .child(text)
        };
        // `repeat(4, minmax(0, 1fr))`: a fact may shrink and wrap, never spill
        // into the next column
        let mut grid = crate::ui::home_kit::cells(4, 16., 12.);
        fn fact_el(label: String, value: impl IntoElement) -> gpui::Div {
            // `Facts` sets min-width 160 for the wrapped lists; here a column may be narrower
            parts::fact(label, value).min_w_0()
        }
        // a sentence in the app's language: its own direction in Arabic
        // ("5 خرائط" keeps its number at the start)
        fn fact(label: String, value: String) -> gpui::Div {
            fact_el(label, crate::ui::home_kit::says(value))
        }
        grid = grid
            .child(fact_el(
                t("Starts").into_owned(),
                v_flex()
                    .child(labels::when(at(tv, "starts_at"), true))
                    .child(small(labels::zone())),
            ))
            .child(fact(
                t("Registration").into_owned(),
                labels::range(
                    at(tv, "registration_opens_at"),
                    at(tv, "registration_closes_at"),
                ),
            ))
            .child(fact(t("Places").into_owned(), places))
            .child(fact(t("Format").into_owned(), labels::format(format)))
            .child(fact(
                t("Entries").into_owned(),
                if team > 1 {
                    crate::ui::tf("Teams of {0}", &[team.into()])
                } else {
                    t("Solo").into_owned()
                },
            ))
            .child(fact_el(
                t("Matches").into_owned(),
                v_flex()
                    .child(crate::ui::dir_text::says_line(crate::ui::tf(
                        "Best of {0}",
                        &[bo_default.into()],
                    )))
                    .when_some(
                        bo_final.filter(|f| *f != bo_default && data::has_final(format)),
                        |d, f| d.child(small(crate::ui::tf("Final: best of {0}", &[f.into()]))),
                    ),
            ))
            .child(fact(
                t("Region").into_owned(),
                labels::region(s(tv, "region").unwrap_or("All")),
            ));
        // `MoreFacts`
        if let Some(veto) = tv.get("veto").filter(|v| v.is_object()) {
            grid = grid.child(fact(
                t("Map veto").into_owned(),
                crate::ui::tf(
                    "{0, plural, one {# map} other {# maps}}, {1, plural, one {# ban} other {# bans}}",
                    &[(data::list(veto, "maps").len() as i64).into(), n(veto, "bans").into()],
                ),
            ));
        }
        if let Some(days) = tv
            .get("round_days")
            .and_then(Value::as_i64)
            .filter(|_| matches!(format, "RoundRobin" | "GroupsKnockout"))
        {
            grid = grid.child(fact(
                t("Rounds").into_owned(),
                crate::ui::tf(
                    "{0, plural, one {# day each} other {# days each}}, players pick the time",
                    &[days.into()],
                ),
            ));
        }
        if data::b(tv, "repeat_weekly") {
            grid = grid.child(fact(
                t("Repeats").into_owned(),
                t("Every week").into_owned(),
            ));
        }
        if let Some(prize) = s(tv, "prize").filter(|p| !p.is_empty()) {
            grid = grid.child(fact(
                t("Prize").into_owned(),
                format!("\u{2068}{prize}\u{2069}"),
            ));
        }
        grid.done().into_any_element()
    }
}

impl Render for PublicTournament {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = crate::ui::colors(cx);
        let this = cx.entity();
        let shell = || {
            v_flex()
                .w_full()
                .max_w(px(1100.))
                .mx_auto()
                .gap(px(16.))
                .pt(px(32.))
                .px(px(16.))
                .pb(px(64.))
                .text_color(tok::fg_primary())
        };
        let body: AnyElement = match self.last.clone() {
            None if self.error.is_some() => {
                let a = this.clone();
                parts::empty_state(
                    "trophy",
                    t("This tournament can't be shown").into_owned(),
                    Some(
                        t("It may have been removed, or it is only for the members of its server.")
                            .into_owned(),
                    ),
                    Some(
                        sp::button(
                            &p,
                            "public-retry",
                            t("Try again").into_owned(),
                            Variant::Tonal,
                        )
                        .on_click(move |_, _, cx| a.update(cx, |v, cx| v.load(cx)))
                        .into_any_element(),
                    ),
                )
                .into_any_element()
            }
            None => div()
                .text_size(px(14.))
                .text_color(tok::fg_secondary())
                .child("…")
                .into_any_element(),
            Some(v) => {
                let tv = v["tournament"].clone();
                let s_ = self.state.read(cx);
                // the server's own icon
                let icon = s(&v, "server_icon")
                    .zip(s_.config.as_ref().and_then(|c| c.files_url()))
                    .map(|(icon, media)| format!("{media}/icons/{icon}"));
                let status = data::status(&tv).to_owned();
                let hero = hrow()
                    .items_center()
                    .gap(px(16.))
                    .min_w_0()
                    .child(parts::game_art(s_, &tv, 72., 14.))
                    .child(
                        v_flex()
                            .min_w_0()
                            .gap(px(4.))
                            .child(
                                hrow()
                                    .items_center()
                                    .gap(px(8.))
                                    .text_size(px(13.))
                                    .text_color(tok::fg_secondary())
                                    .when_some(icon, |d, url| {
                                        d.child(
                                            div()
                                                .size(px(20.))
                                                .flex_none()
                                                .rounded(px(6.))
                                                .overflow_hidden()
                                                .child(img(url).size_full()),
                                        )
                                    })
                                    .child(s(&v, "server_name").unwrap_or_default().to_owned()),
                            )
                            .child(
                                div()
                                    .text_size(px(24.))
                                    .line_height(px(32.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(s(&tv, "name").unwrap_or_default().to_owned()),
                            )
                            .child(
                                hrow()
                                    .items_center()
                                    .flex_wrap()
                                    .gap_x(px(12.))
                                    .gap_y(px(8.))
                                    .text_size(px(14.))
                                    .child(parts::status_chip(
                                        &status,
                                        labels::status(&status),
                                        None,
                                    ))
                                    .child(data::game_name(&tv)),
                            ),
                    );
                let mut col = shell().child(hero);
                if let Some(b) = &self.bracket
                    && let Some(tile) = b.update(cx, |d, cx| d.render_champion(&tv, cx))
                {
                    col = col.child(tile);
                }
                let calendar = !matches!(status.as_str(), "Finished" | "Cancelled");
                let a = this.clone();
                let facts = parts::boxed()
                    .gap(px(16.))
                    .child(self.facts(&v))
                    .when(calendar, |d| {
                        d.child(
                            hrow().child(
                                // `size="sm"` with the calendar icon
                                sp::button(&p, "public-calendar", "", Variant::Tonal)
                                    .child(crate::ui::home_kit::icon(
                                        "calendar",
                                        16.,
                                        tok::fg_primary(),
                                    ))
                                    .child(t("Add to calendar").into_owned())
                                    .on_click(move |_, _, cx| a.update(cx, |v, cx| v.download(cx))),
                            ),
                        )
                    })
                    .when_some(self.calendar_error.clone(), |d, e| {
                        d.child(div().text_size(px(13.)).text_color(tok::danger()).child(e))
                    });
                col = col.child(facts);
                if let Some(b) = &self.bracket {
                    let archived = data::b(&tv, "archived");
                    let inner = b.update(cx, |d, cx| {
                        if archived {
                            d.render_archived_standings(&tv, cx)
                        } else {
                            d.render_bracket(&tv, cx)
                        }
                    });
                    col = col.child(if archived {
                        inner
                    } else {
                        parts::boxed()
                            .gap(px(16.))
                            .child(parts::box_head(
                                if s(&tv, "format") == Some("RoundRobin") {
                                    t("Standings")
                                } else {
                                    t("Bracket")
                                }
                                .into_owned(),
                            ))
                            .child(
                                div()
                                    .id("public-bracket")
                                    .w_full()
                                    .overflow_x_scroll()
                                    .child(inner),
                            )
                            .into_any_element()
                    });
                }
                let st = self.state.clone();
                col = col.child(
                    hrow().map(crate::ui::kit::justify_row_end).child(
                        sp::button(
                            &p,
                            "public-more",
                            t("More tournaments").into_owned(),
                            Variant::Tonal,
                        )
                        .on_click(move |_, _, cx| {
                            crate::ui::discover::open_on(cx, crate::ui::discover::Tab::Tournaments);
                            st.update(cx, |s, cx| s.navigate(Route::Discover, cx));
                        }),
                    ),
                );
                return div()
                    .id("public-tournament")
                    .size_full()
                    .overflow_y_scroll()
                    .bg(tok::bg_page())
                    .child(col)
                    .into_any_element();
            }
        };
        div()
            .id("public-tournament")
            .size_full()
            .overflow_y_scroll()
            .bg(tok::bg_page())
            .child(shell().child(body))
            .into_any_element()
    }
}
