//! Discover in the app (the web's `src/interface/Discover.tsx` with
//! `components/app/interface/discover/{Cards,categories,Hero,Words,api}`):
//! one bar with the tabs Servers / Bots / Teams and the search; the hero
//! line; the topics as words; on the browse page the paid top row, the
//! hand-picked ones and all of them, with the owners' card; with a search
//! or a topic the results, sorted, with Load more. Cards join, visit or
//! add a bot.
//!
//! The Teams tab is `teams::TeamsDiscover` ([`super::teams`]), the
//! Tournaments tab [`super::discover_tournaments`]; a card opens the
//! listing's own page ([`super::discover_page`]) in place of the lists.

use std::collections::HashSet;
use std::time::Duration;

use gpui::{
    AnyElement, AppContext, Context, Entity, Focusable, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Task, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    input::{Input, InputEvent, InputState},
    v_flex,
};
use serde_json::Value;
use zrzur_i18n::t;

use super::discover_parts::{self as dparts, dz};
use super::home_kit::{self as kit, Art, hrow, icon};
use super::settings::parts;
use crate::state::{AppState, Phase, StateEvent};
use gpui::App;

const PAGE_SIZE: usize = 24;

/// The tab Discover opens on next (`/discover/teams` from "Find a team").
struct OpenOn(Option<Tab>);
impl gpui::Global for OpenOn {}

/// Makes Discover show `tab` when it is drawn next.
pub fn open_on(cx: &mut App, tab: Tab) {
    cx.set_global(OpenOn(Some(tab)));
}

/// (lane gaps) The bot listing Discover opens next (`/discover/bots/:id`).
struct OpenBot(Option<String>);
impl gpui::Global for OpenBot {}

/// (lane gaps) `/discover/bots/:id`: Discover on its Bots tab with that
/// bot's own listing page.
pub fn open_bot_listing(state: &Entity<AppState>, id: &str, cx: &mut App) {
    cx.set_global(OpenOn(Some(Tab::Bots)));
    cx.set_global(OpenBot(Some(id.to_owned())));
    state.update(cx, |s, cx| s.navigate(crate::state::Route::Discover, cx));
    cx.refresh_windows();
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Servers,
    Bots,
    Teams,
    Tournaments,
}

/// A listing's own page, shown in place of the lists.
enum Page {
    Server(Entity<super::discover_page::ServerPage>),
    Bot(Entity<super::discover_page::BotPage>),
}

/// The paid top row of the browse page (`promotedRow`).
#[derive(Default, Clone)]
struct PromotedRow {
    /// Free places beside the paid ones
    open: i64,
    items: Vec<Listing>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sort {
    Popular,
    New,
}

/// The topics, with their icons (`categories.tsx`).
pub const SERVER_CATEGORIES: &[(&str, &str)] = &[
    ("gaming", "game-controller"),
    ("community", "users-three"),
    ("education", "books"),
    ("technology", "cpu"),
    ("art", "paint-brush"),
    ("music", "music-note"),
    ("entertainment", "confetti"),
    ("anime", "sparkle"),
    ("sports", "medal"),
    ("science", "flask"),
    ("languages", "translate"),
    ("other", "squares-four"),
];
pub const BOT_CATEGORIES: &[(&str, &str)] = &[
    ("moderation", "shield-check"),
    ("utility", "wrench"),
    ("fun", "smiley"),
    ("music", "music-note"),
    ("games", "game-controller"),
    ("social", "chats-circle"),
    ("other", "squares-four"),
];

/// A topic's name (`useDiscoverLabels().category`).
pub fn category_label(id: &str) -> String {
    match id {
        "gaming" => t("Gaming"),
        "community" => t("Community"),
        "education" => t("Education"),
        "technology" => t("Technology"),
        "art" => t("Art & Creativity"),
        "music" => t("Music"),
        "entertainment" => t("Entertainment"),
        "anime" => t("Anime & Manga"),
        "sports" => t("Sports"),
        "science" => t("Science"),
        "languages" => t("Languages"),
        "moderation" => t("Moderation"),
        "utility" => t("Utility"),
        "fun" => t("Fun"),
        "games" => t("Games"),
        "social" => t("Social"),
        "other" => t("Other"),
        _ => return String::new(),
    }
    .into_owned()
}

/// A language's name in the reader's language.
pub fn language_label(code: &str) -> String {
    // `useDiscoverLabels().language`: `Intl.DisplayNames` in the reader's language
    super::language_names::language_name(code)
}

/// One card's worth of a listed server or bot (`Listing`).
#[derive(Clone, Debug)]
pub struct Listing {
    pub bot: bool,
    pub id: String,
    pub name: String,
    pub description: String,
    pub icon: Option<Value>,
    pub banner: Option<Value>,
    pub verified: bool,
    /// Zrzur's own server: the official mark, not the verified seal
    pub official: bool,
    pub featured: bool,
    /// In the paid top row
    pub promoted: bool,
    /// Custom link name, for the public page address
    pub link: Option<String>,
    pub boost: Option<String>,
    pub tags: Vec<String>,
    pub category: Option<String>,
    pub language: Option<String>,
    pub count: i64,
    /// Members online now (servers only)
    pub online: i64,
}

impl Listing {
    /// `fromServer` / `fromBot`
    pub fn from(v: &Value, bot: bool) -> Option<Listing> {
        let s = |k: &str| kit::js(v, k).map(str::to_owned);
        Some(Listing {
            bot,
            id: s("_id")?,
            name: if bot { s("username") } else { s("name") }.unwrap_or_default(),
            description: s("description").unwrap_or_default(),
            icon: v
                .get(if bot { "avatar" } else { "icon" })
                .filter(|x| !x.is_null())
                .cloned(),
            banner: v.get("banner").filter(|x| !x.is_null()).cloned(),
            verified: if bot {
                v.get("verified").and_then(|x| x.as_bool()).unwrap_or(false)
            } else {
                // ServerFlags.Official (1) | Verified (2), as `fromServer`
                v.get("flags").and_then(|x| x.as_i64()).unwrap_or(0) & 3 != 0
            },
            // ServerFlags.Official is bit 1 (2 is Verified): reading bit 2
            // gave Zrzur's own server the verified seal instead of its mark
            official: !bot && v.get("flags").and_then(|x| x.as_i64()).unwrap_or(0) & 1 != 0,
            featured: v.get("featured").and_then(|x| x.as_bool()).unwrap_or(false),
            promoted: v.get("promoted").and_then(|x| x.as_bool()).unwrap_or(false),
            link: if bot { None } else { s("link") },
            boost: s("boost"),
            tags: v
                .get("tags")
                .and_then(|x| x.as_array())
                .into_iter()
                .flatten()
                .filter_map(|t| t.as_str().map(str::to_owned))
                .collect(),
            category: s("category"),
            language: s("language"),
            count: v
                .get(if bot { "server_count" } else { "member_count" })
                .and_then(|x| x.as_i64())
                .unwrap_or(0),
            online: if bot {
                0
            } else {
                v.get("online_count").and_then(|x| x.as_i64()).unwrap_or(0)
            },
        })
    }
}

/// The listings of an answer (`fromServer` / `fromBot` over the list).
pub fn listings_of(v: &Value, bot: bool) -> Vec<Listing> {
    listings(v, bot)
}

/// A joined server's answer carries the server and its channels: into the store.
pub fn keep_joined<V>(state: &Entity<AppState>, v: &Value, cx: &mut Context<V>) {
    if let Some(server) = v
        .get("server")
        .and_then(|s| serde_json::from_value::<zrzur_core::models::Server>(s.clone()).ok())
    {
        state.update(cx, |s, _| {
            s.store.servers.insert(server.id.clone(), server);
        });
    }
    for c in v
        .get("channels")
        .and_then(|c| c.as_array())
        .into_iter()
        .flatten()
    {
        if let Ok(ch) = serde_json::from_value::<zrzur_core::models::Channel>(c.clone()) {
            state.update(cx, |s, _| {
                s.store.channels.insert(ch.id().to_owned(), ch);
            });
        }
    }
}

/// Cards per row for the window's width.
pub fn columns_for(window: &Window) -> u16 {
    columns_at(f32::from(window.viewport_size().width))
}

/// `Rows`' media queries: 4 from 1100, 3 from 900, 2 from 601, else 1.
fn columns_at(w: f32) -> u16 {
    if w >= 1100. {
        4
    } else if w >= 900. {
        3
    } else if w > 600. {
        2
    } else {
        1
    }
}

/// (lane pagesx) The page's own width, measured as it is drawn (as chat.rs'
/// `view_w`): in a split screen a pane is narrower than the window, and the
/// web's media queries count the page, not the screen.
#[derive(Clone, Default)]
pub struct PaneWidth(std::rc::Rc<std::cell::Cell<f32>>);

/// The rail beside the page: a full-width page plus it is the window.
const RAIL_W: f32 = 72.;
/// `@media (max-width: 899px)`: the narrow layout
const NARROW_W: f32 = 899.;

impl PaneWidth {
    /// An empty layer over the page that measures it; a new column count
    /// draws the window again.
    pub fn probe(&self) -> impl IntoElement {
        self.probe_for(|w| {
            let w = w + RAIL_W;
            (columns_at(w), w <= NARROW_W, w <= 760., w <= 699.)
        })
    }

