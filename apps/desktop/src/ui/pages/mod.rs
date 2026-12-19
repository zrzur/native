//! (lane pages) The in-app pages reachable from the app that are not chat,
//! settings or Home: a server's events and your events, the badge guide,
//! the notice centre. Ported from `src/interface/{events,badgeGuide,common}`
//! and `components/app/interface/support`.
//!
//! The shell draws [`Pages`] for every route [`owns`] says is ours.

pub mod activity_intro;
pub mod ad_label;
pub mod art_rule;
pub mod applications;
pub mod badge_data;
pub mod badges;
pub mod browse;
pub mod calendar;
pub mod commentary_strip;
pub mod design_bits;
pub mod designs;
pub mod developers;
pub mod device_menu;
pub mod event_links;
pub mod event_side;
pub mod events;
pub mod game_join_notices;
pub mod leagues;
pub mod loading_screen;
pub mod live_profiles;
pub mod lobby;
pub mod official_server_link;
pub mod perks;
pub mod profile_tournaments;
pub mod relative;
pub mod server_home;
pub mod server_rows;
pub mod service_return;
pub mod support;
pub mod teams_off;
pub mod tickets;
pub mod tournament_bits;
pub mod tournament_discover_card;
pub mod tournament_system;
pub mod tournaments;
pub mod video;

