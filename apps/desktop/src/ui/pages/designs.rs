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
//! Not here (they live in the web's profile settings, not yet native):
//! Creator Studio, the review queue and Manage creators; the try-on dock
//! and its mirror (a tap on a built-in style wears it at once, a community
//! design opens its dialog); playing effects (their still picture shows).

pub mod data;
// (lane pagesx) Dock.tsx + Mirror.tsx + Scenes.tsx, FlockStage.tsx, TryOn.tsx
pub mod dock;
pub mod flock_stage;
pub mod guide;
pub mod try_on;

use std::collections::HashMap;
use std::time::Duration;

use gpui::{
    AnyElement, App, AppContext, ClipboardItem, Context, Entity, FontWeight, Hsla, InteractiveElement, IntoElement,
    ObjectFit, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, StyledImage, Subscription, Task,
    WeakEntity, Window, canvas, div, img, linear_color_stop, linear_gradient, prelude::FluentBuilder, px, relative,
};
use gpui_component::{
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_i18n::t;

use self::data::{Filter, Ref, View, s};
use super::super::home_kit::{self as kit, hrow, tok};
use super::super::modals::frame::{self, Action, ActionVariant, Frame, Size};
use super::super::settings::parts::{self, Variant};
use crate::state::{AppState, Route, StateEvent};

fn rgb(c: u32) -> Hsla {
    gpui::rgb(c).into()
}

/// `--z-designs-art-ground`: designs are always shown on the dark card ground.
fn art_ground() -> Hsla {
    tok::hex(0x1a1c2b)
}

fn gradient(a: u32, b: u32, angle: f32) -> gpui::Background {
    linear_gradient(angle, linear_color_stop(rgb(a), 0.), linear_color_stop(rgb(b), 1.))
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
    Community { item: Value, maker: String, big: bool },
    Look { id: String },
    Type { font: String },
    Ink { colours: Vec<u32> },
    Paint,
    Mood { id: String },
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
            Tile::Look { .. } => "look",
            Tile::Type { .. } => "type",
            Tile::Ink { .. } => "ink",
            Tile::Paint => "paint",
            Tile::Mood { .. } => "mood",
        }
    }
}

/// `weave`: lists of tiles woven into one wall by `RHYTHM`.
fn weave(mut lists: HashMap<&'static str, Vec<Tile>>) -> Vec<Tile> {
    const RHYTHM: [&str; 23] = [
        "look", "frame", "frame", "plate", "maker", "effect", "card", "frame", "look", "type", "frame", "mood", "plate",
        "effect", "frame", "paint", "look", "frame", "ink", "plate", "frame", "open", "type",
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
    _subs: Vec<Subscription>,
}

impl Page {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(t("Search designs").into_owned()));
        let subs = vec![
            cx.subscribe_in(&query, window, |this: &mut Self, _, ev: &InputEvent, _, cx| {
                if let InputEvent::Change = ev {
                    this.typed(cx);
                }
            }),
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
            state,
            query,
            asked_query: String::new(),
            typing: None,
            last_path: None,
            perms: Load::Idle,
            style: None,
            style_asked: false,
            wall: Community::default(),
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
            "designs" => {
                let path: Vec<String> = arg.split(['/', ' ']).filter(|p| !p.is_empty()).map(str::to_owned).collect();
                self.state.update(cx, |s, cx| s.navigate(Route::Designs { path }, cx));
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
                            let _ = window.update(cx, |_, window, cx| open_design_dialog(window, cx, &state, me, item, can_erase));
                        }
                    });
                }
                true
            }
            _ => false,
        }
    }

    fn path(&self, cx: &App) -> Vec<String> {
        match &self.state.read(cx).route {
            Route::Designs { path } => path.clone(),
            _ => vec![],
        }
    }

    fn go(&self, path: &str, cx: &mut App) {
        let path: Vec<String> = path.split('/').filter(|p| !p.is_empty()).map(str::to_owned).collect();
        self.state.update(cx, |s, cx| s.navigate(Route::Designs { path }, cx));
    }

    fn typed(&mut self, cx: &mut Context<Self>) {
        let value = self.query.read(cx).value().trim().to_owned();
        // typing on another page leads to the gallery
        if !value.is_empty() && !matches!(data::view_of(&self.path(cx)), View::Home | View::Wall(_)) {
            self.go("", cx);
        }
        self.typing = Some(cx.spawn(async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            let _ = this.update(cx, |this, cx| {
                if this.asked_query != value {
                    this.asked_query = value;
                    this.shown = data::PAGE_TILES;
                    cx.notify();
                }
            });
        }));
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.version += 1;
        self.wall.key = None;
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
            if self.last_path.is_some() && !self.asked_query.is_empty() && !matches!(view, View::Home | View::Wall(_)) {
                self.query.update(cx, |q, cx| q.set_value("", window, cx));
                self.asked_query.clear();
            }
            self.last_path = Some(path);
            self.shown = data::PAGE_TILES;
            self.error = None;
        }
        if matches!(self.perms, Load::Idle) {
            self.perms = Load::Loading;
            kit::load(&self.state, cx, |api| async move { api.community_permissions().await }, |this: &mut Self, r, cx| {
                this.perms = match r {
                    Ok(v) => Load::Done(v),
                    Err(_) => Load::Failed,
                };
                cx.notify();
            });
        }
        if !self.style_asked {
            self.style_asked = true;
            kit::load(&self.state, cx, |api| async move { api.me_json().await }, |this: &mut Self, r, cx| {
                if let Ok(me) = r {
                    this.style = Some(me.get("style").cloned().filter(Value::is_object).unwrap_or_else(|| json!({})));
                    cx.notify();
                }
            });
        }
        match view {
            View::Home | View::Wall(_) => {
                let key = (self.asked_query.clone(), false);
                if self.wall.key.as_ref() != Some(&key) {
                    self.wall.key = Some(key);
                    self.load_community(false, true, cx);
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
        let query = if favourites { String::new() } else { self.asked_query.clone() };
        let list = if favourites { &mut self.favourites } else { &mut self.wall };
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
                    match api.community_list(kind, &query, favourites, offset, data::PAGE).await {
                        Ok(page) => pages.push(page),
                        Err(_) if kind == "effects" || kind == "frames" => pages.push(json!({ "items": [], "creators": [] })),
                        Err(e) => return Err(e),
                    }
                }
                Ok(pages)
            },
            move |this: &mut Self, r, cx| {
                let list = if favourites { &mut this.favourites } else { &mut this.wall };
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
                            let items = page.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
                            full |= items.len() == data::PAGE;
                            for item in items {
                                let id = s(&item, "_id").to_owned();
                                if !list.items.iter().any(|i| s(i, "_id") == id) {
                                    list.items.push(item);
                                }
                            }
                            for c in page.get("creators").and_then(Value::as_array).into_iter().flatten() {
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
        let Ref::Community(id) = r.clone() else { return };
        self.design = Some((slug.clone(), Load::Loading));
        let frames = data::frames_open(self.state.read(cx));
        let item_id = id.clone();
        kit::load(&self.state, cx, move |api| async move { api.community_item(&item_id).await }, move |this: &mut Self, res, cx| {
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
                    description: item.get("description").and_then(Value::as_str).filter(|d| !d.is_empty()).map(str::to_owned),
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
        });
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
                        this.style = Some(user.get("style").cloned().filter(Value::is_object).unwrap_or(next));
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
        let app = self.state.read(cx).config.as_ref().map(|c| c.app.trim_end_matches('/').to_owned()).unwrap_or_default();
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
        let mood_looks = self.mood.as_ref().and_then(|m| data::VIBES.iter().find(|v| v.0 == m)).map(|v| v.1);
        let looks: Vec<Tile> = data::LOOKS
            .iter()
            .filter(|l| mood_looks.is_none_or(|ids| ids.contains(&l.0)))
            .filter(|l| has(&data::look_text(l.0).0))
            .map(|l| Tile::Look { id: l.0.to_owned() })
            .collect();
        let types: Vec<Tile> = data::NAME_FONTS.iter().filter(|f| has(&data::font_label(f.0))).map(|f| Tile::Type { font: f.0.to_owned() }).collect();
        let inks: Vec<Tile> = data::NAME_SOLIDS
            .iter()
            .map(|c| vec![*c])
            .chain(data::NAME_GRADIENTS.iter().map(|g| g.to_vec()))
            .map(|colours| Tile::Ink { colours })
            .collect();
        match filter {
            Filter::Looks => looks,
            Filter::Decorations => frames,
            Filter::Nameplates => plates,
            Filter::Effects => effects,
            Filter::Frames => cards,
            Filter::Colours => vec![Tile::Paint],
            Filter::Name => types.into_iter().chain(inks).collect(),
            Filter::Community => weave(HashMap::from([("frame", frames), ("plate", plates), ("effect", effects), ("card", cards)])),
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
                        ("card", cards),
                        ("type", types),
                        ("ink", inks.into_iter().take(4).collect()),
                        ("paint", vec![Tile::Paint]),
                        ("mood", data::VIBES.iter().map(|v| Tile::Mood { id: v.0.to_owned() }).collect()),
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
                    maker: if maker.is_empty() { t("A verified maker").into_owned() } else { maker },
                    big: false,
                }
            })
            .collect()
    }

    fn more(&mut self, cx: &mut Context<Self>) {
        self.shown += data::PAGE_TILES;
        let favourites = matches!(data::view_of(&self.path(cx)), View::Favourites);
        let list = if favourites { &self.favourites } else { &self.wall };
        // the next page once the page after this one would not be full
        if list.more && !list.loading && self.shown + data::PAGE_TILES > list.items.len() {
            self.load_community(favourites, false, cx);
        }
        cx.notify();
    }
}