    /// The same for a page with its own steps: `look` tells them apart, and
    /// a width with another look draws the window again (the first one too:
    /// that drawing was made before anything was measured).
    pub fn probe_for<L: PartialEq + 'static>(
        &self,
        look: impl Fn(f32) -> L + 'static,
    ) -> impl IntoElement {
        let cell = self.0.clone();
        gpui::canvas(
            move |b, window, cx| {
                let w = f32::from(b.size.width);
                let old = cell.replace(w);
                if (old - w).abs() > 0.5 && (old <= 0. || look(old) != look(w)) {
                    crate::ui::kit::remeasure::redraw(window, cx);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }

    /// The page's width once it was drawn.
    pub fn get(&self) -> Option<f32> {
        Some(self.0.get()).filter(|w| *w > 0.)
    }

    /// What the web's media queries read (`100vw`) for this page: the window,
    /// or less in a split screen's half (0058).
    pub fn vw(&self, window: &Window) -> f32 {
        let win = f32::from(window.viewport_size().width);
        self.get().map_or(win, |w| (w + RAIL_W).min(win))
    }

    /// Cards per row for this page's width (the window's until measured).
    pub fn columns(&self, window: &Window) -> u16 {
        let w = self.0.get();
        if w > 0. {
            columns_at(w + RAIL_W).min(columns_for(window))
        } else {
            columns_for(window)
        }
    }
}

fn listings(v: &Value, bot: bool) -> Vec<Listing> {
    let list = match v {
        Value::Array(a) => a.clone(),
        _ => v
            .get(if bot { "bots" } else { "servers" })
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default(),
    };
    list.iter().filter_map(|x| Listing::from(x, bot)).collect()
}

/// Each listing once, in order, past the ones already `seen` (`once`).
fn once(items: &[Listing], seen: &mut HashSet<String>) -> Vec<Listing> {
    items
        .iter()
        .filter(|i| seen.insert(i.id.clone()))
        .cloned()
        .collect()
}

#[derive(Default)]
struct Browse {
    featured: Vec<Listing>,
    popular: Vec<Listing>,
    fresh: Vec<Listing>,
    top_row: Vec<Listing>,
    promoted: Option<PromotedRow>,
}

pub struct DiscoverView {
    state: Entity<AppState>,
    /// (lane pagesx) this page's own width (`PaneWidth`)
    pane: PaneWidth,
    tab: Tab,
    query: Entity<InputState>,
    /// The search as sent (after the pause)
    q: String,
    category: Option<String>,
    /// (lane discover) `tag=`: one tag's listings (from a listing's page)
    tag: Option<String>,
    /// (lane discover) `language=`: listings in one language
    language: Option<String>,
    /// The search words the API last answered (`answered`)
    answered: Option<String>,
    /// A topic or "All" was picked: the field empties on the next draw
    clear_field: bool,
    /// "See all": the whole list, without filters (`view=all`)
    show_all: bool,
    sort: Sort,
    browse: Browse,
    results: Vec<Listing>,
    has_more: bool,
    loading: bool,
    failed: bool,
    busy: Option<String>,
    /// Each load gets a token so stale answers are dropped
    token: u64,
    loaded_key: Option<String>,
    timer: Option<Task<()>>,
    teams: Option<Entity<super::teams::TeamsDiscover>>,
    tournaments: Option<Entity<super::discover_tournaments::DiscoverTournaments>>,
    page: Option<Page>,
    scroll: gpui::ScrollHandle,
    /// Where the lists were scrolled when a page opened
    list_offset: Option<gpui::Point<gpui::Pixels>>,
    /// Your bots, for the "your bot here" place (`ownBots`)
    own_bots: Option<Vec<super::modals::promote::PromoteTarget>>,
    /// Top-row listings already counted as seen on this visit
    seen_views: HashSet<String>,
    _subs: Vec<Subscription>,
}

impl DiscoverView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("Search servers").into_owned()));
        let subs = vec![
            cx.subscribe_in(
                &query,
                window,
                |this: &mut Self, _, ev: &InputEvent, _, cx| match ev {
                    InputEvent::Change => this.typed(cx),
                    InputEvent::PressEnter { .. } => {
                        this.timer = None;
                        this.send_query(cx);
                    }
                    _ => {}
                },
            ),
            cx.observe(&state, |this: &mut Self, _, cx| this.ensure_loaded(cx)),
            cx.subscribe_in(
                &state,
                window,
                |this: &mut Self, _, ev: &StateEvent, window, cx| {
                    if let StateEvent::Dev(d) = ev {
                        match d.name.as_str() {
                            "discover-tab" => {
                                let tab = match d.arg.as_str() {
                                    "bots" => Tab::Bots,
                                    "teams" => Tab::Teams,
                                    "tournaments" => Tab::Tournaments,
                                    _ => Tab::Servers,
                                };
                                this.set_tab(tab, window, cx);
                            }
                            "discover-search" => {
                                let q = d.arg.clone();
                                this.query.update(cx, |s, cx| s.set_value(q, window, cx));
                                this.timer = None;
                                this.send_query(cx);
                            }
                            "discover-category" => {
                                this.category =
                                    (!d.arg.is_empty() && d.arg != "all").then(|| d.arg.clone());
                                this.reload(cx);
                            }
                            "discover-server" => this.open_server_page(d.arg.clone(), cx),
                            "discover-bot" => this.open_bot_page(d.arg.clone(), cx),
                            "discover-back" => this.close_page(cx),
                            "discover-sort" => {
                                this.sort = if d.arg == "new" {
                                    Sort::New
                                } else {
                                    Sort::Popular
                                };
                                this.reload(cx);
                            }
                            "discover-tag" => {
                                this.tag = (!d.arg.is_empty()).then(|| d.arg.clone());
                                this.page = None;
                                this.reload(cx);
                            }
                            "discover-scroll" => {
                                let y: f32 = d.arg.parse().unwrap_or(0.);
                                this.scroll.set_offset(gpui::point(px(0.), px(-y)));
                                cx.notify();
                            }
                            // (lane discover) local test data: list your own servers
                            // the way Server settings -> Discover does, then (as a
                            // moderator of the local stack) approve them
                            "discover-list-test" => this.list_test(d.arg.clone(), cx),
                            _ => {}
                        }
                    }
                },
            ),
        ];
        let mut subs = subs;
        subs.push(Self::shortcuts(cx));
        let mut this = Self {
            state,
            tab: Tab::Servers,
            query,
            q: String::new(),
            category: None,
            tag: None,
            language: None,
            answered: None,
            clear_field: false,
            show_all: false,
            sort: Sort::Popular,
            browse: Browse::default(),
            results: vec![],
            has_more: false,
            loading: true,
            failed: false,
            busy: None,
            token: 0,
            loaded_key: None,
            timer: None,
            teams: None,
            tournaments: None,
            pane: PaneWidth::default(),
            page: None,
            scroll: gpui::ScrollHandle::new(),
            list_offset: None,
            own_bots: None,
            seen_views: HashSet::new(),
            _subs: subs,
        };
        this.ensure_loaded(cx);
        this
    }

    fn teams_on(&self, cx: &App) -> bool {
        self.state
            .read(cx)
            .config
            .as_ref()
            .is_some_and(|c| c.feature("teams"))
    }

    fn tournaments_on(&self, cx: &App) -> bool {
        self.state
            .read(cx)
            .config
            .as_ref()
            .is_some_and(|c| c.feature("tournaments"))
    }

    fn set_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        // going on to a tab is not going back to the page's lists
        self.page = None;
        self.list_offset = None;
        if self.tab == tab {
            cx.notify();
            return;
        }
        self.tab = tab;
        self.category = None;
        self.tag = None;
        self.language = None;
        self.show_all = false;
        self.q.clear();
        self.query.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.set_placeholder(
                match tab {
                    Tab::Servers => t("Search servers"),
                    Tab::Bots => t("Search bots"),
                    Tab::Teams | Tab::Tournaments => t("Search by game"),
                }
                .into_owned(),
                window,
                cx,
            );
        });
        if tab == Tab::Teams && self.teams.is_none() {
            let st = self.state.clone();
            self.teams =
                Some(cx.new(|cx| super::teams::TeamsDiscover::new(st, self.pane.clone(), cx)));
        }
        if tab == Tab::Tournaments && self.tournaments.is_none() {
            let st = self.state.clone();
            let pane = self.pane.clone();
            self.tournaments = Some(cx.new(|cx| {
                let mut list = super::discover_tournaments::DiscoverTournaments::new(st, cx);
                list.pane = pane;
                list
            }));
        } else if tab == Tab::Tournaments
            && let Some(list) = &self.tournaments
        {
            // (lane pagesx) opened again: as the web mounts the list anew, load it again
            list.update(cx, |v, cx| v.load(None, cx));
        }
        self.reload(cx);
    }

    fn typed(&mut self, cx: &mut Context<Self>) {
        if self.tab == Tab::Teams {
            let words = self.query.read(cx).value().trim().to_owned();
            if let Some(teams) = &self.teams {
                teams.update(cx, |v, cx| v.set_game(words, cx));
            }
            return;
        }
        if self.tab == Tab::Tournaments {
            let words = self.query.read(cx).value().trim().to_owned();
            if let Some(list) = &self.tournaments {
                list.update(cx, |v, cx| v.set_game(words, cx));
            }
            return;
        }
        self.page = None;
        self.timer = Some(cx.spawn(
            async move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let _ = this.update(cx, |this, cx| this.send_query(cx));
            },
        ));
        cx.notify();
    }

    fn send_query(&mut self, cx: &mut Context<Self>) {
        let words = self.query.read(cx).value().trim().to_owned();
        if words != self.q {
            self.q = words;
            self.reload(cx);
        }
    }

    fn browsing(&self) -> bool {
        !self.show_all
            && self.q.is_empty()
            && self.category.is_none()
            && self.tag.is_none()
            && self.language.is_none()
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.loaded_key = None;
        self.ensure_loaded(cx);
        cx.notify();
    }

    fn ensure_loaded(&mut self, cx: &mut Context<Self>) {
        if self.tab == Tab::Teams || self.tab == Tab::Tournaments {
            return;
        }
        let s = self.state.read(cx);
        if s.phase != Phase::Ready || s.api.is_none() {
            return;
        }
        let key = format!(
            "{:?}|{}|{:?}|{:?}|{:?}|{:?}|{}",
            self.tab, self.q, self.category, self.language, self.tag, self.sort, self.show_all
        );
        if self.loaded_key.as_deref() == Some(key.as_str()) {
            return;
        }
        self.loaded_key = Some(key);
        self.load(true, cx);
    }

    fn load(&mut self, reset: bool, cx: &mut Context<Self>) {
        self.token += 1;
        let token = self.token;
        let bot = self.tab == Tab::Bots;
        let kind = if bot { "bots" } else { "servers" };
        self.loading = true;
        self.failed = false;
        if self.browsing() {
            let pairs = |extra: Vec<(&'static str, Option<String>)>| extra;
            let featured = pairs(vec![
                ("featured", Some("true".into())),
                ("limit", Some("6".into())),
            ]);
            let popular = pairs(vec![
                ("sort", Some("popular".into())),
                ("limit", Some(PAGE_SIZE.to_string())),
            ]);
            let fresh = pairs(vec![
                ("sort", Some("new".into())),
                ("limit", Some("8".into())),
            ]);
            kit::load(
                &self.state,
                cx,
                move |api| async move {
                    let (f, p, n, row) = futures::join!(
                        api.discover_list(kind, &featured),
                        api.discover_list(kind, &popular),
                        api.discover_list(kind, &fresh),
                        api.discover_promoted(bot),
                    );
                    Ok::<_, zrzur_core::ApiError>((f?, p?, n?, row.ok()))
                },
                move |this: &mut Self, r, cx| {
                    if token != this.token {
                        return;
                    }
                    this.loading = false;
                    match r {
                        Ok((f, p, n, row)) => {
                            // no places on sale (billing off): no row
                            let promoted = row
                                .filter(|row| {
                                    row.get("slots").and_then(|x| x.as_i64()).unwrap_or(0) > 0
                                })
                                .map(|row| PromotedRow {
                                    open: row.get("open").and_then(|x| x.as_i64()).unwrap_or(0),
                                    items: listings(&row, bot),
                                });
                            let top_row = promoted
                                .as_ref()
                                .map(|r| r.items.clone())
                                .unwrap_or_default();
                            this.browse = Browse {
                                featured: listings(&f, bot),
                                popular: listings(&p, bot),
                                fresh: listings(&n, bot),
                                top_row,
                                promoted,
                            };
                            this.count_views(bot, cx);
                        }
                        Err(e) => {
                            log::warn!("discover: {e}");
                            this.failed = true;
                        }
                    }
                    cx.notify();
                },
            );
            return;
        }
        let offset = if reset { 0 } else { self.results.len() };
        let asked = self.q.clone();
        let pairs: Vec<(&'static str, Option<String>)> = vec![
            ("query", (!self.q.is_empty()).then(|| self.q.clone())),
            ("category", self.category.clone()),
            ("language", self.language.clone()),
            ("tag", self.tag.clone()),
            (
                "sort",
                Some(
                    if self.sort == Sort::New {
                        "new"
                    } else {
                        "popular"
                    }
                    .into(),
                ),
            ),
            ("limit", Some(PAGE_SIZE.to_string())),
            ("offset", Some(offset.to_string())),
        ];
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.discover_list(kind, &pairs).await },
            move |this: &mut Self, r, cx| {
                if token != this.token {
                    return;
                }
                this.loading = false;
                match r {
                    Ok(v) => {
                        let page = listings(&v, bot);
                        this.answered = Some(asked);
                        this.has_more = page.len() == PAGE_SIZE;
                        if reset {
                            this.results = page;
                        } else {
                            this.results.extend(page);
                        }
                    }
                    Err(e) => {
                        log::warn!("discover: {e}");
                        this.failed = true;
                    }
                }
                cx.notify();
            },
        );
    }

    /// Join (a server that takes requests records one), or Visit.
    fn join(&mut self, item: &Listing, cx: &mut Context<Self>) {
        let id = item.id.clone();
        if self.state.read(cx).store.servers.contains_key(&id) {
            self.state.update(cx, |s, cx| s.open_server(&id, cx));
            return;
        }
        self.busy = Some(id.clone());
        cx.notify();
        let sid = id.clone();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.discover_join(&sid).await },
            move |this: &mut Self, r, cx| {
                this.busy = None;
                match r {
                    Ok(v) if kit::js(&v, "type") == Some("JoinRequest") => {
                        this.state.update(cx, |s, cx| {
                            s.show_error(
                                t("Request sent. You'll join this server as soon as someone who runs it approves you.").into_owned(),
                                cx,
                            )
                        });
                    }
                    Ok(v) => {
                        // the answer carries the server and its channels
                        keep_joined(&this.state, &v, cx);
                        this.state.update(cx, |s, cx| s.open_server(&id, cx));
                    }
                    Err(e) => this.state.update(cx, |s, cx| s.show_error(e, cx)),
                }
                cx.notify();
            },
        );
    }

    fn columns(&self, window: &Window) -> u16 {
        self.pane.columns(window)
    }

    /// `ListingCard` with the wall's quiet action (`cardAction`): Join or
    /// Visit a server, Add a bot.
    fn card(&self, item: &Listing, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let s = self.state.read(cx);
        let banner = item
            .banner
            .as_ref()
            .and_then(|f| kit::file_url_of(s, f, "banners"));
        let icon_url = item
            .icon
            .as_ref()
            .and_then(|f| kit::file_url_of(s, f, if item.bot { "avatars" } else { "icons" }));
        let member = !item.bot && s.store.servers.contains_key(&item.id);
        let busy = self.busy.as_deref() == Some(item.id.as_str());
        let action_label = if item.bot {
            t("Add")
        } else if member {
            t("Visit")
        } else {
            t("Join")
        };
        let view = cx.entity();
        let st = self.state.clone();
        let it = item.clone();
        let action = dparts::primary_button(
            SharedString::from(format!("discover-act-{}", item.id)),
            action_label.into_owned(),
            dparts::Look::Secondary,
            false,
            busy,
            window,
        )
        .px(px(8.))
        .when(dparts::phone(window), |d| d.min_w(px(44.)))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            if busy {
                return;
            }
            if it.bot {
                super::modals::bots::open_add_bot(window, cx, &st, &it.id, None);
            } else {
                view.update(cx, |this, cx| {
                    if this.busy.is_none() {
                        this.join(&it, cx)
                    }
                });
            }
        })
        .into_any_element();
        let open = cx.entity();
        let it = item.clone();
        dparts::listing_card(
            item,
            dparts::CardInput {
                banner,
                icon: icon_url,
                action: Some(action),
                ..dparts::CardInput::new(std::rc::Rc::new(move |_, cx| {
                    open.update(cx, |this, cx| this.open_detail(&it, cx))
                }))
            },
            window,
            cx,
        )
    }

    /// "/" jumps into the search; Escape empties it, closes it, or leaves a
    /// listing's page (dialogs and menus over the page go first).
    fn shortcuts(cx: &mut Context<Self>) -> Subscription {
        use gpui_component::WindowExt as _;
        let weak = cx.entity().downgrade();
        cx.intercept_keystrokes(move |ev, window, cx| {
            let Some(view) = weak.upgrade() else { return };
            let k = &ev.keystroke;
            if k.modifiers.control || k.modifiers.alt || k.modifiers.platform {
                return;
            }
            if window.has_active_dialog(cx) || super::menus::is_open(cx) {
                return;
            }
            let (here, in_field, empty) = {
                let this = view.read(cx);
                let here = matches!(this.state.read(cx).route, crate::state::Route::Discover);
                let field = this.query.read(cx);
                (
                    here,
                    field.focus_handle(cx).is_focused(window),
                    field.value().is_empty(),
                )
            };
            if !here {
                return;
            }
            match k.key.as_str() {
                "/" if !in_field && k.key_char.as_deref() == Some("/") => {
                    cx.stop_propagation();
                    DISCOVER_SEARCH_OPEN.with(|o| o.set(true));
                    let focus = view.read(cx).query.read(cx).focus_handle(cx);
                    window.focus(&focus, cx);
                    cx.refresh_windows();
                }
                "escape" if in_field && !empty => {
                    cx.stop_propagation();
                    view.update(cx, |this, cx| {
                        this.query.update(cx, |s, cx| s.set_value("", window, cx));
                        this.typed(cx);
                    });
                }
                "escape" if in_field && DISCOVER_SEARCH_OPEN.with(std::cell::Cell::get) => {
                    cx.stop_propagation();
                    DISCOVER_SEARCH_OPEN.with(|o| o.set(false));
                    window.blur(cx);
                    cx.refresh_windows();
                }
                "escape" if !in_field && view.read(cx).page.is_some() => {
                    cx.stop_propagation();
                    view.update(cx, |this, cx| this.close_page(cx));
                }
                _ => {}
            }
        })
    }

    /// (lane discover) `discover-list-test [server]`: local test data only.
    fn list_test(&mut self, only: String, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        let me = s.store.me.clone().unwrap_or_default();
        let servers: Vec<String> = if only.is_empty() {
            s.store
                .ordered_servers()
                .into_iter()
                .filter(|srv| srv.owner == me)
                .map(|srv| srv.id.clone())
                .collect()
        } else {
            vec![only]
        };
        for (i, id) in servers.into_iter().enumerate() {
            let cats = [
                "gaming",
                "community",
                "technology",
                "music",
                "education",
                "art",
            ];
            let body = serde_json::json!({
                "tags": ["local", "test", "zrzur"],
                "category": cats[i % cats.len()],
                "language": if i % 2 == 0 { "en" } else { "ar" },
                "public_page": true,
            });
            kit::load(
                &self.state,
                cx,
                move |api| async move {
                    let put = api
                        .server_listing(&id, zrzur_core::routes_ui::Op::Replace, Some(body))
                        .await;
                    let decide = api.decide_server_listing(&id, true).await;
                    log::info!(
                        "discover-list-test {id}: put={:?} approve={:?}",
                        put.is_ok(),
                        decide.as_ref().map(|_| ())
                    );
                    Ok::<_, zrzur_core::ApiError>(())
                },
                |this: &mut Self, _, cx| this.reload(cx),
            );
        }
    }

    /// `clearAll`: every filter off.
    fn clear_all(&mut self, cx: &mut Context<Self>) {
        self.timer = None;
        self.page = None;
        self.category = None;
        self.tag = None;
        self.language = None;
        self.show_all = false;
        self.q.clear();
        self.clear_field = true;
        self.reload(cx);
    }

    /// `pickCategory`: a topic starts a fresh list; pressed again it comes off.
    fn pick_category(&mut self, id: String, cx: &mut Context<Self>) {
        self.timer = None;
        let off = self.category.as_deref() == Some(id.as_str());
        self.category = (!off).then_some(id);
        self.tag = None;
        self.language = None;
        self.show_all = false;
        self.q.clear();
        self.clear_field = true;
        self.reload(cx);
    }

    /// `PromoteSlot`: the free top-row place, offered beside the paid ones.
    fn promote_slot(
        &self,
        target: super::modals::promote::PromoteTarget,
        window: &Window,
    ) -> AnyElement {
        let bot = self.tab == Tab::Bots;
        let st = self.state.clone();
        let name = target.name.clone();
        dparts::promote_slot(bot, name, window, move |window, cx| {
            if target.bot {
                super::modals::promote::open_promote(window, cx, &st, target.clone());
            } else {
                super::modals::promote::open_promote_server(window, cx, &st, &target.id);
            }
        })
    }

    /// `Owners`: how owners get listed, at the foot of every page; a server
    /// of yours that is not listed yet gets the way there.
    fn owners_card(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let bot = self.tab == Tab::Bots;
        let tk = crate::ui::frame::tok::current();
        let column = self.pane.vw(window) <= 699.;
        let on_art = dz::on_art();
        // `unlisted`: a server you own that is not on Discover yet
        let unlisted = if bot {
            None
        } else {
            let s = self.state.read(cx);
            let me = s.store.me.clone().unwrap_or_default();
            s.store
                .ordered_servers()
                .into_iter()
                .find(|srv| srv.owner == me && !srv.discoverable)
                .map(|srv| (srv.id.clone(), srv.name.clone()))
        };
        let action: AnyElement = match unlisted {
            Some((id, name)) => {
                let st = self.state.clone();
                dparts::primary_button(
                    "discover-owners-add",
                    kit::plain(&super::tf("Add <0>{0}</0> to Discover", &[kit::s(name)])),
                    dparts::Look::Primary,
                    true,
                    false,
                    window,
                )
                .on_click(move |_, window, cx| {
                    super::pages::tournaments::parts::open_server_settings(
                        &st, &id, "overview", window, cx,
                    )
                })
                .into_any_element()
            }
            None => {
                let st = self.state.clone();
                let fg = tk.on_accent;
                hrow()
                    .id("discover-owners-link")
                    .flex_none()
                    .h(px(if dparts::phone(window) { 44. } else { 40. }))
                    .px(px(16.))
                    .gap(px(8.))
                    .items_center()
                    .justify_center()
                    .rounded(px(tk.shape_button()))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .map(crate::ui::kit::button::filled_look)
                    .cursor_pointer()
                    .text_size(px(14.))
                    .font_weight(FontWeight::MEDIUM)
                    .on_click(move |_, _, cx| {
                        if bot {
                            // the portal is part of the app (`/developers`)
                            st.update(cx, |s, cx| {
                                s.navigate(crate::state::Route::Developers { path: vec![] }, cx)
                            });
                        } else {
                            // the rules open beside the page
                            cx.open_url("https://zrzur.com/legal/discover-guidelines");
                        }
                    })
                    .child(crate::ui::dir_text::says_line(if bot {
                        t("Developer Portal")
                    } else {
                        t("Discover rules")
                    }))
                    .child(icon("arrow-square-out", 16., fg))
                    .into_any_element()
            }
        };
        let words = v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(4.))
            .child(
                kit::start(
                    div()
                        .text_size(px(18.))
                        .line_height(px(26.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(on_art),
                )
                .child(crate::ui::dir_text::says_line(if bot {
                    t("Made a bot?")
                } else {
                    t("Own a server?")
                })),
            )
            .child(
                kit::start(
                    div()
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .text_color(on_art),
                )
                .child(crate::ui::dir_text::says(
                    if bot {
                        t("List it from the bot's settings.")
                    } else {
                        t("List it from Server settings → Discover.")
                    }
                    .into_owned(),
                )),
            );
        let inner = if column {
            v_flex().items_stretch().gap(px(16.)).p(px(16.))
        } else {
            hrow().items_center().gap(px(16.)).py(px(20.)).px(px(24.))
        };
        div()
            .relative()
            .overflow_hidden()
            .rounded(px(tk.shape_card()))
            .border_1()
            .border_color(tk.accent.opacity(0.4))
            .bg(crate::ui::frame::mix(tk.accent, dz::page(), 0.12))
            .child(dparts::owners_dots())
            .child(
                inner
                    .relative()
                    .child(div().flex_none().child(icon(
                        if bot { "robot" } else { "users-three" },
                        24.,
                        on_art,
                    )))
                    .child(words)
                    .child(action),
            )
            .into_any_element()
    }
}

