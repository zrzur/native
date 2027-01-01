//! (lane studio) Creator Studio, `/designs/studio/*`, ported from the web:
//!
//! | web                                             | here                         |
//! |-------------------------------------------------|------------------------------|
//! | `profile/CreatorStudio.tsx` `CreatorStudio`, `studioRoute` | [`Studio`], [`Place`] |
//! | `Designs.tsx` studio gate (`maySeeStudio`, Notice) | [`Studio::render`]        |
//! | `studio/StudioHome.tsx` `StudioHome`, `Skeleton` | [`home`]                    |
//! | `studio/StudioHome.tsx` `SpecFacts`, specs dialog | [`dialogs`]                |
//! | `studio/StudioDesign.tsx` `StudioDesign`         | [`design`]                   |
//! | `studio/StudioEditor.tsx` `StudioEditor`         | [`editor`]                   |
//! | `studio/parts.tsx`, `PickBox.tsx`, `studioModel.ts` | [`parts`]                 |
//! | `CreatorSuspension.tsx`                          | [`Studio::render_suspension`]|
//! | `CreatorPublicName.tsx`                          | [`Studio::render_public_name`] |
//!
//! Every call is the web's (`communityApi.ts`): `GET /community/permissions`,
//! `GET /community/mine`, `GET /community/items/:id`, archive, restore,
//! submit, delete, download, `@me/standing`, `@me/public-name`, appeal.
//! Only creators (`maySeeStudio`) get past the gate; the server checks
//! again on every request.

mod design;
mod dialogs;
pub mod editor;
mod home;
mod pack;
pub mod parts;

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, Image, ImageFormat,
    InteractiveElement, IntoElement, ParentElement, Render, SharedString, Styled, Subscription,
    Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    input::{InputEvent, InputState, TextareaState},
    v_flex,
};
use serde_json::Value;
use zrzur_i18n::t;

use crate::state::{AppState, Route, StateEvent};
use crate::ui::home_kit::{self as kit, tok};

use self::parts::s;

/// `Load`
pub enum Load<T> {
    Idle,
    Loading,
    Done(T),
    /// the error's words (kept for logs; the screens use their own)
    #[allow(dead_code)]
    Failed(String),
}

impl<T> Load<T> {
    fn is_loading(&self) -> bool {
        matches!(self, Load::Idle | Load::Loading)
    }
}

/// `StudioRoute`
#[derive(Clone, PartialEq, Debug)]
pub enum Place {
    Home,
    Pack,
    New(Option<String>),
    Design(String),
    Edit(String, Option<String>),
}

const KINDS: [&str; 4] = ["decorations", "nameplates", "effects", "frames"];

/// `studioRoute`: what follows "studio" in the address.
pub fn place_of(path: &[String]) -> Place {
    let first = path.first().map(String::as_str).unwrap_or("");
    let second = path.get(1).map(String::as_str).unwrap_or("");
    match (first, second) {
        ("", _) => Place::Home,
        ("pack", _) => Place::Pack,
        ("new", k) => Place::New(KINDS.contains(&k).then(|| k.to_owned())),
        (id, "edit") => Place::Edit(id.to_owned(), None),
        (id, "rights") => Place::Edit(id.to_owned(), Some("rights".into())),
        (id, _) => Place::Design(id.to_owned()),
    }
}

/// `studioPath`
pub fn path_of(place: &Place) -> Vec<String> {
    let mut path = vec!["studio".to_owned()];
    match place {
        Place::Home => {}
        Place::Pack => path.push("pack".into()),
        Place::New(kind) => {
            path.push("new".into());
            if let Some(k) = kind {
                path.push(k.clone());
            }
        }
        Place::Design(id) => path.push(id.clone()),
        Place::Edit(id, step) => {
            path.push(id.clone());
            path.push(
                if step.as_deref() == Some("rights") {
                    "rights"
                } else {
                    "edit"
                }
                .into(),
            );
        }
    }
    path
}

