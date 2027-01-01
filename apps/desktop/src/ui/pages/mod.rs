//! (lane pages) The in-app pages reachable from the app that are not chat,
//! settings or Home: a server's events and your events, the badge guide,
//! the notice centre. Ported from `src/interface/{events,badgeGuide,common}`
//! and `components/app/interface/support`.
//!
//! The shell draws [`Pages`] for every route [`owns`] says is ours.

pub mod activity_intro;
pub mod ad_label;
pub mod applications;
pub mod art_rule;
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
pub mod live_profiles;
pub mod loading_screen;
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
    AnyElement, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px,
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
///
/// A page is made when it is first shown and let go as soon as another place
/// is on screen (27.0.1, Maher: "a page nobody is using must be stopped"):
/// its lists, pictures, open cards and timers (a tournament's 1 s ticker and
/// 20 s reloads, Designs' community lists) go with it. Coming back loads it
/// again, as the web does on a route change.
pub struct Pages {
    state: Entity<AppState>,
    events: Option<Entity<events::EventsPage>>,
    my_events: Option<Entity<events::MyEventsPage>>,
    badges: Option<Entity<badges::BadgeGuide>>,
    tournaments: Option<Entity<tournaments::Page>>,
    leagues: Option<Entity<leagues::Page>>,
    designs: Option<Entity<designs::Page>>,
    applications: Option<Entity<applications::Page>>,
    lobby: Option<Entity<lobby::Page>>,
    developers: Option<Entity<developers::Page>>,
    browse: Option<Entity<browse::Page>>,
    video: Option<Entity<video::Page>>,
    event_link: Option<Entity<event_links::LinkPage>>,
    /// a tournament's public page, by its id. Each set of pages has its own:
    /// with one for the whole app, a split view's other side dropped it on
    /// every drawing and it loaded for ever
    public: Option<(String, Entity<tournaments::public::PublicTournament>)>,
}

/// Every page slot of [`Pages`], for `$m!(field)` once each.
macro_rules! each_page {
    ($m:ident) => {
        $m!(events);
        $m!(my_events);
        $m!(badges);
        $m!(tournaments);
        $m!(leagues);
        $m!(designs);
        $m!(applications);
        $m!(lobby);
        $m!(developers);
        $m!(browse);
        $m!(video);
        $m!(event_link);
    };
}

/// The page in `$field`, made now if it is not there (and showing its
/// parent's own place in a split view's side or a layout part).
macro_rules! shown_page {
    ($this:ident, $field:ident, $ty:ty, $window:ident, $cx:ident) => {{
        if $this.$field.is_none() {
            let state = $this.state.clone();
            let page = $cx.new(|cx| <$ty>::new(state, $window, cx));
            crate::ui::tabs::inherit_place_route($cx.entity_id(), page.entity_id());
            $this.$field = Some(page);
        }
        $this.$field.clone().expect("made above").into_any_element()
    }};
}

impl Pages {
    /// (lane voicex) this set and its pages, for `tabs::set_place_route`
    /// (a copy in split view's side or a Screen layout part)
    pub fn place_ids(&self, own: gpui::EntityId) -> Vec<gpui::EntityId> {
        let mut ids = vec![own];
        macro_rules! id {
            ($f:ident) => {
                if let Some(p) = &self.$f {
                    ids.push(p.entity_id());
                }
            };
        }
        each_page!(id);
        ids
    }

    /// Lets go of every page but `keep` (a field name; None keeps none).
    /// A page with something typed and not saved stays: a look at a chat
    /// must not lose it.
    fn let_go_except(&mut self, keep: Option<&str>, cx: &mut Context<Self>) {
        let mut typed: Vec<&str> = vec![];
        if self
            .applications
            .as_ref()
            .is_some_and(|p| p.read(cx).has_unsaved(cx))
        {
            typed.push("applications");
        }
        if self
            .developers
            .as_ref()
            .is_some_and(|p| p.read(cx).has_unsaved(cx))
        {
            typed.push("developers");
        }
        macro_rules! drop_page {
            ($f:ident) => {
                if keep != Some(stringify!($f))
                    && !typed.contains(&stringify!($f))
                    && let Some(p) = self.$f.take()
                {
                    crate::ui::tabs::forget_place_route(p.entity_id());
                }
            };
        }
        each_page!(drop_page);
    }

