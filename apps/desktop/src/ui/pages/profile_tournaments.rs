//! (lane pagesx) `src/interface/tournaments/ProfileTournaments.tsx`:
//! tournaments a person took part in and the ones they won, trophies of the
//! server that ran them. The server sends only what the viewer may see.
//! A profile view holds one [`ProfileTournaments`] per person and draws it
//! as a section (`full`: every entry; the card shows three).

use gpui::{
    AppContext as _, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
    px,
};
use gpui_component::{WindowExt as _, v_flex};
use serde_json::Value;
use zrzur_i18n::t;

use super::tournaments::labels;
use crate::state::AppState;
use crate::ui::home_kit::tok;
use crate::ui::profile::sections::{chip, row, section};

/// `ON_CARD`
const ON_CARD: usize = 3;

#[derive(Clone, Default)]
struct Entry {
    tournament: String,
    server: Option<String>,
    name: String,
    game: Option<String>,
    status: Option<String>,
    result: Option<String>,
    champion: bool,
    mvp: bool,
    team: Option<String>,
}

/// `profileOf`
fn read(item: &Value) -> Entry {
    let tv = item
        .get("tournament")
        .filter(|v| v.is_object())
        .cloned()
        .unwrap_or(Value::Null);
    let pv = item
        .get("participant")
        .filter(|v| v.is_object())
        .cloned()
        .unwrap_or(Value::Null);
    let st = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
    Entry {
        tournament: item
            .get("tournament")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| st(&tv, "_id"))
            .unwrap_or_default(),
        server: st(&tv, "server").or_else(|| st(&pv, "server")),
        name: st(&tv, "name").unwrap_or_default(),
        game: tv
            .pointer("/game/name")
            .and_then(Value::as_str)
            .map(str::to_owned),
        status: st(&tv, "status"),
        result: st(&pv, "status"),
        champion: item.get("champion").and_then(Value::as_bool) == Some(true),
        mvp: item.get("mvp").and_then(Value::as_bool) == Some(true),
        team: if tv.get("team_size").and_then(Value::as_i64).unwrap_or(1) > 1 {
            st(&pv, "name")
        } else {
            None
        },
    }
}

pub struct ProfileTournaments {
    state: Entity<AppState>,
    full: bool,
    entries: Vec<Entry>,
    trophies: Vec<Entry>,
}

impl ProfileTournaments {
    pub fn new(state: Entity<AppState>, user: String, full: bool, cx: &mut Context<Self>) -> Self {
        // `tournamentsAvailable`
        if state
            .read(cx)
            .config
            .as_ref()
            .is_some_and(|c| c.feature("tournaments"))
        {
            crate::ui::api_call(
                &state,
                cx,
                move |api| async move { api.home_user_tournaments(&user).await },
                |this: &mut Self, r, cx| {
                    if let Ok(v) = r {
                        let list = |k: &str| {
                            v.get(k)
                                .and_then(Value::as_array)
                                .map(|a| a.iter().map(read).collect())
                                .unwrap_or_default()
                        };
                        this.entries = list("entries");
                        this.trophies = list("trophies");
                        cx.notify();
                    }
                },
            );
        }
        Self {
            state,
            full,
            entries: vec![],
            trophies: vec![],
        }
    }

    /// For a profile view: `cx.new(|cx| ProfileTournaments::new(...))`.
    pub fn create(
        state: &Entity<AppState>,
        user: &str,
        full: bool,
        cx: &mut gpui::App,
    ) -> Entity<Self> {
        let (state, user) = (state.clone(), user.to_owned());
        cx.new(|cx| Self::new(state, user, full, cx))
    }

    fn open(state: &Entity<AppState>, e: &Entry, window: &mut Window, cx: &mut gpui::App) {
        let Some(server) = e.server.clone() else {
            return;
        };
        if e.tournament.is_empty() {
            return;
        }
        // `onClose`: a card or a profile dialog closes first
        window.close_dialog(cx);
        super::tournaments::open_tournament(state, &server, &e.tournament, cx);
    }
}

impl Render for ProfileTournaments {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        if self.entries.is_empty() && self.trophies.is_empty() {
            return div().into_any_element();
        }
        let entries: Vec<Entry> = if self.full {
            self.entries.clone()
        } else {
            self.entries.iter().take(ON_CARD).cloned().collect()
        };
        let mut sec = section(Some(t("Tournaments").into_owned()));
        if !self.trophies.is_empty() {
            let mut wrap = row().flex_wrap().gap(px(6.));
            for (i, trophy) in self.trophies.iter().enumerate() {
                let label = if trophy.champion || !trophy.mvp {
                    trophy.name.clone()
                } else {
                    crate::ui::tf("MVP · {0}", &[crate::ui::arg(trophy.name.clone())])
                };
                let (st, e) = (self.state.clone(), trophy.clone());
                wrap = wrap.child(
                    chip()
                        .id(SharedString::from(format!("trophy-{i}")))
                        .when(trophy.server.is_some(), |d| {
                            d.cursor_pointer()
                                .on_click(move |_, window, cx| Self::open(&st, &e, window, cx))
                        })
                        .child(crate::ui::menus::icons::icon(
                            if trophy.champion { "trophy" } else { "star" },
                            14.,
                            tok::warning(),
                        ))
                        .child(div().min_w_0().truncate().child(label)),
                );
            }
            sec = sec.child(wrap);
        }
        if !entries.is_empty() {
            let mut list = v_flex().gap(px(2.));
            for (i, e) in entries.iter().enumerate() {
                let result = if e.champion {
                    Some(t("Champion").into_owned())
                } else if e.mvp {
                    Some(t("MVP").into_owned())
                } else if let Some(r) = &e.result {
                    Some(labels::participant_status(r))
                } else {
                    e.status.as_deref().map(labels::status)
                };
                let (st, en) = (self.state.clone(), e.clone());
                let mut words = row()
                    .flex_wrap()
                    .items_baseline()
                    .gap_x(px(8.))
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(e.name.clone()),
                    );
                if let Some(g) = &e.game {
                    words = words.child(
                        div()
                            .text_size(px(12.))
                            .text_color(tok::fg_secondary())
                            .child(g.clone()),
                    );
                }
                if let Some(team) = &e.team {
                    words = words.child(
                        div()
                            .text_size(px(12.))
                            .text_color(tok::fg_secondary())
                            .child(crate::ui::modals::plain(&crate::ui::tf(
                                "Team <0>{0}</0>",
                                &[crate::ui::arg(team.clone())],
                            ))),
                    );
                }
                list = list.child(
                    row()
                        .id(SharedString::from(format!("profile-tournament-{i}")))
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .min_h(px(36.))
                        .py(px(4.))
                        .px(px(8.))
                        .mx(px(-8.))
                        .rounded(px(8.))
                        .text_size(px(13.))
                        .text_color(tok::fg_primary())
                        .when(e.server.is_some(), |d| {
                            d.cursor_pointer()
                                .hover(|d| d.bg(tok::nav_hover()))
                                .on_click(move |_, window, cx| Self::open(&st, &en, window, cx))
                        })
                        .child(words)
                        .when_some(result, |d, r| {
                            d.child(
                                div()
                                    .flex_none()
                                    .text_size(px(12.))
                                    .when(e.champion, |d| d.font_weight(FontWeight::SEMIBOLD))
                                    .when(!e.champion, |d| d.text_color(tok::fg_secondary()))
                                    .child(r),
                            )
                        }),
                );
            }
            sec = sec.child(list);
        }
        sec.into_any_element()
    }
}