// ------------------------------------------------------------- render

/// `Notice` of `designs/parts.tsx`: icon, title, words, one action.
fn notice(icon: &'static str, title: String, text: Option<String>, action: Option<AnyElement>) -> AnyElement {
    v_flex()
        .w_full()
        .items_center()
        .gap(px(12.))
        .py(px(48.))
        .px(px(24.))
        .rounded(px(crate::ui::kit::shape::card()))
        .bg(tok::box_bg())
        .border_1()
        .border_color(tok::card_border())
        .child(kit::icon(icon, 32., tok::accent()))
        .child(div().text_size(px(18.)).font_weight(FontWeight(650.)).text_color(tok::fg_primary()).text_center().child(title))
        .children(text.map(|t| div().max_w(px(480.)).text_size(px(14.)).line_height(px(21.)).text_color(tok::fg_secondary()).text_center().child(t)))
        .children(action)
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
        .child(div().absolute().inset_0().opacity(0.).group_hover(group, |s| s.opacity(1.)).child(crate::ui::menus::icons::icon(name, size, hover)))
        .into_any_element()
}

impl Page {
    /// `Stage` (Stage.tsx): one slim bar of its own, start to end the way
    /// back, the name, the chapters as text tabs with a short pink underline,
    /// the search. `cw` is the page's own width (the web's `@container`).
    /// Its place (in the flow, or held at the top once the page scrolls) is
    /// the caller's.
    fn render_stage(&self, view: &View, cw: f32, focused: bool, cx: &mut Context<Self>) -> gpui::Div {
        let me = cx.entity().downgrade();
        let rtl = crate::ui::is_rtl();
        let on_gallery = matches!(view, View::Home | View::Wall(_));
        let mut chapters: Vec<(&'static str, &'static str, String, String, bool)> = vec![
            ("home", "compass", t("Gallery").into_owned(), t("Find a look you like").into_owned(), on_gallery),
            ("favourites", "heart", t("Favourites").into_owned(), t("Designs you saved").into_owned(), matches!(view, View::Favourites)),
        ];
        // Creator Studio: for creators only (`useCreatorAccess`)
        let creator = matches!(&self.perms, Load::Done(p) if p.get("creator").and_then(Value::as_str).is_some());
        if creator {
            let read_only = matches!(&self.perms, Load::Done(p) if p.get("creator").and_then(Value::as_str) != Some("Active"));
            chapters.push((
                "studio",
                "upload-simple",
                t("Creator Studio").into_owned(),
                if read_only { t("The designs you made") } else { t("Upload your designs") }.into_owned(),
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
                .tooltip(crate::ui::kit::tooltip::tooltip(t("Leave designs").into_owned()))
                .on_click(move |_, _, cx| st.update(cx, |s, cx| s.navigate(Route::Home, cx)))
                .child(hover_icon("designs-leave", if rtl { "arrow-right" } else { "arrow-left" }, 18., tok::fg_secondary(), tok::fg_primary()))
                .when(!narrow, |d| d.child(t("Home").into_owned()))
        };
        let brand = hrow()
            .flex_none()
            .when(phone, |d| d.flex_1())
            .gap(px(8.))
            .items_center()
            // (lane icons) Stage.tsx Brand: `<FeatherIcon size={20} tone="plain" />` in fg-primary
            .child(crate::ui::kit::icon::feather_icon(20., crate::ui::kit::icon::FeatherTone::Plain, tok::fg_primary(), tok::fg_muted()))
            .child(div().text_size(px(16.)).font_weight(FontWeight::BOLD).whitespace_nowrap().text_color(tok::fg_primary()).child(t("Designs").into_owned()));
        let mut tabs = hrow().min_w_0().overflow_hidden().items_center();
        tabs = if phone {
            // `_phone`: a line of its own, chips with their names
            tabs.w_full().gap(px(8.)).pt(px(6.)).pb(px(10.))
        } else {
            tabs.flex_1().gap(px(4.)).h(px(if narrow { 44. } else { 64. }))
        };
        for (id, icon, label, hint, on) in chapters {
            let me = me.clone();
            let group = SharedString::from(format!("designs-chapter-{id}"));
            let inset = if narrow { 8. } else if labels { 12. } else { 10. };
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
                    .text_color(if on { tok::fg_primary() } else { tok::fg_secondary() })
                    .bg(if on { tok::nav_selected() } else { tok::fg_5() })
                    .child(crate::ui::menus::icons::icon(icon, 20., if on { tok::fg_primary() } else { tok::fg_secondary() }))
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
                    .text_color(if on { tok::fg_primary() } else { tok::fg_muted() })
                    .hover(|d| d.text_color(tok::fg_primary()))
                    .child(if on {
                        crate::ui::menus::icons::icon(icon, 20., tok::fg_primary()).into_any_element()
                    } else {
                        hover_icon(&group, icon, 20., tok::fg_muted(), tok::fg_primary())
                    })
                    .when(labels, |d| d.child(label))
                    // the open one: a short highlight underline
                    .when(on, |d| {
                        d.child(div().absolute().bottom_0().left(px(inset)).right(px(inset)).h(px(3.)).rounded_t(px(3.)).bg(tok::accent()))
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
            .when(!narrow, |d| d.flex_shrink_1().flex_basis(px(320.)).min_w(px(160.)))
            .when(narrow, |d| d.w_full().min_w(px(120.)).mb(px(8.)))
            .px(px(12.))
            .gap(px(8.))
            .items_center()
            .rounded(px(10.))
            .border_1()
            .border_color(if focused { tok::focus() } else { tok::fg_primary().opacity(0.12) })
            .bg(tok::bg_page().opacity(0.45))
            .when(!focused, |d| d.hover(|d| d.border_color(tok::fg_primary().opacity(0.20)).bg(tok::bg_page().opacity(0.60))))
            .child(crate::ui::menus::icons::icon("magnifying-glass", 16., tok::fg_muted()))
            .child(div().flex_1().min_w_0().text_size(px(if narrow { 16. } else { 14. })).child(Input::new(&self.query).appearance(false)))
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
                        .tooltip(crate::ui::kit::tooltip::tooltip(t("Clear search").into_owned()))
                        .on_click(move |_, window, cx| {
                            let _ = clear_me.update(cx, |v, cx| {
                                v.query.update(cx, |q, cx| q.set_value("", window, cx));
                                v.asked_query.clear();
                                v.shown = data::PAGE_TILES;
                                cx.notify();
                            });
                        })
                        .child(hover_icon("designs-find-clear", "x", 16., tok::fg_secondary(), tok::fg_primary())),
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
            return hrow().w_full().min_h(px(64.)).items_center().gap(px(16.)).child(leave).child(brand).child(tabs).child(find);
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
            .tooltip(crate::ui::kit::tooltip::tooltip(t("Search designs").into_owned()))
            .on_click(|_, _, cx| {
                DESIGNS_SEARCH_OPEN.with(|o| o.set(!o.get()));
                cx.refresh_windows();
            })
            // (lane icons) Stage.tsx SearchToggle: x while open
            .child(crate::ui::menus::icons::icon(if search_open { "x" } else { "magnifying-glass" }, 20., tok::fg_primary()));
        let row = hrow().w_full().min_h(px(44.)).gap(px(4.)).items_center().child(leave).child(brand);
        let (top, under) = if phone { (row.child(toggle), Some(tabs)) } else { (row.child(tabs).child(toggle), None) };
        v_flex().w_full().child(top).children(under).when(search_open, |d| d.child(find))
    }

    /// `Stage` `Body` with `quiet`: the title of a chapter without a sky.
    fn render_hero(&self, view: &View) -> Option<gpui::Div> {
        matches!(view, View::Favourites).then(|| {
            v_flex()
                .w_full()
                .gap(px(8.))
                .child(kit::start(div()).text_size(px(28.)).line_height(px(36.)).font_weight(FontWeight::BOLD).text_color(tok::fg_primary()).child(t("Your saved designs").into_owned()))
                .child(
                    kit::start(div())
                        .max_w(px(640.))
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .text_color(tok::fg_secondary())
                        .child(crate::ui::dir_text::says(t("Tap the heart on any design to keep it here. Only you see this list."))),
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
                .text_color(if on { tok::fg_primary() } else { tok::fg_muted() })
                .hover(|d| d.text_color(tok::fg_primary()))
                .when(on, |d| d.child(div().absolute().left_0().right_0().bottom(px(4.)).h(px(3.)).rounded_full().bg(tok::accent())))
        };
        let mut kinds = hrow()
            .w_full()
            .flex_wrap()
            .items_center()
            .gap_x(px(if phone { 16. } else { 24. }))
            .when(measure, |d| d.mt(px(8.)))
            .py(px(4.))
            .bg(tok::bg_page());
        for (f, label) in Filter::tabs() {
            let on = f == filter && self.mood.is_none();
            let me = me.clone();
            kinds = kinds.child(word(SharedString::from(format!("designs-kind-{}{}", f.path(), u8::from(measure))), on).child(label.into_owned()).on_click(move |_, _, cx| {
                let _ = me.update(cx, |v, cx| {
                    v.mood = None;
                    v.shown = data::PAGE_TILES;
                    v.go(f.path(), cx);
                });
            }));
        }
        if let Some(mood) = self.mood.clone() {
            let me = me.clone();
            let (name, _) = data::vibe_text(&mood);
            kinds = kinds.child(
                word(SharedString::from(format!("designs-mood{}", u8::from(measure))), true)
                    .tooltip(crate::ui::kit::tooltip::tooltip(crate::ui::tf("Remove filter {0}", &[crate::ui::arg(name.clone())])))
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
                    move |b, window, _| {
                        let Some(v) = VIEW.with(std::cell::Cell::get) else { return };
                        let at = gpui::Bounds::new(
                            gpui::point(b.origin.x - v.origin.x, b.origin.y - v.origin.y - scroll.offset().y),
                            b.size,
                        );
                        if KINDS.with(std::cell::Cell::get) != Some(at) {
                            KINDS.with(|k| k.set(Some(at)));
                            window.refresh();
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

    /// `DesignsHome`: the sky, the kinds, the wall.
    fn render_home(&mut self, filter: Filter, cx: &mut Context<Self>) -> AnyElement {
        let me = cx.entity().downgrade();
        let p = crate::ui::colors(cx);
        let quiet = self.asked_query.trim().is_empty();
        let geo = self.geo;
        let rtl = crate::ui::is_rtl();
        // (lane pagesx) `FlockStage`: one lit bird per maker; the whole page
        // wide and up under the bar (`marginBlockStart: -104px`, -68 in a box
        // under 600)
        let sky = quiet.then(|| {
            let lit = self.wall.creators.len() + 1;
            let back = geo.pages_start();
            div()
                .flex_none()
                .w(px(geo.cw))
                .mt(px(if geo.cw < 600. { -68. } else { -104. }))
                .when(!rtl, |d| d.ml(px(-back)))
                .when(rtl, |d| d.mr(px(-back)))
                .child(flock_stage::flock_stage(
                    lit,
                    t("Pick a bird. Wear its colours.").into_owned(),
                    t("Every bird in this flock is a design for your Zrzur profile. Tap one and it lands on you.").into_owned(),
                    geo.cw,
                    cx,
                ))
        });
        let kinds = self.render_kinds(filter, true, cx);
        let tiles = self.tiles(filter);
        let first_page = !self.wall.loading || !self.wall.items.is_empty();
        let wall: AnyElement = if first_page && !tiles.is_empty() {
            self.render_wall(tiles, false, cx)
        } else if self.wall.loading {
            holders()
        } else if self.wall.failed {
            load_error(me.clone())
        } else if filter.creators_only() && self.asked_query.is_empty() {
            let me = me.clone();
            notice(
                "sparkle",
                t("The first design here could be yours").into_owned(),
                Some(t("Designs made by the community appear here as soon as a creator publishes one.").into_owned()),
                Some(
                    parts::button(&p, "designs-browse", t("Browse designs").into_owned(), Variant::Tonal)
                        .on_click(move |_, _, cx| {
                            let _ = me.update(cx, |v, cx| v.go("", cx));
                        })
                        .into_any_element(),
                ),
            )
        } else {
            let me = me.clone();
            notice(
                "magnifying-glass",
                t("Nothing in the flock matches").into_owned(),
                Some(t("Try another word, or a creator's name.").into_owned()),
                Some(
                    parts::button(&p, "designs-clear", t("Clear search").into_owned(), Variant::Tonal)
                        .on_click(move |_, window, cx| {
                            let _ = me.update(cx, |v, cx| {
                                v.query.update(cx, |q, cx| q.set_value("", window, cx));
                                v.asked_query.clear();
                                v.mood = None;
                                v.go("", cx);
                            });
                        })
                        .into_any_element(),
                ),
            )
        };
        // `Pages` gap 24; `Layout`'s column: the kinds, the wall, 8 apart
        v_flex().w_full().gap(px(24.)).children(sky).child(v_flex().w_full().min_w_0().gap(px(8.)).child(kinds).child(wall)).into_any_element()
    }

    /// `Favourites`
    fn render_favourites(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let me = cx.entity().downgrade();
        let p = crate::ui::colors(cx);
        let mut tiles = self.community_tiles(&self.favourites);
        for tile in tiles.iter_mut() {
            if let Tile::Community { item, big, .. } = tile {
                *big = data::steady(s(item, "_id"), 5) == 0;
            }
        }
        if self.favourites.loading && tiles.is_empty() {
            holders()
        } else if self.favourites.failed {
            load_error(me)
        } else if tiles.is_empty() {
            notice(
                "heart",
                t("No favourites yet").into_owned(),
                Some(t("Tap the heart on a design to save it here.").into_owned()),
                Some(
                    parts::button(&p, "designs-browse", t("Browse designs").into_owned(), Variant::Filled)
                        .on_click(move |_, _, cx| {
                            let _ = me.update(cx, |v, cx| v.go("", cx));
                        })
                        .into_any_element(),
                ),
            )
        } else {
            self.render_wall(tiles, true, cx)
        }
    }

    /// `Wall` with `ShowMore` under it.
    fn render_wall(&mut self, tiles: Vec<Tile>, favourites: bool, cx: &mut Context<Self>) -> AnyElement {
        let total = tiles.len();
        let shown = self.shown.min(total);
        let mut grid = div().w_full().flex().flex_wrap().gap(px(16.));
        for (i, tile) in tiles.into_iter().take(shown).enumerate() {
            grid = grid.child(self.tile(i, tile, cx));
        }
        let list = if favourites { &self.favourites } else { &self.wall };
        let state = if total == 0 {
            "none"
        } else if shown < total {
            "more"
        } else if list.loading {
            "loading"
        } else if list.more {
            "more"
        } else if total > data::PAGE_TILES {
            "end"
        } else {
            "none"
        };
        v_flex().w_full().gap(px(20.)).child(grid).children(self.render_more(state, cx)).into_any_element()
    }

    /// `ShowMore`
    fn render_more(&self, state: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = crate::ui::colors(cx);
        let me = cx.entity().downgrade();
        match state {
            "more" | "loading" => Some(
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(
                        parts::button(&p, "designs-more", if state == "loading" { t("Loading…") } else { t("Show more") }.into_owned(), Variant::Tonal)
                            .when(state == "loading", |d| d.opacity(0.6))
                            .on_click(move |_, _, cx| {
                                let _ = me.update(cx, |v, cx| v.more(cx));
                            }),
                    )
                    .into_any_element(),
            ),
            "end" => Some(div().w_full().text_center().text_size(px(13.)).text_color(tok::fg_muted()).child(t("That's everything for now.").into_owned()).into_any_element()),
            _ => None,
        }
    }

    /// You, as the previews draw you: avatar and name.
    fn wearer(&self, cx: &App) -> (Option<String>, String) {
        let s = self.state.read(cx);
        let me = s.store.me.clone().unwrap_or_default();
        (crate::ui::avatar::user_avatar(s, &me, None), s.store.display_name(&me, None))
    }

    fn file_url(&self, item: &Value, cx: &App) -> Option<String> {
        let file = item.get("file")?;
        kit::file_url_of(self.state.read(cx), file, if s(item, "kind") == "Effect" { "effects" } else { "decorations" })
    }

    /// `DesignTile`, `PaintBand`, `MoodTile`: one thing on the wall.
    fn tile(&self, index: usize, tile: Tile, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let me = cx.entity().downgrade();
        let style = self.style();
        let (avatar_url, my_name) = self.wearer(cx);
        let id = SharedString::from(format!("designs-tile-{index}"));
        let caption = |name: String, maker: Option<String>| {
            v_flex()
                .gap(px(2.))
                .px(px(4.))
                .child(kit::auto_dir(&name).text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(tok::fg_primary()).overflow_hidden().text_ellipsis().whitespace_nowrap())
                .children(maker.map(|m| {
                    let by = crate::ui::tf("by <0>{0}</0>", &[crate::ui::arg(m)]);
                    kit::auto_dir(&kit::plain(&by)).text_size(px(12.)).text_color(tok::fg_muted()).overflow_hidden().text_ellipsis().whitespace_nowrap()
                }))
        };
        let worn_mark = || {
            hrow()
                .absolute()
                .top(px(10.))
                // `insetInlineStart` (lane rtlfix)
                .when(!crate::ui::is_rtl(), |d| d.left(px(10.)))
                .when(crate::ui::is_rtl(), |d| d.right(px(10.)))
                .gap(px(4.))
                .px(px(8.))
                .h(px(24.))
                .items_center()
                .rounded(px(999.))
                .bg(tok::accent())
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(gpui::white())
                .child(kit::icon("check", 12., gpui::white()))
                .child(t("You wear this").into_owned())
        };
        let art = |w: f32, h: f32| div().relative().w(px(w)).h(px(h)).rounded(px(14.)).overflow_hidden().bg(art_ground()).border_1().border_color(tok::card_border());
        match tile {
            Tile::Community { item, maker, big } => {
                let kind = s(&item, "kind").to_owned();
                let url = self.file_url(&item, cx);
                let on = data::is_on(&style, &data::wear_of(&item));
                let (w, h) = match kind.as_str() {
                    "Nameplate" => (if big { 664. } else { 324. }, 96.),
                    "Effect" => (200., 356.),
                    "Frame" => (240., 306.),
                    _ => (if big { 324. } else { 200. }, if big { 324. } else { 200. }),
                };
                let picture: AnyElement = match kind.as_str() {
                    // the plate behind your row: avatar and name on it
                    "Nameplate" => div()
                        .size_full()
                        .relative()
                        .children(url.map(|u| img(u).absolute().inset_0().size_full().object_fit(ObjectFit::Cover)))
                        .child(
                            hrow()
                                .absolute()
                                .inset_0()
                                .px(px(16.))
                                .gap(px(10.))
                                .items_center()
                                .child(crate::ui::avatar::avatar(avatar_url.clone(), 36., &p, None))
                                .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(gpui::white()).child(my_name.clone())),
                        )
                        .into_any_element(),
                    "Frame" => div()
                        .size_full()
                        .relative()
                        .child(div().absolute().top(px(306. * 140. / 1020.)).bottom(px(306. * 80. / 1020.)).left(px(240. * 60. / 800.)).right(px(240. * 60. / 800.)).rounded(px(8.)).bg(tok::box_bg()))
                        .children(url.map(|u| img(u).absolute().inset_0().size_full().object_fit(ObjectFit::Contain)))
                        .into_any_element(),
                    "Effect" => div().size_full().children(url.map(|u| img(u).size_full().object_fit(ObjectFit::Cover))).into_any_element(),
                    // a decoration round your avatar
                    _ => {
                        let size = h * 0.5;
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                div()
                                    .relative()
                                    .size(px(size * 1.2))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(crate::ui::avatar::avatar(avatar_url.clone(), size, &p, None))
                                    .children(url.map(|u| img(u).absolute().inset_0().size_full().object_fit(ObjectFit::Contain))),
                            )
                            .into_any_element()
                    }
                };
                let open = {
                    let me = me.clone();
                    let state = self.state.clone();
                    let item = item.clone();
                    let can_erase = self.may_erase();
                    move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| open_design_dialog(window, cx, &state, me.clone(), item.clone(), can_erase)
                };
                let slug = s(&item, "_id").to_owned();
                let caption_me = me.clone();
                v_flex()
                    .w(px(w))
                    .gap(px(8.))
                    .child(art(w, h).id(id).cursor_pointer().hover(|d| d.border_color(tok::border_strong())).on_click(open).child(picture).when(on, |d| d.child(worn_mark())))
                    .child(
                        div()
                            .id(SharedString::from(format!("designs-caption-{index}")))
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                let _ = caption_me.update(cx, |v, cx| v.go(&slug, cx));
                            })
                            .child(caption(s(&item, "name").to_owned(), Some(maker))),
                    )
                    .into_any_element()
            }
            Tile::Look { id: look } => {
                let Some(l) = data::look(&look) else { return div().into_any_element() };
                let wear = data::look_style(&look).unwrap_or_default();
                let on = data::is_on(&style, &wear);
                let (name, _) = data::look_text(&look);
                let slug = format!("look-{look}");
                let st_me = me.clone();
                let cap_me = me.clone();
                v_flex()
                    .w(px(200.))
                    .gap(px(8.))
                    .child(
                        art(200., 250.)
                            .id(id)
                            .cursor_pointer()
                            .on_click(move |ev, _, cx| {
                                try_on::tapped_at(ev.position());
                                let _ = st_me.update(cx, |v, cx| v.toggle(wear.clone(), cx));
                            })
                            .child(style_card(l.1, l.3.first().copied().unwrap_or(0xffffff), font_weight(l.2), avatar_url.clone(), my_name.clone(), &p))
                            .when(on, |d| d.child(worn_mark())),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("designs-caption-{index}")))
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                let _ = cap_me.update(cx, |v, cx| v.go(&slug, cx));
                            })
                            .child(caption(name, Some(t("The Zrzur team").into_owned()))),
                    )
                    .into_any_element()
            }
            Tile::Type { font } => {
                let wear = json!({ "name_font": font });
                let on = data::is_on(&style, &wear);
                let label = data::font_label(&font);
                let w = font_weight(&font);
                v_flex()
                    .w(px(200.))
                    .gap(px(8.))
                    .child(
                        art(200., 120.)
                            .id(id)
                            .cursor_pointer()
                            .on_click(move |ev, _, cx| {
                                try_on::tapped_at(ev.position());
                                let _ = me.update(cx, |v, cx| v.toggle(wear.clone(), cx));
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(div().text_size(px(22.)).font_weight(w).text_color(gpui::white()).child(my_name.clone()))
                            .when(on, |d| d.child(worn_mark())),
                    )
                    .child(caption(label, None))
                    .into_any_element()
            }
            Tile::Ink { colours } => {
                let wear = json!({ "name_colour": colours.iter().map(|c| data::hex(*c)).collect::<Vec<_>>() });
                let on = data::is_on(&style, &wear);
                let name = if colours.len() == 1 { t("Colour") } else { t("Gradient") }.into_owned();
                let first = colours[0];
                let last = *colours.last().unwrap_or(&first);
                v_flex()
                    .w(px(200.))
                    .gap(px(8.))
                    .child(
                        art(200., 120.)
                            .id(id)
                            .cursor_pointer()
                            .on_click(move |ev, _, cx| {
                                try_on::tapped_at(ev.position());
                                let _ = me.update(cx, |v, cx| v.toggle(wear.clone(), cx));
                            })
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(8.))
                            .child(div().text_size(px(22.)).font_weight(FontWeight::BOLD).text_color(rgb(first)).child(my_name.clone()))
                            .child(div().w(px(120.)).h(px(6.)).rounded(px(3.)).bg(gradient(first, last, 90.)))
                            .when(on, |d| d.child(worn_mark())),
                    )
                    .child(caption(name, None))
                    .into_any_element()
            }
            Tile::Paint => {
                // `PaintBand`: every profile colour preset
                let mut band = div().w_full().flex().flex_wrap().gap(px(8.));
                for (pid, colours) in data::THEME_PRESETS {
                    let wear = json!({ "theme": [data::hex(colours[0]), data::hex(colours[1])] });
                    let on = data::is_on(&style, &wear);
                    let me = me.clone();
                    band = band.child(
                        div()
                            .id(SharedString::from(format!("designs-paint-{pid}")))
                            .w(px(120.))
                            .h(px(120.))
                            .rounded(px(14.))
                            .cursor_pointer()
                            .bg(gradient(colours[0], colours[1], 180.))
                            .when(on, |d| d.border_2().border_color(gpui::white()))
                            .flex()
                            .items_end()
                            .p(px(10.))
                            .on_click(move |ev, _, cx| {
                                try_on::tapped_at(ev.position());
                                let _ = me.update(cx, |v, cx| v.toggle(wear.clone(), cx));
                            })
                            .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(gpui::white()).child(data::theme_label(pid))),
                    );
                }
                band.into_any_element()
            }
            Tile::Mood { id: mood } => {
                let (name, line) = data::vibe_text(&mood);
                let looks: Vec<_> = data::VIBES.iter().find(|v| v.0 == mood).map(|v| v.1.iter().take(3).filter_map(|l| data::look(l)).collect()).unwrap_or_default();
                let mut deck = hrow().justify_center();
                for (i, l) in looks.into_iter().enumerate() {
                    deck = deck.child(div().when(i > 0, |d| d.ml(px(-24.))).w(px(72.)).h(px(90.)).rounded(px(10.)).border_2().border_color(tok::box_bg()).bg(gradient(l.1[0], l.1[1], 180.)));
                }
                let m = mood.clone();
                v_flex()
                    .id(id)
                    .w(px(200.))
                    .h(px(250.))
                    .p(px(16.))
                    .gap(px(8.))
                    .rounded(px(14.))
                    .bg(tok::box_bg())
                    .border_1()
                    .border_color(tok::card_border())
                    .cursor_pointer()
                    .hover(|d| d.border_color(tok::border_strong()))
                    .on_click(move |_, _, cx| {
                        let _ = me.update(cx, |v, cx| {
                            v.mood = Some(m.clone());
                            v.go("", cx);
                            cx.notify();
                        });
                    })
                    .child(div().flex_1().flex().items_center().justify_center().child(deck))
                    .child(div().text_size(px(16.)).font_weight(FontWeight::BOLD).text_color(tok::fg_primary()).child(name))
                    .child(div().text_size(px(13.)).text_color(tok::fg_secondary()).child(line))
                    .into_any_element()
            }
        }
    }

    /// `DesignPage`
    fn render_design(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let me = cx.entity().downgrade();
        let found = match &self.design {
            None | Some((_, Load::Idle)) | Some((_, Load::Loading)) => return holders(),
            Some((_, Load::Failed)) | Some((_, Load::Done(None))) => {
                let me = me.clone();
                return notice(
                    "sparkle",
                    t("This design isn't available.").into_owned(),
                    Some(t("It may have been taken down, or the link is mistyped.").into_owned()),
                    Some(
                        parts::button(&p, "designs-browse", t("Browse Designs").into_owned(), Variant::Tonal)
                            .on_click(move |_, _, cx| {
                                let _ = me.update(cx, |v, cx| v.go("", cx));
                            })
                            .into_any_element(),
                    ),
                );
            }
            Some((_, Load::Done(Some(r)))) => r.clone(),
        };
        let slug = data::slug_of(&found.r);
        let style = self.style();
        let worn = data::is_on(&style, &found.style);
        let item = found.community.as_ref().and_then(|d| d.get("item")).cloned();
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
            .child(crumb("crumb-designs", t("Designs").into_owned(), String::new(), me.clone()))
            .child(kit::icon("caret-right", 14., tok::fg_muted()))
            .child(crumb("crumb-kind", found.kind.clone(), found.filter.path().to_owned(), me.clone()))
            .child(kit::icon("caret-right", 14., tok::fg_muted()))
            .child(kit::auto_dir(&found.name));

        // the preview: the design on your own profile
        let preview: AnyElement = match (&found.r, &item) {
            (Ref::Community(_), Some(i)) => {
                let url = self.file_url(i, cx);
                match s(i, "kind") {
                    "Decoration" => div()
                        .relative()
                        .size(px(240.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(crate::ui::avatar::avatar(avatar_url.clone(), 200., &p, None))
                        .children(url.map(|u| img(u).absolute().inset_0().size_full().object_fit(ObjectFit::Contain)))
                        .into_any_element(),
                    "Nameplate" => div()
                        .relative()
                        .w(px(420.))
                        .h(px(72.))
                        .rounded(px(8.))
                        .overflow_hidden()
                        .children(url.map(|u| img(u).absolute().inset_0().size_full().object_fit(ObjectFit::Cover)))
                        .child(
                            hrow()
                                .absolute()
                                .inset_0()
                                .px(px(12.))
                                .gap(px(10.))
                                .items_center()
                                .child(crate::ui::avatar::avatar(avatar_url.clone(), 40., &p, None))
                                .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).text_color(gpui::white()).child(my_name.clone())),
                        )
                        .into_any_element(),
                    "Frame" => div().w(px(320.)).h(px(408.)).children(url.map(|u| img(u).size_full().object_fit(ObjectFit::Contain))).into_any_element(),
                    _ => div().w(px(240.)).h(px(426.)).rounded(px(12.)).overflow_hidden().children(url.map(|u| img(u).size_full().object_fit(ObjectFit::Cover))).into_any_element(),
                }
            }
            (Ref::Look(id), _) => match data::look(id) {
                Some(l) => div()
                    .w(px(280.))
                    .h(px(350.))
                    .rounded(px(14.))
                    .overflow_hidden()
                    .child(style_card(l.1, l.3.first().copied().unwrap_or(0xffffff), font_weight(l.2), avatar_url.clone(), my_name.clone(), &p))
                    .into_any_element(),
                None => div().into_any_element(),
            },
            (Ref::Colours(id), _) => {
                let c = data::THEME_PRESETS.iter().find(|x| x.0 == id).map(|x| x.1).unwrap_or([0, 0]);
                div().w(px(280.)).h(px(350.)).rounded(px(14.)).overflow_hidden().child(style_card(c, 0xffffff, FontWeight::BOLD, avatar_url.clone(), my_name.clone(), &p)).into_any_element()
            }
            _ => div().into_any_element(),
        };
        let stage = v_flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(12.))
            .p(px(32.))
            .rounded(px(20.))
            .bg(art_ground())
            .border_1()
            .border_color(tok::card_border())
            .child(preview)
            .child(div().text_size(px(12.)).text_color(tok::fg_muted()).child(t("Shown on your own profile.").into_owned()));

        // the side: what it is, Free, using it, who made it, the link
        let heading = v_flex()
            .gap(px(6.))
            .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(tok::accent()).child(found.kind.clone()))
            .child(kit::auto_dir(&found.name).text_size(px(28.)).line_height(px(34.)).font_weight(FontWeight(750.)).text_color(tok::header_primary()))
            .children(found.description.clone().filter(|d| !d.is_empty()).map(|d| kit::auto_dir(&d).text_size(px(15.)).line_height(px(22.)).text_color(tok::fg_secondary())));
        let price = div().text_size(px(20.)).font_weight(FontWeight::BOLD).text_color(tok::success()).child(t("Free").into_owned());
        let unpublished_note = unpublished.then(|| {
            hrow()
                .gap(px(10.))
                .items_start()
                .p(px(14.))
                .rounded(px(10.))
                .bg(tok::box_bg())
                .border_1()
                .border_color(tok::card_border())
                .child(kit::icon("eye-slash", 18., tok::fg_secondary()))
                .child(
                    v_flex()
                        .gap(px(4.))
                        .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(tok::fg_primary()).child(t("Not published yet").into_owned()))
                        .child(div().text_size(px(14.)).text_color(tok::fg_secondary()).child(crate::ui::dir_text::says(t("Only you can see this page. Publish it in the Creator Studio, and anyone can use it.")))),
                )
        });
        let actions = (!unpublished).then(|| {
            let use_btn: AnyElement = if worn {
                hrow()
                    .gap(px(8.))
                    .items_center()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tok::success())
                    .child(kit::icon("check", 18., tok::success()))
                    .child(t("On your profile now").into_owned())
                    .into_any_element()
            } else {
                let me = me.clone();
                let r = found.clone();
                parts::button(&p, "design-use", t("Use this design").into_owned(), Variant::Filled)
                    .when(self.busy, |d| d.opacity(0.6))
                    .on_click(move |_, _, cx| {
                        let r = r.clone();
                        let _ = me.update(cx, |v, cx| match (&r.r, &r.community) {
                            (Ref::Community(id), Some(d)) => {
                                let field = data::field_of(d.get("item").map(|i| s(i, "kind")).unwrap_or(""));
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
            v_flex().gap(px(8.)).child(use_btn).children(self.error.clone().map(|e| div().text_size(px(13.)).text_color(tok::danger()).child(e)))
        });
        let made_by = match found.community.as_ref().and_then(|d| d.get("creator")).filter(|c| c.is_object()) {
            Some(c) => Some(data::creator_name(Some(c))),
            None if found.community.is_none() => Some(t("The Zrzur team").into_owned()),
            None => None,
        };
        let details = made_by.map(|name| {
            v_flex()
                .gap(px(4.))
                .child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(tok::fg_muted()).child(t("Made by").into_owned()))
                .child(kit::auto_dir(&name).text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(tok::fg_primary()))
        });
        let copy = (!unpublished).then(|| {
            let me = me.clone();
            let url = self.page_url(&slug, cx);
            parts::icon_button(&p, "design-copy", if self.copied { L::Check } else { L::Link }, if self.copied { t("Copied") } else { t("Copy link") }.into_owned(), Variant::Text).on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                let _ = me.update(cx, |v, cx| {
                    v.copied = true;
                    cx.notify();
                    cx.spawn(async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                        cx.background_executor().timer(Duration::from_secs(2)).await;
                        let _ = this.update(cx, |v, cx| {
                            v.copied = false;
                            cx.notify();
                        });
                    })
                    .detach();
                });
            })
        });
        let report = (item.is_some() && !mine && !unpublished).then(|| {
            let st = self.state.clone();
            let id = item.as_ref().map(|i| s(i, "_id").to_owned()).unwrap_or_default();
            let label = found.name.clone();
            parts::icon_button(&p, "design-report", L::TriangleAlert, t("Report").into_owned(), Variant::Text).on_click(move |_, window, cx| {
                crate::ui::menus::hooks::open(
                    crate::ui::menus::hooks::Dialog::ReportContent { kind: "CommunityItem", id: id.clone(), message: None, label: Some(label.clone()) },
                    window,
                    cx,
                    &st,
                )
            })
        });
        let erase = (self.may_erase() && item.is_some()).then(|| {
            let st = self.state.clone();
            let it = item.clone().unwrap_or_default();
            let version = found.community.as_ref().and_then(|d| d.get("version")).and_then(Value::as_i64);
            let me = me.clone();
            parts::icon_button(&p, "staff-erase", L::Trash, t("Delete for everyone").into_owned(), Variant::Danger).on_click(move |_, window, cx| {
                let me = me.clone();
                open_erase(window, cx, &st, s(&it, "_id").to_owned(), s(&it, "name").to_owned(), version, move |cx| {
                    let _ = me.update(cx, |v, cx| {
                        v.reload(cx);
                        v.go("", cx);
                    });
                });
            })
        });
        let aside = v_flex()
            .w(px(360.))
            .flex_none()
            .gap(px(20.))
            .child(heading)
            .child(price)
            .children(unpublished_note)
            .children(actions)
            .children(details)
            .child(hrow().gap(px(8.)).flex_wrap().children(copy).children(report).children(erase));

        // more like this: the looks and colours that ship with Zrzur
        let similar: Vec<(String, String, [u32; 2])> = match &found.r {
            Ref::Look(id) => data::LOOKS.iter().filter(|l| l.0 != id).take(5).map(|l| (format!("look-{}", l.0), data::look_text(l.0).0, l.1)).collect(),
            Ref::Colours(id) => data::THEME_PRESETS.iter().filter(|p| p.0 != id).take(5).map(|p| (format!("colours-{}", p.0), data::theme_label(p.0), p.1)).collect(),
            _ => vec![],
        };
        let more = (!similar.is_empty()).then(|| {
            let mut row = hrow().gap(px(12.)).flex_wrap();
            for (slug, name, c) in similar {
                let me = me.clone();
                row = row.child(
                    v_flex()
                        .id(SharedString::from(format!("similar-{slug}")))
                        .w(px(140.))
                        .gap(px(6.))
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            let _ = me.update(cx, |v, cx| v.go(&slug, cx));
                        })
                        .child(div().w(px(140.)).h(px(100.)).rounded(px(12.)).bg(gradient(c[0], c[1], 180.)))
                        .child(kit::auto_dir(&name).text_size(px(13.)).text_color(tok::fg_secondary())),
                );
            }
            v_flex().gap(px(12.)).child(kit::start(div()).text_size(px(20.)).font_weight(FontWeight(650.)).text_color(tok::fg_primary()).child(t("More like this").into_owned())).child(row)
        });
        v_flex()
            .w_full()
            .max_w(px(1200.))
            .mx_auto()
            .gap(px(24.))
            .child(crumbs)
            .child(hrow().w_full().gap(px(32.)).items_start().child(stage).child(aside))
            .children(more)
            .into_any_element()
    }
}