    pub fn new(state: Entity<AppState>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |this: &mut Self, state, cx| {
            // off every page (a chat, Home, Discover): none is kept, as the
            // shell no longer draws this set and its render would not run
            let route = crate::ui::tabs::route_for(cx.entity_id(), state.read(cx));
            if !owns(&route) {
                this.let_go_except(None, cx);
                this.public = None;
            }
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
        Self {
            state,
            events: None,
            my_events: None,
            badges: None,
            tournaments: None,
            leagues: None,
            designs: None,
            applications: None,
            lobby: None,
            developers: None,
            browse: None,
            video: None,
            event_link: None,
            public: None,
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
                    fixed = std::iter::once(server.as_str())
                        .chain(parts.iter().skip(1).copied())
                        .collect::<Vec<_>>()
                        .join(" ");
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
                    state.update(cx, |s, cx| {
                        s.navigate(
                            Route::ServerEvents {
                                server,
                                event: second,
                            },
                            cx,
                        )
                    });
                }
            }
            "events-force" => {
                events::FORCE_ENABLED.store(
                    first.as_deref() != Some("off"),
                    std::sync::atomic::Ordering::Relaxed,
                );
                cx.notify();
            }
            "my-events" => state.update(cx, |s, cx| s.navigate(Route::MyEvents, cx)),
            // (lane pagesx) `service-return <zrzur://connections/…/return?…>`
            "service-return" => service_return::dev(&state, arg, cx),
            // (lane pagesx) `public-tournament <id>`
            "public-tournament" => {
                tournaments::public::FORCE.store(
                    second.as_deref() == Some("force"),
                    std::sync::atomic::Ordering::Relaxed,
                );
                let id = first.clone().unwrap_or_default();
                state.update(cx, |s, cx| s.navigate(Route::PublicTournament { id }, cx))
            }
            // (lane pagesx) `server-named <name>`: open a server by its name
            "server-named" => state.update(cx, |s, cx| {
                let id = s
                    .store
                    .servers
                    .values()
                    .find(|v| v.name == arg.trim())
                    .map(|v| v.id.clone());
                if let Some(id) = id {
                    s.open_server(&id, cx);
                }
            }),
            // `event-link <name-code>` / `event-invite <code>`
            "event-link" => state.update(cx, |s, cx| {
                s.navigate(
                    Route::EventLink {
                        path: first.unwrap_or_default(),
                    },
                    cx,
                )
            }),
            "event-invite" => state.update(cx, |s, cx| {
                s.navigate(
                    Route::EventInvitation {
                        code: first.unwrap_or_default(),
                    },
                    cx,
                )
            }),
            "badges" => {
                state.update(cx, |s, cx| s.navigate(Route::Badges, cx));
                if let Some(b) = first {
                    if let Some(p) = &self.badges {
                        p.update(cx, |v, cx| v.open_badge(Some(b), cx));
                    }
                }
            }
            "events-tab" => {
                let tab = first.unwrap_or_default();
                if let Some(p) = &self.events {
                    p.update(cx, |v, cx| v.set_tab_name(&tab, cx));
                }
            }
            // (lane features) `events-answer <server> <event> <Going|Maybe|NotGoing>`
            "events-answer" => {
                let answer = arg.split_whitespace().nth(2).unwrap_or_default().to_owned();
                if let (Some(server), Some(event)) = (first.clone(), second.clone()) {
                    if let Some(p) = &self.events {
                        p.update(cx, |v, cx| v.dev_answer(&server, &event, &answer, cx));
                    }
                }
            }
            "my-events-tab" => {
                let tab = first.unwrap_or_default();
                if let Some(p) = &self.my_events {
                    p.update(cx, |v, cx| v.set_tab_name(&tab, cx));
                }
            }
            _ => {
                // the other pages' own commands (a page is there only while
                // it is shown: open it first)
                let mut done = false;
                macro_rules! try_dev {
                    ($f:ident) => {
                        if !done && let Some(p) = &self.$f {
                            done = p.update(cx, |v, cx| v.dev(name, arg, cx));
                        }
                    };
                }
                try_dev!(tournaments);
                try_dev!(leagues);
                try_dev!(designs);
                try_dev!(applications);
                try_dev!(lobby);
                try_dev!(developers);
                try_dev!(browse);
                try_dev!(video);
                let _ = done;
            }
        }
    }
}