impl DiscoverView {
    /// What a listing page asks for.
    fn go_handler(
        &self,
        cx: &mut Context<Self>,
    ) -> std::rc::Rc<dyn Fn(super::discover_page::Go, &mut App)> {
        let view = cx.entity().downgrade();
        std::rc::Rc::new(move |go, cx: &mut App| {
            let _ = view.update(cx, |this, cx| match go {
                super::discover_page::Go::Back => this.close_page(cx),
                super::discover_page::Go::Server(id) => this.open_server_page(id, cx),
                super::discover_page::Go::Category { bot, category } => {
                    this.page = None;
                    this.list_offset = None;
                    this.tab = if bot { Tab::Bots } else { Tab::Servers };
                    this.category = Some(category);
                    this.show_all = false;
                    this.reload(cx);
                }
                super::discover_page::Go::Tag { bot, tag } => {
                    this.page = None;
                    this.list_offset = None;
                    this.tab = if bot { Tab::Bots } else { Tab::Servers };
                    this.category = None;
                    this.tag = Some(tag);
                    this.show_all = false;
                    this.reload(cx);
                }
            });
        })
    }

    /// `openDetail`: a card opens its page; a promoted one counts the click.
    fn open_detail(&mut self, item: &Listing, cx: &mut Context<Self>) {
        let promoted = self
            .browse
            .promoted
            .as_ref()
            .is_some_and(|r| r.items.iter().any(|i| i.id == item.id));
        if promoted {
            let (kind, id) = (if item.bot { "bots" } else { "servers" }, item.id.clone());
            kit::load(
                &self.state,
                cx,
                move |api| async move { api.discover_event(kind, &id, "click").await },
                |_: &mut Self, _, _| {},
            );
        }
        if item.bot {
            let known = item.clone();
            self.open_bot(item.id.clone(), Some(known), cx);
        } else {
            self.open_server_page(item.id.clone(), cx);
        }
    }

