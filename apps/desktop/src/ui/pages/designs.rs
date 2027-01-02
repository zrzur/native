//! (lane pages) Designs: the gallery of profile designs (`/designs/*`),
//! ported from `src/interface/Designs.tsx` and `src/interface/designs/`:
//!
//! | web                                   | here                                   |
//! |---------------------------------------|----------------------------------------|
//! | `Designs.tsx` `Designs`, `Gallery`    | [`Page`] (route, chapters, tools)      |
//! | `Designs.tsx` `Favourites`            | [`Page::render_favourites`]            |
//! | `Designs.tsx` `DesignDialog`          | [`DesignDialog`]                       |
//! | `designs/Stage.tsx` `Stage`, `CreatorTools` | [`Page::render_stage`]           |
//! | `designs/Home.tsx` `DesignsHome`, `KindWall` | [`Page::render_home`]           |
//! | `designs/Wall.tsx` `useCommunity`     | [`Community`]                          |
//! | `designs/Wall.tsx` `useGalleryTiles`, `useBuiltInTiles`, `useCommunityTiles` | [`Page::tiles`] |
//! | `designs/Wall.tsx` `Wall`, `DesignTile`, `Caption`, `PaintBand`, `MoodTile`, `WallHolders`, `WallEmpty` | [`Page::render_wall`], [`Page::tile`] |
//! | `designs/ShowMore.tsx`                | [`Page::render_more`]                  |
//! | `designs/parts.tsx` `Notice`, `LoadError` | [`notice`], [`load_error`]         |
//! | `designs/DesignPage.tsx`              | [`Page::render_design`]                |
//! | `settings/user/profile/StaffErase.tsx` | [`EraseDialog`]                       |
//! | `designs/FrameGuide.tsx`              | [`guide::render`]                      |
//! | `gallery.ts`, `designSlug.ts`, `Looks.tsx` data, `communityApi.ts` | [`data`] |
//!
//! Elsewhere: Creator Studio in [`studio`] (`/designs/studio/*`), the
//! try-on dock and its mirror in [`dock`] and [`try_on`]. Not in the app:
//! the review queue and Manage creators (staff tools, as the admin panel).

pub mod data;
// (lane pagesx) Dock.tsx + Mirror.tsx + Scenes.tsx, FlockStage.tsx, TryOn.tsx
pub mod dock;
pub mod flock_stage;
pub mod guide;
pub mod guide_art;
// (lane studio) Creator Studio, a port of the web's studio/
pub mod studio;
pub mod try_on;
// (lane designs) Wall.tsx tiles and pack.ts
pub mod strip;
pub mod wall;

use std::collections::HashMap;
use std::time::Duration;