impl Render for Pages {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _window = &mut *window;
        // (lane voicex) a copy in split view's side or a Screen layout part
        // shows its own place (`tabs::route_for`)
        let route = crate::ui::tabs::route_for(cx.entity_id(), self.state.read(cx));
        // the one page shown stays; every other is let go
        let keep = match &route {
            Route::ServerEvents { .. } => Some("events"),
            Route::MyEvents => Some("my_events"),
            Route::Badges => Some("badges"),
            Route::ServerTournaments { .. } => Some("tournaments"),
            Route::Leagues { .. } => Some("leagues"),
            Route::Designs { .. } => Some("designs"),
            Route::ServerApplications { .. } => Some("applications"),
            Route::Lobby { .. } => Some("lobby"),
            Route::Developers { .. } => Some("developers"),
            Route::Browse { .. } => Some("browse"),
            Route::Video { .. } => Some("video"),
            Route::EventLink { .. } | Route::EventInvitation { .. } => Some("event_link"),
            _ => None,
        };
        self.let_go_except(keep, cx);
        if !matches!(&route, Route::PublicTournament { id } if self.public.as_ref().is_some_and(|(p, _)| p == id))
        {
            self.public = None;
        }
        match route {
            Route::ServerEvents { .. } => {
                shown_page!(self, events, events::EventsPage, _window, cx)
            }
            Route::MyEvents => shown_page!(self, my_events, events::MyEventsPage, _window, cx),
            Route::Badges => shown_page!(self, badges, badges::BadgeGuide, _window, cx),
            Route::ServerTournaments { .. } => {
                shown_page!(self, tournaments, tournaments::Page, _window, cx)
            }
            Route::Leagues { .. } => shown_page!(self, leagues, leagues::Page, _window, cx),
            Route::Designs { .. } => shown_page!(self, designs, designs::Page, _window, cx),
            Route::ServerApplications { .. } => {
                shown_page!(self, applications, applications::Page, _window, cx)
            }
            Route::Lobby { .. } => shown_page!(self, lobby, lobby::Page, _window, cx),
            Route::Developers { .. } => {
                shown_page!(self, developers, developers::Page, _window, cx)
            }
            Route::Browse { .. } => shown_page!(self, browse, browse::Page, _window, cx),
            Route::Video { .. } => shown_page!(self, video, video::Page, _window, cx),
            Route::EventLink { .. } | Route::EventInvitation { .. } => {
                shown_page!(self, event_link, event_links::LinkPage, _window, cx)
            }
            Route::ConnectionReturn { .. } => {
                service_return::render(&self.state, _window, cx).into_any_element()
            }
            Route::PublicTournament { id } => {
                let state = self.state.clone();
                let (_, page) = self.public.get_or_insert_with(|| {
                    (id.clone(), tournaments::public::view(&state, &id, cx))
                });
                page.clone().into_any_element()
            }
            Route::DiscordMove => {
                crate::ui::discord_move::flow::page(&self.state, _window, cx).into_any_element()
            }
            _ => div().into_any_element(),
        }
    }
}

// ------------------------------------------------------- shared parts

/// `Page` of the list pages: the chat background, a column.
pub fn page() -> gpui::Div {
    v_flex()
        .flex_1()
        .size_full()
        .min_w_0()
        .bg(tok::bg_page())
        .text_color(tok::fg_primary())
}