    fn remember_offset(&mut self) {
        if self.page.is_none() {
            self.list_offset = Some(self.scroll.offset());
        }
    }

    pub fn open_server_page(&mut self, slug: String, cx: &mut Context<Self>) {
        self.remember_offset();
        let st = self.state.clone();
        let go = self.go_handler(cx);
        let pane = self.pane.clone();
        self.page =
            Some(Page::Server(cx.new(|cx| {
                super::discover_page::ServerPage::new(st, slug, go, pane, cx)
            })));
        self.scroll.set_offset(gpui::Point::default());
        cx.notify();
    }

    pub fn open_bot_page(&mut self, id: String, cx: &mut Context<Self>) {
        let known = self
            .browse
            .featured
            .iter()
            .chain(self.browse.popular.iter())
            .chain(self.browse.fresh.iter())
            .chain(self.results.iter())
            .chain(self.browse.top_row.iter())
            .find(|i| i.bot && i.id == id)
            .cloned();
        self.open_bot(id, known, cx);
    }

    fn open_bot(&mut self, id: String, known: Option<Listing>, cx: &mut Context<Self>) {
        self.remember_offset();
        let st = self.state.clone();
        let go = self.go_handler(cx);
        let pane = self.pane.clone();
        self.page = Some(Page::Bot(cx.new(|cx| {
            super::discover_page::BotPage::new(st, id, known, go, pane, cx)
        })));
        self.scroll.set_offset(gpui::Point::default());
        cx.notify();
    }