use gpui::{
    AnyElement, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;

use super::home_kit::{hrow, tok};
use crate::state::{AppState, Route, StateEvent};

/// Whether a route is drawn by [`Pages`].
pub fn owns(route: &Route) -> bool {
    matches!(
        route,
        Route::ServerEvents { .. }
            | Route::MyEvents
            | Route::Badges
            | Route::ServerTournaments { .. }
            | Route::Leagues { .. }
            | Route::Designs { .. }
            | Route::ServerApplications { .. }
            | Route::Lobby { .. }
            | Route::Developers { .. }
            | Route::Browse { .. }
            | Route::Video { .. }
            | Route::EventLink { .. }
            | Route::EventInvitation { .. }
            | Route::ConnectionReturn { .. }
            | Route::PublicTournament { .. }
            | Route::DiscordMove
    )
}

/// All pages of this lane, one entity for the shell to hold.
pub struct Pages {
    state: Entity<AppState>,
    events: Entity<events::EventsPage>,
    my_events: Entity<events::MyEventsPage>,
    badges: Entity<badges::BadgeGuide>,
    tournaments: Entity<tournaments::Page>,
    leagues: Entity<leagues::Page>,
    designs: Entity<designs::Page>,
    applications: Entity<applications::Page>,
    lobby: Entity<lobby::Page>,
    developers: Entity<developers::Page>,
    browse: Entity<browse::Page>,
    video: Entity<video::Page>,
    event_link: Entity<event_links::LinkPage>,
}

impl Pages {
    /// (lane voicex) this set and its pages, for `tabs::set_place_route`
    /// (a copy in split view's side or a Screen layout part)
    pub fn place_ids(&self, own: gpui::EntityId) -> Vec<gpui::EntityId> {
        vec![
            own,
            self.events.entity_id(),
            self.my_events.entity_id(),
            self.badges.entity_id(),
            self.tournaments.entity_id(),
            self.leagues.entity_id(),
            self.designs.entity_id(),
            self.applications.entity_id(),
            self.lobby.entity_id(),
            self.developers.entity_id(),
            self.browse.entity_id(),
            self.video.entity_id(),
            self.event_link.entity_id(),
        ]
    }

    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, state, cx| {
            // the Events row of the server on screen loads its list
            let server = state.read(cx).current_server().map(str::to_owned);
            if let Some(server) = server {
                events::prefetch(&state, &server, cx);
            }
            cx.notify()
        })
        .detach();
        cx.subscribe(&state, |this: &mut Self, _, ev: &StateEvent, cx| {
            if let StateEvent::Dev(d) = ev {
                this.dev(&d.name, &d.arg, cx);
            }
        })
        .detach();
        let events = cx.new(|cx| events::EventsPage::new(state.clone(), window, cx));
        let my_events = cx.new(|cx| events::MyEventsPage::new(state.clone(), window, cx));
        let badges = cx.new(|cx| badges::BadgeGuide::new(state.clone(), window, cx));
        Self {
            tournaments: cx.new(|cx| tournaments::Page::new(state.clone(), window, cx)),
            leagues: cx.new(|cx| leagues::Page::new(state.clone(), window, cx)),
            designs: cx.new(|cx| designs::Page::new(state.clone(), window, cx)),
            applications: cx.new(|cx| applications::Page::new(state.clone(), window, cx)),
            lobby: cx.new(|cx| lobby::Page::new(state.clone(), window, cx)),
            developers: cx.new(|cx| developers::Page::new(state.clone(), window, cx)),
            browse: cx.new(|cx| browse::Page::new(state.clone(), window, cx)),
            video: cx.new(|cx| video::Page::new(state.clone(), window, cx)),
            event_link: cx.new(|cx| event_links::LinkPage::new(state.clone(), window, cx)),
            state,
            events,
            my_events,
            badges,
        }
    }

    /// Development commands (debug builds):
    /// `events <server|.> [event]`, `events-force [off]`, `my-events`, `badges [badge]`,
    /// `events-tab <upcoming|mine|calendar|past|drafts>`, `my-events-tab <mine|all>`.
    fn dev(&mut self, name: &str, arg: &str, cx: &mut Context<Self>) {
        // a server page asked for with `.` (or nothing) while no server is on
        // screen: the first server you are in
        let fixed;
        let arg = if matches!(name, "tournaments" | "lobby" | "applications" | "apply") {
            let mut parts: Vec<&str> = arg.split_whitespace().collect();
            if parts.first().is_none_or(|p| *p == ".") {
                let s = self.state.read(cx);
                let server = s.current_server().map(str::to_owned).or_else(|| {
                    let mut ids: Vec<&String> = s.store.servers.keys().collect();
                    ids.sort();
                    ids.first().map(|id| (*id).clone())
                });
                if let Some(server) = server {
                    if parts.is_empty() {
                        parts.push(".");
                    }
                    fixed = std::iter::once(server.as_str()).chain(parts.iter().skip(1).copied()).collect::<Vec<_>>().join(" ");
                    fixed.as_str()
                } else {
                    arg
                }
            } else {
                arg
            }
        } else {
            arg
        };
        let mut it = arg.split_whitespace();
        let first = it.next().map(str::to_owned);
        let second = it.next().map(str::to_owned);
        let state = self.state.clone();
        match name {
            "events" => {
                let server = match first.as_deref() {
                    // the server on screen, else the first one you are in
                    Some(".") | None => {
                        let s = state.read(cx);
                        s.current_server().map(str::to_owned).or_else(|| {
                            let mut ids: Vec<&String> = s.store.servers.keys().collect();
                            ids.sort();
                            ids.first().map(|id| (*id).clone())
                        })
                    }
                    Some(id) => Some(id.to_owned()),
                };
                if let Some(server) = server {
                    state.update(cx, |s, cx| s.navigate(Route::ServerEvents { server, event: second }, cx));
                }
            }
            "events-force" => {
                events::FORCE_ENABLED.store(first.as_deref() != Some("off"), std::sync::atomic::Ordering::Relaxed);
                cx.notify();
            }
            "my-events" => state.update(cx, |s, cx| s.navigate(Route::MyEvents, cx)),
            // (lane pagesx) `service-return <zrzur://connections/…/return?…>`
            "service-return" => service_return::dev(&state, arg, cx),
            // (lane pagesx) `public-tournament <id>`
            "public-tournament" => {
                tournaments::public::FORCE.store(second.as_deref() == Some("force"), std::sync::atomic::Ordering::Relaxed);
                let id = first.clone().unwrap_or_default();
                state.update(cx, |s, cx| s.navigate(Route::PublicTournament { id }, cx))
            }
            // (lane pagesx) `server-named <name>`: open a server by its name
            "server-named" => state.update(cx, |s, cx| {
                let id = s.store.servers.values().find(|v| v.name == arg.trim()).map(|v| v.id.clone());
                if let Some(id) = id {
                    s.open_server(&id, cx);
                }
            }),
            // `event-link <name-code>` / `event-invite <code>`
            "event-link" => state.update(cx, |s, cx| s.navigate(Route::EventLink { path: first.unwrap_or_default() }, cx)),
            "event-invite" => state.update(cx, |s, cx| s.navigate(Route::EventInvitation { code: first.unwrap_or_default() }, cx)),
            "badges" => {
                state.update(cx, |s, cx| s.navigate(Route::Badges, cx));
                if let Some(b) = first {
                    self.badges.update(cx, |v, cx| v.open_badge(Some(b), cx));
                }
            }
            "events-tab" => {
                let tab = first.unwrap_or_default();
                self.events.update(cx, |v, cx| v.set_tab_name(&tab, cx));
            }
            // (lane features) `events-answer <server> <event> <Going|Maybe|NotGoing>`
            "events-answer" => {
                let answer = arg.split_whitespace().nth(2).unwrap_or_default().to_owned();
                if let (Some(server), Some(event)) = (first.clone(), second.clone()) {
                    self.events.update(cx, |v, cx| v.dev_answer(&server, &event, &answer, cx));
                }
            }
            "my-events-tab" => {
                let tab = first.unwrap_or_default();
                self.my_events.update(cx, |v, cx| v.set_tab_name(&tab, cx));
            }
            _ => {
                // the other pages' own commands
                let _ = self.tournaments.update(cx, |v, cx| v.dev(name, arg, cx))
                    || self.leagues.update(cx, |v, cx| v.dev(name, arg, cx))
                    || self.designs.update(cx, |v, cx| v.dev(name, arg, cx))
                    || self.applications.update(cx, |v, cx| v.dev(name, arg, cx))
                    || self.lobby.update(cx, |v, cx| v.dev(name, arg, cx))
                    || self.developers.update(cx, |v, cx| v.dev(name, arg, cx))
                    || self.browse.update(cx, |v, cx| v.dev(name, arg, cx))
                    || self.video.update(cx, |v, cx| v.dev(name, arg, cx));
            }
        }
    }
}