use gpui::{
    AnyElement, App, AppContext, ClipboardItem, Context, Entity, FontWeight, Hsla,
    InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Task, WeakEntity, Window, canvas, div,
    linear_color_stop, linear_gradient, prelude::FluentBuilder, px, relative,
};
use gpui_component::{
    input::{Input, InputEvent, InputState, TextareaState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_i18n::t;

use self::data::{Filter, Ref, View, s};
use super::super::home_kit::{self as kit, hrow, tok};
use super::super::modals::frame::{self, Action, ActionVariant, Frame, Size};
use crate::state::{AppState, Route, StateEvent};

fn rgb(c: u32) -> Hsla {
    gpui::rgb(c).into()
}

/// `--z-designs-page` = `--z-bg-frame` (designs/palette.ts): the page's
/// ground, the same as Discover's `--dz-page`.
pub(crate) fn designs_page() -> Hsla {
    crate::ui::frame::tok::current().bg_frame
}

/// `--z-designs-art-ground`: the tiles' ground. The theme's own card surface
/// (`--z-box-bg`, as the "Your look" card and the search box), not a fixed
/// blue-grey that stood apart from the page (Maher, 2026-12-20).
fn art_ground() -> Hsla {
    tok::box_bg()
}

fn gradient(a: u32, b: u32, angle: f32) -> gpui::Background {
    linear_gradient(
        angle,
        linear_color_stop(rgb(a), 0.),
        linear_color_stop(rgb(b), 1.),
    )
}

// ------------------------------------------------------------- loading

enum Load<T> {
    Idle,
    Loading,
    Done(T),
    Failed,
}

/// `useCommunity`: community designs of every kind, a page at a time.
#[derive(Default)]
pub struct Community {
    key: Option<(String, bool)>,
    items: Vec<Value>,
    creators: HashMap<String, Value>,
    more: bool,
    loading: bool,
    failed: bool,
    offset: usize,
    ask: u64,
}

/// Whole sets, a page at a time. A server without them leaves `tones` empty
/// and the gallery shows no "Sets".
#[derive(Default)]
pub struct Sets {
    /// what was asked for: the search and the colour
    key: Option<(String, Option<String>)>,
    items: Vec<Value>,
    creators: HashMap<String, Value>,
    tones: Vec<String>,
    /// the server has sets (it answered with some once)
    known: bool,
    more: bool,
    loading: bool,
    failed: bool,
    offset: usize,
    ask: u64,
}

/// A resolved design page (`Resolved` of `DesignPage.tsx`).
#[derive(Clone)]
struct Resolved {
    r: Ref,
    kind: String,
    name: String,
    description: Option<String>,
    style: Value,
    filter: Filter,
    /// `CommunityItemDetails`
    community: Option<Value>,
}

/// One thing on the wall (`Tile`).
#[derive(Clone)]
enum Tile {
    Community {
        item: Value,
        maker: String,
        big: bool,
    },
    /// designs of one name, worn together
    Set {
        set: Value,
        maker: String,
    },
    Look {
        id: String,
    },
    Type {
        font: String,
    },
    Ink {
        colours: Vec<u32>,
    },
    Paint,
    Mood {
        id: String,
    },
    /// `useOpenTile`: "Your design could be here"
    Open,
}

impl Tile {
    fn kind(&self) -> &'static str {
        match self {
            Tile::Community { item, .. } => match s(item, "kind") {
                "Nameplate" => "plate",
                "Effect" => "effect",
                "Frame" => "card",
                _ => "frame",
            },
            Tile::Set { .. } | Tile::Look { .. } => "look",
            Tile::Type { .. } => "type",
            Tile::Ink { .. } => "ink",
            Tile::Paint => "paint",
            Tile::Mood { .. } => "mood",
            Tile::Open => "open",
        }
    }
}

/// `weave`: lists of tiles woven into one wall by `RHYTHM`.
fn weave(mut lists: HashMap<&'static str, Vec<Tile>>) -> Vec<Tile> {
    const RHYTHM: [&str; 23] = [
        "look", "frame", "frame", "plate", "maker", "effect", "card", "frame", "look", "type",
        "frame", "mood", "plate", "effect", "frame", "paint", "look", "frame", "ink", "plate",
        "frame", "open", "type",
    ];
    for list in lists.values_mut() {
        list.reverse();
    }
    let mut wall = vec![];
    loop {
        let mut took = false;
        for kind in RHYTHM {
            if let Some(next) = lists.get_mut(kind).and_then(Vec::pop) {
                wall.push(next);
                took = true;
            }
        }
        if !took {
            break;
        }
    }
    wall
}

// --------------------------------------------------------------- page

pub struct Page {
    state: Entity<AppState>,
    /// this page's entity, for the address it shows in a split side
    id: gpui::EntityId,
    query: Entity<InputState>,
    /// what the search asks for, 300 ms after typing stops
    asked_query: String,
    typing: Option<Task<()>>,
    last_path: Option<Vec<String>>,
    /// `GET /community/permissions`
    perms: Load<Value>,
    /// your style as the server has it (`GET /users/@me`)
    style: Option<Value>,
    style_asked: bool,
    wall: Community,
    sets: Sets,
    /// the colour chosen among the sets
    tone: Option<String>,
    favourites: Community,
    /// tiles shown so far (`usePaged`)
    shown: usize,
    /// the mood a mood tile chose
    mood: Option<String>,
    design: Option<(String, Load<Option<Resolved>>)>,
    busy: bool,
    error: Option<String>,
    copied: bool,
    /// `version`: favourites and erased designs ask again
    version: u64,
    /// (lane pagesx) `TryOnProvider`: what you try on
    try_on: try_on::TryOn,
    /// the page's scrolling box, and its measures as last drawn
    scroll: gpui::ScrollHandle,
    geo: Geo,
    /// `peek`: the design a resting pointer shows on you (`REST_MS`)
    peek: Option<Value>,
    /// the tile whose effect plays, and that play's clock
    playing: Option<usize>,
    film: std::rc::Rc<crate::film::FilmPlay>,
    /// the tile the pointer rests on, and its wait to play
    rest: Option<(usize, Task<()>)>,
    /// `ProfilePreview`: your own card wearing what is shown, and the style
    /// (with "its effect plays") it was last given
    card: Option<Entity<crate::ui::profile::ProfileView>>,
    card_style: std::cell::RefCell<(Value, bool)>,
    /// `replay` on the design page: the effect plays again
    replay: u32,
    /// the page's own focus, so `/` reaches it when no field has the keys
    focus: gpui::FocusHandle,
    _subs: Vec<Subscription>,
}

impl Page {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("Search designs").into_owned()));
        let subs = vec![
            cx.subscribe_in(
                &query,
                window,
                |this: &mut Self, _, ev: &InputEvent, _, cx| {
                    if let InputEvent::Change = ev {
                        this.typed(cx);
                    }
                },
            ),
            cx.observe(&state, |_, _, cx| cx.notify()),
            cx.subscribe(&state, |this: &mut Self, _, ev: &StateEvent, cx| {
                if let StateEvent::Dev(d) = ev
                    && d.name == "designs-reload"
                {
                    this.reload(cx);
                }
            }),
        ];
        Self {
            id: cx.entity_id(),
            state,
            query,
            asked_query: String::new(),
            typing: None,
            last_path: None,
            perms: Load::Idle,
            style: None,
            style_asked: false,
            wall: Community::default(),
            sets: Sets::default(),
            tone: None,
            favourites: Community::default(),
            shown: data::PAGE_TILES,
            mood: None,
            design: None,
            busy: false,
            error: None,
            copied: false,
            version: 0,
            try_on: Default::default(),
            scroll: gpui::ScrollHandle::new(),
            geo: Geo::default(),
            peek: None,
            playing: None,
            film: Default::default(),
            rest: None,
            card: None,
            card_style: std::cell::RefCell::new((Value::Null, false)),
            replay: 0,
            focus: cx.focus_handle(),
            _subs: subs,
        }
    }

    /// Development commands: `designs [path…]` opens a Designs page
    /// (`designs`, `designs frames`, `designs favourites`, `designs frame-guide`,
    /// `designs look-ember`, `designs <design id>`); `designs-search <words>`;
    /// `designs-more` shows the next page of the wall; `designs-open <n>`
    /// opens the dialog of the n-th community design loaded;
    /// `designs-reload` asks the server again.
    pub fn dev(&mut self, name: &str, arg: &str, cx: &mut Context<Self>) -> bool {
        match name {
            // (lane studio) `studio-…`: the Creator Studio's own commands
            n if n.starts_with("studio") => studio::dev(n, arg, cx),
            "designs" => {
                let path: Vec<String> = arg
                    .split(['/', ' '])
                    .filter(|p| !p.is_empty())
                    .map(str::to_owned)
                    .collect();
                self.state
                    .update(cx, |s, cx| s.navigate(Route::Designs { path }, cx));
                true
            }
            // `designs-tone <colour>`: the sets of a colour (none: every one)
            "designs-tone" => {
                self.tone = Some(arg.trim().to_owned()).filter(|t| !t.is_empty());
                self.shown = data::PAGE_TILES;
                cx.notify();
                true
            }
            "designs-search" => {
                self.asked_query = arg.trim().to_owned();
                self.shown = data::PAGE_TILES;
                cx.notify();
                true
            }
            // (lane pagesx) `designs-try <look>`: try a look on (as a tap);
            // `designs-dock`: open or close the bar's preview; `designs-save`
            "designs-try" => {
                if let Some(wear) = data::look_style(arg.trim()) {
                    try_on::tapped_at(gpui::point(px(400.), px(600.)));
                    let name = data::look_text(arg.trim()).0;
                    self.try_on_toggle(wear, Some(name), cx);
                }
                true
            }
            "designs-dock" => {
                dock::toggle_open();
                cx.notify();
                true
            }
            "designs-save" => {
                self.try_on_save(cx);
                true
            }
            // (lane designs) `designs-scroll <px>`: the page scrolled down by px
            "designs-scroll" => {
                let y: f32 = arg.trim().parse().unwrap_or(0.);
                self.scroll.set_offset(gpui::point(px(0.), px(-y)));
                cx.notify();
                true
            }
            "designs-more" => {
                self.more(cx);
                true
            }
            "designs-open" => {
                let n: usize = arg.trim().parse().unwrap_or(0);
                if let Some(item) = self.wall.items.get(n).cloned() {
                    let me = cx.entity().downgrade();
                    let state = self.state.clone();
                    let can_erase = self.may_erase();
                    cx.defer(move |cx| {
                        if let Some(window) = cx.active_window() {
                            let _ = window.update(cx, |_, window, cx| {
                                open_design_dialog(window, cx, &state, me, item, can_erase)
                            });
                        }
                    });
                }
                true
            }
            _ => false,
        }
    }

    fn path(&self, cx: &App) -> Vec<String> {
        // (321) in a split side the page shows the side's address
        match crate::ui::tabs::route_for(self.id, self.state.read(cx)) {
            Route::Designs { path } => path,
            _ => vec![],
        }
    }

    fn go(&self, path: &str, cx: &mut App) {
        let path: Vec<String> = path
            .split('/')
            .filter(|p| !p.is_empty())
            .map(str::to_owned)
            .collect();
        self.state
            .update(cx, |s, cx| s.navigate(Route::Designs { path }, cx));
    }

    /// The gallery, searched for these words.
    fn search_for(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.query
            .update(cx, |q, cx| q.set_value(words.to_owned(), window, cx));
        self.asked_query = words.to_owned();
        self.shown = data::PAGE_TILES;
        self.mood = None;
        self.go("", cx);
        cx.notify();
    }

    fn typed(&mut self, cx: &mut Context<Self>) {
        let value = self.query.read(cx).value().trim().to_owned();
        // typing on another page leads to the gallery
        if !value.is_empty() && !matches!(data::view_of(&self.path(cx)), View::Home | View::Wall(_))
        {
            self.go("", cx);
        }
        self.typing = Some(cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                cx.background_executor()
                    .timer(Duration::from_millis(300))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if this.asked_query != value {
                        this.asked_query = value;
                        this.shown = data::PAGE_TILES;
                        cx.notify();
                    }
                });
            },
        ));
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.version += 1;
        self.wall.key = None;
        self.sets.key = None;
        self.favourites.key = None;
        if let Some((slug, _)) = self.design.take() {
            self.load_design(slug, cx);
        }
        cx.notify();
    }

    // ------------------------------------------------------- loading

    fn ensure(&mut self, view: &View, window: &mut Window, cx: &mut Context<Self>) {
        let path = self.path(cx);
        if self.last_path.as_ref() != Some(&path) {
            // a new page starts with an empty search
            if self.last_path.is_some()
                && !self.asked_query.is_empty()
                && !matches!(view, View::Home | View::Wall(_))
            {
                self.query.update(cx, |q, cx| q.set_value("", window, cx));
                self.asked_query.clear();
            }
            self.last_path = Some(path);
            self.shown = data::PAGE_TILES;
            self.error = None;
        }
        if matches!(self.perms, Load::Idle) {
            self.perms = Load::Loading;
            kit::load(
                &self.state,
                cx,
                |api| async move { api.community_permissions().await },
                |this: &mut Self, r, cx| {
                    this.perms = match r {
                        Ok(v) => Load::Done(v),
                        Err(_) => Load::Failed,
                    };
                    cx.notify();
                },
            );
        }
        if !self.style_asked {
            self.style_asked = true;
            kit::load(
                &self.state,
                cx,
                |api| async move { api.me_json().await },
                |this: &mut Self, r, cx| {
                    if let Ok(me) = r {
                        this.style = Some(
                            me.get("style")
                                .cloned()
                                .filter(Value::is_object)
                                .unwrap_or_else(|| json!({})),
                        );
                        cx.notify();
                    }
                },
            );
        }
        match view {
            View::Home | View::Wall(_) => {
                let key = (self.asked_query.clone(), false);
                if self.wall.key.as_ref() != Some(&key) {
                    self.wall.key = Some(key);
                    self.load_community(false, true, cx);
                }
                // a colour belongs to the sets' own page
                if *view != View::Wall(Filter::Sets) {
                    self.tone = None;
                }
                let key = (self.asked_query.clone(), self.tone.clone());
                if self.sets.key.as_ref() != Some(&key) {
                    self.sets.key = Some(key);
                    self.load_sets(true, cx);
                }
            }
            View::Favourites => {
                let key = (String::new(), true);
                if self.favourites.key.as_ref() != Some(&key) {
                    self.favourites.key = Some(key);
                    self.load_community(true, true, cx);
                }
            }
            View::Design(slug) => {
                if self.design.as_ref().map(|d| &d.0) != Some(slug) {
                    self.load_design(slug.clone(), cx);
                }
            }
            _ => {}
        }
    }

    /// `useCommunity().load`: every kind; effects and frames may fail alone
    /// (a server without them still shows everything else).
    fn load_community(&mut self, favourites: bool, reset: bool, cx: &mut Context<Self>) {
        let frames = data::frames_open(self.state.read(cx));
        let query = if favourites {
            String::new()
        } else {
            self.asked_query.clone()
        };
        let list = if favourites {
            &mut self.favourites
        } else {
            &mut self.wall
        };
        if reset {
            list.offset = 0;
        }
        list.ask += 1;
        list.loading = true;
        list.failed = false;
        let ask = list.ask;
        let offset = list.offset;
        let mut kinds = vec!["decorations", "nameplates", "effects"];
        if frames {
            kinds.push("frames");
        }
        kit::load(
            &self.state,
            cx,
            move |api| async move {
                let mut pages = vec![];
                for kind in kinds {
                    match api
                        .community_list(kind, &query, favourites, offset, data::PAGE)
                        .await
                    {
                        Ok(page) => pages.push(page),
                        Err(_) if kind == "effects" || kind == "frames" => {
                            pages.push(json!({ "items": [], "creators": [] }))
                        }
                        Err(e) => return Err(e),
                    }
                }
                Ok(pages)
            },
            move |this: &mut Self, r, cx| {
                let list = if favourites {
                    &mut this.favourites
                } else {
                    &mut this.wall
                };
                if list.ask != ask {
                    return;
                }
                list.loading = false;
                match r {
                    Ok(pages) => {
                        if reset {
                            list.items.clear();
                            list.creators.clear();
                        }
                        let mut full = false;
                        for page in &pages {
                            let items = page
                                .get("items")
                                .and_then(Value::as_array)
                                .cloned()
                                .unwrap_or_default();
                            full |= items.len() == data::PAGE;
                            for item in items {
                                let id = s(&item, "_id").to_owned();
                                if !list.items.iter().any(|i| s(i, "_id") == id) {
                                    list.items.push(item);
                                }
                            }
                            for c in page
                                .get("creators")
                                .and_then(Value::as_array)
                                .into_iter()
                                .flatten()
                            {
                                list.creators.insert(s(c, "_id").to_owned(), c.clone());
                            }
                        }
                        list.offset += data::PAGE;
                        list.more = full;
                    }
                    Err(_) => list.failed = true,
                }
                cx.notify();
            },
        );
    }

    fn load_sets(&mut self, reset: bool, cx: &mut Context<Self>) {
        let query = self.asked_query.clone();
        let tone = self.tone.clone();
        let list = &mut self.sets;
        if reset {
            list.offset = 0;
        }
        list.ask += 1;
        list.loading = true;
        list.failed = false;
        let (ask, offset) = (list.ask, list.offset);
        kit::load(
            &self.state,
            cx,
            move |api| async move {
                api.community_sets(&query, tone.as_deref(), offset, data::SET_PAGE)
                    .await
            },
            move |this: &mut Self, r, cx| {
                let list = &mut this.sets;
                if list.ask != ask {
                    return;
                }
                list.loading = false;
                match r {
                    Ok(page) => {
                        if reset {
                            list.items.clear();
                            list.creators.clear();
                        }
                        let rows = |key: &str| {
                            page.get(key)
                                .and_then(Value::as_array)
                                .cloned()
                                .unwrap_or_default()
                        };
                        list.items.extend(rows("sets"));
                        for c in rows("creators") {
                            list.creators.insert(s(&c, "_id").to_owned(), c);
                        }
                        list.tones = rows("tones")
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect();
                        list.known |= !list.items.is_empty();
                        list.offset += data::SET_PAGE;
                        list.more = page.get("more").and_then(Value::as_bool) == Some(true);
                    }
                    Err(_) => {
                        if reset {
                            list.items.clear();
                        }
                        list.more = false;
                        list.failed = true;
                    }
                }
                cx.notify();
            },
        );
    }

    fn load_design(&mut self, slug: String, cx: &mut Context<Self>) {
        self.error = None;
        self.copied = false;
        let Some(r) = data::parse_slug(&slug) else {
            self.design = Some((slug, Load::Done(None)));
            return;
        };
        let local = match &r {
            Ref::Look(id) => Some(data::look_style(id).map(|style| {
                let (name, description) = data::look_text(id);
                Resolved {
                    r: r.clone(),
                    kind: t("Profile look").into_owned(),
                    name,
                    description: Some(description),
                    style,
                    filter: Filter::Looks,
                    community: None,
                }
            })),
            Ref::Colours(id) => Some(data::theme_style(id).map(|style| Resolved {
                r: r.clone(),
                kind: t("Profile colours").into_owned(),
                name: data::theme_label(id),
                description: None,
                style,
                filter: Filter::Colours,
                community: None,
            })),
            // the built-in decorations and nameplates are gone (2026-11-26)
            Ref::Decoration(_) | Ref::Nameplate(_) => Some(None),
            Ref::Community(_) => None,
        };
        if let Some(found) = local {
            self.design = Some((slug, Load::Done(found)));
            return;
        }
        let Ref::Community(id) = r.clone() else {
            return;
        };
        self.design = Some((slug.clone(), Load::Loading));
        let frames = data::frames_open(self.state.read(cx));
        let item_id = id.clone();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.community_item(&item_id).await },
            move |this: &mut Self, res, cx| {
                if this.design.as_ref().map(|d| &d.0) != Some(&slug) {
                    return;
                }
                let found = res.ok().and_then(|details| {
                    let item = details.get("item")?.clone();
                    let made = s(&item, "kind").to_owned();
                    if made == "Frame" && !frames {
                        return None;
                    }
                    let field = data::field_of(&made);
                    Some(Resolved {
                        r: r.clone(),
                        kind: data::kind_label(&made),
                        name: s(&item, "name").to_owned(),
                        description: item
                            .get("description")
                            .and_then(Value::as_str)
                            .filter(|d| !d.is_empty())
                            .map(str::to_owned),
                        style: json!({ field: format!("c:{id}") }),
                        filter: match made.as_str() {
                            "Effect" => Filter::Effects,
                            "Frame" => Filter::Frames,
                            _ => Filter::Community,
                        },
                        community: Some(details),
                    })
                });
                this.design = Some((slug, Load::Done(found)));
                cx.notify();
            },
        );
    }

    // -------------------------------------------------------- wearing

    /// What you are seen in: the try-on draft, else your saved style
    /// (`tryOn.shown`).
    fn style(&self) -> Value {
        self.try_on.draft.clone().unwrap_or_else(|| self.current())
    }

    /// Saves a whole style (`user.edit({ style })`).
    fn save_style(&mut self, next: Value, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let body = json!({ "style": data::sendable(&next) });
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.edit_me_json(body).await },
            move |this: &mut Self, r, cx| {
                this.busy = false;
                match r {
                    Ok(user) => {
                        this.style = Some(
                            user.get("style")
                                .cloned()
                                .filter(Value::is_object)
                                .unwrap_or(next),
                        );
                        this.try_on.draft = None;
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// A tap on a tile: wears it, or takes it off again.
    /// (lane pagesx) `useTryOn().toggle`: on you in the dock, saved only
    /// with its Save.
    fn toggle(&mut self, wear: Value, cx: &mut Context<Self>) {
        self.try_on_toggle(wear, None, cx);
    }

    /// `useWearDesign`: one design field on or off.
    pub fn wear_field(&mut self, field: &str, value: Option<String>, cx: &mut Context<Self>) {
        let mut next = self.style().as_object().cloned().unwrap_or_default();
        match value {
            Some(v) => {
                next.insert(field.into(), json!(v));
            }
            None => {
                next.remove(field);
            }
        }
        next.remove(&format!("{field}_file"));
        self.save_style(Value::Object(next), cx);
    }

    fn may_erase(&self) -> bool {
        matches!(&self.perms, Load::Done(p) if p.get("can_delete_any").and_then(Value::as_bool) == Some(true))
    }

    fn can(&self, permission: &str) -> bool {
        matches!(&self.perms, Load::Done(p) if p.get("permissions").and_then(Value::as_array).is_some_and(|l| l.iter().any(|x| x.as_str() == Some(permission))))
    }

    /// The page of a design, for links (`designsUrl()`).
    fn page_url(&self, slug: &str, cx: &App) -> String {
        let app = self
            .state
            .read(cx)
            .config
            .as_ref()
            .map(|c| c.app.trim_end_matches('/').to_owned())
            .unwrap_or_default();
        format!("{app}/designs/{slug}")
    }

    // -------------------------------------------------------- tiles

    /// `useGalleryTiles` for a filter.
    fn tiles(&self, filter: Filter) -> Vec<Tile> {
        let q = self.asked_query.to_lowercase();
        let has = |name: &str| q.is_empty() || name.to_lowercase().contains(&q);
        let community = self.community_tiles(&self.wall);
        let by_kind = |kind: &str| -> Vec<Tile> {
            community
                .iter()
                .filter(|t| t.kind() == kind)
                .filter(|t| matches!(t, Tile::Community { item, .. } if has(s(item, "name"))))
                .cloned()
                .collect()
        };
        let mut frames = by_kind("frame");
        for tile in frames.iter_mut() {
            if let Tile::Community { item, big, .. } = tile {
                *big = data::steady(s(item, "_id"), 5) == 0;
            }
        }
        let plates = by_kind("plate");
        let effects = by_kind("effect");
        let cards = by_kind("card");
        let mood_looks = self
            .mood
            .as_ref()
            .and_then(|m| data::VIBES.iter().find(|v| v.0 == m))
            .map(|v| v.1);
        let looks: Vec<Tile> = data::LOOKS
            .iter()
            .filter(|l| mood_looks.is_none_or(|ids| ids.contains(&l.0)))
            .filter(|l| has(&data::look_text(l.0).0))
            .map(|l| Tile::Look { id: l.0.to_owned() })
            .collect();
        let sets: Vec<Tile> = self
            .sets
            .items
            .iter()
            .filter(|_| self.mood.is_none())
            .map(|set| {
                let maker = data::creator_name(self.sets.creators.get(s(set, "creator_id")));
                Tile::Set {
                    set: set.clone(),
                    maker: if maker.is_empty() {
                        t("A verified maker").into_owned()
                    } else {
                        maker
                    },
                }
            })
            .collect();
        // among everything, a set takes every other place of the looks
        let looks: Vec<Tile> = if matches!(filter, Filter::All) {
            let mut sets = sets.iter().cloned();
            let mut both = vec![];
            for look in looks {
                both.extend(sets.next());
                both.push(look);
            }
            both.extend(sets);
            both
        } else {
            looks
        };
        let types: Vec<Tile> = data::NAME_FONTS
            .iter()
            .filter(|f| f.0 != "default")
            .filter(|f| has(&data::font_label(f.0)))
            .map(|f| Tile::Type {
                font: f.0.to_owned(),
            })
            .collect();
        let inks: Vec<Tile> = data::NAME_SOLIDS
            .iter()
            .map(|c| vec![*c])
            .chain(data::NAME_GRADIENTS.iter().map(|g| g.to_vec()))
            .map(|colours| Tile::Ink { colours })
            .collect();
        match filter {
            Filter::Sets => sets,
            Filter::Looks => looks,
            Filter::Decorations => frames,
            Filter::Nameplates => plates,
            Filter::Effects => effects,
            Filter::Frames => cards,
            Filter::Colours => vec![Tile::Paint],
            Filter::Name => types.into_iter().chain(inks).collect(),
            Filter::Community => weave(HashMap::from([
                ("frame", frames),
                ("plate", plates),
                ("effect", effects),
                ("card", cards),
            ])),
            Filter::All => {
                if !q.is_empty() || self.mood.is_some() {
                    weave(HashMap::from([
                        ("look", looks),
                        ("frame", frames),
                        ("plate", plates),
                        ("effect", effects),
                        ("card", cards),
                        ("type", types),
                    ]))
                } else {
                    weave(HashMap::from([
                        ("look", looks),
                        ("frame", frames),
                        ("plate", plates),
                        ("effect", effects),
                        ("type", types),
                        ("ink", inks.into_iter().take(4).collect()),
                        ("paint", vec![Tile::Paint]),
                        (
                            "mood",
                            data::VIBES
                                .iter()
                                .filter(|v| v.0 != "all")
                                .map(|v| Tile::Mood { id: v.0.to_owned() })
                                .collect(),
                        ),
                        // no creators' tiles; the open slot while there are few designs
                        (
                            "open",
                            if community.len() < 6 {
                                vec![Tile::Open]
                            } else {
                                vec![]
                            },
                        ),
                    ]))
                }
            }
        }
    }

    /// `useCommunityTiles`
    fn community_tiles(&self, list: &Community) -> Vec<Tile> {
        list.items
            .iter()
            .map(|item| {
                let maker = data::creator_name(list.creators.get(s(item, "creator_id")));
                Tile::Community {
                    item: item.clone(),
                    maker: if maker.is_empty() {
                        t("A verified maker").into_owned()
                    } else {
                        maker
                    },
                    big: false,
                }
            })
            .collect()
    }

    fn more(&mut self, cx: &mut Context<Self>) {
        self.shown += data::PAGE_TILES;
        let view = data::view_of(&self.path(cx));
        if matches!(view, View::Wall(Filter::Sets)) {
            let list = &self.sets;
            if list.more && !list.loading && self.shown + data::PAGE_TILES > list.items.len() {
                self.load_sets(false, cx);
            }
            cx.notify();
            return;
        }
        let favourites = matches!(view, View::Favourites);
        let list = if favourites {
            &self.favourites
        } else {
            &self.wall
        };
        // the next page once the page after this one would not be full
        if list.more && !list.loading && self.shown + data::PAGE_TILES > list.items.len() {
            self.load_community(favourites, false, cx);
        }
        cx.notify();
    }
}

// ------------------------------------------------------------- render

/// `Notice` of `designs/parts.tsx`: icon, title, words, one action.
/// What a `Notice` shows over its title: an icon, or `art`
enum Mark {
    Icon(&'static str),
    /// `OpenRing`: a frame nobody wears yet
    Ring,
}

/// `Notice` (parts.tsx): no box, a muted icon 32, the title 18/26 700, the
/// line 15/24 at most 440, a large button 8 lower
fn notice(
    mark: Mark,
    title: String,
    text: Option<String>,
    action: Option<AnyElement>,
) -> AnyElement {
    let mark = match mark {
        Mark::Icon(name) => {
            crate::ui::menus::icons::icon(name, 32., tok::fg_muted()).into_any_element()
        }
        Mark::Ring => div()
            .mb(px(12.))
            .size(px(88.))
            .rounded_full()
            .border_2()
            .border_dashed()
            .border_color(tok::border_strong())
            .into_any_element(),
    };
    v_flex()
        .w_full()
        .items_center()
        .gap(px(12.))
        .py(px(56.))
        .px(px(16.))
        .child(mark)
        .child(
            div()
                .text_size(px(18.))
                .line_height(px(26.))
                .font_weight(FontWeight::BOLD)
                .text_color(tok::fg_primary())
                .text_center()
                .child(title),
        )
        .children(text.map(|t| {
            div()
                .max_w(px(440.))
                .text_size(px(15.))
                .line_height(px(24.))
                .text_color(tok::fg_secondary())
                .text_center()
                .child(crate::ui::dir_text::says(t))
        }))
        .children(action.map(|a| div().mt(px(8.)).child(a)))
        .into_any_element()
}

/// the notice's `Button size="lg"`
fn notice_button(
    id: &'static str,
    label: String,
    filled: bool,
    on: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    use crate::ui::kit::button::{Button, ButtonSize, ButtonVariant};
    Button::new(id)
        .label(label)
        .size(ButtonSize::Lg)
        .variant(if filled {
            ButtonVariant::Filled
        } else {
            ButtonVariant::Tonal
        })
        .on_click(on)
        .into_any_element()
}

/// An icon in `normal`, in `hover` while `group` is hovered (the web's
/// `--z-icon-color: currentColor` on a button whose colour changes).
fn hover_icon(group: &str, name: &str, size: f32, normal: Hsla, hover: Hsla) -> AnyElement {
    let group = SharedString::from(group.to_owned());
    div()
        .relative()
        .flex_none()
        .size(px(size))
        .child(crate::ui::menus::icons::icon(name, size, normal))
        .child(
            div()
                .absolute()
                .inset_0()
                .opacity(0.)
                .group_hover(group, |s| s.opacity(1.))
                .child(crate::ui::menus::icons::icon(name, size, hover)),
        )
        .into_any_element()
}

impl Page {
    /// `Stage` (Stage.tsx): one slim bar of its own, start to end the way
    /// back, the name, the chapters as text tabs with a short pink underline,
    /// the search. `cw` is the page's own width (the web's `@container`).
    /// Its place (in the flow, or held at the top once the page scrolls) is
    /// the caller's.
    fn render_stage(
        &self,
        view: &View,
        cw: f32,
        focused: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let me = cx.entity().downgrade();
        let rtl = crate::ui::is_rtl();
        let on_gallery = matches!(view, View::Home | View::Wall(_));
        let mut chapters: Vec<(&'static str, &'static str, String, String, bool)> = vec![
            (
                "home",
                "compass",
                t("Gallery").into_owned(),
                t("Find a look you like").into_owned(),
                on_gallery,
            ),
            (
                "favourites",
                "heart",
                t("Favourites").into_owned(),
                t("Designs you saved").into_owned(),
                matches!(view, View::Favourites),
            ),
        ];
        // Creator Studio: for creators only (`useCreatorAccess`)
        let creator = matches!(&self.perms, Load::Done(p) if p.get("creator").and_then(Value::as_str).is_some());
        if creator {
            let read_only = matches!(&self.perms, Load::Done(p) if p.get("creator").and_then(Value::as_str) != Some("Active"));
            chapters.push((
                "studio",
                "upload-simple",
                t("Creator Studio").into_owned(),
                if read_only {
                    t("The designs you made")
                } else {
                    t("Upload your designs")
                }
                .into_owned(),
                matches!(view, View::Studio(_)),
            ));
        }
        // `@media (max-width: 899px)` (the window) and `_phone`
        let narrow = crate::ui::screens::width() <= 899.;
        let phone = crate::ui::screens::phone();
        // `@container (max-width: 1099px)`: the icons alone
        let labels = phone || (!narrow && cw > 1099.);
        let leave = {
            let st = self.state.clone();
            hrow()
                .id("designs-leave")
                .group("designs-leave")
                .flex_none()
                .h(px(if phone { 44. } else { 32. }))
                .when(phone, |d| d.min_w(px(44.)).justify_center())
                .px(px(8.))
                .gap(px(6.))
                .items_center()
                .rounded(px(10.))
                .cursor_pointer()
                .text_size(px(14.))
                .font_weight(FontWeight(650.))
                .text_color(tok::fg_secondary())
                .hover(|d| d.bg(tok::nav_hover()).text_color(tok::fg_primary()))
                .active(|d| d.bg(tok::nav_selected()))
                .tooltip(crate::ui::kit::tooltip::tooltip(
                    t("Leave designs").into_owned(),
                ))
                .on_click(move |_, _, cx| st.update(cx, |s, cx| s.navigate(Route::Home, cx)))
                .child(hover_icon(
                    "designs-leave",
                    if rtl { "arrow-right" } else { "arrow-left" },
                    18.,
                    tok::fg_secondary(),
                    tok::fg_primary(),
                ))
                .when(!narrow, |d| d.child(t("Home").into_owned()))
        };
        let brand = hrow()
            .flex_none()
            .when(phone, |d| d.flex_1())
            .gap(px(8.))
            .items_center()
            // (lane icons) Stage.tsx Brand: `<FeatherIcon size={20} tone="plain" />` in fg-primary
            .child(crate::ui::kit::icon::feather_icon(
                20.,
                crate::ui::kit::icon::FeatherTone::Plain,
                tok::fg_primary(),
                tok::fg_muted(),
            ))
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::BOLD)
                    .whitespace_nowrap()
                    .text_color(tok::fg_primary())
                    .child(t("Designs").into_owned()),
            );
        let mut tabs = hrow().min_w_0().overflow_hidden().items_center();
        tabs = if phone {
            // `_phone`: a line of its own, chips with their names
            tabs.w_full().gap(px(8.)).pt(px(6.)).pb(px(10.))
        } else {
            tabs.flex_1()
                .gap(px(4.))
                .h(px(if narrow { 44. } else { 64. }))
        };
        for (id, icon, label, hint, on) in chapters {
            let me = me.clone();
            let group = SharedString::from(format!("designs-chapter-{id}"));
            let inset = if narrow {
                8.
            } else if labels {
                12.
            } else {
                10.
            };
            let tab = hrow()
                .id(group.clone())
                .group(group.clone())
                .relative()
                .flex_none()
                .items_center()
                .cursor_pointer()
                .tooltip(crate::ui::kit::tooltip::tooltip(hint.clone()))
                .on_click(move |_, _, cx| {
                    let _ = me.update(cx, |v, cx| v.go(if id == "home" { "" } else { id }, cx));
                });
            let tab = if phone {
                tab.h(px(36.))
                    .gap(px(6.))
                    .when(!rtl, |d| d.pl(px(12.)).pr(px(14.)))
                    .when(rtl, |d| d.pr(px(12.)).pl(px(14.)))
                    .rounded(px(18.))
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if on {
                        tok::fg_primary()
                    } else {
                        tok::fg_secondary()
                    })
                    .bg(if on { tok::nav_selected() } else { tok::fg_5() })
                    .child(crate::ui::menus::icons::icon(
                        icon,
                        20.,
                        if on {
                            tok::fg_primary()
                        } else {
                            tok::fg_secondary()
                        },
                    ))
                    .child(label)
            } else {
                tab.h_full()
                    .min_h(px(44.))
                    .when(!labels, |d| d.min_w(px(44.)).justify_center())
                    .px(px(inset))
                    .gap(px(8.))
                    .text_size(px(15.))
                    .font_weight(FontWeight(650.))
                    .whitespace_nowrap()
                    .text_color(if on {
                        tok::fg_primary()
                    } else {
                        tok::fg_muted()
                    })
                    .hover(|d| d.text_color(tok::fg_primary()))
                    .child(if on {
                        crate::ui::menus::icons::icon(icon, 20., tok::fg_primary())
                            .into_any_element()
                    } else {
                        hover_icon(&group, icon, 20., tok::fg_muted(), tok::fg_primary())
                    })
                    .when(labels, |d| d.child(label))
                    // the open one: a short highlight underline
                    .when(on, |d| {
                        d.child(
                            div()
                                .absolute()
                                .bottom_0()
                                .left(px(inset))
                                .right(px(inset))
                                .h(px(3.))
                                .rounded_t(px(3.))
                                .bg(tok::accent()),
                        )
                    })
            };
            tabs = tabs.child(tab);
        }

        // `Find`: the small search at the end of the bar
        let typed = !self.query.read(cx).value().is_empty();
        let clear_me = me.clone();
        let find = hrow()
            .id("designs-find")
            .relative()
            .h(px(if narrow { 44. } else { 40. }))
            .when(!narrow, |d| {
                d.flex_shrink_1().flex_basis(px(320.)).min_w(px(160.))
            })
            .when(narrow, |d| d.w_full().min_w(px(120.)).mb(px(8.)))
            .px(px(12.))
            .gap(px(8.))
            .items_center()
            .rounded(px(10.))
            .border_1()
            .border_color(if focused {
                tok::focus()
            } else {
                tok::fg_primary().opacity(0.12)
            })
            .bg(designs_page().opacity(0.45))
            .when(!focused, |d| {
                d.hover(|d| {
                    d.border_color(tok::fg_primary().opacity(0.20))
                        .bg(designs_page().opacity(0.60))
                })
            })
            .child(crate::ui::menus::icons::icon(
                "magnifying-glass",
                16.,
                tok::fg_muted(),
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(if narrow { 16. } else { 14. }))
                    .child(Input::new(&self.query).appearance(false)),
            )
            .when(typed, |d| {
                d.child(
                    div()
                        .id("designs-find-clear")
                        .group("designs-find-clear")
                        .flex_none()
                        .size(px(if phone { 44. } else { 24. }))
                        .when(phone, |d| if rtl { d.ml(px(-12.)) } else { d.mr(px(-12.)) })
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .tooltip(crate::ui::kit::tooltip::tooltip(
                            t("Clear search").into_owned(),
                        ))
                        .on_click(move |_, window, cx| {
                            let _ = clear_me.update(cx, |v, cx| {
                                v.query.update(cx, |q, cx| q.set_value("", window, cx));
                                v.asked_query.clear();
                                v.shown = data::PAGE_TILES;
                                cx.notify();
                            });
                        })
                        .child(hover_icon(
                            "designs-find-clear",
                            "x",
                            16.,
                            tok::fg_secondary(),
                            tok::fg_primary(),
                        )),
                )
            })
            // the key that jumps here
            .when(!typed && !phone, |d| {
                d.child(
                    div()
                        .flex_none()
                        .size(px(20.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.))
                        .border_1()
                        .border_color(tok::border_subtle())
                        .text_size(px(12.))
                        .text_color(tok::fg_muted())
                        .child("/"),
                )
            });

        if !narrow {
            return hrow()
                .w_full()
                .min_h(px(64.))
                .items_center()
                .gap(px(16.))
                .child(leave)
                .child(brand)
                .child(tabs)
                .child(find);
        }
        // narrow: the search opens from an icon
        let search_open = DESIGNS_SEARCH_OPEN.with(std::cell::Cell::get);
        let toggle = div()
            .id("designs-search-toggle")
            .flex_none()
            .size(px(44.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(10.))
            .cursor_pointer()
            .tooltip(crate::ui::kit::tooltip::tooltip(
                t("Search designs").into_owned(),
            ))
            .on_click(|_, _, cx| {
                DESIGNS_SEARCH_OPEN.with(|o| o.set(!o.get()));
                cx.refresh_windows();
            })
            // (lane icons) Stage.tsx SearchToggle: x while open
            .child(crate::ui::menus::icons::icon(
                if search_open { "x" } else { "magnifying-glass" },
                20.,
                tok::fg_primary(),
            ));
        let row = hrow()
            .w_full()
            .min_h(px(44.))
            .gap(px(4.))
            .items_center()
            .child(leave)
            .child(brand);
        let (top, under) = if phone {
            (row.child(toggle), Some(tabs))
        } else {
            (row.child(tabs).child(toggle), None)
        };
        v_flex()
            .w_full()
            .child(top)
            .children(under)
            .when(search_open, |d| d.child(find))
    }

    /// `Stage` `Body` with `quiet`: the title of a chapter without a sky.
    fn render_hero(&self, view: &View) -> Option<gpui::Div> {
        matches!(view, View::Favourites).then(|| {
            v_flex()
                .w_full()
                .gap(px(8.))
                .child(
                    kit::start(div())
                        .text_size(px(28.))
                        .line_height(px(36.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(tok::fg_primary())
                        .child(t("Your saved designs").into_owned()),
                )
                .child(
                    kit::start(div())
                        .max_w(px(640.))
                        .when(crate::ui::is_rtl(), |d| d.self_end())
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .text_color(tok::fg_secondary())
                        .child(crate::ui::dir_text::says(t(
                            "Tap the heart on any design to keep it here. Only you see this list.",
                        ))),
                )
        })
    }

    /// `Kinds` (Home.tsx): every kind at a glance, big words on the page
    /// itself, the one shown bright with a short pink mark under it; they
    /// wrap onto a second line where the row is short. `measure`: this is
    /// the row in the flow, the gallery's start (`data-designs-start`).
    fn render_kinds(&self, filter: Filter, measure: bool, cx: &mut Context<Self>) -> gpui::Div {
        let me = cx.entity().downgrade();
        let phone = crate::ui::screens::phone();
        let word = |id: SharedString, on: bool| {
            hrow()
                .id(id)
                .relative()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .min_h(px(44.))
                .when(phone, |d| d.min_w(px(44.)).justify_center())
                .text_size(px(if phone { 18. } else { 20. }))
                .line_height(px(if phone { 24. } else { 28. }))
                .font_weight(FontWeight::BOLD)
                .whitespace_nowrap()
                .cursor_pointer()
                .text_color(if on {
                    tok::fg_primary()
                } else {
                    tok::fg_muted()
                })
                .hover(|d| d.text_color(tok::fg_primary()))
                .when(on, |d| {
                    d.child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom(px(4.))
                            .h(px(3.))
                            .rounded_full()
                            .bg(tok::accent()),
                    )
                })
        };
        let mut kinds = hrow()
            .w_full()
            .flex_wrap()
            .items_center()
            .gap_x(px(if phone { 16. } else { 24. }))
            .when(measure, |d| d.mt(px(8.)))
            .py(px(4.))
            .bg(designs_page());
        for (f, label) in Filter::tabs() {
            // only where the server has sets
            if f == Filter::Sets && !self.sets.known && filter != f {
                continue;
            }
            let on = f == filter && self.mood.is_none();
            let me = me.clone();
            kinds = kinds.child(
                word(
                    SharedString::from(format!("designs-kind-{}{}", f.path(), u8::from(measure))),
                    on,
                )
                .child(label.into_owned())
                .on_click(move |_, _, cx| {
                    let _ = me.update(cx, |v, cx| {
                        v.mood = None;
                        v.shown = data::PAGE_TILES;
                        v.go(f.path(), cx);
                    });
                }),
            );
        }
        if let Some(mood) = self.mood.clone() {
            let me = me.clone();
            let (name, _) = data::vibe_text(&mood);
            kinds = kinds.child(
                word(
                    SharedString::from(format!("designs-mood{}", u8::from(measure))),
                    true,
                )
                .tooltip(crate::ui::kit::tooltip::tooltip(crate::ui::tf(
                    "Remove filter {0}",
                    &[crate::ui::arg(name.clone())],
                )))
                .on_click(move |_, _, cx| {
                    let _ = me.update(cx, |v, cx| {
                        v.mood = None;
                        cx.notify();
                    });
                })
                .child(name)
                .child(crate::ui::menus::icons::icon("x", 16., tok::fg_primary())),
            );
        }
        if measure {
            let scroll = self.scroll.clone();
            kinds = kinds.child(
                canvas(
                    move |b, window, cx| {
                        let Some(v) = VIEW.with(std::cell::Cell::get) else {
                            return;
                        };
                        let at = gpui::Bounds::new(
                            gpui::point(
                                b.origin.x - v.origin.x,
                                b.origin.y - v.origin.y - scroll.offset().y,
                            ),
                            b.size,
                        );
                        if KINDS.with(std::cell::Cell::get) != Some(at) {
                            KINDS.with(|k| k.set(Some(at)));
                            crate::ui::kit::remeasure::redraw(window, cx);
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            );
        }
        kinds
    }

    /// The colours the sets are found by, those there are sets for.
    fn render_tones(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.sets.tones.len() < 2 && self.tone.is_none() {
            return None;
        }
        let chip = |tone: Option<(&'static str, u32)>| {
            let on = self.tone.as_deref() == tone.map(|t| t.0);
            let me = cx.entity().downgrade();
            hrow()
                .id(SharedString::from(format!(
                    "designs-tone-{}",
                    tone.map_or("all", |t| t.0)
                )))
                .flex_none()
                .items_center()
                .gap(px(8.))
                .h(px(34.))
                .px(px(12.))
                .rounded(px(10.))
                .border_1()
                .border_color(if on { tok::accent() } else { tok::card_border() })
                .bg(tok::box_bg())
                .text_size(px(14.))
                .line_height(px(20.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if on { tok::fg_primary() } else { tok::fg_muted() })
                .cursor_pointer()
                .hover(|d| d.text_color(tok::fg_primary()))
                .children(tone.map(|t| {
                    div()
                        .flex_none()
                        .size(px(10.))
                        .rounded_full()
                        .border_1()
                        .border_color(tok::border_strong())
                        .bg(rgb(t.1))
                }))
                .child(match tone {
                    Some(t) => data::tone_label(t.0).into_owned(),
                    None => t("Every colour").into_owned(),
                })
                .on_click(move |_, _, cx| {
                    let _ = me.update(cx, |v, cx| {
                        v.tone = tone.map(|t| t.0.to_owned());
                        v.shown = data::PAGE_TILES;
                        cx.notify();
                    });
                })
        };
        Some(
            hrow()
                .w_full()
                .flex_wrap()
                .gap(px(8.))
                .pb(px(8.))
                .child(chip(None))
                .children(
                    data::TONES
                        .iter()
                        .filter(|t| self.sets.tones.iter().any(|have| have == t.0))
                        .map(|t| chip(Some(*t))),
                )
                .into_any_element(),
        )
    }

    /// `DesignsHome`: the sky, the kinds, the wall.
    fn render_home(&mut self, filter: Filter, cx: &mut Context<Self>) -> AnyElement {
        let me = cx.entity().downgrade();
        let _p = crate::ui::colors(cx);
        let quiet = self.asked_query.trim().is_empty();
        let geo = self.geo;
        let rtl = crate::ui::is_rtl();
        // (lane pagesx) `FlockStage`: one lit bird per maker; the whole page
        // wide and up under the bar (`marginBlockStart: -104px`, -68 in a box
        // under 600)
        let sky = quiet.then(|| {
            let lit = self.wall.creators.len() + 1;
            // the pages' column from the box's left edge (in Arabic the
            // column beside them stands on the left)
            let back = geo.pages_start() + if rtl && geo.side { geo.look + 32. } else { 0. };
            div()
                .flex_none()
                .w(px(geo.cw))
                .mt(px(if geo.cw < 600. { -68. } else { -104. }))
                .ml(px(-back))
                .child(flock_stage::flock_stage(
                    lit,
                    t("Pick a bird. Wear its colours.").into_owned(),
                    t("Every bird in this flock is a design for your Zrzur profile. Tap one and it lands on you.").into_owned(),
                    geo.cw,
                    geo.pages_start(),
                    cx,
                ))
        });
        let kinds = self.render_kinds(filter, true, cx);
        let tiles = self.tiles(filter);
        let sets = filter == Filter::Sets;
        let (loading, failed, none) = if sets {
            let list = &self.sets;
            (list.loading, list.failed, list.items.is_empty())
        } else {
            let list = &self.wall;
            (list.loading, list.failed, list.items.is_empty())
        };
        let first_page = !loading || !none;
        let wall: AnyElement = if first_page && !tiles.is_empty() {
            self.render_wall(tiles, false, cx)
        } else if loading {
            wall::holders(self.wall_width())
        } else if failed {
            load_error(me.clone())
        } else if filter.creators_only() && self.asked_query.is_empty() {
            let me = me.clone();
            notice(
                Mark::Ring,
                t("The first design here could be yours").into_owned(),
                Some(t("Designs made by the community appear here as soon as a creator publishes one.").into_owned()),
                Some(
                    notice_button("designs-browse", t("Browse designs").into_owned(), false, move |_, _, cx| {
                            let _ = me.update(cx, |v, cx| v.go("", cx));
                        })
                        .into_any_element(),
                ),
            )
        } else {
            let me = me.clone();
            notice(
                Mark::Icon("magnifying-glass"),
                t("Nothing in the flock matches").into_owned(),
                Some(t("Try another word, or a creator's name.").into_owned()),
                Some(
                    notice_button(
                        "designs-clear",
                        t("Clear search").into_owned(),
                        false,
                        move |_, window, cx| {
                            let _ = me.update(cx, |v, cx| {
                                v.query.update(cx, |q, cx| q.set_value("", window, cx));
                                v.asked_query.clear();
                                v.mood = None;
                                v.go("", cx);
                            });
                        },
                    )
                    .into_any_element(),
                ),
            )
        };
        // `Pages` gap 24; `Layout`'s column: the kinds, the wall, 8 apart
        v_flex()
            .w_full()
            .gap(px(24.))
            .children(sky)
            .child(
                v_flex()
                    .w_full()
                    .min_w_0()
                    .gap(px(8.))
                    .child(kinds)
                    .children(sets.then(|| self.render_tones(cx)).flatten())
                    .child(wall),
            )
            .into_any_element()
    }

    /// `Favourites`
    fn render_favourites(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let me = cx.entity().downgrade();
        let _p = crate::ui::colors(cx);
        let mut tiles = self.community_tiles(&self.favourites);
        for tile in tiles.iter_mut() {
            if let Tile::Community { item, big, .. } = tile {
                *big = data::steady(s(item, "_id"), 5) == 0;
            }
        }
        if self.favourites.loading && tiles.is_empty() {
            wall::holders(self.wall_width())
        } else if self.favourites.failed {
            load_error(me)
        } else if tiles.is_empty() {
            notice(
                Mark::Icon("heart"),
                t("No favourites yet").into_owned(),
                Some(t("Tap the heart on a design to save it here.").into_owned()),
                Some(
                    notice_button(
                        "designs-browse",
                        t("Browse designs").into_owned(),
                        true,
                        move |_, _, cx| {
                            let _ = me.update(cx, |v, cx| v.go("", cx));
                        },
                    )
                    .into_any_element(),
                ),
            )
        } else {
            self.render_wall(tiles, true, cx)
        }
    }

    /// `ShowMore`
    fn render_more(&self, state: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let me = cx.entity().downgrade();
        wall::show_more(state, move |_, _, cx| {
            let _ = me.update(cx, |v, cx| v.more(cx));
        })
    }

    /// You, as the previews draw you: avatar and name.
    fn wearer(&self, cx: &App) -> (Option<String>, String) {
        let s = self.state.read(cx);
        let me = s.store.me.clone().unwrap_or_default();
        (
            crate::ui::avatar::user_avatar(s, &me, None),
            crate::ui::people::name_in(&s.store, &me, None),
        )
    }

    fn file_url(&self, item: &Value, cx: &App) -> Option<String> {
        let file = item.get("file")?;
        kit::file_url_of(
            self.state.read(cx),
            file,
            if s(item, "kind") == "Effect" {
                "effects"
            } else {
                "decorations"
            },
        )
    }

    /// `DesignPage`
    fn render_design(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let me = cx.entity().downgrade();
        let found = match &self.design {
            // `Loading`: one quiet box, `skeletonPulse 1.4s`
            None | Some((_, Load::Idle)) | Some((_, Load::Loading)) => {
                return crate::ui::kit::skeleton::pulse_with(
                    div()
                        .w_full()
                        .max_w(px(1200.))
                        .mx_auto()
                        .h(px(360.))
                        .rounded(px(14.))
                        .bg(tok::bg_raised()),
                    "designs-page-loading",
                    1400,
                    0.55,
                );
            }
            Some((_, Load::Failed)) | Some((_, Load::Done(None))) => {
                let me = me.clone();
                // `Message`: 480 at most, 80 above and below, the link in accent
                return v_flex()
                    .w_full()
                    .max_w(px(480.))
                    .mx_auto()
                    .my(px(80.))
                    .items_center()
                    .gap(px(12.))
                    .text_color(tok::fg_secondary())
                    .child(crate::ui::menus::icons::icon(
                        "sparkle",
                        32.,
                        tok::fg_secondary(),
                    ))
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(tok::fg_primary())
                            .text_center()
                            .child(t("This design isn't available.").into_owned()),
                    )
                    .child(div().text_center().child(crate::ui::dir_text::says(t(
                        "It may have been taken down, or the link is mistyped.",
                    ))))
                    .child(
                        div()
                            .id("designs-browse")
                            .cursor_pointer()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tok::accent_text())
                            .hover(|d| d.underline())
                            .on_click(move |_, _, cx| {
                                let _ = me.update(cx, |v, cx| v.go("", cx));
                            })
                            .child(t("Browse Designs").into_owned()),
                    )
                    .into_any_element();
            }
            Some((_, Load::Done(Some(r)))) => r.clone(),
        };
        let slug = data::slug_of(&found.r);
        let style = self.style();
        let worn = data::is_on(&style, &found.style);
        let item = found
            .community
            .as_ref()
            .and_then(|d| d.get("item"))
            .cloned();
        let unpublished = item.as_ref().is_some_and(|i| s(i, "status") != "Published");
        let my_id = self.state.read(cx).store.me.clone().unwrap_or_default();
        let mine = item.as_ref().is_some_and(|i| s(i, "creator_id") == my_id);
        let (avatar_url, my_name) = self.wearer(cx);

        // crumbs: Designs › kind › name
        let crumb = |id: &'static str, text: String, path: String, me: WeakEntity<Self>| {
            div()
                .id(id)
                .cursor_pointer()
                .text_color(tok::fg_secondary())
                .hover(|d| d.text_color(tok::fg_primary()))
                .on_click(move |_, _, cx| {
                    let _ = me.update(cx, |v, cx| v.go(&path, cx));
                })
                .child(text)
        };
        let crumbs = hrow()
            .gap(px(6.))
            .items_center()
            .flex_wrap()
            .text_size(px(13.))
            .text_color(tok::fg_muted())
            .child(crumb(
                "crumb-designs",
                t("Designs").into_owned(),
                String::new(),
                me.clone(),
            ))
            .child(kit::icon("caret-right", 14., tok::fg_muted()))
            .child(crumb(
                "crumb-kind",
                found.kind.clone(),
                found.filter.path().to_owned(),
                me.clone(),
            ))
            .child(kit::icon("caret-right", 14., tok::fg_muted()))
            .child(kit::auto_dir(&found.name));

        // `Stage`: the design on your own profile, in a chat, in the member
        // list (`Mirror`), as everywhere in Designs
        // (`{ ...item().style, ...communityFile(item()) }`: the design alone)
        let shown = match &item {
            Some(i) => data::wear_of(i),
            None => found.style.clone(),
        };
        let effect = shown
            .get("effect")
            .and_then(Value::as_str)
            .is_some_and(|e| !e.is_empty());
        self.sync_card(&shown, effect, cx);
        let replay_me = me.clone();
        let again_me = me.clone();
        let stage = v_flex()
            .flex_1()
            .min_w_0()
            .w_full()
            .gap(px(8.))
            .child(
                div()
                    .id("design-stage")
                    .w_full()
                    // the pointer coming onto the stage plays the effect again
                    .when(effect, |d| {
                        d.on_hover(move |on: &bool, _, cx| {
                            if *on {
                                let _ = replay_me.update(cx, |v, cx| v.play_again(cx));
                            }
                        })
                    })
                    .child(self.mirror(&shown, cx)),
            )
            .when(effect, |d| {
                // `Ghost` with a play icon
                d.child(
                    hrow().child(
                        hrow()
                            .id("effect-play")
                            .h(px(36.))
                            .px(px(12.))
                            .gap(px(8.))
                            .items_center()
                            .rounded(px(10.))
                            .cursor_pointer()
                            .text_size(px(14.))
                            .text_color(tok::fg_secondary())
                            .hover(|d| d.bg(tok::nav_hover()))
                            .on_click(move |_, _, cx| {
                                let _ = again_me.update(cx, |v, cx| v.play_again(cx));
                            })
                            .child(crate::ui::menus::icons::icon(
                                "play",
                                18.,
                                tok::fg_secondary(),
                            ))
                            .child(t("Play again").into_owned()),
                    ),
                )
            })
            .child(
                kit::start(div())
                    .text_size(px(12.))
                    .text_color(tok::fg_muted())
                    .child(crate::ui::dir_text::says(t("Shown on your own profile."))),
            );

        // `Aside`: what it is, Free, using it, who made it, the link
        let heading = v_flex()
            .gap(px(8.))
            .child(
                kit::start(div())
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tok::fg_muted())
                    .child(found.kind.clone()),
            )
            .child(
                kit::auto_dir(&found.name)
                    .text_size(px(28.))
                    .line_height(px(36.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(tok::fg_primary()),
            )
            .children(
                found
                    .description
                    .clone()
                    .filter(|d| !d.is_empty())
                    .map(|d| {
                        kit::auto_dir(&d)
                            .text_size(px(15.))
                            .line_height(px(24.))
                            .text_color(tok::fg_secondary())
                    }),
            );
        let price = hrow().child(
            div()
                .h(px(28.))
                .px(px(12.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .bg(tok::bg_raised())
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_primary())
                .child(t("Free").into_owned()),
        );
        let unpublished_note = unpublished.then(|| {
            hrow()
                .gap(px(10.))
                .items_start()
                .py(px(12.))
                .px(px(14.))
                .rounded(px(10.))
                .bg(tok::box_bg())
                .border_1()
                .border_color(tok::card_border())
                .text_size(px(14.))
                .line_height(px(20.))
                .text_color(tok::fg_secondary())
                .child(crate::ui::menus::icons::icon("eye-slash", 18., tok::fg_secondary()))
                .child(
                    v_flex()
                        .min_w_0()
                        .flex_1()
                        .gap(px(4.))
                        .child(kit::start(div()).font_weight(FontWeight::SEMIBOLD).text_color(tok::fg_primary()).child(t("Not published yet").into_owned()))
                        .child(kit::start(div()).child(crate::ui::dir_text::says(t("Only you can see this page. Publish it in the Creator Studio, and anyone can use it.")))),
                )
        });
        let online: gpui::Hsla = crate::ui::frame::tok::current().presence_online;
        let actions = (!unpublished).then(|| {
            let use_btn: AnyElement = if worn {
                // `Done`
                hrow()
                    .h(px(48.))
                    .rounded(px(10.))
                    .justify_center()
                    .items_center()
                    .gap(px(8.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(online)
                    .bg(online.opacity(0.14))
                    .child(crate::ui::menus::icons::icon("check", 18., online))
                    .child(t("On your profile now").into_owned())
                    .into_any_element()
            } else {
                let me = me.clone();
                let r = found.clone();
                let busy = self.busy;
                // `Primary`
                div()
                    .id("design-use")
                    .h(px(48.))
                    .px(px(16.))
                    .rounded(px(10.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(tok::accent())
                    .text_color(gpui::white())
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(busy, |d| d.opacity(0.7))
                    .when(!busy, |d| {
                        d.cursor_pointer().hover(|d| d.bg(tok::accent_hover()))
                    })
                    .child(t("Use this design").into_owned())
                    .on_click(move |_, _, cx| {
                        let r = r.clone();
                        let _ = me.update(cx, |v, cx| match (&r.r, &r.community) {
                            (Ref::Community(id), Some(d)) => {
                                let field = data::field_of(
                                    d.get("item").map(|i| s(i, "kind")).unwrap_or(""),
                                );
                                v.wear_field(field, Some(format!("c:{id}")), cx)
                            }
                            _ => {
                                let mut next = v.style().as_object().cloned().unwrap_or_default();
                                if let Some(o) = r.style.as_object() {
                                    next.extend(o.clone());
                                }
                                v.save_style(Value::Object(next), cx)
                            }
                        });
                    })
                    .into_any_element()
            };
            // `Secondary`: into the fitting room with it on
            let try_me = me.clone();
            let try_style = {
                let mut v = style.clone();
                if let (Some(o), Some(add)) = (v.as_object_mut(), shown.as_object()) {
                    o.extend(add.clone());
                }
                v
            };
            let try_name = found.name.clone();
            let try_tab = found.filter;
            let try_btn = div()
                .id("design-try")
                .h(px(44.))
                .px(px(16.))
                .rounded(px(10.))
                .flex()
                .items_center()
                .justify_center()
                .border_1()
                .border_color(tok::border_strong())
                .text_color(tok::fg_primary())
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .hover(|d| d.bg(tok::nav_hover()))
                .child(t("Try it in the fitting room").into_owned())
                .on_click(move |_, _, cx| {
                    let _ = try_me.update(cx, |v, cx| {
                        v.try_on.draft = Some(try_style.clone());
                        v.try_on.saved = None;
                        v.try_on.error = None;
                        v.try_on.last_name = Some(try_name.clone());
                        v.go(try_tab.path(), cx);
                    });
                });
            v_flex()
                .p(px(20.))
                .rounded(px(14.))
                .border_1()
                .border_color(tok::border_subtle())
                .bg(tok::bg_raised())
                .gap(px(12.))
                .child(use_btn)
                .child(try_btn)
                .children(self.error.clone().map(|e| {
                    kit::start(div())
                        .text_size(px(13.))
                        .text_color(tok::danger())
                        .child(e)
                }))
        });
        let made_by = match found
            .community
            .as_ref()
            .and_then(|d| d.get("creator"))
            .filter(|c| c.is_object())
        {
            Some(c) => Some(data::creator_name(Some(c))),
            None if found.community.is_none() => Some(t("The Zrzur team").into_owned()),
            None => None,
        };
        // `Details`: a `dl` of two columns
        let details = made_by.map(|name| {
            hrow()
                .gap(px(16.))
                .items_center()
                .text_size(px(14.))
                .child(
                    div()
                        .flex_none()
                        .text_color(tok::fg_muted())
                        .child(t("Made by").into_owned()),
                )
                .child(kit::auto_dir(&name).min_w_0().text_color(tok::fg_primary()))
        });
        // `Ghost`: quiet buttons, each on its own line at the start
        let ghost = |id: &'static str, icon: &'static str, label: String, danger: bool| {
            let colour = if danger {
                tok::danger()
            } else {
                tok::fg_secondary()
            };
            hrow()
                .id(id)
                .h(px(36.))
                .px(px(12.))
                .gap(px(8.))
                .items_center()
                .rounded(px(10.))
                .cursor_pointer()
                .text_size(px(14.))
                .text_color(colour)
                .hover(|d| d.bg(tok::nav_hover()))
                .child(crate::ui::menus::icons::icon(icon, 18., colour))
                .child(label)
        };
        let copy = (!unpublished).then(|| {
            let me = me.clone();
            let url = self.page_url(&slug, cx);
            ghost(
                "design-copy",
                if self.copied { "check" } else { "link" },
                if self.copied {
                    t("Copied")
                } else {
                    t("Copy link")
                }
                .into_owned(),
                false,
            )
            .on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                let _ = me.update(cx, |v, cx| {
                    v.copied = true;
                    cx.notify();
                    cx.spawn(
                        async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                            cx.background_executor().timer(Duration::from_secs(2)).await;
                            let _ = this.update(cx, |v, cx| {
                                v.copied = false;
                                cx.notify();
                            });
                        },
                    )
                    .detach();
                });
            })
        });
        let report = (item.is_some() && !mine && !unpublished).then(|| {
            let st = self.state.clone();
            let id = item
                .as_ref()
                .map(|i| s(i, "_id").to_owned())
                .unwrap_or_default();
            let label = found.name.clone();
            ghost("design-report", "flag", t("Report").into_owned(), false).on_click(
                move |_, window, cx| {
                    crate::ui::menus::hooks::open(
                        crate::ui::menus::hooks::Dialog::ReportContent {
                            kind: "CommunityItem",
                            id: id.clone(),
                            message: None,
                            label: Some(label.clone()),
                        },
                        window,
                        cx,
                        &st,
                    )
                },
            )
        });
        let erase = (self.may_erase() && item.is_some()).then(|| {
            let st = self.state.clone();
            let it = item.clone().unwrap_or_default();
            let version = found
                .community
                .as_ref()
                .and_then(|d| d.get("version"))
                .and_then(Value::as_i64);
            let me = me.clone();
            ghost(
                "staff-erase",
                "trash",
                t("Delete for everyone").into_owned(),
                true,
            )
            .on_click(move |_, window, cx| {
                let me = me.clone();
                open_erase(
                    window,
                    cx,
                    &st,
                    s(&it, "_id").to_owned(),
                    s(&it, "name").to_owned(),
                    version,
                    move |cx| {
                        let _ = me.update(cx, |v, cx| {
                            v.reload(cx);
                            v.go("", cx);
                        });
                    },
                );
            })
        });
        let one_column = crate::ui::screens::width() <= 900.;
        let aside = v_flex()
            .when(!one_column, |d| d.w(px(380.)).flex_none())
            .when(one_column, |d| d.w_full())
            .gap(px(20.))
            .child(heading)
            .child(price)
            .children(unpublished_note)
            .children(actions)
            .children(details)
            .children(copy.map(|c| hrow().child(c)))
            .children(report.map(|c| hrow().child(c)))
            .children(erase.map(|c| hrow().child(c)));

        // `More`: more like this, the looks and colours that ship with Zrzur
        let similar: Vec<(String, String, [u32; 2], u32, FontWeight)> = match &found.r {
            Ref::Look(id) => data::LOOKS
                .iter()
                .filter(|l| l.0 != id)
                .take(5)
                .map(|l| {
                    (
                        format!("look-{}", l.0),
                        data::look_text(l.0).0,
                        l.1,
                        l.3.first().copied().unwrap_or(0xffffff),
                        font_weight(l.2),
                    )
                })
                .collect(),
            Ref::Colours(id) => data::THEME_PRESETS
                .iter()
                .filter(|p| p.0 != id)
                .take(5)
                .map(|p| {
                    (
                        format!("colours-{}", p.0),
                        data::theme_label(p.0),
                        p.1,
                        0xffffff,
                        FontWeight::BOLD,
                    )
                })
                .collect(),
            _ => vec![],
        };
        let width = self.wall_width();
        let more = (!similar.is_empty()).then(|| {
            let phone = crate::ui::screens::phone();
            let gap = if phone { 8. } else { 16. };
            let n = if phone {
                2.
            } else {
                ((width + gap) / (180. + gap)).floor().max(1.)
            };
            let card_w = (width - (n - 1.) * gap) / n;
            let mut row = hrow().w_full().gap(px(gap)).flex_wrap();
            for (slug, name, c, ink, weight) in similar {
                let me = me.clone();
                row = row.child(
                    v_flex()
                        .id(SharedString::from(format!("similar-{slug}")))
                        .w(px(card_w))
                        .p(px(12.))
                        .gap(px(10.))
                        .rounded(px(14.))
                        .border_1()
                        .border_color(tok::border_subtle())
                        .bg(tok::bg_raised())
                        .cursor_pointer()
                        .hover(|d| d.border_color(tok::border_strong()))
                        .on_click(move |_, _, cx| {
                            let _ = me.update(cx, |v, cx| v.go(&slug, cx));
                        })
                        .child(
                            div()
                                .w_full()
                                .h(px(150.))
                                .rounded(px(12.))
                                .overflow_hidden()
                                .child(style_card(
                                    c,
                                    ink,
                                    weight,
                                    avatar_url.clone(),
                                    my_name.clone(),
                                    &p,
                                )),
                        )
                        .child(
                            kit::auto_dir(&name)
                                .text_size(px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tok::fg_primary()),
                        ),
                );
            }
            v_flex()
                .gap(px(16.))
                .child(
                    kit::start(div())
                        .text_size(px(22.))
                        .line_height(px(30.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(tok::fg_primary())
                        .child(t("More like this").into_owned()),
                )
                .child(row)
        });
        let columns = if one_column {
            v_flex().w_full().gap(px(24.)).child(stage).child(aside)
        } else {
            hrow()
                .w_full()
                .gap(px(40.))
                .items_start()
                .child(stage)
                .child(aside)
        };
        v_flex()
            .w_full()
            .max_w(px(1200.))
            .mx_auto()
            .gap(px(24.))
            .child(crumbs)
            .child(columns)
            .children(more)
            .into_any_element()
    }
}

fn font_weight(font: &str) -> FontWeight {
    data::NAME_FONTS
        .iter()
        .find(|f| f.0 == font)
        .map(|f| FontWeight(f.1 as f32))
        .unwrap_or(FontWeight::SEMIBOLD)
}

/// `StyleCard`: a small profile card in a style's colours.
fn style_card(
    theme: [u32; 2],
    name_colour: u32,
    weight: FontWeight,
    avatar: Option<String>,
    name: String,
    p: &crate::theme::Palette,
) -> AnyElement {
    // rounded like the tile round it: no square corners at the top
    v_flex()
        .size_full()
        .rounded(px(10.))
        .overflow_hidden()
        .child(
            div()
                .h(relative(0.4))
                .w_full()
                .bg(gradient(theme[0], theme[1], 180.)),
        )
        .child(
            v_flex()
                .flex_1()
                .px(px(14.))
                .gap(px(6.))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(rgb(theme[1]).opacity(0.35), 0.),
                    linear_color_stop(art_ground(), 1.),
                ))
                // `insetInlineStart`: the avatar on the start side (lane rtlfix)
                .child(
                    div()
                        .mt(px(-28.))
                        .flex()
                        .when(crate::ui::is_rtl(), |d| d.justify_end())
                        .child(crate::ui::avatar::avatar(avatar, 56., p, None)),
                )
                .child(
                    div()
                        .text_size(px(18.))
                        .font_weight(weight)
                        .text_color(rgb(name_colour))
                        .child(name),
                ),
        )
        .into_any_element()
}

/// `LoadError`
fn load_error(me: WeakEntity<Page>) -> AnyElement {
    notice(
        Mark::Icon("warning-circle"),
        t("Designs couldn't be loaded").into_owned(),
        Some(t("Check your connection and try again in a moment.").into_owned()),
        Some(notice_button(
            "designs-retry",
            t("Try again").into_owned(),
            false,
            move |_, _, cx| {
                let _ = me.update(cx, |v, cx| v.reload(cx));
            },
        )),
    )
}

/// The page's measures, from its own box as last drawn (the web's
/// `@container` queries on `Scroll`, and `WithLook`'s grid).
#[derive(Clone, Copy, Default)]
pub(super) struct Geo {
    /// the scrolling box's width (`100cqw`) and height (`--dz-view-h`)
    pub cw: f32,
    pub vh: f32,
    /// `Content`'s inline padding: `clamp(16px, 3vw, 40px)`, 16 on a phone
    pub pad: f32,
    /// `Content`'s width: up to 1200, 1680 with you beside the pages
    pub content: f32,
    /// you beside the pages (`LOOK_SIDE_PX`), and that column's width
    /// (`clamp(440px, 30cqw, 520px)`)
    pub side: bool,
    pub look: f32,
    /// how far the page scrolled
    pub scrolled: f32,
}

impl Geo {
    fn of(cw: f32, vh: f32, vw: f32, look_shown: bool, scrolled: f32) -> Self {
        let phone = crate::ui::screens::phone();
        let side = look_shown && cw >= dock::LOOK_SIDE_PX;
        let max = if !side {
            1200.
        } else if cw >= 2200. {
            2240.
        } else {
            1680.
        };
        Geo {
            cw,
            vh,
            pad: if phone {
                16.
            } else {
                (vw * 0.03).clamp(16., 40.)
            },
            content: cw.min(max),
            side,
            look: (cw * 0.3).clamp(440., 520.),
            scrolled,
        }
    }

    /// From the box's start edge to the pages' start edge.
    pub fn pages_start(&self) -> f32 {
        (self.cw - self.content) / 2. + self.pad
    }

    /// From the box's start edge to the start of the column beside the pages.
    pub fn look_start(&self) -> f32 {
        (self.cw - self.content) / 2. + self.content - self.pad - self.look
    }
}

thread_local! {
    /// (lane screens) narrow windows: the designs search row is open
    static DESIGNS_SEARCH_OPEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// the scrolling box and the kinds row, as last drawn (window space)
    static VIEW: std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>> = const { std::cell::Cell::new(None) };
    static BAR_H: std::cell::Cell<f32> = const { std::cell::Cell::new(44.) };
    /// (in the scrolling box's own space, from its start edge and the top
    /// of what it scrolls: they do not move as the page scrolls)
    pub(super) static KINDS: std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>> = const { std::cell::Cell::new(None) };
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = data::view_of(&self.path(cx));
        self.ensure(&view, window, cx);
        // `ProfilePreview`: made once, with a window, when you are known
        if self.card.is_none()
            && let Some(my_id) = self.state.read(cx).store.me.clone()
        {
            self.card = Some(crate::ui::profile::ProfileView::preview(
                &self.state,
                &my_id,
                Default::default(),
                window,
                cx,
            ));
        }
        let me = cx.entity().downgrade();
        // `lookShown`: you in what you try on, beside the gallery only
        let look_shown = matches!(view, View::Home | View::Wall(_));
        let win = f32::from(window.viewport_size().width);
        let (cw, vh) = VIEW
            .with(std::cell::Cell::get)
            .map(|b| (f32::from(b.size.width), f32::from(b.size.height)))
            .unwrap_or((win - 72., f32::from(window.viewport_size().height) - 40.));
        // (0058) the page's own width and the rail: half a split screen is
        // narrower than the window
        let vw = (cw + 72.).min(win);
        let scrolled = (-f32::from(self.scroll.offset().y)).max(0.);
        self.geo = Geo::of(cw, vh, vw, look_shown, scrolled);
        let geo = self.geo;
        let phone = crate::ui::screens::phone();
        let narrow = vw <= 899.;
        let rtl = crate::ui::is_rtl();
        if !matches!(view, View::Home | View::Wall(_)) {
            KINDS.with(|k| k.set(None));
        }

        let focused = gpui::Focusable::focus_handle(self.query.read(cx), cx).is_focused(window);
        let stage = self.render_stage(&view, geo.cw, focused, cx);
        let hero = self.render_hero(&view);
        let content: AnyElement = match &view {
            View::Home => self.render_home(Filter::All, cx),
            View::Wall(f) => self.render_home(*f, cx),
            View::Favourites => self.render_favourites(cx),
            View::Design(_) => self.render_design(cx),
            View::Guide => {
                let me = me.clone();
                guide::render(
                    &self.state,
                    None,
                    move |cx| {
                        let _ = me.update(cx, |v, cx| v.go("", cx));
                    },
                    cx,
                )
            }
            // (lane studio) Creator Studio: `studio/` (its own gate, as the web's)
            View::Studio(path) => studio::view(&self.state, &path, window, cx),
        };
        let state = self.state.clone();
        // `Pages`: the page's parts one under another, and the official
        // server under them, in their column
        let pages = v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(if phone { 16. } else { 24. }))
            .child(content)
            .child(super::official_server_link::official_server_link(
                &state,
                super::official_server_link::OfficialServer::Designs,
                cx,
            ));
        // `WithLook`: beside them (its room kept here, the panel itself is
        // held in view over the page), else the bar along the bottom
        let with_look = hrow()
            .w_full()
            .items_start()
            .gap(px(32.))
            .child(pages)
            .when(geo.side, |d| d.child(div().flex_none().w(px(geo.look))));
        // the bar: drawn over the page (so the sky passes behind it, as the
        // web's z-index 5), its room kept here; from 900 px it is held at the
        // top once the page scrolls (`position: sticky`)
        let sticky = !narrow;
        let pad_top = if phone { 8. } else { 16. };
        let bar_h = if sticky {
            64.
        } else {
            BAR_H.with(std::cell::Cell::get).max(44.)
        };
        let content_box = v_flex()
            .w_full()
            .max_w(px(geo.content))
            .mx_auto()
            .when(phone, |d| d.pt(px(8.)).px(px(16.)).pb(px(24.)).gap(px(16.)))
            .when(!phone, |d| {
                d.pt(px(16.)).px(px(geo.pad)).pb(px(24.)).gap(px(24.))
            })
            .child(div().h(px(bar_h)).flex_none())
            .children(hero)
            .child(with_look)
            // room for the bar along the bottom
            .when(look_shown && !geo.side, |d| d.pb(px(96.)));
        let scroll = div()
            .id("designs-scroll")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .on_scroll_wheel(cx.listener(|_, _, _, cx| cx.notify()))
            .child(content_box);

        // the bar held at the top: flat on the page at first, then a solid
        // strip edge to edge with a hairline under it (`data-stuck`)
        let bar_overlay = {
            let top = if sticky {
                (pad_top - geo.scrolled).max(0.)
            } else {
                pad_top - geo.scrolled
            };
            let stuck = sticky && geo.scrolled > pad_top - 1.;
            let start = (geo.cw - geo.content) / 2. + geo.pad;
            div()
                .absolute()
                .top(px(top))
                .left_0()
                .right_0()
                .h(px(bar_h))
                .when(stuck, |d| {
                    d.bg(designs_page())
                        .border_b_1()
                        .border_color(tok::border_subtle())
                        .block_mouse_except_scroll()
                })
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left(px(start))
                        .right(px(start))
                        .min_h(px(if sticky { 64. } else { 44. }))
                        .flex()
                        .flex_col()
                        .justify_center()
                        .child(stage)
                        // the bar's own height (its search row opens below 900 px)
                        .child(
                            canvas(
                                |b, window, cx| {
                                    let h = f32::from(b.size.height);
                                    if (BAR_H.with(std::cell::Cell::get) - h).abs() > 0.5 {
                                        BAR_H.with(|c| c.set(h));
                                        crate::ui::kit::remeasure::redraw(window, cx);
                                    }
                                },
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .inset_0(),
                        ),
                )
        };

        // `Kinds` is sticky under the bar (top 64; 0 below 900 px): once the
        // page scrolls past it, it is held there on the page's ground
        let kinds_overlay = KINDS.with(std::cell::Cell::get).and_then(|k| {
            let line = if narrow { 0. } else { 64. };
            let at = f32::from(k.origin.y) - geo.scrolled;
            (!phone && look_shown && at < line).then(|| {
                let x = f32::from(k.origin.x);
                let filter = match &view {
                    View::Wall(f) => *f,
                    _ => Filter::All,
                };
                div()
                    .absolute()
                    .top(px(line))
                    .left(px(x))
                    .w(k.size.width)
                    .block_mouse_except_scroll()
                    .child(self.render_kinds(filter, false, cx))
            })
        });

        // `Dock`: beside the gallery, or along the bottom
        let dock = look_shown.then(|| {
            if geo.side {
                // `SidePanel`: level with the kinds row, then held 64 from the
                // top; it ends 16 above the bottom of the page's box
                let kinds_at = KINDS
                    .with(std::cell::Cell::get)
                    .map(|k| f32::from(k.origin.y) - geo.scrolled)
                    .unwrap_or(64.);
                let top = kinds_at.max(64.);
                let height = (geo.vh - top - 16.).min(geo.vh - 80.).max(120.);
                let x = geo.look_start();
                div()
                    .absolute()
                    .top(px(top))
                    .when(!rtl, |d| d.left(px(x)))
                    .when(rtl, |d| d.right(px(x)))
                    .w(px(geo.look))
                    .h(px(height))
                    .flex()
                    .flex_col()
                    .child(self.render_dock_side(cx))
                    .into_any_element()
            } else {
                self.render_dock_bottom(cx)
            }
        });
        let flight = self.render_flight(cx);
        // `/` anywhere on the page puts you in the search (Stage.tsx `onKey`)
        if window.focused(cx).is_none() {
            window.focus(&self.focus, cx);
        }
        let focus = self.focus.clone();
        super::page().bg(designs_page()).child(
            div()
                .track_focus(&self.focus)
                .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                    if !focus.contains_focused(window, cx) {
                        window.focus(&focus, cx);
                    }
                })
                .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, window, cx| {
                    let k = &ev.keystroke;
                    if k.key == "/"
                        && !k.modifiers.control
                        && !k.modifiers.alt
                        && !k.modifiers.platform
                    {
                        let typing = gpui::Focusable::focus_handle(this.query.read(cx), cx)
                            .is_focused(window);
                        if !typing {
                            this.query.update(cx, |q, cx| q.focus(window, cx));
                            cx.stop_propagation();
                        }
                    }
                }))
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(scroll)
                .child(
                    canvas(|b, _, _| VIEW.with(|v| v.set(Some(b))), |_, _, _, _| {})
                        .absolute()
                        .inset_0(),
                )
                .children(kinds_overlay)
                .child(bar_overlay)
                .children(dock)
                .children(flight),
        )
    }
}

