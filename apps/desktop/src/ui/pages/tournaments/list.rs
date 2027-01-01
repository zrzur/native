//! (lane pages) `tournaments/TournamentList.tsx`: a server's tournaments in
//! three lists (coming up, live, finished), and `TournamentCard`. The data
//! is `useServerTournaments` (open ones whole, finished ones 50 at a time)
//! and `useLiveMatches` (how far each live one has played, every minute).

use std::collections::HashMap;

use gpui::{
    AnyElement, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_i18n::{t, t_ctx};

use super::super::super::home_kit::{self as kit, hrow, tok};
use super::super::super::settings::parts::{self as sp, Variant};
use super::data::{self, Fail, ListKind, TournamentCall as Tc, at, s};
use super::{labels, parts};
use crate::state::AppState;

/// `PlayState`: matches in play, played, all.
#[derive(Clone, Copy, Default)]
pub struct Play {
    pub live: usize,
    pub played: usize,
    pub total: usize,
}

pub struct TournamentList {
    state: Entity<AppState>,
    server: String,
    tab: ListKind,
    open: Vec<Value>,
    finished: Vec<Value>,
    more: bool,
    loading: bool,
    loaded: bool,
    error: Option<Fail>,
    play: HashMap<String, Play>,
    perks: Value,
    /// the server's tournaments switch when last loaded: turned on or off
    /// while this list is kept, it loads again (the web remounts it)
    enabled_seen: Option<bool>,
    /// (lane events) the grid's own width (`repeat(auto-fill, minmax(320px, 1fr))`)
    grid_w: std::rc::Rc<std::cell::Cell<f32>>,
}

impl TournamentList {
    pub fn new(state: Entity<AppState>, server: String, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            state,
            server,
            tab: ListKind::Upcoming,
            open: vec![],
            finished: vec![],
            more: false,
            loading: false,
            loaded: false,
            error: None,
            play: HashMap::new(),
            perks: Value::Null,
            enabled_seen: None,
            grid_w: Default::default(),
        };
        this.reload(cx);
        // how far live tournaments have played, every minute
        cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(60))
                        .await;
                    if this.update(cx, |v, cx| v.check_play(cx)).is_err() {
                        break;
                    }
                }
            },
        )
        .detach();
        this
    }

    /// (lane events) the first tournament listed, for the `tournament-first` dev command
    pub fn first_id(&self) -> Option<String> {
        self.open
            .iter()
            .chain(self.finished.iter())
            .next()
            .and_then(|t| data::s(t, "_id"))
            .map(str::to_owned)
    }

    /// (lane events) the n-th tournament of the tab shown (0 first), for `tournament-nth`
    pub fn nth_id(&self, n: usize) -> Option<String> {
        let list = if self.tab == ListKind::Finished {
            &self.finished
        } else {
            &self.open
        };
        list.iter()
            .nth(n)
            .and_then(|t| data::s(t, "_id"))
            .map(str::to_owned)
    }

    pub fn set_tab(&mut self, tab: ListKind, cx: &mut Context<Self>) {
        self.tab = tab;
        cx.notify();
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        self.error = None;
        let server = self.server.clone();
        // the open ones, every page of each state; then the first finished page
        let paths: Vec<Tc> = data::OPEN_STATUSES
            .iter()
            .map(|st| Tc::List {
                server: server.clone(),
                status: Some((*st).into()),
                before: None,
                limit: Some(data::TOURNAMENT_PAGE),
            })
            .collect();
        data::get_all(
            &self.state,
            cx,
            paths,
            move |this: &mut Self, answers, cx| {
                let mut open = vec![];
                for a in answers {
                    match a {
                        Ok(v) => open.extend(data::list_of(&v, "tournaments")),
                        Err(e) => this.error = Some(e),
                    }
                }
                this.open = open;
                this.loaded = true;
                this.check_play(cx);
                this.load_finished(None, cx);
            },
        );
        // the server's level and its limits (`serverPerks`)
        let server = self.server.clone();
        data::fetch(
            &self.state,
            cx,
            move |api| async move { api.server_perks::<Value>(&server).await },
            |this: &mut Self, r, cx| {
                if let Ok(v) = r {
                    this.perks = v;
                    cx.notify();
                }
            },
        );
    }

    fn load_finished(&mut self, before: Option<String>, cx: &mut Context<Self>) {
        let server = self.server.clone();
        let paths: Vec<Tc> = ["Finished", "Cancelled"]
            .iter()
            .map(|st| Tc::List {
                server: server.clone(),
                status: Some((*st).into()),
                before: before.clone(),
                limit: Some(data::TOURNAMENT_PAGE),
            })
            .collect();
        self.loading = true;
        data::get_all(
            &self.state,
            cx,
            paths,
            move |this: &mut Self, answers, cx| {
                this.loading = false;
                let mut more = false;
                for a in answers {
                    match a {
                        Ok(v) => {
                            let page = data::list_of(&v, "tournaments");
                            more |= page.len() >= data::TOURNAMENT_PAGE;
                            for item in page {
                                data::upsert(&mut this.finished, item);
                            }
                        }
                        Err(e) => this.error = Some(e),
                    }
                }
                this.more = more;
                cx.notify();
            },
        );
    }

    /// `useLiveMatches`
    fn check_play(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<String> = self
            .open
            .iter()
            .filter(|x| data::status(x) == "Running")
            .map(|x| data::id(x).to_owned())
            .collect();
        if ids.is_empty() {
            self.play.clear();
            cx.notify();
            return;
        }
        let paths = ids
            .iter()
            .map(|i| Tc::Matches(data::tref(&self.server, i)))
            .collect();
        data::get_all(
            &self.state,
            cx,
            paths,
            move |this: &mut Self, answers, cx| {
                let mut next = HashMap::new();
                for (id, a) in ids.into_iter().zip(answers) {
                    if let Ok(v) = a {
                        let real: Vec<Value> = data::list_of(&v, "matches")
                            .into_iter()
                            .filter(|m| {
                                !(s(m, "status") == Some("Done")
                                    && !(s(m, "a").is_some() && s(m, "b").is_some()))
                            })
                            .collect();
                        next.insert(
                            id,
                            Play {
                                live: real
                                    .iter()
                                    .filter(|m| s(m, "status") == Some("Running"))
                                    .count(),
                                played: real
                                    .iter()
                                    .filter(|m| s(m, "status") == Some("Done"))
                                    .count(),
                                total: real.len(),
                            },
                        );
                    }
                }
                this.play = next;
                cx.notify();
            },
        );
    }

    fn items(&self) -> Vec<&Value> {
        self.open.iter().chain(self.finished.iter()).collect()
    }

    fn count(&self, kind: ListKind) -> usize {
        self.items()
            .iter()
            .filter(|x| data::list_kind(data::status(x)) == kind)
            .count()
    }
}