impl Render for Pages {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // (lane voicex) a copy in split view's side or a Screen layout part
        // shows its own place (`tabs::route_for`)
        match crate::ui::tabs::route_for(cx.entity_id(), self.state.read(cx)) {
            Route::ServerEvents { .. } => self.events.clone().into_any_element(),
            Route::MyEvents => self.my_events.clone().into_any_element(),
            Route::Badges => self.badges.clone().into_any_element(),
            Route::ServerTournaments { .. } => self.tournaments.clone().into_any_element(),
            Route::Leagues { .. } => self.leagues.clone().into_any_element(),
            Route::Designs { .. } => self.designs.clone().into_any_element(),
            Route::ServerApplications { .. } => self.applications.clone().into_any_element(),
            Route::Lobby { .. } => self.lobby.clone().into_any_element(),
            Route::Developers { .. } => self.developers.clone().into_any_element(),
            Route::Browse { .. } => self.browse.clone().into_any_element(),
            Route::Video { .. } => self.video.clone().into_any_element(),
            Route::EventLink { .. } | Route::EventInvitation { .. } => self.event_link.clone().into_any_element(),
            Route::ConnectionReturn { .. } => service_return::render(&self.state, _window, cx).into_any_element(),
            Route::PublicTournament { id } => tournaments::public::view(&self.state, &id, cx).into_any_element(),
            Route::DiscordMove => crate::ui::discord_move::flow::page(&self.state, _window, cx).into_any_element(),
            _ => div().into_any_element(),
        }
    }
}

// ------------------------------------------------------- shared parts

/// `Page` of the list pages: the chat background, a column.
pub fn page() -> gpui::Div {
    v_flex().flex_1().size_full().min_w_0().bg(tok::bg_page()).text_color(tok::fg_primary())
}

/// `Body`: scrolls; a centred column at most 1008 wide, padding 24, gap 24.
pub fn body(id: &'static str, content: impl IntoElement) -> impl IntoElement {
    div()
        .id(id)
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scroll()
        .child(v_flex().w_full().max_w(px(1008.)).mx_auto().p(px(24.)).gap(px(24.)).child(content))
}

/// `Title` of a list page: the 18/650 heading (the page's icon is drawn by
/// `page_header` beside the sidebar toggle).
pub fn title(_icon_name: &'static str, text: impl Into<SharedString>) -> gpui::Div {
    hrow()
        .flex_none()
        .min_w_0()
        .gap(px(8.))
        .items_center()
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_size(px(18.))
                .font_weight(FontWeight(650.))
                .child(text.into()),
        )
}

/// `ListDivider`: 1×20, 4 on both sides, `--z-border-strong`.
pub fn list_divider() -> gpui::Div {
    div().flex_none().w(px(1.)).h(px(20.)).mx(px(4.)).bg(tok::border_strong())
}

/// `ListTab`: 30 high, padding 0 12, radius 8, 14/500; secondary text,
/// hover 5% of the text colour; the current one raised (`--z-tab-active-bg`).
pub fn list_tab(id: impl Into<SharedString>, label: impl Into<SharedString>, selected: bool) -> gpui::Stateful<gpui::Div> {
    let id: SharedString = id.into();
    hrow()
        .id(id)
        .flex_none()
        .h(px(30.))
        .px(px(12.))
        .gap(px(6.))
        .items_center()
        .rounded(px(8.))
        .cursor_pointer()
        .whitespace_nowrap()
        .text_size(px(14.))
        .font_weight(FontWeight::MEDIUM)
        .when(selected, |d| d.text_color(tok::fg_primary()).bg(super::settings::parts::tab_active_bg()).shadow(tab_lift()))
        .when(!selected, |d| d.text_color(tok::fg_secondary()).hover(|d| d.text_color(tok::fg_primary()).bg(tok::fg_5())))
        .child(label.into())
}