// ------------------------------------------------------------ dialogs

/// Opens `DesignDialog` for a community design.
pub fn open_design_dialog(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    page: WeakEntity<Page>,
    item: Value,
    may_erase: bool,
) {
    let view = cx.new(|cx| DesignDialog::new(state.clone(), page, item, may_erase, cx));
    frame::open(window, cx, Size::Sm, false, view);
}

/// `DesignDialog`: who made it, Apply or Remove, Save, Report, Delete.
pub struct DesignDialog {
    state: Entity<AppState>,
    page: WeakEntity<Page>,
    item: Value,
    creator: Option<Value>,
    version: Option<i64>,
    favourite: Option<bool>,
    busy: bool,
    error: Option<String>,
    may_erase: bool,
}

impl DesignDialog {
    fn new(
        state: Entity<AppState>,
        page: WeakEntity<Page>,
        item: Value,
        may_erase: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        if let Some(p) = page.upgrade() {
            cx.observe(&p, |_, _, cx| cx.notify()).detach();
        }
        let id = s(&item, "_id").to_owned();
        kit::load(
            &state,
            cx,
            move |api| async move { api.community_item(&id).await },
            |this: &mut Self, r, cx| {
                if let Ok(d) = r {
                    if let Some(i) = d.get("item") {
                        this.item = i.clone();
                    }
                    this.creator = d.get("creator").cloned().filter(Value::is_object);
                    this.version = d.get("version").and_then(Value::as_i64);
                    cx.notify();
                }
            },
        );
        Self {
            state,
            page,
            item,
            creator: None,
            version: None,
            favourite: None,
            busy: false,
            error: None,
            may_erase,
        }
    }