/// `canManageTournaments`: Manage Tournaments (bit 51) or Manage Server.
pub fn can_manage(state: &AppState, server: &str) -> bool {
    if !state.store.servers.contains_key(server) {
        return false;
    }
    let bits = zrzur_core::permissions::server_permissions(&state.store, server);
    let tournaments = 1u64 << 51;
    bits & tournaments == tournaments
        || zrzur_core::permissions::has(bits, zrzur_core::permissions::Permission::ManageServer)
}

impl Render for TournamentList {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let enabled = self
            .state
            .read(cx)
            .store
            .servers
            .get(&self.server)
            .map(|sv| sv.tournaments.as_ref().is_some_and(|x| x.enabled));
        if enabled.is_some() && enabled != self.enabled_seen && !self.loading {
            if self.enabled_seen.is_some() {
                self.reload(cx);
            }
            self.enabled_seen = enabled;
        }
        let p = crate::ui::colors(cx);
        let st = self.state.read(cx);
        let organiser = can_manage(st, &self.server);
        let this = cx.entity().downgrade();
        let max_active = self.perks.get("tournaments_active").and_then(Value::as_i64);
        let level = self
            .perks
            .get("level")
            .and_then(Value::as_i64)
            .unwrap_or(data::TOP_LEVEL);
        let active = self
            .items()
            .iter()
            .filter(|x| data::list_kind(data::status(x)) != ListKind::Finished)
            .count() as i64;
        let at_limit = max_active.is_some_and(|m| active >= m);
        // turned off in this server: nothing to make or to try again here,
        // only the switch in the server's settings
        let off = self.error.as_ref().is_some_and(Fail::disabled);