fn font_weight(font: &str) -> FontWeight {
    data::NAME_FONTS.iter().find(|f| f.0 == font).map(|f| FontWeight(f.1 as f32)).unwrap_or(FontWeight::SEMIBOLD)
}

/// `StyleCard`: a small profile card in a style's colours.
fn style_card(theme: [u32; 2], name_colour: u32, weight: FontWeight, avatar: Option<String>, name: String, p: &crate::theme::Palette) -> AnyElement {
    v_flex()
        .size_full()
        .child(div().h(relative(0.4)).w_full().bg(gradient(theme[0], theme[1], 180.)))
        .child(
            v_flex()
                .flex_1()
                .px(px(14.))
                .gap(px(6.))
                .bg(linear_gradient(180., linear_color_stop(rgb(theme[1]).opacity(0.35), 0.), linear_color_stop(art_ground(), 1.)))
                // `insetInlineStart`: the avatar on the start side (lane rtlfix)
                .child(div().mt(px(-28.)).flex().when(crate::ui::is_rtl(), |d| d.justify_end()).child(crate::ui::avatar::avatar(avatar, 56., p, None)))
                .child(div().text_size(px(18.)).font_weight(weight).text_color(rgb(name_colour)).child(name)),
        )
        .into_any_element()
}

/// `WallHolders`
fn holders() -> AnyElement {
    let mut grid = div().w_full().flex().flex_wrap().gap(px(16.));
    for (w, h) in [(324., 324.), (200., 200.), (200., 200.), (324., 96.), (200., 200.), (200., 200.), (324., 96.), (200., 200.)] {
        grid = grid.child(div().w(px(w)).h(px(h)).rounded(px(14.)).bg(tok::box_bg()));
    }
    grid.into_any_element()
}