    fn favourite(&mut self, cx: &mut Context<Self>) {
        let on = !self
            .favourite
            .unwrap_or_else(|| self.item.get("favourite").and_then(Value::as_bool) == Some(true));
        self.favourite = Some(on);
        self.busy = true;
        cx.notify();
        let id = s(&self.item, "_id").to_owned();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.favourite_community_item(&id, on).await },
            move |this: &mut Self, r, cx| {
                this.busy = false;
                match r {
                    Ok(()) => {
                        let _ = this.page.update(cx, |p, cx| {
                            p.favourites.key = None;
                            cx.notify();
                        });
                    }
                    Err(e) => {
                        this.error = Some(e);
                        this.favourite = Some(!on);
                    }
                }
                cx.notify();
            },
        );
    }
}

impl Render for DesignDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = crate::ui::colors(cx);
        let me = cx.entity().downgrade();
        let field = data::field_of(s(&self.item, "kind"));
        let id = s(&self.item, "_id").to_owned();
        let style = self
            .page
            .upgrade()
            .map(|p| p.read(cx).style())
            .unwrap_or_else(|| json!({}));
        let wearing = style.get(field).and_then(Value::as_str) == Some(format!("c:{id}").as_str());
        let busy = self.busy || self.page.upgrade().is_some_and(|p| p.read(cx).busy);
        let favourite = self
            .favourite
            .unwrap_or_else(|| self.item.get("favourite").and_then(Value::as_bool) == Some(true));
        let my_id = self.state.read(cx).store.me.clone().unwrap_or_default();
        let mine = s(&self.item, "creator_id") == my_id;

        let creator = self.creator.as_ref().map(|c| {
            let name = data::creator_name(Some(c));
            let avatar = c
                .get("avatar")
                .filter(|a| a.is_object())
                .and_then(|a| kit::file_url_of(self.state.read(cx), a, "avatars"));
            hrow()
                .gap(px(8.))
                .items_center()
                .text_size(px(14.))
                .text_color(tok::fg_secondary())
                .child(crate::ui::avatar::avatar(avatar, 24., &p, None))
                .child(kit::plain(&crate::ui::tf(
                    "by <0>{0}</0>",
                    &[crate::ui::arg(name)],
                )))
                .when(
                    c.get("verified").and_then(Value::as_bool) == Some(true),
                    |d| {
                        d.child(
                            gpui_component::Icon::new(L::BadgeCheck)
                                .size(px(14.))
                                .text_color(tok::accent()),
                        )
                    },
                )
        });
        // `Buttons`: Apply (or Remove) and Save, two of one size filling the row
        let button = |id: &'static str, primary: bool| {
            hrow()
                .id(id)
                .flex_1()
                .min_w_0()
                .h(px(44.))
                .px(px(16.))
                .gap(px(8.))
                .items_center()
                .justify_center()
                .rounded(px(10.))
                .border_1()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .map(|d| {
                    if primary {
                        d.border_color(gpui::transparent_black())
                            .bg(tok::accent())
                            .text_color(gpui::white())
                            .hover(|d| d.bg(tok::accent_hover()))
                    } else {
                        d.border_color(tok::border_subtle())
                            .bg(tok::bg_raised())
                            .text_color(tok::fg_primary())
                            .hover(|d| d.bg(tok::nav_selected()))
                    }
                })
                .when(busy, |d| d.opacity(0.5))
                .when(!busy, |d| d.cursor_pointer())
        };
        let apply = {
            let page = self.page.clone();
            let id = id.clone();
            if wearing {
                button("design-remove", false)
                    .child(crate::ui::menus::icons::icon("x", 16., tok::fg_primary()))
                    .child(t("Remove").into_owned())
                    .on_click(move |_, _, cx| {
                        let _ = page.update(cx, |v, cx| v.wear_field(field, None, cx));
                    })
            } else {
                button("design-apply", true)
                    .child(crate::ui::menus::icons::icon("sparkle", 16., gpui::white()))
                    .child(t("Apply").into_owned())
                    .on_click(move |_, _, cx| {
                        let _ = page
                            .update(cx, |v, cx| v.wear_field(field, Some(format!("c:{id}")), cx));
                    })
            }
        };
        let save = {
            let me = me.clone();
            button("design-save", false)
                .tooltip(move |window, cx| {
                    crate::ui::kit::tooltip::tooltip(
                        if favourite {
                            t("Remove from favourites")
                        } else {
                            t("Add to favourites")
                        }
                        .into_owned(),
                    )(window, cx)
                })
                .on_click(move |_, _, cx| {
                    let _ = me.update(cx, |v, cx| v.favourite(cx));
                })
                .child(if favourite {
                    crate::ui::menus::icons::filled("heart", 16., tok::accent())
                } else {
                    crate::ui::menus::icons::icon("heart", 16., tok::fg_primary())
                })
                .child(if favourite { t("Saved") } else { t("Save") }.into_owned())
        };
        let online: gpui::Hsla = crate::ui::frame::tok::current().presence_online;
        // `Hint`
        let hint = wearing.then(|| {
            hrow()
                .mt(px(-6.))
                .gap(px(8.))
                .items_center()
                .text_size(px(13.))
                .line_height(px(18.))
                .text_color(tok::fg_muted())
                .child(crate::ui::menus::icons::icon("check", 14., online))
                .child(crate::ui::dir_text::says(t(
                    "You're wearing this. Everyone sees it on your profile.",
                )))
        });
        // `Footer`: quiet links under a hairline
        let quiet = |id: &'static str, icon: &'static str, label: String, danger: bool| {
            let colour = if danger {
                tok::danger()
            } else {
                tok::fg_muted()
            };
            let group = SharedString::from(id);
            hrow()
                .id(id)
                .group(group.clone())
                .h(px(32.))
                .mx(px(-8.))
                .px(px(8.))
                .gap(px(6.))
                .items_center()
                .rounded(px(8.))
                .cursor_pointer()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colour)
                .map(|d| {
                    if danger {
                        d.hover(|d| d.bg(tok::danger().opacity(0.12)))
                    } else {
                        d.hover(|d| d.text_color(tok::fg_primary()).bg(tok::bg_raised()))
                    }
                })
                .child(if danger {
                    crate::ui::menus::icons::icon(icon, 14., colour).into_any_element()
                } else {
                    hover_icon(id, icon, 16., colour, tok::fg_primary())
                })
                .child(label)
        };
        let mut footer = hrow()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_x(px(16.))
            .gap_y(px(4.))
            .pt(px(12.))
            .border_t_1()
            .border_color(tok::border_subtle());
        let mut has_footer = false;
        if !mine {
            has_footer = true;
            let st = self.state.clone();
            let id = id.clone();
            let label = s(&self.item, "name").to_owned();
            footer = footer.child(
                quiet("design-report", "flag", t("Report").into_owned(), false).on_click(
                    move |_, window, cx| {
                        crate::ui::menus::hooks::open(
                            crate::ui::menus::hooks::Dialog::ReportContent {
                                kind: "CommunityItem",
                                id: id.clone(),
                                message: None,
                                label: Some(label.clone()),
                            },
                            window,
                            cx,
                            &st,
                        )
                    },
                ),
            );
        }
        if self.may_erase {
            has_footer = true;
            let st = self.state.clone();
            let id = id.clone();
            let name = s(&self.item, "name").to_owned();
            let version = self.version;
            let page = self.page.clone();
            footer = footer.child(
                quiet(
                    "staff-erase",
                    "trash",
                    t("Delete for everyone").into_owned(),
                    true,
                )
                .on_click(move |_, window, cx| {
                    let page = page.clone();
                    frame::close(window, cx);
                    open_erase(
                        window,
                        cx,
                        &st,
                        id.clone(),
                        name.clone(),
                        version,
                        move |cx| {
                            let _ = page.update(cx, |v, cx| v.reload(cx));
                        },
                    );
                }),
            );
        }
        Frame::new("design-dialog")
            .title(s(&self.item, "name").to_owned())
            .error(self.error.clone())
            .action(Action::close())
            .child(
                v_flex()
                    .gap(px(16.))
                    .children(creator)
                    .child(hrow().w_full().gap(px(8.)).child(apply).child(save))
                    .children(hint)
                    .when(has_footer, |d| d.child(footer)),
            )
    }
}

