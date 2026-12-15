//! (lane pages) `tournaments/TournamentsPage.tsx`: the tournaments of a
//! server, `/server/:server/tournaments/:a?/:b?/:c?`. No `a`: the list;
//! `a` a tournament (`b` a tab, or `matches` and `c` a match); `new` and
//! `<t>/edit` the form (not ported yet: they show the list or the
//! tournament). The parts live in `tournaments/`.

mod bracket;
pub mod data;
pub mod detail;
mod entry;
pub mod labels;
pub mod list;
mod match_view;
mod organiser;
pub mod parts;

#[allow(unused_imports)]
use gpui::StyledImage as _;
use gpui::prelude::*;
use gpui::{AnyElement, AppContext, Context, Entity, IntoElement, ParentElement, Render, Window, div};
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
                    self.state.update(cx, |s, cx| s.navigate(Route::ServerTournaments { server, path }, cx));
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
                if let (Some((_, d)), Some(tab)) = (&self.detail, words.first().and_then(|w| detail::Tab::parse(w))) {
                    d.update(cx, |d, cx| d.set_tab(tab, cx));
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

    fn detail_of(&mut self, server: &str, id: &str, cx: &mut Context<Self>) -> Entity<detail::Detail> {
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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (route, on) = {
            let s = self.state.read(cx);
            (s.route.clone(), s.config.as_ref().is_none_or(|c| c.feature("tournaments")))
        };
        let Route::ServerTournaments { server, path } = route else {
            return super::page().into_any_element();
        };
        if !on {
            // `TournamentsOff`: the instance has no tournaments
            return super::page()
                .child(
                    div()
                        .p(gpui::px(24.))
                        .child(parts::empty_state("trophy", t("Tournaments").into_owned(), None, None)),
                )
                .into_any_element();
        }
        let a = path.first().map(String::as_str).filter(|a| !a.is_empty() && *a != "new");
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
    let route = crate::state::Route::ServerTournaments {
        server: server.to_owned(),
        path: vec![id.to_owned()],
    };
    state.update(cx, |s, cx| s.navigate(route, cx));
}