/// `LoadError`
fn load_error(me: WeakEntity<Page>) -> AnyElement {
    notice(
        "warning-circle",
        t("Designs couldn't be loaded").into_owned(),
        Some(t("Check your connection and try again in a moment.").into_owned()),
        Some(
            div()
                .id("designs-retry")
                .px(px(16.))
                .h(px(40.))
                .flex()
                .items_center()
                .rounded(px(8.))
                .bg(tok::bg_raised())
                .cursor_pointer()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .on_click(move |_, _, cx| {
                    let _ = me.update(cx, |v, cx| v.reload(cx));
                })
                .child(t("Try again").into_owned())
                .into_any_element(),
        ),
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
            pad: if phone { 16. } else { (vw * 0.03).clamp(16., 40.) },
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
        let me = cx.entity().downgrade();
        // `lookShown`: you in what you try on, beside the gallery only
        let look_shown = matches!(view, View::Home | View::Wall(_));
        let vw = f32::from(window.viewport_size().width);
        let (cw, vh) = VIEW
            .with(std::cell::Cell::get)
            .map(|b| (f32::from(b.size.width), f32::from(b.size.height)))
            .unwrap_or((vw - 72., f32::from(window.viewport_size().height) - 40.));
        let scrolled = (-f32::from(self.scroll.offset().y)).max(0.);
        self.geo = Geo::of(cw, vh, vw, look_shown, scrolled);
        let geo = self.geo;
        let phone = crate::ui::screens::phone();
        let narrow = crate::ui::screens::width() <= 899.;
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
            // Creator Studio lives in the web's profile settings and is not
            // native yet: the chapter says so in the web's own words
            View::Studio(_) => match &self.perms {
                Load::Failed => notice(
                    "warning-circle",
                    t("Creator Studio couldn't be opened").into_owned(),
                    Some(t("We couldn't check your creator rank. Try again in a moment.").into_owned()),
                    None,
                ),
                Load::Done(_) => notice("upload-simple", t("Creator Studio").into_owned(), Some(t("Upload your designs").into_owned()), None),
                _ => notice("", t("Loading…").into_owned(), None, None),
            },
        };
        let state = self.state.clone();
        // `Pages`: the page's parts one under another, and the official
        // server under them, in their column
        let pages = v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(if phone { 16. } else { 24. }))
            .child(content)
            .child(super::official_server_link::official_server_link(&state, super::official_server_link::OfficialServer::Designs, cx));
        // `WithLook`: beside them (its room kept here, the panel itself is
        // held in view over the page), else the bar along the bottom
        let with_look = hrow().w_full().items_start().gap(px(32.)).child(pages).when(geo.side, |d| d.child(div().flex_none().w(px(geo.look))));
        // the bar: drawn over the page (so the sky passes behind it, as the
        // web's z-index 5), its room kept here; from 900 px it is held at the
        // top once the page scrolls (`position: sticky`)
        let sticky = !narrow;
        let pad_top = if phone { 8. } else { 16. };
        let bar_h = if sticky { 64. } else { BAR_H.with(std::cell::Cell::get).max(44.) };
        let content_box = v_flex()
            .w_full()
            .max_w(px(geo.content))
            .mx_auto()
            .when(phone, |d| d.pt(px(8.)).px(px(16.)).pb(px(24.)).gap(px(16.)))
            .when(!phone, |d| d.pt(px(16.)).px(px(geo.pad)).pb(px(24.)).gap(px(24.)))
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
            let top = if sticky { (pad_top - geo.scrolled).max(0.) } else { pad_top - geo.scrolled };
            let stuck = sticky && geo.scrolled > pad_top - 1.;
            let start = (geo.cw - geo.content) / 2. + geo.pad;
            div()
                .absolute()
                .top(px(top))
                .left_0()
                .right_0()
                .h(px(bar_h))
                .when(stuck, |d| d.bg(tok::bg_page()).border_b_1().border_color(tok::border_subtle()).block_mouse_except_scroll())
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
                                |b, window, _| {
                                    let h = f32::from(b.size.height);
                                    if (BAR_H.with(std::cell::Cell::get) - h).abs() > 0.5 {
                                        BAR_H.with(|c| c.set(h));
                                        window.refresh();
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
                let kinds_at = KINDS.with(std::cell::Cell::get).map(|k| f32::from(k.origin.y) - geo.scrolled).unwrap_or(64.);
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
        super::page().child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(scroll)
                .child(canvas(|b, _, _| VIEW.with(|v| v.set(Some(b))), |_, _, _, _| {}).absolute().inset_0())
                .children(kinds_overlay)
                .child(bar_overlay)
                .children(dock)
                .children(flight),
        )
    }
}