        let mut shown: Vec<Value> = self
            .items()
            .into_iter()
            .filter(|x| data::list_kind(data::status(x)) == self.tab)
            .cloned()
            .collect();
        let finished = self.tab == ListKind::Finished;
        shown.sort_by(|a, b| {
            let (x, y) = (
                at(a, "starts_at").unwrap_or(0),
                at(b, "starts_at").unwrap_or(0),
            );
            if finished { y.cmp(&x) } else { x.cmp(&y) }
        });

        // the header: title, tabs, then New tournament
        let mut tabs = super::super::list_tabs();
        for (kind, label, key) in [
            (ListKind::Upcoming, t("Upcoming").into_owned(), "upcoming"),
            (
                ListKind::Live,
                t_ctx("tournament status", "Live").into_owned(),
                "live",
            ),
            (
                ListKind::Finished,
                t_ctx("tournament list", "Finished").into_owned(),
                "finished",
            ),
        ] {
            let count = self.count(kind);
            let this = this.clone();
            let count_label = if kind == ListKind::Finished && self.more {
                format!("{}+", labels::number(count as i64))
            } else {
                labels::number(count as i64)
            };
            tabs = tabs.child(
                super::super::list_tab(format!("tournaments-tab-{key}"), label, self.tab == kind)
                    .when(count > 0, |d| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(tok::fg_muted())
                                .child(count_label),
                        )
                    })
                    .on_click(move |_, _, cx| {
                        let _ = this.update(cx, |v, cx| v.set_tab(kind, cx));
                    }),
            );
        }
        let server = self.server.clone();
        let create = {
            let st = self.state.clone();
            let server = server.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut gpui::App| {
                super::form::open(window, cx, &st, &server, None)
            }
        };
        // the head of the events page
        let new_button = (organiser && !off).then(|| {
            sp::icon_button(
                &p,
                "tournaments-new",
                gpui_kit_assets::IconName::Plus,
                t("New tournament").into_owned(),
                Variant::Filled,
            )
            .when(at_limit, |b| b.opacity(0.5))
            .when(!at_limit, |b| b.on_click(create.clone()))
            .into_any_element()
        });
        let header = super::super::head_with_tabs(
            kit::page_header("trophy")
                .child(super::super::title("trophy", t("Tournaments").into_owned())),
            tabs,
            new_button.into_iter().collect(),
        );

        let mut body = v_flex().w_full().flex_grow(1.).gap(px(20.));
        if organiser && at_limit {
            body = body.child(
                parts::problem()
                    .child(crate::ui::dir_text::says(crate::ui::tf(
                        "This server is running as many tournaments as its level allows ({0}). Finish or cancel one to start another.",
                        &[max_active.unwrap_or(0).into()],
                    )))
                    .when(level < data::TOP_LEVEL, |d| {
                        d.child(parts::level_lock(&self.state, Some(server.clone()), data::TOP_LEVEL))
                    }),
            );
        }
        if let Some(e) = &self.error {
            let this = this.clone();
            body = body.child(if off {
                // switched off is not an error: the page's quiet empty state
                let (st, sv) = (self.state.clone(), server.clone());
                kit::centered(kit::empty_state(
                    kit::Art::Communities,
                    t("Tournaments are turned off in this server.").into_owned(),
                    None,
                    organiser.then(|| {
                        sp::button(
                            &p,
                            "tournaments-turn-on",
                            t("Server settings").into_owned(),
                            Variant::Tonal,
                        )
                        .on_click(move |_, window, cx| {
                            parts::open_server_settings(&st, &sv, "tournaments", window, cx)
                        })
                        .into_any_element()
                    }),
                ))
            } else {
                parts::problem()
                    .child(parts::error_line(&self.state, e, Some(server.clone())))
                    .child(
                        sp::button(
                            &p,
                            "tournaments-retry",
                            t("Try again").into_owned(),
                            Variant::Tonal,
                        )
                        .on_click(move |_, _, cx| {
                            let _ = this.update(cx, |v, cx| v.reload(cx));
                        }),
                    )
            });
        }
        if off {
            // the line above says it all
        } else if !self.loaded {
            body = body.child(super::super::skeletons());
        } else if shown.is_empty() {
            let title = match self.tab {
                ListKind::Upcoming => t("No tournaments coming up."),
                ListKind::Live => t("No tournament is being played right now."),
                ListKind::Finished => t("No finished tournaments yet."),
            };
            let invite = organiser && self.tab == ListKind::Upcoming && !at_limit;
            body = body.child(kit::centered(parts::empty_state(
                "trophy",
                title.into_owned(),
                invite.then(|| t("Set one up: registration, check-in, the bracket and the match rooms all run here.").into_owned()),
                invite.then(|| {
                    sp::button(&p, "tournaments-empty-new", t("New tournament").into_owned(), Variant::Filled)
                        .on_click(create.clone())
                        .into_any_element()
                }),
            )));
        } else {
            // (lane events) `Cards`: a real grid, as many 320+ columns as fit,
            // the cards of a row equally high, a last odd card one column wide
            let w = self.grid_w.get();
            let columns = if w <= 0. {
                2
            } else {
                (((w + 12.) / (320. + 12.)).floor() as usize).max(1)
            };
            let measure = self.grid_w.clone();
            let mut grid = v_flex().relative().w_full().gap(px(12.)).child(
                gpui::canvas(
                    move |b, window, cx| {
                        let w: f32 = b.size.width.into();
                        if (measure.get() - w).abs() > 0.5 {
                            measure.set(w);
                            crate::ui::kit::remeasure::redraw(window, cx);
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            );
            for chunk in shown.chunks(columns) {
                let mut row = hrow().w_full().items_stretch().gap(px(12.));
                for item in chunk {
                    let id = data::id(item).to_owned();
                    let st = self.state.clone();
                    let server = server.clone();
                    row = row.child(v_flex().flex_1().flex_basis(px(0.)).min_w_0().child(
                        tournament_card(
                            st.read(cx),
                            item,
                            self.play.get(&id).copied(),
                            None,
                            move |_, cx| super::open_tournament(&st, &server, &id, cx),
                        ),
                    ));
                }
                for _ in chunk.len()..columns {
                    row = row.child(div().flex_1().flex_basis(px(0.)));
                }
                grid = grid.child(row);
            }
            body = body.child(grid);
            if finished && self.more {
                let this = this.clone();
                let last = self.finished.last().map(|x| data::id(x).to_owned());
                body = body.child(
                    div().child(
                        sp::button(
                            &p,
                            "tournaments-more",
                            t("Show more").into_owned(),
                            Variant::Tonal,
                        )
                        .when(!self.loading, |b| {
                            b.on_click(move |_, _, cx| {
                                let last = last.clone();
                                let _ = this.update(cx, |v, cx| v.load_finished(last, cx));
                            })
                        }),
                    ),
                );
            }
        }

        super::super::page()
            .child(header)
            .child(super::super::body("tournaments-body", body))
    }
}

/// `TournamentCard`: the game's art, its name, status, when, format,
/// places, team size, region, the server (Discover) and the prize.
pub fn tournament_card(
    state: &AppState,
    item: &Value,
    play: Option<Play>,
    server_name: Option<String>,
    on_open: impl Fn(&mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let status = data::status(item).to_owned();
    let max = data::n(item, "max_participants");
    let places = match item.get("participant_count").and_then(Value::as_i64) {
        None => zrzur_i18n::t_args(
            "{max, plural, one {# place} other {# places}}",
            &[("max", max.into())],
        ),
        Some(taken) => zrzur_i18n::t_args(
            "{0} of {max, plural, one {# place} other {# places}}",
            &[("0", labels::number(taken).into()), ("max", max.into())],
        ),
    };
    let fact = |icon: Option<&str>, text: String| {
        hrow()
            .items_center()
            .gap(px(4.))
            .when_some(icon, |d, i| d.child(kit::icon(i, 14., tok::fg_muted())))
            .child(text)
    };
    let mut facts = hrow()
        .flex_wrap()
        .gap_x(px(12.))
        .gap_y(px(4.))
        .text_size(px(13.))
        .line_height(px(18.))
        .text_color(tok::fg_secondary());
    match play.filter(|_| status == "Running") {
        Some(pl) => {
            facts = facts.child(fact(
                Some("squares-four"),
                crate::ui::tf(
                    "{0} of {1} matches played",
                    &[
                        labels::number(pl.played as i64).into(),
                        labels::number(pl.total as i64).into(),
                    ],
                ),
            ))
        }
        None => facts = facts.child(fact(Some("calendar"), labels::starts(item))),
    }
    facts = facts.child(fact(
        None,
        labels::format(s(item, "format").unwrap_or_default()),
    ));
    facts = facts.child(fact(Some("users"), places));
    let team = data::n(item, "team_size");
    if team > 1 {
        facts = facts.child(fact(None, crate::ui::tf("Teams of {0}", &[team.into()])));
    }
    let region = s(item, "region").unwrap_or("All");
    if region != "All" {
        facts = facts.child(fact(Some("globe"), labels::region(region)));
    }
    if let Some(sn) = server_name {
        facts = facts.child(fact(Some("users-three"), sn));
    }
    let name = s(item, "name").unwrap_or_default().to_owned();
    let game = data::game_name(item);
    let prize = s(item, "prize")
        .filter(|x| !x.is_empty())
        .map(str::to_owned);
    hrow()
        .id(SharedString::from(format!(
            "tournament-card-{}",
            data::id(item)
        )))
        // (lane events) fills its grid cell: the cards of a row equally high
        .flex_1()
        .items_start()
        .gap(px(14.))
        .p(px(16.))
        .rounded(px(crate::ui::kit::shape::card()))
        .bg(tok::box_bg())
        .border_1()
        .border_color(tok::card_border())
        .shadow(kit::card_lift())
        .hover(|d| d.bg(tok::card_bg_hover()))
        .cursor_pointer()
        .on_click(move |_, window, cx| on_open(window, cx))
        .child(parts::game_art(state, item, 56., 12.))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(4.))
                .child(
                    hrow()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            kit::auto_dir(&game)
                                .flex_1()
                                .min_w_0()
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tok::fg_muted()),
                        )
                        .child(parts::status_chip(
                            &status,
                            labels::status(&status),
                            play.map(|p| p.live > 0),
                        )),
                )
                .child(
                    kit::auto_dir(&name)
                        .text_size(px(16.))
                        .line_height(px(22.))
                        .font_weight(FontWeight(650.))
                        .text_color(tok::fg_primary()),
                )
                .child(facts)
                .when_some(prize, |d, prize| {
                    d.child(
                        hrow()
                            .items_center()
                            .gap(px(4.))
                            .text_size(px(13.))
                            .text_color(parts::gold())
                            .child(kit::icon("medal", 14., parts::gold()))
                            .child(prize),
                    )
                }),
        )
        .into_any_element()
}