    /// Back to the lists, where they were.
    pub fn close_page(&mut self, cx: &mut Context<Self>) {
        if self.page.take().is_some()
            && let Some(offset) = self.list_offset.take()
        {
            self.scroll.set_offset(offset);
        }
        cx.notify();
    }

    /// Top-row views count once per listing per visit (the server also
    /// counts each person once a day).
    fn count_views(&mut self, bot: bool, cx: &mut Context<Self>) {
        let kind = if bot { "bots" } else { "servers" };
        let fresh: Vec<String> = self
            .browse
            .promoted
            .iter()
            .flat_map(|r| r.items.iter())
            .filter(|i| self.seen_views.insert(i.id.clone()))
            .map(|i| i.id.clone())
            .collect();
        for id in fresh {
            kit::load(
                &self.state,
                cx,
                move |api| async move { api.discover_event(kind, &id, "view").await },
                |_: &mut Self, _, _| {},
            );
        }
    }

    /// Your bots, once, for the "your bot here" place.
    fn ensure_own_bots(&mut self, cx: &mut Context<Self>) {
        if self.own_bots.is_some() {
            return;
        }
        self.own_bots = Some(vec![]);
        kit::load(
            &self.state,
            cx,
            |api| async move { api.discover_own_bots().await },
            |this: &mut Self, r, cx| {
                if let Ok(v) = r {
                    let s = this.state.read(cx);
                    let users = v
                        .get("users")
                        .and_then(|u| u.as_array())
                        .cloned()
                        .unwrap_or_default();
                    let bots: Vec<super::modals::promote::PromoteTarget> = v
                        .get("bots")
                        .and_then(|b| b.as_array())
                        .into_iter()
                        .flatten()
                        .filter_map(|b| {
                            let id = kit::js(b, "_id")?.to_owned();
                            let user = users
                                .iter()
                                .find(|u| kit::js(u, "_id") == Some(id.as_str()));
                            let name = user
                                .and_then(|u| {
                                    kit::js(u, "display_name").or_else(|| kit::js(u, "username"))
                                })
                                .map(str::to_owned)
                                .unwrap_or_else(|| crate::ui::people::name(s, &id, None));
                            let icon = user
                                .and_then(|u| u.get("avatar"))
                                .and_then(|f| kit::file_url_of(s, f, "avatars"));
                            Some(super::modals::promote::PromoteTarget {
                                bot: true,
                                id,
                                name,
                                icon,
                            })
                        })
                        .collect();
                    this.own_bots = Some(bots);
                    cx.notify();
                }
            },
        );
    }

    /// `promotable`: a server or bot of yours that could take a free place.
    fn promotable(&self, cx: &App) -> Option<super::modals::promote::PromoteTarget> {
        let row = self.browse.promoted.as_ref()?;
        let taken: HashSet<&str> = row.items.iter().map(|i| i.id.as_str()).collect();
        if self.tab == Tab::Bots {
            return self
                .own_bots
                .as_ref()?
                .iter()
                .find(|b| !taken.contains(b.id.as_str()))
                .cloned();
        }
        let s = self.state.read(cx);
        let me = s.store.me.clone().unwrap_or_default();
        let mut servers: Vec<&zrzur_core::models::Server> = s
            .store
            .ordered_servers()
            .into_iter()
            .filter(|srv| {
                !taken.contains(srv.id.as_str())
                    && zrzur_core::permissions::server_permissions(&s.store, &srv.id) & (1 << 1)
                        != 0
            })
            .collect();
        let pick = servers.iter().position(|srv| srv.owner == me).unwrap_or(0);
        if servers.is_empty() {
            return None;
        }
        let srv = servers.swap_remove(pick);
        Some(super::modals::promote::PromoteTarget {
            bot: false,
            id: srv.id.clone(),
            name: srv.name.clone(),
            icon: srv
                .icon
                .as_ref()
                .and_then(|f| super::avatar::file_url(s, f)),
        })
    }
}