/// `--z-tab-active-lift`
fn tab_lift() -> Vec<gpui::BoxShadow> {
    vec![gpui::BoxShadow {
        color: tok::rgba(0, 0, 0, 0.35),
        offset: gpui::point(px(0.), px(1.)),
        blur_radius: px(2.),
        spread_radius: px(0.),
        inset: false,
    }]
}

/// `ListTabs`: a row of tabs, gap 4.
pub fn list_tabs() -> gpui::Div {
    hrow().min_w_0().flex_1().gap(px(4.)).items_center().overflow_hidden()
}

/// `Problem` / `Off`: a box (`--z-box-*`), padding 16, gap 8, 14/20.
pub fn problem_box() -> gpui::Div {
    // (lane sweep) `align-items: flex-start` is the right side in Arabic
    let rtl = crate::ui::is_rtl();
    v_flex()
        .when(!rtl, |d| d.items_start())
        .when(rtl, |d| d.items_end().text_right())
        .gap(px(8.))
        .p(px(16.))
        .rounded(px(crate::ui::kit::shape::card()))
        .bg(tok::box_bg())
        .border_1()
        .border_color(tok::card_border())
        .text_size(px(14.))
        .line_height(px(20.))
}

/// `Note`: 13/20 secondary.
pub fn note(text: impl Into<SharedString>) -> gpui::Div {
    // a sentence: its own direction, wrapped per line before reordering
    super::home_kit::start(div().text_size(px(13.)).line_height(px(20.)).text_color(tok::fg_secondary()).child(crate::ui::dir_text::says(text.into().to_string())))
}

/// `PromoteCta` of `settings/shared/Discoverable.tsx`: megaphone, title and
/// line, and the Promote button (`promote_server` / `promote_bot`). Shown by
/// the callers while billing is on and the server or bot is listed.
pub fn promote_cta(on_promote: impl Fn(&mut Window, &mut gpui::App) + 'static) -> gpui::Stateful<gpui::Div> {
    use crate::ui::modals::plus::{premium, premium_fill};
    let fill = premium_fill();
    let hover = gpui::Hsla { l: (fill.l * 1.06).min(1.), ..fill };
    hrow()
        .id("discover-promote")
        .w_full()
        .items_center()
        .gap(px(12.))
        .py(px(14.))
        .px(px(16.))
        .rounded(px(crate::ui::kit::shape::card()))
        .border_1()
        .border_color(tok::card_border())
        .bg(tok::box_bg())
        .child(gpui_component::Icon::new(gpui_kit_assets::IconName::Megaphone).flex_none().size(px(20.)).text_color(premium()))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(super::home_kit::start(
                    div()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(tok::fg_primary())
                        .child(zrzur_i18n::t("Promote on Discover").into_owned()),
                ))
                .child(super::home_kit::start(
                    div()
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .text_color(tok::fg_secondary())
                        .child(crate::ui::dir_text::says(zrzur_i18n::t("Move it up the list or take a place in the top row."))),
                )),
        )
        .child(
            div()
                .id("discover-promote-button")
                .flex_none()
                .h(px(34.))
                .px(px(16.))
                .flex()
                .items_center()
                .rounded(px(10.))
                .bg(fill)
                .hover(move |d| d.bg(hover))
                .cursor_pointer()
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .text_color(gpui::white())
                .whitespace_nowrap()
                .child(zrzur_i18n::t("Promote").into_owned())
                .on_click(move |_, window, cx| on_promote(window, cx)),
        )
}

/// `SkeletonCard`: 112 high, radius 14, `--z-bg-raised`.
pub fn skeleton() -> AnyElement {
    // `pulse 1.6s ease-in-out infinite` (lane motion)
    crate::ui::kit::skeleton::pulse(skeleton_still(), "skeleton-card")
}

fn skeleton_still() -> gpui::Div {
    div().w_full().h(px(112.)).rounded(px(14.)).bg(tok::bg_raised())
}

/// Three skeleton cards (`Grid aria-busy`), gap 14.
pub fn skeletons() -> AnyElement {
    // `pulse 1.6s ease-in-out infinite` (lane motion)
    crate::ui::kit::skeleton::pulse(v_flex().w_full().gap(px(14.)).child(skeleton_still()).child(skeleton_still()).child(skeleton_still()), "skeleton-cards")
}