/// `StaffEraseDialog`: delete a design for everyone, with a reason.
pub fn open_erase(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    id: String,
    name: String,
    version: Option<i64>,
    done: impl Fn(&mut App) + 'static,
) {
    let view = cx.new(|cx| EraseDialog {
        state: state.clone(),
        id,
        name,
        version,
        // `TextField rows={3}`
        reason: cx.new(|cx| {
            TextareaState::new(window, cx)
                .spell_checker(crate::ui::spellcheck::checker())
                .rows(3)
        }),
        tried: false,
        busy: false,
        error: None,
        done: std::rc::Rc::new(done),
    });
    frame::open(window, cx, Size::Sm, true, view);
}

pub struct EraseDialog {
    state: Entity<AppState>,
    id: String,
    name: String,
    version: Option<i64>,
    reason: Entity<TextareaState>,
    tried: bool,
    busy: bool,
    error: Option<String>,
    done: std::rc::Rc<dyn Fn(&mut App)>,
}

impl EraseDialog {
    fn erase(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tried = true;
        let reason = self.reason.read(cx).value().trim().to_owned();
        if reason.is_empty() || self.busy {
            cx.notify();
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let id = self.id.clone();
        let body = json!({ "reason": reason, "version": self.version });
        let handle = window.window_handle();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.erase_community_item(&id, body).await },
            move |this: &mut Self, r, cx| {
                this.busy = false;
                match r {
                    Ok(()) => {
                        let done = this.done.clone();
                        cx.defer(move |cx| {
                            let _ = handle.update(cx, |_, window, cx| frame::close(window, cx));
                            done(cx);
                        });
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for EraseDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity().downgrade();
        let missing = self.tried && self.reason.read(cx).value().trim().is_empty();
        let first = kit::plain(&crate::ui::tf(
            "<0>{0}</0> and its image are deleted for good, from Designs and from everyone wearing it. This can't be undone.",
            &[crate::ui::arg(self.name.clone())],
        ));
        Frame::new("staff-erase-dialog")
            .title(t("Delete this design for everyone?").into_owned())
            .error(self.error.clone())
            .disabled(self.busy)
            .action(Action::cancel())
            .action(
                Action::new(t("Delete for everyone").into_owned())
                    .variant(ActionVariant::Destructive)
                    .loading(self.busy)
                    .on_click(move |window, cx| {
                        let _ = me.update(cx, |v, cx| v.erase(window, cx));
                    }),
            )
            .child(
                v_flex()
                    .gap(px(12.))
                    .text_size(px(14.))
                    .text_color(tok::fg_secondary())
                    .child(first)
                    .child(crate::ui::dir_text::says(t(
                        "The creator is told why, with a statement of reasons they can appeal.",
                    )))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tok::fg_primary())
                            .child(t("Reason for the creator").into_owned()),
                    )
                    .child(crate::ui::kit::text_field::textarea_field(
                        "design-reason",
                        &self.reason,
                        crate::ui::kit::text_field::FieldLook::default(),
                        window,
                        cx,
                    ))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(if missing {
                                tok::danger()
                            } else {
                                tok::fg_muted()
                            })
                            .child(
                                if missing {
                                    t("Write a reason first. The creator will see it.")
                                } else {
                                    t("Required. The creator sees it in the notice.")
                                }
                                .into_owned(),
                            ),
                    ),
            )
    }
}