/// `Body`: scrolls; a centred column at most 1008 wide, padding 24, gap 24.
pub fn body(id: &'static str, content: impl IntoElement) -> impl IntoElement {
    div()
        .id(id)
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scroll()
        // at least the whole height: an empty page can stand in the middle
        .child(
            v_flex()
                .w_full()
                .min_h_full()
                .max_w(px(1008.))
                .mx_auto()
                .p(px(24.))
                .gap(px(24.))
                .child(content),
        )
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
                .text_size(px(16.))
                .line_height(px(24.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(text.into()),
        )
}

/// `ListDivider`: 1×20, 4 on both sides, `--z-border-strong`.
pub fn list_divider() -> gpui::Div {
    div()
        .flex_none()
        .w(px(1.))
        .h(px(20.))
        .mx(px(4.))
        .bg(tok::border_strong())
}

/// `ListTab`: 30 high, padding 0 12, radius 8, 14/500; secondary text,
/// hover 5% of the text colour; the current one raised (`--z-tab-active-bg`).
pub fn list_tab(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    selected: bool,
) -> gpui::Stateful<gpui::Div> {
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
        .when(selected, |d| {
            d.text_color(tok::fg_primary())
                .bg(super::settings::parts::tab_active_bg())
                .shadow(tab_lift())
        })
        .when(!selected, |d| {
            d.text_color(tok::fg_secondary())
                .hover(|d| d.text_color(tok::fg_primary()).bg(tok::fg_5()))
        })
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
    let row = hrow().min_w_0().flex_1().gap(px(4.)).items_center();
    if crate::ui::screens::phone() {
        row.flex_wrap()
    } else {
        row.overflow_hidden()
    }
}

/// A page's head with its choices beside the title; in a narrow window they
/// get a row of their own under it, as on Friends.
pub fn head_with_tabs(head: gpui::Div, tabs: gpui::Div, after: Vec<gpui::AnyElement>) -> gpui::Div {
    if crate::ui::screens::phone() {
        v_flex()
            .flex_none()
            .w_full()
            .child(head.child(div().flex_1()).children(after))
            .child(hrow().w_full().px(px(16.)).py(px(8.)).child(tabs))
    } else {
        head.child(list_divider()).child(tabs).children(after)
    }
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
    super::home_kit::start(
        div()
            .text_size(px(13.))
            .line_height(px(20.))
            .text_color(tok::fg_secondary())
            .child(crate::ui::dir_text::says(text.into().to_string())),
    )
}

/// `PromoteCta` of `settings/shared/Discoverable.tsx`: megaphone, title and
/// line, and the Promote button (`promote_server` / `promote_bot`). Shown by
/// the callers while billing is on and the server or bot is listed.
pub fn promote_cta(
    on_promote: impl Fn(&mut Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    use crate::ui::modals::plus::{premium, premium_fill};
    let fill = premium_fill();
    let hover = gpui::Hsla {
        l: (fill.l * 1.06).min(1.),
        ..fill
    };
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
        .child(
            gpui_component::Icon::new(gpui_kit_assets::IconName::Megaphone)
                .flex_none()
                .size(px(20.))
                .text_color(premium()),
        )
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
                        .child(crate::ui::dir_text::says(zrzur_i18n::t(
                            "Move it up the list or take a place in the top row.",
                        ))),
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
    div()
        .w_full()
        .h(px(112.))
        .rounded(px(14.))
        .bg(tok::bg_raised())
}

/// Three skeleton cards (`Grid aria-busy`), gap 14.
pub fn skeletons() -> AnyElement {
    // `pulse 1.6s ease-in-out infinite` (lane motion)
    crate::ui::kit::skeleton::pulse(
        v_flex()
            .w_full()
            .gap(px(14.))
            .child(skeleton_still())
            .child(skeleton_still())
            .child(skeleton_still()),
        "skeleton-cards",
    )
}