thread_local! {
    static STUDIO: RefCell<Option<(String, Entity<Studio>)>> = const { RefCell::new(None) };
    /// debug builds: `studio-preview` was asked before the studio was made
    static PREVIEW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// (lane accounts) The open studio (its unsaved work) belongs to the
/// account left.
pub fn forget_studio() {
    STUDIO.with(|s| s.borrow_mut().take());
}

/// Debug commands `studio-…` (from `Page::dev` in designs.rs): run on the
/// studio's next drawing, where they have a window.
pub fn dev(name: &str, arg: &str, cx: &mut App) -> bool {
    if !cfg!(debug_assertions) || !name.starts_with("studio") {
        return false;
    }
    if name == "studio-preview" {
        PREVIEW.with(|p| p.set(arg.trim() != "off"));
    }
    if let Some(e) = STUDIO.with(|s| s.borrow().as_ref().map(|(_, e)| e.clone())) {
        e.update(cx, |v, cx| {
            if name == "studio-preview" {
                v.preview = arg.trim() != "off";
                v.mine = Load::Idle;
            } else if !v.pending.iter().any(|(n, a)| n == name && a == arg) {
                // the same command can arrive twice (two pages forward it)
                v.pending.push((name.to_owned(), arg.to_owned()));
            }
            cx.notify();
        });
    }
    true
}

/// The studio page for `/designs/studio/<path>` (one per signed-in
/// account, kept while the app runs, as the web keeps its resources).
///
/// Wiring (designs.rs `View::Studio(path)` arm):
/// `View::Studio(path) => studio::view(&self.state, path, window, cx),`
pub fn view(
    state: &Entity<AppState>,
    path: &[String],
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let me = state.read(cx).store.me.clone().unwrap_or_default();
    let found = STUDIO.with(|s| {
        s.borrow()
            .as_ref()
            .filter(|(id, _)| *id == me)
            .map(|(_, e)| e.clone())
    });
    let entity = found.unwrap_or_else(|| {
        let e = cx.new(|cx| Studio::new(state.clone(), window, cx));
        STUDIO.with(|s| *s.borrow_mut() = Some((me, e.clone())));
        e
    });
    let path = path.to_vec();
    entity.update(cx, |v, cx| v.set_path(path, cx));
    entity.into_any_element()
}

/// `client().configuration.features.community_effects`
fn effects_open(state: &AppState) -> bool {
    state
        .config
        .as_ref()
        .is_some_and(|c| c.feature("community_effects"))
}

pub struct Studio {
    pub(crate) state: Entity<AppState>,
    path: Vec<String>,
    /// `GET /community/permissions`
    pub(crate) perms: Load<Value>,
    /// `communityApi.mine`
    pub(crate) mine: Load<Vec<Value>>,
    // ---- home
    pub(crate) filter: &'static str,
    pub(crate) kind: &'static str,
    pub(crate) query: Entity<InputState>,
    pub(crate) asked: String,
    pub(crate) shown: usize,
    pub(crate) picked: BTreeSet<String>,
    pub(crate) removing: Option<(usize, usize)>,
    pub(crate) remove_failed: usize,
    /// a dialog of the studio closes when this moves on (its work is done)
    pub(crate) close_asks: u64,
    // ---- one design
    /// `communityApi.details`, keyed by id, status and pending status
    pub(crate) details: Option<(String, Load<Value>)>,
    pub(crate) busy: bool,
    pub(crate) error: Option<String>,
    pub(crate) delete_failure: Option<String>,
    // ---- suspension
    standing: Load<Value>,
    appeal: Entity<TextareaState>,
    writing: bool,
    short: bool,
    appeal_busy: bool,
    appeal_error: Option<String>,
    // ---- public name
    public_name: Option<bool>,
    name_saving: bool,
    name_error: Option<String>,
    /// pictures only their creator may load (`fetchPrivateImage`)
    pub(crate) private: HashMap<String, Load<Arc<Image>>>,
    /// the editor of a new design or a new version
    pub(crate) editor: Option<(Place, Entity<editor::Editor>)>,
    /// `StudioPack`, while the pack page is open
    pack: Option<Entity<pack::Pack>>,
    /// debug builds only: `studio-preview` opens the studio for an account
    /// that is not a creator, to check its screens on the local stack
    preview: bool,
    /// debug commands waiting for a window (`dev`)
    pending: Vec<(String, String)>,
    _subs: Vec<Subscription>,
}

impl Studio {
    fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t("Search your designs").into_owned())
        });
        let appeal = cx.new(|cx| TextareaState::new(window, cx).rows(4));
        let subs = vec![
            cx.subscribe_in(
                &query,
                window,
                |this: &mut Self, q, ev: &InputEvent, _, cx| {
                    if let InputEvent::Change = ev {
                        this.asked = q.read(cx).value().to_string();
                        this.shown = home::PAGE;
                        cx.notify();
                    }
                },
            ),
            cx.subscribe_in(
                &state,
                window,
                |this: &mut Self, _, ev: &StateEvent, window, cx| {
                    if let StateEvent::Dev(d) = ev {
                        this.dev(&d.name, &d.arg, window, cx);
                    }
                },
            ),
        ];
        Self {
            state,
            path: vec![],
            perms: Load::Idle,
            mine: Load::Idle,
            filter: "all",
            kind: "all",
            query,
            asked: String::new(),
            shown: home::PAGE,
            picked: BTreeSet::new(),
            removing: None,
            remove_failed: 0,
            close_asks: 0,
            details: None,
            busy: false,
            error: None,
            delete_failure: None,
            standing: Load::Idle,
            appeal,
            writing: false,
            short: false,
            appeal_busy: false,
            appeal_error: None,
            public_name: None,
            name_saving: false,
            name_error: None,
            private: HashMap::new(),
            editor: None,
            pack: None,
            preview: cfg!(debug_assertions) && PREVIEW.with(std::cell::Cell::get),
            pending: vec![],
            _subs: subs,
        }
    }

    fn set_path(&mut self, path: Vec<String>, cx: &mut Context<Self>) {
        if self.path != path {
            // a new place starts without the last one's error
            self.error = None;
            self.path = path;
            cx.notify();
        }
    }

    pub(crate) fn place(&self) -> Place {
        place_of(&self.path)
    }

    /// `go`: a place in the studio.
    pub(crate) fn go(&self, place: Place, cx: &mut App) {
        let path = path_of(&place);
        self.state
            .update(cx, |s, cx| s.navigate(Route::Designs { path }, cx));
    }

    /// `onLeave` / `onClose`: back to Designs.
    pub(crate) fn leave(&self, cx: &mut App) {
        self.state
            .update(cx, |s, cx| s.navigate(Route::Designs { path: vec![] }, cx));
    }

    /// `onFrameGuide`
    pub(crate) fn frame_guide(&self, cx: &mut App) {
        self.state.update(cx, |s, cx| {
            s.navigate(
                Route::Designs {
                    path: vec!["frame-guide".into()],
                },
                cx,
            )
        });
    }

    // ------------------------------------------------------- answers

    pub(crate) fn perms(&self) -> Option<&Value> {
        match &self.perms {
            Load::Done(p) => Some(p),
            _ => None,
        }
    }

    /// `perms.creator`
    pub(crate) fn creator(&self) -> Option<&str> {
        if self.preview {
            return Some(
                self.perms()
                    .and_then(|p| p.get("creator"))
                    .and_then(Value::as_str)
                    .unwrap_or("Active"),
            );
        }
        self.perms()
            .and_then(|p| p.get("creator"))
            .and_then(Value::as_str)
    }

    fn can(&self, permission: &str) -> bool {
        self.perms()
            .and_then(|p| p.get("permissions"))
            .and_then(Value::as_array)
            .is_some_and(|l| l.iter().any(|x| x.as_str() == Some(permission)))
    }

    /// `maySeeStudio`: active creators to work, suspended ones to look.
    fn may_see(&self) -> bool {
        if self.preview {
            return true;
        }
        let c = self.creator();
        (c == Some("Active") && self.can("cosmetics.submit")) || c == Some("Suspended")
    }

    /// suspended (or revoked): look, download, change nothing
    pub(crate) fn read_only(&self) -> bool {
        self.creator().is_some_and(|c| c != "Active")
    }

    pub(crate) fn items(&self) -> &[Value] {
        match &self.mine {
            Load::Done(v) => v,
            _ => &[],
        }
    }

    pub(crate) fn find(&self, id: &str) -> Option<&Value> {
        self.items().iter().find(|i| s(i, "_id") == id)
    }

    pub(crate) fn effects(&self, cx: &App) -> bool {
        effects_open(self.state.read(cx))
    }

    pub(crate) fn frames(&self, cx: &App) -> bool {
        super::data::frames_open(self.state.read(cx))
    }

    /// `design_limits` of the latest answer
    pub(crate) fn limits(&self) -> Option<Value> {
        self.perms()
            .and_then(|p| p.get("design_limits"))
            .filter(|v| v.is_object())
            .cloned()
    }

    /// You, as the previews draw you: avatar and name.
    pub(crate) fn wearer(&self, cx: &App) -> (Option<String>, String) {
        let s = self.state.read(cx);
        let me = s.store.me.clone().unwrap_or_default();
        (
            crate::ui::avatar::user_avatar(s, &me, None),
            crate::ui::people::name_in(&s.store, &me, None),
        )
    }

    // ------------------------------------------------------- loading

    /// `access.refresh`: the rank again (a refusal, today's count).
    pub(crate) fn refresh_perms(&mut self, cx: &mut Context<Self>) {
        kit::load(
            &self.state,
            cx,
            |api| async move {
                let r = api.community_permissions().await;
                if let Err(e) = &r {
                    log::warn!("studio: /community/permissions failed: {e:?}");
                }
                r
            },
            |this: &mut Self, r, cx| {
                match r {
                    Ok(v) => this.perms = Load::Done(v),
                    Err(e) if !matches!(this.perms, Load::Done(_)) => this.perms = Load::Failed(e),
                    Err(_) => {}
                }
                cx.notify();
            },
        );
    }

    fn ensure(&mut self, cx: &mut Context<Self>) {
        if matches!(self.perms, Load::Idle) {
            self.perms = Load::Loading;
            self.refresh_perms(cx);
        }
        // only creators have designs
        if matches!(self.mine, Load::Idle) && self.creator().is_some() {
            self.load_mine(cx);
        }
        if matches!(self.standing, Load::Idle) && self.creator() == Some("Suspended") {
            self.standing = Load::Loading;
            self.load_standing(cx);
        }
    }

    pub(crate) fn load_mine(&mut self, cx: &mut Context<Self>) {
        self.mine = Load::Loading;
        cx.notify();
        kit::load(
            &self.state,
            cx,
            |api| async move {
                let r = api.community_mine().await;
                if let Err(e) = &r {
                    log::warn!("studio: /community/mine failed: {e:?}");
                }
                r
            },
            |this: &mut Self, r, cx| {
                this.mine = match r {
                    Ok(Value::Array(list)) => Load::Done(list),
                    Ok(_) => Load::Done(vec![]),
                    // debug `studio-preview` on an account that is not a creator: the
                    // server refuses `/community/mine` (403 MissingPlatformPermission,
                    // `CosmeticsManageOwn`), which the web never asks for such an
                    // account (its gate sends it to Designs); show the empty studio
                    Err(e) if this.preview => {
                        log::warn!("studio-preview: /community/mine refused ({e}); shown empty");
                        Load::Done(vec![])
                    }
                    Err(e) => Load::Failed(e),
                };
                cx.notify();
            },
        );
    }

    fn load_standing(&mut self, cx: &mut Context<Self>) {
        kit::load(
            &self.state,
            cx,
            |api| async move { api.creator_standing().await },
            |this: &mut Self, r, cx| {
                this.standing = match r {
                    Ok(v) => Load::Done(v),
                    Err(e) => Load::Failed(e),
                };
                cx.notify();
            },
        );
    }

    /// `changed`: the design changed, or is gone (`None`).
    pub(crate) fn changed(&mut self, item: Option<Value>, id: &str, cx: &mut Context<Self>) {
        if let Load::Done(list) = &mut self.mine {
            list.retain(|e| s(e, "_id") != id);
            if let Some(item) = item.clone() {
                list.insert(0, item);
            }
        }
        if item.is_none() {
            self.go(Place::Home, cx);
        }
        cx.notify();
    }

    /// A picture the media server gives its creator alone, fetched once
    /// with the session and kept (`fetchPrivateImage`).
    pub(crate) fn private_image(
        &mut self,
        url: &str,
        cx: &mut Context<Self>,
    ) -> Option<Arc<Image>> {
        match self.private.get(url) {
            Some(Load::Done(img)) => return Some(img.clone()),
            Some(_) => return None,
            None => {}
        }
        self.private.insert(url.to_owned(), Load::Loading);
        let key = url.to_owned();
        let fetch = url.to_owned();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.private_file(&fetch).await },
            move |this: &mut Self, r, cx| {
                let got = r.ok().and_then(|bytes| {
                    picture_format(&bytes).map(|f| Arc::new(Image::from_bytes(f, bytes)))
                });
                this.private.insert(
                    key,
                    got.map(Load::Done).unwrap_or(Load::Failed(String::new())),
                );
                cx.notify();
            },
        );
        None
    }

    // ------------------------------------------------------- actions

    /// `CreatorPublicName.toggle`
    fn toggle_public_name(&mut self, cx: &mut Context<Self>) {
        let next = !self.public_name.unwrap_or(false);
        self.public_name = Some(next);
        self.name_saving = true;
        self.name_error = None;
        cx.notify();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.set_creator_public_name(next).await },
            move |this: &mut Self, r, cx| {
                this.name_saving = false;
                match r {
                    Ok(()) => {
                        if let Load::Done(p) = &mut this.perms
                            && let Some(o) = p.as_object_mut()
                        {
                            o.insert("show_public_name".into(), Value::Bool(next));
                        }
                    }
                    Err(e) => {
                        this.public_name = Some(!next);
                        this.name_error = Some(e);
                    }
                }
                cx.notify();
            },
        );
    }

    /// `CreatorSuspension.send`
    fn send_appeal(&mut self, cx: &mut Context<Self>) {
        let Load::Done(standing) = &self.standing else {
            return;
        };
        let Some(action) = standing
            .get("action_id")
            .and_then(Value::as_str)
            .map(str::to_owned)
        else {
            return;
        };
        if self.appeal_busy {
            return;
        }
        let statement = self.appeal.read(cx).value().trim().to_owned();
        if statement.chars().count() < 10 {
            self.short = true;
            cx.notify();
            return;
        }
        self.appeal_busy = true;
        self.short = false;
        self.appeal_error = None;
        cx.notify();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.appeal_standing(&action, &statement).await },
            |this: &mut Self, r, cx| {
                this.appeal_busy = false;
                match r {
                    Ok(_) => {
                        this.writing = false;
                        this.load_standing(cx);
                    }
                    Err(e) => this.appeal_error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// Debug builds only, local stack only.
    /// - `studio-preview` / `studio-preview off`: open the studio's screens
    ///   for an account that is not a creator (the server still refuses
    ///   what it refuses; nothing about the account changes)
    /// - `studio-tab <all|drafts|published|withdrawn>`, `studio-kind <kind|all>`,
    ///   `studio-search <words>`, `studio-specs`, `studio-pick-all`,
    ///   `studio-delete-picked`, `studio-reload`, `studio-open <n>`
    fn dev(&mut self, name: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !cfg!(debug_assertions) || !name.starts_with("studio") {
            return;
        }
        match name {
            "studio-preview" => {
                self.preview = arg.trim() != "off";
                self.mine = Load::Idle;
                log::warn!("dev studio-preview: {}", self.preview);
            }
            "studio-tab" => {
                self.filter = home::FILTERS
                    .iter()
                    .find(|f| **f == arg.trim())
                    .copied()
                    .unwrap_or("all");
            }
            "studio-kind" => {
                self.kind = KINDS
                    .iter()
                    .find(|k| **k == arg.trim())
                    .copied()
                    .unwrap_or("all");
            }
            "studio-search" => {
                let q = arg.trim().to_owned();
                self.query.update(cx, |s, cx| s.set_value(q, window, cx));
            }
            "studio-specs" => {
                let me = cx.entity().downgrade();
                dialogs::open(window, cx, me, dialogs::Ask::Specs)
            }
            "studio-pick-all" => {
                let ids: Vec<String> = home::deletable_shown(self)
                    .into_iter()
                    .map(|i| s(i, "_id").to_owned())
                    .collect();
                self.picked.extend(ids);
            }
            "studio-delete-picked" => {
                let me = cx.entity().downgrade();
                dialogs::open(window, cx, me, dialogs::Ask::DeleteMany)
            }
            "studio-reload" => {
                self.perms = Load::Idle;
                self.mine = Load::Idle;
                self.standing = Load::Idle;
            }
            // `studio-action <withdraw|restore|submit|delete>`: on the open design
            "studio-action" => {
                if let Place::Design(id) = self.place() {
                    let which = match arg.trim() {
                        "withdraw" => Some("archive"),
                        "restore" => Some("restore"),
                        "submit" => Some("submit"),
                        "delete" => Some("delete"),
                        _ => None,
                    };
                    if let Some(which) = which {
                        self.run_action(which, id, cx);
                    }
                }
            }
            // `studio-download <dir>`: the open design's copy, saved in <dir>
            "studio-download" => {
                if let Place::Design(id) = self.place() {
                    self.download(id, Some(std::path::PathBuf::from(arg.trim())), cx);
                }
            }
            "studio-open" => {
                let n: usize = arg.trim().parse().unwrap_or(0);
                if let Some(id) = self.items().get(n).map(|i| s(i, "_id").to_owned()) {
                    self.go(Place::Design(id), cx);
                }
            }
            _ if self.place() == Place::Pack => {
                if let Some(pk) = self.pack.clone() {
                    let (name, arg) = (name.to_owned(), arg.to_owned());
                    window.defer(cx, move |window, cx| {
                        pk.update(cx, |p, cx| p.dev(&name, &arg, window, cx))
                    });
                }
            }
            _ => {
                // after this update: the editor reads the studio
                if let Some((_, ed)) = self.editor.clone() {
                    let (name, arg) = (name.to_owned(), arg.to_owned());
                    window.defer(cx, move |window, cx| {
                        ed.update(cx, |e, cx| e.dev(&name, &arg, window, cx))
                    });
                }
            }
        }
        cx.notify();
    }

    // ------------------------------------------------------- parts

    /// `CreatorSuspension`
    fn render_suspension(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let me = cx.entity().downgrade();
        let standing = match &self.standing {
            Load::Done(v) => Some(v.clone()),
            _ => None,
        };
        let reason = standing
            .as_ref()
            .and_then(|v| v.get("reason"))
            .and_then(Value::as_str)
            .filter(|r| !r.is_empty())
            .map(str::to_owned);
        let since = standing.as_ref().and_then(|v| parts::ms(v.get("since")));
        let appeal = standing
            .as_ref()
            .and_then(|v| v.get("appeal_status"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let note = standing
            .as_ref()
            .and_then(|v| v.get("appeal_note"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let can_appeal = standing
            .as_ref()
            .and_then(|v| v.get("can_appeal"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let small = |text: String| div().child(parts::says(text));
        let dl_row = |label: String, value: String| {
            kit::hrow()
                .gap(px(12.))
                .child(
                    div()
                        .flex_none()
                        .min_w(px(64.))
                        .text_color(tok::fg_muted())
                        .child(label),
                )
                .child(div().flex_1().min_w_0().child(parts::says(value)))
        };
        v_flex()
            .w_full()
            .gap(px(12.))
            .p(px(12.))
            .rounded(px(crate::ui::modals::frame::box_radius()))
            .border_1()
            .border_color(crate::ui::modals::frame::box_border())
            .bg(tok::box_bg())
            .text_size(px(13.))
            .line_height(px(20.))
            .text_color(tok::fg_secondary())
            .child(
                kit::hrow()
                    .items_start()
                    .gap(px(8.))
                    .child(div().flex_none().mt(px(2.)).child(crate::ui::kit::icon("info", 16., tok::fg_muted())))
                    .child(div().flex_1().min_w_0().child(parts::says(t(
                        "Your creator access is paused. Your designs are hidden from everyone until it is lifted. You can still see them and download a copy.",
                    )))),
            )
            .children(reason.map(|r| {
                v_flex().gap(px(4.)).child(dl_row(t("Reason").into_owned(), r)).children(since.map(|ms| dl_row(t("Since").into_owned(), parts::date(Some(ms)))))
            }))
            .when(appeal == "Pending", |d| d.child(small(t("Your appeal is with a reviewer.").into_owned())))
            .when(appeal == "Upheld", |d| d.child(small(format!("{} {}", t("Your appeal was declined."), note).trim().to_owned())))
            .when(can_appeal, |d| {
                if !self.writing {
                    let m = me.clone();
                    d.child(kit::hrow().child(crate::ui::kit::Button::new("studio-appeal").label(t("Appeal this decision").into_owned()).on_click(move |_, _, cx| {
                        let _ = m.update(cx, |v, cx| {
                            v.writing = true;
                            cx.notify();
                        });
                    })))
                } else {
                    let (send, cancel) = (me.clone(), me.clone());
                    d.child(
                        v_flex()
                            .gap(px(6.))
                            .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(tok::fg_primary()).child(t("Why should this decision change?").into_owned()))
                            .child(crate::ui::kit::text_field::textarea_field("studio-appeal", &self.appeal, crate::ui::kit::text_field::FieldLook::default().invalid(self.short), window, cx))
                            .when(self.short, |d| d.child(div().text_color(tok::danger()).child(t("Say in a sentence why.").into_owned()))),
                    )
                    .children(self.appeal_error.clone().map(|e| div().text_color(tok::danger()).child(e)))
                    .child(
                        kit::hrow()
                            .flex_wrap()
                            .gap(px(8.))
                            .child(crate::ui::kit::Button::new("studio-appeal-send").label(t("Send appeal").into_owned()).disabled(self.appeal_busy).on_click(move |_, _, cx| {
                                let _ = send.update(cx, |v, cx| v.send_appeal(cx));
                            }))
                            .child(crate::ui::kit::Button::new("studio-appeal-cancel").variant(crate::ui::kit::ButtonVariant::Text).label(t("Cancel").into_owned()).on_click(
                                move |_, _, cx| {
                                    let _ = cancel.update(cx, |v, cx| {
                                        v.writing = false;
                                        cx.notify();
                                    });
                                },
                            )),
                    )
                }
            })
            .into_any_element()
    }

    /// `CreatorPublicName`: in a settings section "Designs".
    pub(crate) fn render_public_name(&mut self, cx: &mut Context<Self>) -> AnyElement {
        use crate::ui::settings::parts as sp;
        let p = crate::ui::colors(cx);
        let shown = *self.public_name.get_or_insert_with(|| {
            self.perms
                .as_done()
                .and_then(|p| p.get("show_public_name"))
                .and_then(Value::as_bool)
                .unwrap_or(false)
        });
        let me = cx.entity().downgrade();
        let saving = self.name_saving;
        let toggle = sp::toggle(&p, "studio-public-name", shown, move |_, _, cx| {
            if !saving {
                let _ = me.update(cx, |v, cx| v.toggle_public_name(cx));
            }
        });
        let mut section = sp::section(t("Designs").into_owned()).row(
            sp::row(
                "studio-public-name-row",
                t("Show my name on the public Designs site").into_owned(),
            )
            .description(t("On designs.zrzur.com. Your #tag never shows.").into_owned())
            .control(toggle),
        );
        if let Some(e) = self.name_error.clone() {
            section = section.child(div().text_size(px(13.)).text_color(tok::danger()).child(e));
        }
        section.render(&p)
    }
}

impl<T> Load<T> {
    fn as_done(&self) -> Option<&T> {
        match self {
            Load::Done(v) => Some(v),
            _ => None,
        }
    }
}

/// The picture's format from its first bytes.
pub(crate) fn picture_format(b: &[u8]) -> Option<ImageFormat> {
    if b.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some(ImageFormat::Png)
    } else if b.starts_with(b"GIF8") {
        Some(ImageFormat::Gif)
    } else if b.len() > 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some(ImageFormat::Webp)
    } else if b.starts_with(&[0xff, 0xd8]) {
        Some(ImageFormat::Jpeg)
    } else {
        None
    }
}

/// `Notice` of `designs/parts.tsx` (the gate's loading and failure).
fn notice(
    icon: &'static str,
    title: String,
    text: Option<String>,
    action: Option<AnyElement>,
) -> AnyElement {
    v_flex()
        .w_full()
        .items_center()
        .gap(px(12.))
        .py(px(48.))
        .px(px(24.))
        .rounded(px(16.))
        .bg(tok::box_bg())
        .border_1()
        .border_color(tok::card_border())
        .child(crate::ui::kit::icon(icon, 32., tok::accent()))
        .child(
            div()
                .text_size(px(18.))
                .font_weight(FontWeight(650.))
                .text_color(tok::fg_primary())
                .text_center()
                .child(title),
        )
        .children(text.map(|t| {
            div()
                .max_w(px(480.))
                .text_size(px(14.))
                .line_height(px(21.))
                .text_color(tok::fg_secondary())
                .text_center()
                .child(t)
        }))
        .children(action)
        .into_any_element()
}

impl Render for Studio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ensure(cx);
        for (name, arg) in std::mem::take(&mut self.pending) {
            self.dev(&name, &arg, window, cx);
        }
        let me = cx.entity().downgrade();
        // the gate (`Designs.tsx`): failed, loading, no rank, the studio
        match &self.perms {
            // debug `studio-preview` goes past a refused rank check
            Load::Failed(_) if !self.preview => {
                let m = me.clone();
                return notice(
                    "warning-circle",
                    t("Creator Studio couldn't be opened").into_owned(),
                    Some(
                        t("We couldn't check your creator rank. Try again in a moment.")
                            .into_owned(),
                    ),
                    Some(
                        crate::ui::kit::Button::new("studio-gate-retry")
                            .variant(crate::ui::kit::ButtonVariant::Tonal)
                            .label(t("Try again").into_owned())
                            .on_click(move |_, _, cx| {
                                let _ = m.update(cx, |v, cx| {
                                    v.perms = Load::Loading;
                                    v.refresh_perms(cx);
                                    cx.notify();
                                });
                            })
                            .into_any_element(),
                    ),
                );
            }
            Load::Idle | Load::Loading => {
                return notice("paint-brush", t("Loading…").into_owned(), None, None);
            }
            _ => {}
        }
        if !self.may_see() {
            // the address alone opens nothing: without the rank it leads to Designs
            let state = self.state.clone();
            cx.defer(move |cx| {
                state.update(cx, |s, cx| s.navigate(Route::Designs { path: vec![] }, cx))
            });
            return div().into_any_element();
        }
        let place = self.place();
        let read_only = self.read_only();
        let creator = self.creator().unwrap_or("").to_owned();
        let top: Vec<AnyElement> = match creator.as_str() {
            "Revoked" => vec![parts::callout(
                parts::Tone::Info,
                None,
                Some(parts::says(t(
                    "You're no longer a creator. Your published designs stay up, but you can't submit new ones.",
                ))),
                None,
            )],
            "Suspended" => vec![self.render_suspension(window, cx)],
            _ => vec![],
        };
        let mine_loading = self.mine.is_loading();
        if place != Place::Pack {
            self.pack = None;
        }
        let body: AnyElement = match &place {
            Place::Pack if !read_only => {
                let pk = match self.pack.clone() {
                    Some(pk) => pk,
                    None => {
                        let weak = cx.entity().downgrade();
                        let pk = cx.new(|cx| pack::Pack::new(self, weak, window, cx));
                        self.pack = Some(pk.clone());
                        pk
                    }
                };
                pk.into_any_element()
            }
            Place::New(_) if !read_only => editor::render(self, &place, window, cx),
            Place::Edit(id, _) if !read_only && self.find(id).is_some() => {
                editor::render(self, &place, window, cx)
            }
            Place::Design(id) if self.find(id).is_some() => {
                let item = self.find(id).cloned().unwrap_or_default();
                design::render(self, item, window, cx)
            }
            Place::Design(_) | Place::Edit(..) if mine_loading => parts::callout(
                parts::Tone::Info,
                None,
                Some(parts::says(t("Loading…"))),
                None,
            ),
            _ => {
                let missing = matches!(place, Place::Design(_) | Place::Edit(..)) && !mine_loading;
                let home = home::render(self, window, cx);
                v_flex()
                    .w_full()
                    .gap(px(24.))
                    .when(missing, |d| {
                        d.child(parts::callout(
                            parts::Tone::Error,
                            None,
                            Some(parts::says(t(
                                "That design isn't in your studio. It may have been deleted.",
                            ))),
                            None,
                        ))
                    })
                    .child(home)
                    .into_any_element()
            }
        };
        // the editor lives while its place does
        if !matches!(place, Place::New(_) | Place::Edit(..)) {
            self.editor = None;
        }
        // `Page`: 1200 wide at most, 24 above, 72 under, 24 between
        v_flex()
            .id("studio-page")
            .w_full()
            .max_w(px(1200.))
            .mx_auto()
            .pt(px(24.))
            .pb(px(72.))
            .gap(px(24.))
            .min_w_0()
            .text_color(tok::fg_primary())
            .children(top)
            .child(body)
            .into_any_element()
    }
}

/// `Skeleton` frame color (`--z-bg-raised`).
pub(crate) fn bone(w: gpui::DefiniteLength, h: f32, r: f32) -> gpui::Div {
    div().w(w).h(px(h)).rounded(px(r)).bg(tok::bg_raised())
}

pub(crate) fn sid(prefix: &str, rest: impl std::fmt::Display) -> SharedString {
    SharedString::from(format!("{prefix}-{rest}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn routes() {
        assert_eq!(place_of(&p(&[])), Place::Home);
        assert_eq!(place_of(&p(&["pack"])), Place::Pack);
        assert_eq!(place_of(&p(&["new"])), Place::New(None));
        assert_eq!(
            place_of(&p(&["new", "frames"])),
            Place::New(Some("frames".into()))
        );
        assert_eq!(place_of(&p(&["new", "x"])), Place::New(None));
        assert_eq!(
            place_of(&p(&["abc", "edit"])),
            Place::Edit("abc".into(), None)
        );
        assert_eq!(
            place_of(&p(&["abc", "rights"])),
            Place::Edit("abc".into(), Some("rights".into()))
        );
        assert_eq!(place_of(&p(&["abc"])), Place::Design("abc".into()));
        assert_eq!(
            path_of(&Place::Edit("a".into(), Some("rights".into()))),
            p(&["studio", "a", "rights"])
        );
    }
}