thread_local! {
    /// (lane screens) narrow windows: the search row is open
    static DISCOVER_SEARCH_OPEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl Render for DiscoverView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(tab) = cx.try_global::<OpenOn>().and_then(|o| o.0) {
            cx.set_global(OpenOn(None));
            self.set_tab(tab, window, cx);
        }
        if let Some(id) = cx.try_global::<OpenBot>().and_then(|o| o.0.clone()) {
            cx.set_global(OpenBot(None));
            self.open_bot_page(id, cx);
        }
        if std::mem::take(&mut self.clear_field) {
            self.query.update(cx, |s, cx| s.set_value("", window, cx));
        }
        let p = super::colors(cx);
        let tk = crate::ui::frame::tok::current();
        let view = cx.entity();
        let bot = self.tab == Tab::Bots;
        let rtl = super::is_rtl();

        // (lane discover) the sizes the web's media queries and `cqw` read
        let win_w = f32::from(window.viewport_size().width);
        let win_h = f32::from(window.viewport_size().height);
        let pane_w = match self.pane.0.get() {
            w if w > 0. => w,
            _ => win_w - RAIL_W,
        };
        // (lane screens) `@media (max-width: 899px)`: the tabs scroll on one
        // line, the search is an icon that opens its own row below
        let narrow = self.pane.vw(window) <= NARROW_W;
        let phone = dparts::phone(window);
        // `Content`: padding 16 clamp(16px, 3vw, 40px) 24, gap 24; phones 8 16 24, gap 16
        let pad_x = if phone {
            16.
        } else {
            (win_w * 0.03).clamp(16., 40.)
        };
        let pad_top = if phone { 8. } else { 16. };
        let gap = if phone { 16. } else { 24. };
        let search_open = narrow && DISCOVER_SEARCH_OPEN.with(std::cell::Cell::get);
        // `Bar`: 64 high and sticky; narrow 44, in the page, the field on its own row
        let bar_h = if narrow {
            44. + if search_open { 52. } else { 0. }
        } else {
            64.
        };
        let tab_h = if narrow { 44. } else { 64. };
        let scrolled = -f32::from(self.scroll.offset().y);
        // `TopMark` (24 down) has left the screen: the bar stands on a strip
        let stuck = !narrow && scrolled > 24.;

        // ---- the bar: tabs and the search
        let mut tabs = vec![
            (Tab::Servers, "users-three", t("Servers")),
            (Tab::Bots, "robot", t("Bots")),
        ];
        if self.teams_on(cx) {
            tabs.push((Tab::Teams, "users", t("Teams")));
        }
        // public tournaments: signed in, on a node that has them
        if self.tournaments_on(cx) {
            tabs.push((Tab::Tournaments, "trophy", t("Tournaments")));
        }
        let mut tab_row = hrow()
            .id("discover-tabs")
            .flex_none()
            .h(px(tab_h))
            .gap(px(4.))
            // the first tab's words start where the page's do
            .when(!narrow, |d| {
                if crate::ui::is_rtl() {
                    d.mr(px(-12.))
                } else {
                    d.ml(px(-12.))
                }
            })
            .when(narrow, |d| d.flex_1().min_w_0().overflow_x_scroll());
        for (tab, ic, label) in tabs {
            // `tabSelected`: a listing's page keeps its kind's tab
            let selected = self.tab == tab;
            let v = view.clone();
            let label = label.into_owned();
            let (muted, primary, fill) = (tk.fg_muted, tk.fg_primary, tk.accent_fill);
            let pad = if narrow { 10. } else { 12. };
            tab_row = tab_row.child(
                div()
                    .id(SharedString::from(format!("discover-tab-{tab:?}")))
                    .flex_none()
                    .h_full()
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        v.update(cx, |this, cx| this.set_tab(tab, window, cx))
                    })
                    .child(crate::ui::kit::presence::hovered(
                        SharedString::from(format!("discover-tab-touch-{tab:?}")),
                        120,
                        move |ht| {
                            let fg = if selected {
                                primary
                            } else {
                                crate::ui::kit::presence::lerp_color(muted, primary, ht)
                            };
                            hrow()
                                .relative()
                                .h(px(tab_h))
                                .px(px(pad))
                                .gap(px(8.))
                                .items_center()
                                .text_size(px(15.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(fg)
                                .whitespace_nowrap()
                                .child(icon(ic, 20., fg))
                                .child(crate::ui::dir_text::says_line(label))
                                // the open one: a short underline
                                .when(selected, |d| {
                                    d.child(
                                        div()
                                            .absolute()
                                            .bottom_0()
                                            .left(px(12.))
                                            .right(px(12.))
                                            .h(px(3.))
                                            .rounded_t(px(4.))
                                            .bg(fill),
                                    )
                                })
                                .into_any_element()
                        },
                    )),
            );
        }

        // `Find`: the small search at the end of the bar
        let field_value = self.query.read(cx).value().to_string();
        let focused = self.query.read(cx).focus_handle(cx).is_focused(window);
        let page_bg = dz::page();
        let (rest_border, hover_border) =
            (tk.fg_primary.opacity(0.12), tk.fg_primary.opacity(0.20));
        let trailing: AnyElement = if field_value.is_empty() {
            // the key that jumps here
            div()
                .when(phone, |d| d.hidden())
                .flex_none()
                .size(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .border_1()
                .border_color(dz::edge())
                .text_size(px(12.))
                .text_color(tk.fg_muted)
                .child("/")
                .into_any_element()
        } else {
            let v = view.clone();
            let (secondary, primary) = (tk.fg_secondary, tk.fg_primary);
            div()
                .id("discover-clear-search")
                .flex_none()
                .size(px(if phone { 44. } else { 24. }))
                .when(phone, |d| if rtl { d.ml(px(-12.)) } else { d.mr(px(-12.)) })
                .rounded(px(tk.shape_chip()))
                .cursor_pointer()
                .tooltip(crate::ui::kit::tooltip::tooltip(
                    t("Clear search").into_owned(),
                ))
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    v.update(cx, |this, cx| {
                        this.query.update(cx, |s, cx| s.set_value("", window, cx));
                        let focus = this.query.read(cx).focus_handle(cx);
                        window.focus(&focus, cx);
                        this.typed(cx);
                    })
                })
                .child(crate::ui::kit::presence::hovered(
                    "discover-clear-touch",
                    120,
                    move |ht| {
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(
                                "x",
                                16.,
                                crate::ui::kit::presence::lerp_color(secondary, primary, ht),
                            ))
                            .into_any_element()
                    },
                ))
                .into_any_element()
        };
        let focus_shadow = tk.field_focus_shadow();
        let find = hrow()
            .id("discover-search")
            .relative()
            .when(!narrow, |d| d.w(px(320.)).min_w(px(160.)))
            .when(narrow, |d| d.w_full().min_w(px(120.)).mb(px(8.)))
            .h(px(if narrow { 44. } else { 40. }))
            .px(px(12.))
            .gap(px(8.))
            .items_center()
            .rounded(px(tk.shape_field()))
            .border_1()
            .border_color(if focused { tk.focus } else { rest_border })
            .bg(page_bg.opacity(0.45))
            .when(focused, |d| d.shadow(focus_shadow))
            .when(!focused, |d| {
                d.hover(move |d| d.border_color(hover_border).bg(page_bg.opacity(0.60)))
            })
            .text_color(tk.fg_muted)
            .child(icon("magnifying-glass", 16., tk.fg_muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(if narrow { 16. } else { 14. }))
                    .text_color(tk.fg_primary)
                    .child(Input::new(&self.query).appearance(false)),
            )
            .child(trailing);

        let bar = if narrow {
            let open = search_open;
            let toggle = div()
                .id("discover-search-toggle")
                .flex_none()
                .size(px(44.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(tk.shape_button()))
                .cursor_pointer()
                .on_click({
                    let v = view.clone();
                    move |_, window, cx| {
                        DISCOVER_SEARCH_OPEN.with(|o| o.set(!o.get()));
                        if !open {
                            let focus = v.read(cx).query.read(cx).focus_handle(cx);
                            window.focus(&focus, cx);
                        }
                        cx.refresh_windows();
                    }
                })
                // (lane icons) Discover.tsx SearchToggle: x while open, 24 px
                .child(icon(
                    if open { "x" } else { "magnifying-glass" },
                    24.,
                    tk.fg_primary,
                ));
            v_flex()
                .w_full()
                .min_h(px(44.))
                .child(
                    hrow()
                        .w_full()
                        .items_center()
                        .gap(px(4.))
                        .child(tab_row)
                        .child(toggle),
                )
                .when(search_open, |d| d.child(find))
        } else {
            v_flex().child(
                hrow()
                    .h(px(64.))
                    .items_center()
                    .gap(px(16.))
                    .child(tab_row)
                    .child(div().flex_1())
                    .child(find),
            )
        };
        let bar_layer = |bar: gpui::Div| {
            div()
                .w_full()
                .relative()
                .when(stuck, |d| {
                    // the solid strip, edge to edge
                    d.child(
                        div()
                            .absolute()
                            .inset_0()
                            .bg(dz::page())
                            .border_b_1()
                            .border_color(tk.border_subtle),
                    )
                })
                .child(
                    div()
                        .w_full()
                        .max_w(px(1200.))
                        .mx_auto()
                        .px(px(pad_x))
                        .child(bar),
                )
        };

        // ---- below the bar
        let mut hero_block: Option<AnyElement> = None;
        let mut content = v_flex()
            .w_full()
            .max_w(px(1200.))
            .mx_auto()
            .px(px(pad_x))
            .pb(px(24.))
            .gap(px(gap));
        let mut on_hero = false;
        let mut hero_h = 0f32;
        let mut sticky_words: Option<AnyElement> = None;

        if let Some(page) = &self.page {
            content = content.child(match page {
                Page::Server(v) => v.clone().into_any_element(),
                Page::Bot(v) => v.clone().into_any_element(),
            });
        } else if self.tab == Tab::Teams {
            if let Some(teams) = &self.teams {
                // `TeamsDiscover` with Discover's `Hero`, lit by the teams shown
                let title = kit::plain(&t("Teams looking for <0>players</0>"));
                let line = t("Open a team to apply, or start your own.").into_owned();
                let lit = teams.read(cx).lit();
                let height: f32 = if pane_w < 600. { 280. } else { 340. };
                let top = pad_top + bar_h + gap - if pane_w < 600. { 68. } else { 104. };
                hero_block = Some(
                    div()
                        .relative()
                        .w_full()
                        .h(px((height + top).max(0.)))
                        .overflow_hidden()
                        .child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .top(px(top))
                                .child(dparts::hero(lit, title, line, pane_w)),
                        )
                        .into_any_element(),
                );
                on_hero = true;
                content = content.child(teams.clone());
            }
        } else if self.tab == Tab::Tournaments {
            if let Some(list) = &self.tournaments {
                // (lane tourney) DiscoverTournaments wears the servers tab's `Hero`:
                // the same sky edge to edge, lit by `live_now`
                {
                    let title = kit::plain(&t("Find your next <0>tournament</0>"));
                    let line = t("Public tournaments of every server on Zrzur.").into_owned();
                    let lit = list.read(cx).live_now();
                    let height: f32 = if pane_w < 600. { 280. } else { 340. };
                    let top = pad_top + bar_h + gap - if pane_w < 600. { 68. } else { 104. };
                    hero_block = Some(
                        div()
                            .relative()
                            .w_full()
                            .h(px((height + top).max(0.)))
                            .overflow_hidden()
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .right_0()
                                    .top(px(top))
                                    .child(dparts::hero(lit, title, line, pane_w)),
                            )
                            .into_any_element(),
                    );
                    on_hero = true;
                }
                content = content.child(list.clone());
            }
        } else {
            let typed = self.query.read(cx).value().trim().to_owned();
            let typing = !typed.is_empty();
            let show_results = !self.browsing() || typing;
            let columns = self.columns(window);
            if !show_results {
                // `Hero`: the sky, edge to edge under the bar, its top under the bar too
                let title = kit::plain(&if bot {
                    t("Find the right <0>bot</0>")
                } else {
                    t("Find your <0>community</0>")
                });
                let line = if bot {
                    t("See what each bot does and which permissions it asks for.")
                } else {
                    t("Communities reviewed by the Zrzur team.")
                }
                .into_owned();
                let lit = self.browse.popular.len() + self.browse.featured.len();
                let height: f32 = if pane_w < 600. { 280. } else { 340. };
                let top = pad_top + bar_h + gap - if pane_w < 600. { 68. } else { 104. };
                hero_h = (height + top).max(0.);
                hero_block = Some(
                    div()
                        .relative()
                        .w_full()
                        .h(px((height + top).max(0.)))
                        .overflow_hidden()
                        .child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .top(px(top))
                                .child(dparts::hero(lit, title, line, pane_w)),
                        )
                        .into_any_element(),
                );
                on_hero = true;
            }

            // `Words`: the topics as big words, the current one lit (wrapping
            // from 601 px, gap 4/24; phones scroll them sideways, gap 16,
            // and they stay at the top once the page scrolls under them)
            let make_words = |sticky: bool| {
                let mut row = div()
                    .flex()
                    .when(rtl, |d| d.flex_row_reverse())
                    .when(!phone, |d| d.flex_wrap().gap_x(px(24.)).gap_y(px(4.)))
                    .when(phone, |d| d.flex_none().gap(px(16.)));
                let word = |id: String,
                            label: String,
                            current: bool,
                            on: std::rc::Rc<dyn Fn(&mut App)>| {
                    let (muted, primary) = (tk.fg_muted, tk.fg_primary);
                    div()
                        .id(SharedString::from(format!("discover-word-{id}")))
                        .flex_none()
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .min_h(px(44.))
                        .when(phone, |d| d.min_w(px(44.)).justify_center())
                        .text_size(px(if phone { 16. } else { 18. }))
                        .line_height(px(24.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .whitespace_nowrap()
                        .text_color(if current { primary } else { muted })
                        .hover(move |d| d.text_color(primary))
                        .on_click(move |_, _, cx| on(cx))
                        .child(crate::ui::dir_text::says_line(label))
                };
                {
                    let v = view.clone();
                    // `clearAll`
                    row = row.child(word(
                        "all".into(),
                        t("All").into_owned(),
                        self.category.is_none() && self.tag.is_none() && !typing,
                        std::rc::Rc::new(move |cx: &mut App| {
                            v.update(cx, |this, cx| this.clear_all(cx))
                        }),
                    ));
                }
                for (id, _) in if bot {
                    BOT_CATEGORIES
                } else {
                    SERVER_CATEGORIES
                } {
                    let v = view.clone();
                    let pick = (*id).to_owned();
                    row = row.child(word(
                        (*id).to_owned(),
                        category_label(id),
                        self.category.as_deref() == Some(*id),
                        std::rc::Rc::new(move |cx: &mut App| {
                            let pick = pick.clone();
                            v.update(cx, |this, cx| this.pick_category(pick, cx))
                        }),
                    ));
                }
                if let Some(tag) = self.tag.clone() {
                    // the tag in use: pressed, it comes off
                    let v = view.clone();
                    let primary = tk.fg_primary;
                    row = row.child(
                        hrow()
                            .id("discover-word-tag")
                            .flex_none()
                            .min_h(px(44.))
                            .gap(px(8.))
                            .items_center()
                            .cursor_pointer()
                            .text_size(px(if phone { 16. } else { 18. }))
                            .line_height(px(24.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(primary)
                            .tooltip(crate::ui::kit::tooltip::tooltip(
                                t("Remove filter").into_owned(),
                            ))
                            .on_click(move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.tag = None;
                                    this.reload(cx);
                                })
                            })
                            .child(crate::ui::dir_text::auto_line(format!("#{tag}")))
                            .child(icon("x", 16., primary)),
                    );
                }
                div()
                    .id(if sticky {
                        "discover-words-stuck"
                    } else {
                        "discover-words"
                    })
                    .w_full()
                    .when(!sticky, |d| d.mt(px(8.)))
                    .py(px(4.))
                    .when(phone, |d| d.overflow_x_scroll())
                    .child(row)
            };
            let words = make_words(false);
            // `Words` on a phone: `position: sticky; top: 0`
            let words_y = if on_hero {
                hero_h + gap
            } else {
                pad_top + bar_h + gap
            };
            if phone && scrolled > words_y + 8. {
                sticky_words = Some(
                    div()
                        .w_full()
                        .bg(dz::page())
                        .px(px(pad_x))
                        .child(make_words(true))
                        .into_any_element(),
                );
            }
            // `MainList`: at least a screen high, so the bar can stick
            let mut main = v_flex().gap(px(8.)).min_w_0().min_h(px(win_h)).child(words);

            if show_results {
                // `shown`: what the page can tell now, then the API's list
                let shown: Vec<Listing> = if typing {
                    let pool: Vec<Listing> = self
                        .browse
                        .featured
                        .iter()
                        .chain(self.browse.popular.iter())
                        .chain(self.browse.fresh.iter())
                        .chain(self.results.iter())
                        .filter(|i| {
                            i.bot == bot
                                && self
                                    .category
                                    .as_ref()
                                    .is_none_or(|c| i.category.as_ref() == Some(c))
                                && self
                                    .language
                                    .as_ref()
                                    .is_none_or(|l| i.language.as_ref() == Some(l))
                                && self.tag.as_ref().is_none_or(|t| i.tags.contains(t))
                        })
                        .cloned()
                        .collect();
                    let local = dparts::find_local(&pool, &typed);
                    if self.answered.as_deref() == Some(typed.as_str()) {
                        dparts::merge_results(&self.results, &local)
                    } else {
                        local
                    }
                } else {
                    self.results.clone()
                };
                let waiting =
                    self.loading || (typing && self.answered.as_deref() != Some(typed.as_str()));
                let title = if typing || !self.q.is_empty() {
                    super::tf(
                        "Results for “{0}”",
                        &[kit::s(if typing {
                            typed.clone()
                        } else {
                            self.q.clone()
                        })],
                    )
                } else if let Some(tag) = &self.tag {
                    format!("#{tag}")
                } else if let Some(c) = &self.category {
                    category_label(c)
                } else if bot {
                    t("All bots").into_owned()
                } else {
                    t("All servers").into_owned()
                };
                let v = view.clone();
                let sort = parts::segmented(
                    &p,
                    "discover-sort",
                    &self.sort,
                    vec![
                        (Sort::Popular, t("Popular").into(), None),
                        (Sort::New, t("New").into(), None),
                    ],
                    move |value, _, cx| {
                        v.update(cx, |this, cx| {
                            this.sort = value;
                            this.reload(cx);
                        })
                    },
                );
                // `ResultsHead`
                main = main.child(
                    hrow()
                        .flex_wrap()
                        .my(px(8.))
                        .items_center()
                        .justify_between()
                        .gap(px(16.))
                        .child(
                            v_flex()
                                .min_w_0()
                                .child(
                                    kit::auto_dir(&title)
                                        .text_size(px(22.))
                                        .line_height(px(30.))
                                        .font_weight(FontWeight::BOLD),
                                )
                                .child(
                                    kit::start(
                                        div()
                                            .min_h(px(20.))
                                            .text_size(px(13.))
                                            .line_height(px(20.))
                                            .text_color(tk.fg_muted),
                                    )
                                    .when(
                                        !shown.is_empty(),
                                        |d| {
                                            d.child(crate::ui::dir_text::says(super::tf(
                                                "{0, plural, one {# result} other {# results}}",
                                                &[kit::n(shown.len() as i64)],
                                            )))
                                        },
                                    ),
                                ),
                        )
                        .child(sort),
                );
                let mut grid = dparts::rows(columns);
                for item in &shown {
                    grid = grid.child(self.card(item, window, cx));
                }
                if waiting && shown.is_empty() {
                    grid = grid.children(dparts::skeletons(6, window));
                }
                main = main.child(grid);
                if !waiting && !self.failed && shown.is_empty() {
                    let v = view.clone();
                    let clear = dparts::primary_button(
                        "discover-clear",
                        t("Clear filters").into_owned(),
                        dparts::Look::Secondary,
                        false,
                        false,
                        window,
                    )
                    .on_click(move |_, window, cx| {
                        v.update(cx, |this, cx| {
                            this.query.update(cx, |s, cx| s.set_value("", window, cx));
                            this.clear_all(cx);
                        })
                    })
                    .into_any_element();
                    main = main.child(kit::empty_state(
                        Art::Search,
                        t("Nothing matches your search.").into_owned(),
                        Some(t("Try another word, tag or category.").into_owned()),
                        Some(clear),
                    ));
                    if !self.browse.popular.is_empty() {
                        let mut four = dparts::rows(columns);
                        for item in self.browse.popular.clone().iter().take(4) {
                            four = four.child(self.card(item, window, cx));
                        }
                        main = main.child(div().flex_1()).child(dparts::section(
                            "lightning",
                            if bot {
                                t("Popular bots")
                            } else {
                                t("Popular communities")
                            }
                            .into_owned(),
                            None,
                            four.into_any_element(),
                        ));
                    }
                }
                if self.has_more {
                    let v = view.clone();
                    main = main.child(
                        hrow().justify_center().child(
                            dparts::primary_button(
                                "discover-more",
                                if self.loading {
                                    t("Loading…")
                                } else {
                                    t("Load more")
                                }
                                .into_owned(),
                                dparts::Look::Secondary,
                                true,
                                self.loading,
                                window,
                            )
                            .on_click(move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    if !this.loading {
                                        this.load(false, cx)
                                    }
                                })
                            }),
                        ),
                    );
                }
            } else {
                // the browse page (`page()`): each listing once
                let mut seen = HashSet::new();
                let headline = self
                    .browse
                    .popular
                    .iter()
                    .chain(self.browse.featured.iter())
                    .find(|i| i.boost.as_deref() == Some("MegaBoost"))
                    .cloned();
                if let Some(h) = &headline {
                    seen.insert(h.id.clone());
                }
                let mut top: Vec<Listing> = headline.into_iter().collect();
                top.extend(once(&self.browse.top_row, &mut seen));
                let picked = once(&self.browse.featured, &mut seen);
                let all: Vec<Listing> = self
                    .browse
                    .popular
                    .iter()
                    .chain(self.browse.featured.iter())
                    .chain(self.browse.fresh.iter())
                    .cloned()
                    .collect();
                let list = once(&all, &mut seen);
                // a free top-row place is offered beside the paid ones
                let free = if self.browse.promoted.as_ref().is_some_and(|r| r.open > 0) {
                    if bot {
                        self.ensure_own_bots(cx);
                    }
                    self.promotable(cx)
                } else {
                    None
                };
                if !top.is_empty() || free.is_some() {
                    let mut grid = dparts::rows(columns);
                    for item in &top {
                        grid = grid.child(self.card(item, window, cx));
                    }
                    if let Some(target) = free {
                        grid = grid.child(self.promote_slot(target, window));
                    }
                    // only a row that is on sale has the heading
                    main = main.child(if self.browse.promoted.is_some() {
                        dparts::section(
                            "megaphone",
                            t("Top row").into_owned(),
                            None,
                            grid.into_any_element(),
                        )
                        .into_any_element()
                    } else {
                        grid.into_any_element()
                    });
                }
                if !picked.is_empty() {
                    let mut grid = dparts::rows(columns);
                    for item in &picked {
                        grid = grid.child(self.card(item, window, cx));
                    }
                    main = main.child(dparts::section(
                        "seal-check",
                        t("Hand-picked").into_owned(),
                        None,
                        grid.into_any_element(),
                    ));
                }
                if !list.is_empty() {
                    let more = (self.browse.popular.len() >= PAGE_SIZE).then(|| {
                        let v = view.clone();
                        dparts::see_all("discover-see-all", window, move |_, cx| {
                            v.update(cx, |this, cx| {
                                // "view=all": the result list without filters
                                this.sort = Sort::Popular;
                                this.show_all = true;
                                this.reload(cx);
                            })
                        })
                    });
                    let mut grid = dparts::rows(columns);
                    for item in &list {
                        grid = grid.child(self.card(item, window, cx));
                    }
                    main = main.child(dparts::section(
                        "squares-four",
                        if bot { t("All bots") } else { t("All servers") }.into_owned(),
                        more,
                        grid.into_any_element(),
                    ));
                }
                if self.loading && list.is_empty() && picked.is_empty() {
                    main = main.child(dparts::rows(columns).children(dparts::skeletons(8, window)));
                }
                if !self.loading
                    && !self.failed
                    && self.browse.popular.is_empty()
                    && self.browse.featured.is_empty()
                {
                    main = main.child(kit::empty_state(
                        Art::Communities,
                        if bot {
                            t("No bots are listed yet.")
                        } else {
                            t("No servers are listed yet.")
                        }
                        .into_owned(),
                        None,
                        None,
                    ));
                }
                // the last section sits at the foot of the list
                main = main
                    .child(div().flex_1())
                    .child(self.owners_card(window, cx));
            }
            content = content.child(main);

            if self.failed {
                let v = view.clone();
                content = content.child(kit::empty_state(
                    Art::Offline,
                    t("Discover couldn't be loaded right now.").into_owned(),
                    None,
                    Some(
                        dparts::primary_button(
                            "discover-retry",
                            t("Try again").into_owned(),
                            dparts::Look::Secondary,
                            false,
                            false,
                            window,
                        )
                        .on_click(move |_, _, cx| v.update(cx, |this, cx| this.reload(cx)))
                        .into_any_element(),
                    ),
                ));
            }
            // (lane pagesx) `OfficialServerLink`: questions go to the Discover server
            content = content.child(super::pages::official_server_link::official_server_link(
                &self.state,
                super::pages::official_server_link::OfficialServer::Discover,
                cx,
            ));
        }
        let content = content.pt(px(if on_hero { gap } else { pad_top + bar_h + gap }));

        // the bar over the page: sticky on wide windows, in the page on narrow ones
        let bar_el = bar_layer(bar);
        let (bar_in_page, bar_on_top) = if narrow {
            (Some(bar_el), None)
        } else {
            (None, Some(bar_el))
        };
        let scroll_body = div()
            .relative()
            .w_full()
            .children(hero_block)
            .child(content)
            .when_some(bar_in_page, |d, b| {
                d.child(
                    div()
                        .absolute()
                        .top(px(pad_top))
                        .left_0()
                        .right_0()
                        .child(b),
                )
            });
        let root = v_flex()
            .relative()
            .size_full()
            .bg(dz::page())
            .text_color(tk.fg_primary)
            .child(self.pane.probe())
            .child(
                div()
                    .id("discover-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    // the bar's strip follows the scroll
                    .on_scroll_wheel(cx.listener(|_, _, _, cx| cx.notify()))
                    .child(scroll_body),
            )
            .when_some(sticky_words, |d, w| {
                d.child(div().absolute().top_0().left_0().right_0().child(w))
            })
            .when_some(bar_on_top, |d, b| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px((pad_top - scrolled).max(0.)))
                        .child(b),
                )
            });
        root
    }
}

/// Development commands: `discover` opens it (the caller routes).
pub fn dev(cmd: &str, _arg: &str, state: &Entity<AppState>, cx: &mut App) -> bool {
    if cmd == "discover" {
        state.update(cx, |s, cx| s.navigate(crate::state::Route::Discover, cx));
        return true;
    }
    false
}
