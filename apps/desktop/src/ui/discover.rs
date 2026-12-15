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
    AnyElement, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Subscription, Task, Window, div, img, prelude::FluentBuilder, px,
};
use gpui_component::{
    input::{Input, InputEvent, InputState},
    v_flex,
};
use serde_json::Value;
use zrzur_i18n::t;

use super::frame::square_avatar;
use super::home_kit::{self as kit, Art, hrow, icon, tok};
use super::settings::parts::{self, Variant};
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
    pub featured: bool,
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
            icon: v.get(if bot { "avatar" } else { "icon" }).filter(|x| !x.is_null()).cloned(),
            banner: v.get("banner").filter(|x| !x.is_null()).cloned(),
            verified: if bot {
                v.get("verified").and_then(|x| x.as_bool()).unwrap_or(false)
            } else {
                // ServerFlags.Verified (1) | Official (2)
                v.get("flags").and_then(|x| x.as_i64()).unwrap_or(0) & 3 != 0
            },
            featured: v.get("featured").and_then(|x| x.as_bool()).unwrap_or(false),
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
    for c in v.get("channels").and_then(|c| c.as_array()).into_iter().flatten() {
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

impl PaneWidth {
    /// An empty layer over the page that measures it; a new column count
    /// draws the window again.
    pub fn probe(&self) -> impl IntoElement {
        let cell = self.0.clone();
        gpui::canvas(
            move |b, window, _| {
                let w = f32::from(b.size.width);
                let old = cell.replace(w);
                if old > 0. && columns_at(old + RAIL_W) != columns_at(w + RAIL_W) {
                    window.refresh();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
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
    items.iter().filter(|i| seen.insert(i.id.clone())).cloned().collect()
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
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(t("Search servers").into_owned()));
        let subs = vec![
            cx.subscribe_in(&query, window, |this: &mut Self, _, ev: &InputEvent, _, cx| match ev {
                InputEvent::Change => this.typed(cx),
                InputEvent::PressEnter { .. } => {
                    this.timer = None;
                    this.send_query(cx);
                }
                _ => {}
            }),
            cx.observe(&state, |this: &mut Self, _, cx| this.ensure_loaded(cx)),
            cx.subscribe_in(&state, window, |this: &mut Self, _, ev: &StateEvent, window, cx| {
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
                            this.category = (!d.arg.is_empty() && d.arg != "all").then(|| d.arg.clone());
                            this.reload(cx);
                        }
                        "discover-server" => this.open_server_page(d.arg.clone(), cx),
                        "discover-bot" => this.open_bot_page(d.arg.clone(), cx),
                        "discover-back" => this.close_page(cx),
                        "discover-sort" => {
                            this.sort = if d.arg == "new" { Sort::New } else { Sort::Popular };
                            this.reload(cx);
                        }
                        _ => {}
                    }
                }
            }),
        ];
        let mut this = Self {
            state,
            tab: Tab::Servers,
            query,
            q: String::new(),
            category: None,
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
        self.state.read(cx).config.as_ref().is_some_and(|c| c.feature("teams"))
    }

    fn tournaments_on(&self, cx: &App) -> bool {
        self.state.read(cx).config.as_ref().is_some_and(|c| c.feature("tournaments"))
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
            self.teams = Some(cx.new(|cx| super::teams::TeamsDiscover::new(st, cx)));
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
        self.timer = Some(cx.spawn(async move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            cx.background_executor().timer(Duration::from_millis(120)).await;
            let _ = this.update(cx, |this, cx| this.send_query(cx));
        }));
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
        !self.show_all && self.q.is_empty() && self.category.is_none()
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
        let key = format!("{:?}|{}|{:?}|{:?}|{}", self.tab, self.q, self.category, self.sort, self.show_all);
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
            let featured = pairs(vec![("featured", Some("true".into())), ("limit", Some("6".into()))]);
            let popular = pairs(vec![("sort", Some("popular".into())), ("limit", Some(PAGE_SIZE.to_string()))]);
            let fresh = pairs(vec![("sort", Some("new".into())), ("limit", Some("8".into()))]);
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
                                .filter(|row| row.get("slots").and_then(|x| x.as_i64()).unwrap_or(0) > 0)
                                .map(|row| PromotedRow {
                                    open: row.get("open").and_then(|x| x.as_i64()).unwrap_or(0),
                                    items: listings(&row, bot),
                                });
                            let top_row = promoted.as_ref().map(|r| r.items.clone()).unwrap_or_default();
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
        let pairs: Vec<(&'static str, Option<String>)> = vec![
            ("query", (!self.q.is_empty()).then(|| self.q.clone())),
            ("category", self.category.clone()),
            ("sort", Some(if self.sort == Sort::New { "new" } else { "popular" }.into())),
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

    fn cards(&self, items: &[Listing], window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let mut grid = div().grid().grid_cols(self.columns(window)).gap(px(8.)).w_full();
        for item in items {
            grid = grid.child(self.card(item, cx));
        }
        grid.into_any_element()
    }

    /// `ListingCard`
    fn card(&self, item: &Listing, cx: &mut Context<Self>) -> AnyElement {
        let s = self.state.read(cx);
        let p = super::colors(cx);
        let rtl = super::is_rtl();
        let banner = item.banner.as_ref().and_then(|f| kit::file_url_of(s, f, "banners"));
        let icon_url = item
            .icon
            .as_ref()
            .and_then(|f| kit::file_url_of(s, f, if item.bot { "avatars" } else { "icons" }));
        let member = !item.bot && s.store.servers.contains_key(&item.id);
        let busy = self.busy.as_deref() == Some(item.id.as_str());

        let picture = div()
            .relative()
            .h(px(100.))
            .flex_none()
            .bg(super::discover_art::sky(&item.id))
            .child(super::discover_art::listing_art(
                item.bot,
                item.category.as_deref(),
                &item.id,
                item.count,
                item.online,
            ))
            .when_some(banner, |d, url| {
                d.child(img(url).absolute().inset_0().size_full().object_fit(ObjectFit::Cover))
            })
            .when(item.boost.is_some(), |d| {
                // `useTierName`
                let label = match item.boost.as_deref() {
                    Some("MegaBoost") => t("Headline"),
                    Some("SuperBoost") => t("Spotlight"),
                    _ => t("Promoted"),
                };
                // (lane pagesx) `Marks`: the tier pill, then the "Ad" label (`AdLabel`)
                d.child(
                    hrow()
                        .absolute()
                        .top(px(8.))
                        .when(!rtl, |d| d.right(px(8.)))
                        .when(rtl, |d| d.left(px(8.)))
                        .gap(px(6.))
                        .items_center()
                        .child(
                            hrow()
                                .h(px(24.))
                                .px(px(8.))
                                .gap(px(4.))
                                .items_center()
                                .rounded(px(999.))
                                .bg(tok::bg_raised())
                                .border_1()
                                .border_color(tok::accent())
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .child(icon("lightning", 12., tok::fg_primary()))
                                .child(label.into_owned()),
                        )
                        .child(super::pages::ad_label::ad_label(
                            SharedString::from(format!("ad-{}", item.id)),
                            if item.bot { super::pages::ad_label::AdKind::Bots } else { super::pages::ad_label::AdKind::Servers },
                            item.name.clone(),
                        )),
                )
            });
        let ring = div()
            .absolute()
            .top(px(70.))
            .when(!rtl, |d| d.left(px(8.)))
            .when(rtl, |d| d.right(px(8.)))
            .p(px(4.))
            .rounded(px(18.))
            .bg(tok::box_bg())
            .child(if item.bot {
                super::avatar::avatar(icon_url, 52., &p, None)
            } else {
                square_avatar(icon_url, &item.name, 52.)
            });

        let mut meta = hrow()
            .gap(px(10.))
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(tok::fg_muted());
        let mut has_meta = false;
        if let Some(c) = item.category.as_deref().filter(|c| !category_label(c).is_empty()) {
            let icon_name = (if item.bot { BOT_CATEGORIES } else { SERVER_CATEGORIES })
                .iter()
                .find(|(id, _)| *id == c)
                .map(|(_, i)| *i)
                .unwrap_or("squares-four");
            meta = meta.child(
                hrow()
                    .gap(px(4.))
                    .items_center()
                    .child(icon(icon_name, 14., tok::fg_muted()))
                    .child(category_label(c)),
            );
            has_meta = true;
        }
        if let Some(l) = &item.language {
            meta = meta.child(
                hrow()
                    .gap(px(4.))
                    .items_center()
                    .child(icon("globe", 14., tok::fg_muted()))
                    .child(language_label(l)),
            );
            has_meta = true;
        }
        let about = item.description.trim().to_owned();
        let mut tags = div().flex().flex_wrap().gap(px(4.));
        for tag in item.tags.iter().take(5) {
            tags = tags.child(
                hrow()
                    .h(px(22.))
                    .px(px(8.))
                    .items_center()
                    .rounded(px(999.))
                    .bg(tok::fg_5())
                    .text_size(px(12.))
                    .text_color(tok::fg_secondary())
                    .child(div().text_color(tok::fg_muted()).child("#"))
                    .child(tag.clone()),
            );
        }
        let count = if item.bot {
            super::tf(
                "{0, plural, =0 {Not in any servers yet} one {In # server} other {In # servers}}",
                &[kit::n(item.count)],
            )
        } else {
            super::tf("{0, plural, one {# member} other {# members}}", &[kit::n(item.count)])
        };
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
        let action = parts::button(
            &p,
            SharedString::from(format!("discover-act-{}", item.id)),
            action_label.into_owned(),
            Variant::Tonal,
        )
        .when(busy, |d| d.opacity(0.5))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            if it.bot {
                super::modals::bots::open_add_bot(window, cx, &st, &it.id, None);
            } else {
                view.update(cx, |this, cx| {
                    if this.busy.is_none() {
                        this.join(&it, cx)
                    }
                });
            }
        });

        let body = v_flex()
            .flex_1()
            .gap(px(6.))
            .pt(px(38.))
            .px(px(12.))
            .pb(px(12.))
            .child(
                hrow()
                    .gap(px(6.))
                    .items_center()
                    .min_w_0()
                    .child(
                        kit::auto_dir(&item.name)
                            .min_w_0()
                            .truncate()
                            .text_size(px(15.))
                            .line_height(px(22.))
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .when(item.verified, |d| d.child(icon("seal-check", 16., tok::accent_text())))
                    .when(item.bot, |d| {
                        d.child(
                            div()
                                .flex_none()
                                .px(px(4.))
                                .rounded(px(4.))
                                .bg(tok::accent())
                                .text_size(px(10.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(gpui::white())
                                .child(t("Bot").into_owned()),
                        )
                    }),
            )
            .when(has_meta, |d| d.child(meta))
            .child(if about.is_empty() {
                kit::start(
                    div()
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .text_color(tok::fg_muted())
                        .child(t("No description yet.").into_owned()),
                )
            } else {
                kit::auto_dir(&about)
                    .line_clamp(3)
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(tok::fg_secondary())
            })
            .when(!item.tags.is_empty(), |d| d.child(tags))
            .child(div().flex_1())
            .child(
                hrow()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        hrow()
                            .gap(px(6.))
                            .items_center()
                            .min_w_0()
                            .text_size(px(13.))
                            .text_color(tok::fg_secondary())
                            .child(icon(if item.bot { "robot" } else { "users" }, 16., tok::fg_secondary()))
                            .child(div().min_w_0().truncate().child(count)),
                    )
                    .child(action),
            );

        let st = self.state.clone();
        let it = item.clone();
        let view_open = cx.entity();
        v_flex()
            .id(SharedString::from(format!("discover-card-{}", item.id)))
            .relative()
            .min_w_0()
            .min_h(px(360.))
            .overflow_hidden()
            .rounded(px(16.))
            .border_1()
            .border_color(if item.featured {
                tok::rgba(224, 25, 95, 0.55)
            } else {
                tok::card_border()
            })
            .bg(tok::box_bg())
            .shadow(kit::card_lift())
            .cursor_pointer()
            .hover(|d| d.bg(tok::card_bg_hover()).border_color(tok::border_strong()))
            .on_click(move |_, _, cx| {
                // the listing's own page, in place of the lists (`openDetail`)
                let _ = &st;
                let it = it.clone();
                view_open.update(cx, |this, cx| this.open_detail(&it, cx));
            })
            .child(picture)
            .child(ring)
            .child(body)
            .into_any_element()
    }

    fn section(icon_name: &'static str, title: String, more: Option<AnyElement>, body: AnyElement) -> AnyElement {
        v_flex()
            .gap(px(8.))
            .mt(px(16.))
            .child(
                hrow()
                    .items_center()
                    .justify_between()
                    .gap(px(16.))
                    .child(
                        hrow()
                            .gap(px(8.))
                            .items_center()
                            .child(icon(icon_name, 20., tok::accent_text()))
                            .child(
                                div()
                                    .text_size(px(18.))
                                    .line_height(px(26.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(title),
                            ),
                    )
                    .children(more),
            )
            .child(body)
            .into_any_element()
    }
}

impl DiscoverView {
    /// What a listing page asks for.
    fn go_handler(&self, cx: &mut Context<Self>) -> std::rc::Rc<dyn Fn(super::discover_page::Go, &mut App)> {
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
        self.page = Some(Page::Server(cx.new(|cx| super::discover_page::ServerPage::new(st, slug, go, cx))));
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
        self.page = Some(Page::Bot(cx.new(|cx| super::discover_page::BotPage::new(st, id, known, go, cx))));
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
                    let users = v.get("users").and_then(|u| u.as_array()).cloned().unwrap_or_default();
                    let bots: Vec<super::modals::promote::PromoteTarget> = v
                        .get("bots")
                        .and_then(|b| b.as_array())
                        .into_iter()
                        .flatten()
                        .filter_map(|b| {
                            let id = kit::js(b, "_id")?.to_owned();
                            let user = users.iter().find(|u| kit::js(u, "_id") == Some(id.as_str()));
                            let name = user
                                .and_then(|u| kit::js(u, "display_name").or_else(|| kit::js(u, "username")))
                                .map(str::to_owned)
                                .unwrap_or_else(|| id.clone());
                            let icon = user.and_then(|u| u.get("avatar")).and_then(|f| kit::file_url_of(s, f, "avatars"));
                            Some(super::modals::promote::PromoteTarget { bot: true, id, name, icon })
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
            return self.own_bots.as_ref()?.iter().find(|b| !taken.contains(b.id.as_str())).cloned();
        }
        let s = self.state.read(cx);
        let me = s.store.me.clone().unwrap_or_default();
        let mut servers: Vec<&zrzur_core::models::Server> = s
            .store
            .ordered_servers()
            .into_iter()
            .filter(|srv| {
                !taken.contains(srv.id.as_str()) && zrzur_core::permissions::server_permissions(&s.store, &srv.id) & (1 << 1) != 0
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
            icon: srv.icon.as_ref().and_then(|f| super::avatar::file_url(s, f)),
        })
    }

    /// `PromoteSlot`: the free top-row place, offered beside the paid ones.
    fn promote_slot(&self, target: super::modals::promote::PromoteTarget) -> AnyElement {
        let bot = self.tab == Tab::Bots;
        let st = self.state.clone();
        let name = target.name.clone();
        v_flex()
            .id("discover-promote-slot")
            .min_h(px(360.))
            .p(px(20.))
            .gap(px(10.))
            .justify_center()
            .items_center()
            .rounded(px(16.))
            .border_1()
            .border_dashed()
            .border_color(tok::border_strong())
            .text_center()
            .child(icon("megaphone", 24., tok::fg_primary()))
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::BOLD)
                    .child(if bot { t("Your bot here") } else { t("Your server here") }.into_owned()),
            )
            .child(
                div().text_size(px(13.)).line_height(px(20.)).text_color(tok::fg_secondary()).child(
                    if bot {
                        t("Promoted bots show up first for everyone who looks for bots on Discover. Get added to more servers.")
                    } else {
                        t("Promoted servers show up first for everyone who opens Discover. Get seen and grow faster.")
                    }
                    .into_owned(),
                ),
            )
            .child(
                hrow()
                    .id("discover-promote")
                    .h(px(36.))
                    .px(px(14.))
                    .items_center()
                    .rounded(px(10.))
                    .bg(tok::accent())
                    .hover(|d| d.bg(tok::accent_hover()))
                    .cursor_pointer()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(gpui::white())
                    .on_click(move |_, window, cx| {
                        if target.bot {
                            super::modals::promote::open_promote(window, cx, &st, target.clone());
                        } else {
                            super::modals::promote::open_promote_server(window, cx, &st, &target.id);
                        }
                    })
                    .child(div().max_w(px(220.)).truncate().child(crate::ui::dir_text::says_line(super::tf("Promote {0}", &[kit::s(name)])))),
            )
            .into_any_element()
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
        let p = super::colors(cx);
        let view = cx.entity();
        let bot = self.tab == Tab::Bots;

        // ---- the bar: tabs and the search
        let mut tabs = vec![(Tab::Servers, "users-three", t("Servers")), (Tab::Bots, "robot", t("Bots"))];
        if self.teams_on(cx) {
            tabs.push((Tab::Teams, "users", t("Teams")));
        }
        // public tournaments: signed in, on a node that has them
        if self.tournaments_on(cx) {
            tabs.push((Tab::Tournaments, "trophy", t("Tournaments")));
        }
        // (lane screens) `@media (max-width: 899px)`: the tabs scroll on one
        // line, the search is an icon that opens its own row below
        let narrow = crate::ui::screens::width() <= 899.;
        let search_open = narrow && DISCOVER_SEARCH_OPEN.with(std::cell::Cell::get);
        let mut tab_row = hrow()
            .id("discover-tabs")
            .gap(px(4.))
            .items_center()
            .when(narrow, |d| d.flex_1().min_w_0().overflow_x_scroll());
        for (tab, ic, label) in tabs {
            let selected = self.tab == tab && self.page.is_none();
            let v = view.clone();
            tab_row = tab_row.child(
                hrow()
                    .id(SharedString::from(format!("discover-tab-{tab:?}")))
                    .flex_none()
                    .h(px(40.))
                    .px(px(if narrow { 10. } else { 12. }))
                    .gap(px(8.))
                    .items_center()
                    .rounded(px(10.))
                    .cursor_pointer()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if selected { tok::fg_primary() } else { tok::fg_secondary() })
                    .when(selected, |d| d.bg(tok::slate1()))
                    .when(!selected, |d| d.hover(|d| d.bg(tok::nav_hover())))
                    .on_click(move |_, window, cx| v.update(cx, |this, cx| this.set_tab(tab, window, cx)))
                    .child(icon(ic, 20., if selected { tok::fg_primary() } else { tok::fg_secondary() }))
                    .child(label.into_owned()),
            );
        }
        let search = kit::search_box("discover-search").w(px(280.)).h(px(40.)).child(
            div()
                .flex_1()
                .min_w_0()
                .child(Input::new(&self.query).appearance(false).cleanable(true)),
        );
        let bar = if narrow {
            let toggle = div()
                .id("discover-search-toggle")
                .flex_none()
                .size(px(44.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(10.))
                .cursor_pointer()
                .hover(|d| d.bg(tok::nav_hover()))
                .tooltip(crate::ui::kit::tooltip::tooltip(t("Search").into_owned()))
                .on_click(|_, _, cx| {
                    DISCOVER_SEARCH_OPEN.with(|o| o.set(!o.get()));
                    cx.refresh_windows();
                })
                .child(icon("magnifying-glass", 20., tok::fg_primary()));
            v_flex()
                .w_full()
                .gap(px(8.))
                .child(hrow().w_full().items_center().gap(px(4.)).child(tab_row).child(toggle))
                .when(search_open, |d| d.child(search.w_full()))
        } else {
            v_flex().child(hrow().items_center().justify_between().gap(px(12.)).child(tab_row).child(search))
        };

        let mut content = v_flex()
            .w_full()
            .max_w(px(1200.))
            .mx_auto()
            .pt(px(16.))
            .px(px(32.))
            .pb(px(24.))
            .gap(px(24.))
            .child(bar);

        if let Some(page) = &self.page {
            content = content.child(match page {
                Page::Server(v) => v.clone().into_any_element(),
                Page::Bot(v) => v.clone().into_any_element(),
            });
        } else if self.tab == Tab::Teams {
            if let Some(teams) = &self.teams {
                content = content.child(teams.clone());
            }
        } else if self.tab == Tab::Tournaments {
            if let Some(list) = &self.tournaments {
                content = content.child(list.clone());
            }
        } else {
            let typing = !self.query.read(cx).value().trim().is_empty();
            let show_results = !self.browsing() || typing;
            if !show_results {
                // the hero: the page's one big line
                let title = if bot {
                    t("Find the right <0>bot</0>")
                } else {
                    t("Find your <0>community</0>")
                };
                content = content.child(
                    v_flex()
                        .gap(px(8.))
                        .py(px(24.))
                        .px(px(24.))
                        .rounded(px(20.))
                        .bg(tok::hex(0x141B3A))
                        .child(kit::start(
                            div()
                                .text_size(px(36.))
                                .line_height(px(44.))
                                .font_weight(FontWeight::BOLD)
                                .child(kit::plain(&title)),
                        ))
                        .child(kit::start(
                            div()
                                .text_size(px(15.))
                                .line_height(px(22.))
                                .text_color(tok::fg_secondary())
                                .child(kit::says(
                                    if bot {
                                        t("See what each bot does and which permissions it asks for.")
                                    } else {
                                        t("Communities reviewed by the Zrzur team.")
                                    }
                                    .into_owned(),
                                )),
                        )),
                );
            }

            // the topics as words
            // `Words` (wider than 601: wrap, gap 4px 24px; 8px above, 4px block padding)
            let mut words = div()
                .flex()
                .flex_wrap()
                .mt(px(8.))
                .py(px(4.))
                .gap_x(px(24.))
                .gap_y(px(4.))
                .when(super::is_rtl(), |d| d.flex_row_reverse());
            let word = |id: Option<&str>, label: String, current: bool, v: Entity<Self>| {
                let id = id.map(str::to_owned);
                div()
                    .id(SharedString::from(format!("discover-word-{}", id.as_deref().unwrap_or("all"))))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .min_h(px(44.))
                    .text_size(px(18.))
                    .line_height(px(24.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if current { tok::fg_primary() } else { tok::fg_muted() })
                    .hover(|d| d.text_color(tok::fg_primary()))
                    .on_click(move |_, _, cx| {
                        let id = id.clone();
                        v.update(cx, |this, cx| {
                            this.category = id;
                            this.show_all = false;
                            this.reload(cx);
                        })
                    })
                    .child(label)
            };
            words = words.child(word(None, t("All").into_owned(), self.category.is_none() && !typing, view.clone()));
            for (id, _) in if bot { BOT_CATEGORIES } else { SERVER_CATEGORIES } {
                words = words.child(word(
                    Some(id),
                    category_label(id),
                    self.category.as_deref() == Some(*id),
                    view.clone(),
                ));
            }
            let mut main = v_flex().gap(px(8.)).min_w_0().child(words);

            if show_results {
                let title = if !self.q.is_empty() {
                    super::tf("Results for “{0}”", &[kit::s(self.q.clone())])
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
                    vec![(Sort::Popular, t("Popular").into(), None), (Sort::New, t("New").into(), None)],
                    move |value, _, cx| {
                        v.update(cx, |this, cx| {
                            this.sort = value;
                            this.reload(cx);
                        })
                    },
                );
                main = main.child(
                    hrow()
                        .mt(px(16.))
                        .items_end()
                        .justify_between()
                        .gap(px(16.))
                        .child(
                            v_flex()
                                .min_w_0()
                                .child(
                                    kit::auto_dir(&title)
                                        .text_size(px(20.))
                                        .line_height(px(28.))
                                        .font_weight(FontWeight::BOLD),
                                )
                                .when(!self.results.is_empty(), |d| {
                                    d.child(kit::start(div().text_size(px(13.)).text_color(tok::fg_muted()).child(crate::ui::dir_text::says(super::tf(
                                        "{0, plural, one {# result} other {# results}}",
                                        &[kit::n(self.results.len() as i64)],
                                    )))))
                                }),
                        )
                        .child(sort),
                );
                if self.loading && self.results.is_empty() {
                    main = main.child(v_flex().items_center().py(px(36.)).child(kit::progress()));
                } else {
                    main = main.child(self.cards(&self.results.clone(), window, cx));
                }
                if !self.loading && !self.failed && self.results.is_empty() {
                    let v = view.clone();
                    let clear = parts::button(&p, "discover-clear", t("Clear filters").into_owned(), Variant::Tonal)
                        .on_click(move |_, window, cx| {
                            v.update(cx, |this, cx| {
                                this.category = None;
                                this.q.clear();
                                this.query.update(cx, |s, cx| s.set_value("", window, cx));
                                this.reload(cx);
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
                        let four: Vec<Listing> = self.browse.popular.iter().take(4).cloned().collect();
                        let cards = self.cards(&four, window, cx);
                        main = main.child(Self::section(
                            "lightning",
                            if bot { t("Popular bots") } else { t("Popular communities") }.into_owned(),
                            None,
                            cards,
                        ));
                    }
                }
                if self.has_more {
                    let v = view.clone();
                    main = main.child(
                        hrow().justify_center().py(px(8.)).child(
                            parts::button(
                                &p,
                                "discover-more",
                                if self.loading { t("Loading…") } else { t("Load more") }.into_owned(),
                                Variant::Tonal,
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
                    let mut grid = div().grid().grid_cols(self.columns(window)).gap(px(8.)).w_full();
                    for item in &top {
                        grid = grid.child(self.card(item, cx));
                    }
                    if let Some(target) = free {
                        grid = grid.child(self.promote_slot(target));
                    }
                    main = main.child(Self::section("megaphone", t("Top row").into_owned(), None, grid.into_any_element()));
                }
                if !picked.is_empty() {
                    let cards = self.cards(&picked, window, cx);
                    main = main.child(Self::section("seal-check", t("Hand-picked").into_owned(), None, cards));
                }
                if !list.is_empty() {
                    let more = (self.browse.popular.len() >= PAGE_SIZE).then(|| {
                        let v = view.clone();
                        hrow()
                            .id("discover-see-all")
                            .h(px(32.))
                            .px(px(8.))
                            .gap(px(4.))
                            .items_center()
                            .rounded(px(10.))
                            .cursor_pointer()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tok::fg_secondary())
                            .hover(|d| d.bg(tok::nav_hover()))
                            .on_click(move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    // "view=all": the result list without filters
                                    this.sort = Sort::Popular;
                                    this.show_all = true;
                                    this.reload(cx);
                                })
                            })
                            .child(t("See all").into_owned())
                            .child(icon("caret-right", 16., tok::fg_secondary()))
                            .into_any_element()
                    });
                    let cards = self.cards(&list, window, cx);
                    main = main.child(Self::section(
                        "squares-four",
                        if bot { t("All bots") } else { t("All servers") }.into_owned(),
                        more,
                        cards,
                    ));
                }
                if self.loading && list.is_empty() && picked.is_empty() {
                    main = main.child(v_flex().items_center().py(px(36.)).child(kit::progress()));
                }
                if !self.loading && !self.failed && self.browse.popular.is_empty() && self.browse.featured.is_empty() {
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
                main = main.child(self.owners_card(cx));
            }
            content = content.child(main);

            if self.failed {
                let v = view.clone();
                content = content.child(kit::empty_state(
                    Art::Offline,
                    t("Discover couldn't be loaded right now.").into_owned(),
                    None,
                    Some(
                        parts::button(&p, "discover-retry", t("Try again").into_owned(), Variant::Tonal)
                            .on_click(move |_, _, cx| v.update(cx, |this, cx| this.reload(cx)))
                            .into_any_element(),
                    ),
                ));
            }
        }
        // (lane pagesx) `OfficialServerLink`: questions go to the Discover server
        content = content.child(super::pages::official_server_link::official_server_link(
            &self.state,
            super::pages::official_server_link::OfficialServer::Discover,
            cx,
        ));

        v_flex().relative().size_full().bg(tok::bg_page()).text_color(tok::fg_primary()).child(self.pane.probe()).child(
            div()
                .id("discover-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .child(content),
        )
    }
}

impl DiscoverView {
    /// For owners: how to get listed.
    fn owners_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let bot = self.tab == Tab::Bots;
        let link = hrow()
            .id("discover-owners-link")
            .flex_none()
            .h(px(40.))
            .px(px(16.))
            .gap(px(8.))
            .items_center()
            .rounded(px(10.))
            .bg(tok::accent())
            .hover(|d| d.bg(tok::accent_hover()))
            .cursor_pointer()
            .text_size(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(gpui::white())
            .on_click({
                let st = self.state.clone();
                move |_, _, cx| {
                    if bot {
                        // the web navigates in the app (`/developers`)
                        st.update(cx, |s, cx| s.navigate(crate::state::Route::Developers { path: vec![] }, cx));
                    } else {
                        cx.open_url("https://zrzur.com/legal/discover-guidelines");
                    }
                }
            })
            .child(if bot { t("Developer Portal") } else { t("Discover rules") }.into_owned())
            .child(icon("arrow-square-out", 16., gpui::white()));
        let _ = cx;
        hrow()
            .mt(px(16.))
            .items_center()
            .gap(px(16.))
            .py(px(20.))
            .px(px(24.))
            .rounded(px(16.))
            .border_1()
            .border_color(tok::rgba(224, 25, 95, 0.4))
            .bg(tok::rgba(224, 25, 95, 0.12))
            .child(icon(if bot { "robot" } else { "users-three" }, 24., tok::fg_primary()))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.))
                    .child(kit::start(
                        div()
                            .text_size(px(18.))
                            .line_height(px(26.))
                            .font_weight(FontWeight::BOLD)
                            .child(if bot { t("Made a bot?") } else { t("Own a server?") }.into_owned()),
                    ))
                    .child(kit::start(
                        div().text_size(px(13.)).line_height(px(20.)).child(kit::says(
                            if bot {
                                t("List it from the bot's settings.")
                            } else {
                                t("List it from Server settings → Discover.")
                            }
                            .into_owned(),
                        )),
                    )),
            )
            .child(link)
            .into_any_element()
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
