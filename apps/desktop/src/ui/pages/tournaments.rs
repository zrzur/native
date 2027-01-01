//! (lane pages) `tournaments/TournamentsPage.tsx`: the tournaments of a
//! server, `/server/:server/tournaments/:a?/:b?/:c?`. No `a`: the list;
//! `a` a tournament (`b` a tab, or `matches` and `c` a match); `new` and
//! `<t>/edit` open the form's card (`tournaments/form.rs`) over it. The parts live in
//! `tournaments/`.

mod bracket;
pub mod data;
pub mod detail;
mod entry;
mod evidence;
pub mod form;
pub mod labels;
pub mod list;
mod match_extras;
mod match_view;
mod organiser;
pub mod parts;
pub mod public;

#[allow(unused_imports)]
use gpui::StyledImage as _;
use gpui::prelude::*;
use gpui::{
    AnyElement, AppContext, Context, Entity, IntoElement, ParentElement, Render, Window, div,
};
use zrzur_i18n::t;

use crate::state::{AppState, Route};

pub struct Page {
    state: Entity<AppState>,
    /// the list of the server shown last
    list: Option<(String, Entity<list::TournamentList>)>,
    /// the tournament shown last
    detail: Option<((String, String), Entity<detail::Detail>)>,
}

impl Page {
    pub fn new(state: Entity<AppState>, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            state,
            list: None,
            detail: None,
        }
    }

    /// Development commands: `tournaments <server|.> [a] [b] [c]`,
    /// `tournaments-tab <upcoming|live|finished>`,
    /// `tournament-tab <road|bracket|matches|participants|manage|log|standings>`,
    /// `tournament-reload`.
    pub fn dev(&mut self, name: &str, arg: &str, cx: &mut Context<Self>) -> bool {
        let words: Vec<String> = arg.split_whitespace().map(str::to_owned).collect();
        match name {
            "tournaments" => {
                let server = match words.first().map(String::as_str) {
                    Some(".") | None => self.state.read(cx).current_server().map(str::to_owned),
                    Some(id) => Some(id.to_owned()),
                };
                if let Some(server) = server {
                    let path = words.iter().skip(1).take(3).cloned().collect();
                    self.state.update(cx, |s, cx| {
                        s.navigate(Route::ServerTournaments { server, path }, cx)
                    });
                }
                true
            }
            "tournaments-tab" => {
                let kind = match words.first().map(String::as_str) {
                    Some("live") => data::ListKind::Live,
                    Some("finished") => data::ListKind::Finished,
                    _ => data::ListKind::Upcoming,
                };
                if let Some((_, l)) = &self.list {
                    l.update(cx, |l, cx| l.set_tab(kind, cx));
                }
                true
            }
            "tournament-tab" => {
                if let (Some((_, d)), Some(tab)) = (
                    &self.detail,
                    words.first().and_then(|w| detail::Tab::parse(w)),
                ) {
                    d.update(cx, |d, cx| d.set_tab(tab, cx));
                }
                true
            }
            // `tournament-form <submit|name|game|format|veto|commentary|question> [value]`
            "tournament-form" => {
                if let Some(f) = form::current(cx) {
                    let what = words.first().cloned().unwrap_or_default();
                    let value = words.iter().skip(1).cloned().collect::<Vec<_>>().join(" ");
                    // (lane pagesx) a lane app is seldom the active window: fall back to the first one
                    if let Some(handle) =
                        cx.active_window().or_else(|| cx.windows().first().copied())
                    {
                        let _ = handle.update(cx, move |_, window, cx| {
                            f.update(cx, |f, cx| f.dev(&what, &value, window, cx))
                        });
                    }
                }
                true
            }
            // (lane features) `tournament-act <open|checkin|start|finish|register|checkin-me>`
            "tournament-act" => {
                if let (Some((_, d)), Some(what)) = (&self.detail, words.first()) {
                    let what = what.clone();
                    d.update(cx, |d, cx| d.dev_act(&what, cx));
                }
                true
            }
            // (lane pagesx) `tournament-scroll <px>`: look further down the page
            "tournament-scroll" => {
                if let Some((_, d)) = &self.detail {
                    let y = words
                        .first()
                        .and_then(|w| w.parse::<f32>().ok())
                        .unwrap_or(0.);
                    d.update(cx, |d, cx| {
                        d.extras
                            .scroll
                            .set_offset(gpui::point(gpui::px(0.), gpui::px(-y)));
                        cx.notify();
                    });
                }
                true
            }
            // (lane core) `tournament-match <n>`: open the n-th match (0 first, not a bye)
            "tournament-match" => {
                if let Some((_, d)) = &self.detail {
                    let at = words
                        .first()
                        .and_then(|w| w.parse::<usize>().ok())
                        .unwrap_or(0);
                    let opener = d.read(cx).opener();
                    let id = d
                        .read(cx)
                        .matches
                        .as_ref()
                        .and_then(|l| l.iter().filter(|m| !data::is_bye(m)).nth(at))
                        .map(|m| data::id(m).to_owned());
                    if let Some(id) = id {
                        opener(&id, cx);
                    }
                }
                true
            }
            // (lane events) `tournament-nth <n> [tab]`: open the n-th tournament of the tab shown
            "tournament-nth" => {
                let n = words
                    .first()
                    .and_then(|w| w.parse::<usize>().ok())
                    .unwrap_or(0);
                if let Some((server, l)) = &self.list
                    && let Some(id) = l.read(cx).nth_id(n)
                {
                    let path = std::iter::once(id).chain(words.get(1).cloned()).collect();
                    let server = server.clone();
                    self.state.update(cx, |s, cx| {
                        s.navigate(Route::ServerTournaments { server, path }, cx)
                    });
                }
                true
            }
            // (lane events) `tournament-calendar <toggle|ics>`
            "tournament-calendar" => {
                if let Some((_, d)) = &self.detail {
                    let what = words.first().cloned().unwrap_or_default();
                    d.update(cx, |d, cx| d.dev_calendar(&what, cx));
                }
                true
            }
            // (lane events) `tournament-first [tab]`: open the first tournament of the list shown
            "tournament-first" => {
                if let Some((server, l)) = &self.list
                    && let Some(id) = l.read(cx).first_id()
                {
                    let path = std::iter::once(id).chain(words.first().cloned()).collect();
                    let server = server.clone();
                    self.state.update(cx, |s, cx| {
                        s.navigate(Route::ServerTournaments { server, path }, cx)
                    });
                }
                true
            }
            "tournament-reload" => {
                if let Some((_, d)) = &self.detail {
                    d.update(cx, |d, cx| d.reload(cx));
                }
                true
            }
            _ => false,
        }
    }

    fn list_of(&mut self, server: &str, cx: &mut Context<Self>) -> Entity<list::TournamentList> {
        if let Some((s, l)) = &self.list
            && s == server
        {
            return l.clone();
        }
        let state = self.state.clone();
        let server_s = server.to_owned();
        let l = cx.new(|cx| list::TournamentList::new(state, server_s, cx));
        self.list = Some((server.to_owned(), l.clone()));
        l
    }

    fn detail_of(
        &mut self,
        server: &str,
        id: &str,
        cx: &mut Context<Self>,
    ) -> Entity<detail::Detail> {
        if let Some(((s, i), d)) = &self.detail
            && s == server
            && i == id
        {
            return d.clone();
        }
        let state = self.state.clone();
        let (server_s, id_s) = (server.to_owned(), id.to_owned());
        let d = cx.new(|cx| detail::Detail::new(state, server_s, id_s, cx));
        self.detail = Some(((server.to_owned(), id.to_owned()), d.clone()));
        d
    }
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (route, on) = {
            let s = self.state.read(cx);
            (
                crate::ui::tabs::route_for(cx.entity_id(), s),
                s.config.as_ref().is_none_or(|c| c.feature("tournaments")),
            )
        };
        let Route::ServerTournaments { server, path } = route else {
            return super::page().into_any_element();
        };
        if !on {
            // `TournamentsOff`: the instance has no tournaments
            return super::page()
                .child(div().p(gpui::px(24.)).child(parts::empty_state(
                    "trophy",
                    t("Tournaments").into_owned(),
                    None,
                    None,
                )))
                .into_any_element();
        }
        // the form: `new`, or `<t>/edit`
        let editing = match (
            path.first().map(String::as_str),
            path.get(1).map(String::as_str),
        ) {
            (Some("new"), _) => Some(None),
            (Some(id), Some("edit")) if !id.is_empty() => Some(Some(id.to_owned())),
            _ => None,
        };
        if let Some(editing) = editing {
            // a link to the form: the list or the tournament opens, with the
            // card over it
            let (st, server) = (self.state.clone(), server.clone());
            window.defer(cx, move |window, cx| {
                let path = editing.clone().into_iter().collect();
                st.update(cx, |s, cx| {
                    s.navigate(
                        Route::ServerTournaments {
                            server: server.clone(),
                            path,
                        },
                        cx,
                    )
                });
                form::open(window, cx, &st, &server, editing);
            });
        }
        let a = path
            .first()
            .map(String::as_str)
            .filter(|a| !a.is_empty() && *a != "new");
        let content: AnyElement = match a {
            None => {
                self.detail = None;
                self.list_of(&server, cx).into_any_element()
            }
            Some(id) => {
                let d = self.detail_of(&server, id, cx);
                let (b, c) = (path.get(1).cloned(), path.get(2).cloned());
                let (match_id, tab) = match b.as_deref() {
                    Some("matches") if c.is_some() => (c, None),
                    Some("edit") => (None, None),
                    _ => (None, b),
                };
                d.update(cx, |d, cx| d.set_place(match_id, tab, cx));
                d.into_any_element()
            }
        };
        content
    }
}

/// `tournamentHref`: opens a tournament's page.
pub fn open_tournament(state: &Entity<AppState>, server: &str, id: &str, cx: &mut gpui::App) {
    // (lane pagesx) `tournamentHref`: outside the server, its public page
    let route = if state.read(cx).store.servers.contains_key(server) {
        crate::state::Route::ServerTournaments {
            server: server.to_owned(),
            path: vec![id.to_owned()],
        }
    } else {
        crate::state::Route::PublicTournament { id: id.to_owned() }
    };
    state.update(cx, |s, cx| s.navigate(route, cx));
}