// ------------------------------------------------------------ dialogs

/// Opens `DesignDialog` for a community design.
pub fn open_design_dialog(window: &mut Window, cx: &mut App, state: &Entity<AppState>, page: WeakEntity<Page>, item: Value, may_erase: bool) {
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
    fn new(state: Entity<AppState>, page: WeakEntity<Page>, item: Value, may_erase: bool, cx: &mut Context<Self>) -> Self {
        if let Some(p) = page.upgrade() {
            cx.observe(&p, |_, _, cx| cx.notify()).detach();
        }
        let id = s(&item, "_id").to_owned();
        kit::load(&state, cx, move |api| async move { api.community_item(&id).await }, |this: &mut Self, r, cx| {
            if let Ok(d) = r {
                if let Some(i) = d.get("item") {
                    this.item = i.clone();
                }
                this.creator = d.get("creator").cloned().filter(Value::is_object);
                this.version = d.get("version").and_then(Value::as_i64);
                cx.notify();
            }
        });
        Self { state, page, item, creator: None, version: None, favourite: None, busy: false, error: None, may_erase }
    }

    fn favourite(&mut self, cx: &mut Context<Self>) {
        let on = !self.favourite.unwrap_or_else(|| self.item.get("favourite").and_then(Value::as_bool) == Some(true));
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
        let style = self.page.upgrade().map(|p| p.read(cx).style()).unwrap_or_else(|| json!({}));
        let wearing = style.get(field).and_then(Value::as_str) == Some(format!("c:{id}").as_str());
        let busy = self.busy || self.page.upgrade().is_some_and(|p| p.read(cx).busy);
        let favourite = self.favourite.unwrap_or_else(|| self.item.get("favourite").and_then(Value::as_bool) == Some(true));
        let my_id = self.state.read(cx).store.me.clone().unwrap_or_default();
        let mine = s(&self.item, "creator_id") == my_id;

        let creator = self.creator.as_ref().map(|c| {
            let name = data::creator_name(Some(c));
            let avatar = c.get("avatar").filter(|a| a.is_object()).and_then(|a| kit::file_url_of(self.state.read(cx), a, "avatars"));
            hrow()
                .gap(px(8.))
                .items_center()
                .text_size(px(14.))
                .text_color(tok::fg_secondary())
                .child(crate::ui::avatar::avatar(avatar, 24., &p, None))
                .child(kit::plain(&crate::ui::tf("by <0>{0}</0>", &[crate::ui::arg(name)])))
                .when(c.get("verified").and_then(Value::as_bool) == Some(true), |d| d.child(gpui_component::Icon::new(L::BadgeCheck).size(px(14.)).text_color(tok::accent())))
        });
        let apply = {
            let page = self.page.clone();
            let id = id.clone();
            if wearing {
                parts::icon_button(&p, "design-remove", L::CircleX, t("Remove").into_owned(), Variant::Tonal).on_click(move |_, _, cx| {
                    let _ = page.update(cx, |v, cx| v.wear_field(field, None, cx));
                })
            } else {
                parts::icon_button(&p, "design-apply", L::Sparkles, t("Apply").into_owned(), Variant::Filled).on_click(move |_, _, cx| {
                    let _ = page.update(cx, |v, cx| v.wear_field(field, Some(format!("c:{id}")), cx));
                })
            }
            .when(busy, |d| d.opacity(0.6))
        };
        let save = {
            let me = me.clone();
            hrow()
                .id("design-save")
                .h(px(36.))
                .px(px(14.))
                .gap(px(6.))
                .items_center()
                .rounded(px(8.))
                .cursor_pointer()
                .bg(tok::bg_raised())
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .tooltip(move |window, cx| {
                    crate::ui::kit::tooltip::tooltip(if favourite { t("Remove from favourites") } else { t("Add to favourites") }.into_owned())(window, cx)
                })
                .on_click(move |_, _, cx| {
                    let _ = me.update(cx, |v, cx| v.favourite(cx));
                })
                .child(kit::icon("heart", 16., if favourite { tok::danger() } else { tok::fg_secondary() }))
                .child(if favourite { t("Saved") } else { t("Save") }.into_owned())
        };
        let hint = wearing.then(|| {
            hrow()
                .gap(px(6.))
                .items_center()
                .text_size(px(13.))
                .text_color(tok::fg_secondary())
                .child(kit::icon("check", 14., tok::success()))
                .child(crate::ui::dir_text::says(t("You're wearing this. Everyone sees it on your profile.")))
        });
        let mut footer = hrow().gap(px(8.)).pt(px(12.)).border_t_1().border_color(tok::border_subtle());
        let mut has_footer = false;
        if !mine {
            has_footer = true;
            let st = self.state.clone();
            let id = id.clone();
            let label = s(&self.item, "name").to_owned();
            footer = footer.child(parts::icon_button(&p, "design-report", L::TriangleAlert, t("Report").into_owned(), Variant::Text).on_click(move |_, window, cx| {
                crate::ui::menus::hooks::open(
                    crate::ui::menus::hooks::Dialog::ReportContent { kind: "CommunityItem", id: id.clone(), message: None, label: Some(label.clone()) },
                    window,
                    cx,
                    &st,
                )
            }));
        }
        if self.may_erase {
            has_footer = true;
            let st = self.state.clone();
            let id = id.clone();
            let name = s(&self.item, "name").to_owned();
            let version = self.version;
            let page = self.page.clone();
            footer = footer.child(parts::icon_button(&p, "staff-erase", L::Trash, t("Delete for everyone").into_owned(), Variant::Danger).on_click(move |_, window, cx| {
                let page = page.clone();
                frame::close(window, cx);
                open_erase(window, cx, &st, id.clone(), name.clone(), version, move |cx| {
                    let _ = page.update(cx, |v, cx| v.reload(cx));
                });
            }));
        }
        Frame::new("design-dialog")
            .title(s(&self.item, "name").to_owned())
            .error(self.error.clone())
            .action(Action::close())
            .child(
                v_flex()
                    .gap(px(14.))
                    .children(creator)
                    .child(hrow().gap(px(8.)).child(apply).child(save))
                    .children(hint)
                    .when(has_footer, |d| d.child(footer)),
            )
    }
}

/// `StaffEraseDialog`: delete a design for everyone, with a reason.
pub fn open_erase(window: &mut Window, cx: &mut App, state: &Entity<AppState>, id: String, name: String, version: Option<i64>, done: impl Fn(&mut App) + 'static) {
    let view = cx.new(|cx| EraseDialog {
        state: state.clone(),
        id,
        name,
        version,
        // `TextField rows={3}`
        reason: cx.new(|cx| TextareaState::new(window, cx).spell_checker(crate::ui::spellcheck::checker()).rows(3)),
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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
                Action::new(t("Delete for everyone").into_owned()).variant(ActionVariant::Destructive).loading(self.busy).on_click(move |window, cx| {
                    let _ = me.update(cx, |v, cx| v.erase(window, cx));
                }),
            )
            .child(
                v_flex()
                    .gap(px(12.))
                    .text_size(px(14.))
                    .text_color(tok::fg_secondary())
                    .child(first)
                    .child(crate::ui::dir_text::says(t("The creator is told why, with a statement of reasons they can appeal.")))
                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(tok::fg_primary()).child(t("Reason for the creator").into_owned()))
                    .child(Textarea::new(&self.reason))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(if missing { tok::danger() } else { tok::fg_muted() })
                            .child(if missing { t("Write a reason first. The creator will see it.") } else { t("Required. The creator sees it in the notice.") }.into_owned()),
                    ),
            )
    }
}
