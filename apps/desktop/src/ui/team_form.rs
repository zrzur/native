//! Create a team, or (captain) change one: the web's `teams/TeamForm.tsx`.
//! Its crest (shape, symbol, colours), home server, name and short name;
//! the banner (with the Wings that unlock it); what it plays, where and in
//! which languages; and how it recruits (the note and questions).
//!
//! Creating posts the team, then sends what `POST /teams` does not take
//! (recruiting, banner, tag colour, tag badge) as an edit, like the web's
//! `teamApi.create`.

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use std::path::PathBuf;

use gpui::{
    AnyElement, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ObjectFit, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    StyledImage, Subscription, Window, div, img, prelude::FluentBuilder, px,
};
use gpui_component::{
    input::{InputEvent, InputState, TextareaState},
    v_flex,
};
use serde_json::{Value, json};
use zrzur_i18n::{t, t_ctx};

use super::home_kit::{self as kit, hrow, icon, tok};
use super::modals::event_parts::{self, switch_box};
use super::modals::frame::{self, Action, ActionVariant, Frame};
use super::modals::kit as fields;
use super::settings::parts::{self, Variant};
use super::team_page::{
    crest::{self, Crest, Limits, data},
    level_lock, note, problem, read_perks,
};
use super::teams::{PLAY_LANGUAGES, REGIONS, open_saved, region_label};
use crate::state::{AppState, Phase};

#[path = "team_crest_picker.rs"]
mod picker;

/// `TEAM_LIMITS`
mod limits {
    pub const NAME_MIN: usize = 2;
    pub const NAME_MAX: usize = 32;
    pub const TAG_MAX: usize = 4;
    pub const DESCRIPTION: usize = 500;
    pub const GAMES: usize = 5;
    pub const GAME: usize = 48;
    pub const NOTE: usize = 200;
    pub const QUESTION: usize = 100;
    pub const TEAMS_PER_USER: i64 = 3;
}

/// `normaliseTag`: no spaces, upper case.
/// Whether the crest in the form differs from the saved one, so the edit
/// sends it. The second colour counts too: the web's `bodyOf` compares only
/// shape, symbol and colour, so a new second colour alone was never saved.
fn crest_changed(old: Option<&Crest>, new: &Crest) -> bool {
    old != Some(new)
}

fn normalise_tag(tag: &str) -> String {
    tag.chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_uppercase()
}

/// `TAG_PATTERN`: 2 to 4 of A–Z, 0–9, Arabic letters or Arabic digits.
fn tag_ok(tag: &str) -> bool {
    let n = tag.chars().count();
    (2..=limits::TAG_MAX).contains(&n)
        && tag.chars().all(|c| {
            c.is_ascii_uppercase()
                || c.is_ascii_digit()
                || ('ء'..='ي').contains(&c)
                || ('٠'..='٩').contains(&c)
        })
}

/// `teamFileId`: an id, or the id of a file object.
fn file_id(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        o @ Value::Object(_) => kit::js(o, "_id").map(str::to_owned),
        _ => None,
    }
}

/// The form is four steps (Maher 2026-12-22, as planning an event): the name
/// with its server, the design of the crest, about the team, and recruiting.
const LAST_STEP: usize = 3;

/// The step of the crest.
const DESIGN_STEP: usize = 1;

/// The parts of the design step: one at a time under the crest, which stays
/// in sight. Nothing but the symbol list scrolls there.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Symbol,
    Shape,
    Colour,
}

/// What the card needs around the design step: its margins, the steps line,
/// the heading (its line on two rows in some languages) and the buttons.
const DESIGN_AROUND: f32 = 240.;
/// The crest of the design step, and what is under it.
const DESIGN_CREST: f32 = 104.;
const DESIGN_GAP: f32 = 16.;
/// The two selects over the symbol list, and the gap under them.
const DESIGN_SELECTS: f32 = 72.;

/// The height under the crest of the design step in a window this tall: the
/// card is as tall in each part, and its body does not scroll.
fn design_room(viewport: f32) -> f32 {
    let card = (viewport - 96.).min(frame::CREATION_HEIGHT);
    (card - DESIGN_AROUND - DESIGN_CREST - DESIGN_GAP).max(DESIGN_SELECTS + CREST_ROW * 2.)
}

/// A row of the symbol list, px.
const CREST_ROW: f32 = 60.;

/// The step the next form opens at (`team-new <1-4>`, development only).
pub static OPEN_AT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The step of each of [`TeamForm::problems`], in their order.
const PROBLEM_STEPS: [usize; 5] = [0, 0, 2, 2, 3];

/// The form on screen, or a new one left half filled in with Escape: it opens
/// again as it was. Cancel and saving let it go.
struct Kept {
    me: Option<String>,
    form: Entity<TeamForm>,
}
impl gpui::Global for Kept {}

fn forget(cx: &mut gpui::App) {
    if cx.has_global::<Kept>() {
        cx.remove_global::<Kept>();
    }
}

/// Opens the card that makes a team, or changes `team` (Maher 2026-12-22: over
/// the app, as every other thing people make).
pub fn open(
    window: &mut Window,
    cx: &mut gpui::App,
    state: &Entity<AppState>,
    team: Option<String>,
) {
    let me = state.read(cx).store.me.clone();
    let kept = cx
        .try_global::<Kept>()
        .filter(|k| k.me == me && team.is_none())
        .map(|k| k.form.clone())
        .filter(|f| f.read(cx).team_id.is_none());
    let view = match kept {
        Some(f) => f,
        None => {
            let state = state.clone();
            cx.new(|cx| TeamForm::new(state, team, window, cx))
        }
    };
    cx.set_global(Kept {
        me,
        form: view.clone(),
    });
    let handle = window.window_handle();
    view.update(cx, |f, _| f.window = Some(handle));
    let weak = view.downgrade();
    frame::open_dismissable(window, cx, frame::CARD, true, view.clone(), move |_, cx| {
        let edit = weak.update(cx, |f, _| {
            f.window = None;
            f.team_id.is_some()
        });
        if edit.unwrap_or(true) {
            forget(cx);
        }
    });
    super::modals::dev_view(cx, &view, TeamForm::dev);
}

pub struct TeamForm {
    state: Entity<AppState>,
    /// the window its card is open in
    window: Option<gpui::AnyWindowHandle>,
    /// The team being changed; `None` makes a new one
    team_id: Option<String>,
    original: Option<Value>,
    loading: bool,
    loaded: bool,
    error: Option<String>,
    pending: bool,
    uploading: bool,
    /// Submit was pressed once: the name's problem shows from then on
    tried: bool,
    /// The step on screen, and the furthest one reached
    step: usize,
    reached: usize,
    scroll: gpui::ScrollHandle,
    name: Entity<InputState>,
    tag: Entity<InputState>,
    description: Entity<TextareaState>,
    game: Entity<InputState>,
    note: Entity<InputState>,
    questions: Vec<Entity<InputState>>,
    crest: Crest,
    /// The part of the design on screen
    crest_part: Part,
    /// The section of the symbol list last gone to
    crest_set: &'static str,
    /// How the names of the list are written
    crest_writing: &'static str,
    crest_search: Entity<InputState>,
    crest_rows: std::rc::Rc<Vec<picker::Row>>,
    crest_scroll: gpui::UniformListScrollHandle,
    server: String,
    region: String,
    languages: Vec<String>,
    games: Vec<String>,
    open: bool,
    logo: Option<String>,
    banner: Option<String>,
    /// The banner picked on this computer, shown until saved
    banner_preview: Option<PathBuf>,
    tag_colour: String,
    banner_problem: Option<String>,
    /// The team came: fill the inputs at the next draw (they need the window)
    pending_fill: bool,
    _subs: Vec<Subscription>,
}

impl TeamForm {
    pub fn new(
        state: Entity<AppState>,
        team_id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let first = OPEN_AT
            .swap(0, std::sync::atomic::Ordering::Relaxed)
            .min(LAST_STEP);
        // a team that exists opens at any of its steps
        let reached = if team_id.is_some() { LAST_STEP } else { first };
        let name = cx.new(|cx| InputState::new(window, cx));
        let tag = cx.new(|cx| InputState::new(window, cx).placeholder("ZRZ"));
        let description = cx.new(|cx| {
            TextareaState::new(window, cx)
                .spell_checker(crate::ui::spellcheck::checker())
                .auto_grow(3, 10)
                .placeholder(
                    t("What you play, when you play and what you are looking for.").into_owned(),
                )
        });
        let game = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("e.g. EA SPORTS FC, Valorant, Chess").into_owned())
        });
        let note = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("e.g. We play weekday evenings and need a goalkeeper.").into_owned())
        });
        let crest_search = cx.new(|cx| InputState::new(window, cx).placeholder(picker::hint()));
        let mut subs =
            vec![
                cx.subscribe(&crest_search, |this: &mut Self, _, ev: &InputEvent, cx| {
                    if matches!(ev, InputEvent::Change) {
                        this.list_crests(cx);
                        this.crest_scroll
                            .scroll_to_item(0, gpui::ScrollStrategy::Top);
                        cx.notify();
                    }
                }),
            ];
        for input in [&name, &note] {
            subs.push(
                cx.subscribe_in(input, window, |_: &mut Self, _, _: &InputEvent, _, cx| {
                    cx.notify()
                }),
            );
        }
        subs.push(cx.subscribe_in(
            &description,
            window,
            |_: &mut Self, _, _: &InputEvent, _, cx| cx.notify(),
        ));
        subs.push(cx.subscribe_in(
            &tag,
            window,
            |this: &mut Self, input, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::Change) {
                    let value = input.read(cx).value().to_string();
                    let norm = normalise_tag(&value);
                    if norm != value {
                        this.tag.update(cx, |s, cx| s.set_value(norm, window, cx));
                    }
                    cx.notify();
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &game,
            window,
            |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { .. } => this.add_game(window, cx),
                _ => cx.notify(),
            },
        ));
        subs.push(cx.observe(&state, |this: &mut Self, _, cx| this.ensure_loaded(cx)));
        let mut this = Self {
            state,
            window: None,
            loading: team_id.is_some(),
            team_id,
            original: None,
            loaded: false,
            error: None,
            pending: false,
            uploading: false,
            tried: false,
            step: first,
            reached,
            scroll: gpui::ScrollHandle::new(),
            name,
            tag,
            description,
            game,
            note,
            questions: vec![],
            crest: Crest::default_new(),
            crest_part: Part::Symbol,
            crest_set: picker::SECTIONS[0],
            crest_writing: picker::own_writing(),
            crest_search,
            crest_rows: Default::default(),
            crest_scroll: gpui::UniformListScrollHandle::new(),
            server: String::new(),
            region: "All".into(),
            languages: vec![],
            games: vec![],
            open: true,
            logo: None,
            banner: None,
            banner_preview: None,
            tag_colour: String::new(),
            banner_problem: None,
            pending_fill: false,
            _subs: subs,
        };
        this.list_crests(cx);
        this.ensure_loaded(cx);
        this
    }

    /// The rows of the symbol list, for what is searched.
    fn list_crests(&mut self, cx: &mut Context<Self>) {
        // a saved symbol the picker no longer offers stays in Classic
        let keep = self
            .original
            .as_ref()
            .and_then(|t| t.get("crest"))
            .and_then(|c| c.get("symbol"))
            .and_then(Value::as_str);
        let keep = keep.and_then(|s| {
            data::EMBLEMS
                .iter()
                .map(|e| e.0)
                .chain(data::TEAM_BADGES.iter().copied())
                .find(|k| *k == s)
        });
        self.crest_rows = std::rc::Rc::new(picker::rows(&self.crest_search.read(cx).value(), keep));
    }

    /// Brings the chosen symbol's row into view.
    fn show_crest(&mut self) {
        self.crest_set = picker::section_of(&self.crest.symbol);
        if let Some(writing) = crest::writing_of(&self.crest.symbol) {
            self.crest_writing = writing;
        }
        let symbol = crest::base_of(&self.crest.symbol);
        let row = self
            .crest_rows
            .iter()
            .position(|r| matches!(r, picker::Row::Symbols(s) if s.contains(&symbol)));
        if let Some(row) = row {
            // with its heading, when that is right above
            self.crest_scroll
                .scroll_to_item(row.saturating_sub(1), gpui::ScrollStrategy::Top);
        }
    }

    /// Names in another writing; a chosen name changes with them.
    fn write_crest(&mut self, writing: &'static str) {
        self.crest_writing = writing;
        self.crest.symbol = crest::spelled(&self.crest.symbol, writing);
        if !crest::suits(&self.crest.symbol, &self.crest.shape) {
            self.crest.shape = "badge".to_owned();
        }
    }

    /// Brings the list to a section, out of a search.
    fn go_section(&mut self, section: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.crest_set = section;
        if !self.crest_search.read(cx).value().is_empty() {
            self.crest_search
                .update(cx, |s, cx| s.set_value("", window, cx));
            self.list_crests(cx);
        }
        if let Some(row) = self
            .crest_rows
            .iter()
            .position(|r| *r == picker::Row::Heading(section))
        {
            self.crest_scroll
                .scroll_to_item(row, gpui::ScrollStrategy::Top);
        }
        cx.notify();
    }

    /// The section at the top of the list; the one gone to while it is on its
    /// way there, or when the list ends before it reaches the top.
    fn section_in_sight(&self) -> &'static str {
        let list = self.crest_scroll.0.borrow();
        let (y, end) = (
            -f32::from(list.base_handle.offset().y),
            f32::from(list.base_handle.max_offset().y),
        );
        if list.deferred_scroll_to_item.is_some() {
            return self.crest_set;
        }
        section_at(&self.crest_rows, self.crest_set, y, end)
    }

    /// Rows of the symbol list: a heading, or seven symbols each drawn in
    /// the crest's frame and colours.
    fn crest_row(
        &self,
        ix: usize,
        p: &crate::theme::Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let rtl = crate::ui::is_rtl();
        // seven and their gaps, in a narrow window smaller
        let side = ((2. * event_parts::half() + 16. - 6. * 8.) / 7.).min(56.);
        Some(match self.crest_rows.get(ix)? {
            picker::Row::Heading(section) => div()
                .h(px(CREST_ROW))
                .flex()
                .items_end()
                .when(rtl, |d| d.flex_row_reverse())
                .px(px(6.))
                .pb(px(8.))
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.fg_muted)
                .child(picker::title(section).into_owned())
                .into_any_element(),
            picker::Row::Symbols(symbols) => div()
                .h(px(CREST_ROW))
                .flex()
                .items_center()
                .when(rtl, |d| d.flex_row_reverse())
                // seven fill the width of the card
                .gap(px(8.))
                .children(symbols.iter().enumerate().map(|(at, symbol)| {
                    let base = *symbol;
                    let chosen = crest::base_of(&self.crest.symbol) == base;
                    let symbol = crest::spelled(base, self.crest_writing);
                    // on a frame it does not suit, a symbol comes with one it does
                    let frame = if chosen || crest::suits(&symbol, &self.crest.shape) {
                        self.crest.shape.clone()
                    } else {
                        "badge".to_owned()
                    };
                    let pic = crest::crest(
                        &Crest {
                            symbol: symbol.clone(),
                            shape: frame.clone(),
                            ..self.crest.clone()
                        },
                        side - 8.,
                    );
                    choice(
                        SharedString::from(format!(
                            "team-crest-symbol-{}",
                            ix * picker::COLUMNS + at
                        )),
                        chosen,
                        side,
                    )
                    .child(pic)
                    .when_some(picker::label(base), |d, name| {
                        d.tooltip(move |window, cx| {
                            crate::ui::kit::tooltip::tooltip(name.clone())(window, cx)
                        })
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.crest.symbol = symbol.clone();
                        this.crest.shape = frame.clone();
                        cx.notify();
                    }))
                }))
                .into_any_element(),
        })
    }

    /// Development commands: `step <1-4>`, `part <symbol|shape|colour>`, `next`, `scroll <px>`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "step" => self.go_step(arg.parse::<usize>().unwrap_or(1).saturating_sub(1), cx),
            "next" => self.next_step(cx),
            "part" => {
                self.crest_part = match arg {
                    "shape" => Part::Shape,
                    "colour" => Part::Colour,
                    _ => Part::Symbol,
                }
            }
            // `crest <symbol> <frame> <colour>`
            "crest" => {
                let mut parts = arg.split_whitespace();
                if let Some(symbol) = parts.next() {
                    self.crest.symbol = symbol.to_owned();
                    self.show_crest();
                }
                if let Some(shape) = parts.next() {
                    self.crest.shape = shape.to_owned();
                }
                if let Some(colour) = parts.next() {
                    self.crest.colour = colour.to_owned();
                }
            }
            "write" => {
                if let Some((writing, _)) = picker::writings().into_iter().find(|w| w.0 == arg) {
                    self.write_crest(writing);
                }
            }
            // `find <words>`: the search of the symbol list
            "find" => {
                self.crest_search
                    .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx));
                self.list_crests(cx);
                self.crest_scroll
                    .scroll_to_item(0, gpui::ScrollStrategy::Top);
            }
            "scroll" => self
                .scroll
                .set_offset(gpui::point(px(0.), px(-arg.parse::<f32>().unwrap_or(0.)))),
            _ => {}
        }
        cx.notify();
    }

    /// Saved: the card closes and the team opens.
    fn saved(&mut self, id: String, cx: &mut Context<Self>) {
        let window = self.window.take();
        let st = self.state.clone();
        cx.defer(move |cx| {
            forget(cx);
            // closed with Escape meanwhile: whoever went on is not moved
            let Some(window) = window else { return };
            let _ = window.update(cx, |_, window, cx| frame::close(window, cx));
            open_saved(&st, cx, id);
        });
    }

    fn ensure_loaded(&mut self, cx: &mut Context<Self>) {
        if self.loaded || self.team_id.is_none() {
            return;
        }
        let s = self.state.read(cx);
        if s.phase != Phase::Ready || s.api.is_none() {
            return;
        }
        self.loaded = true;
        let id = self.team_id.clone().unwrap_or_default();
        kit::load(
            &self.state,
            cx,
            move |api| async move {
                let (team, perks) = futures::join!(api.team_get(&id), api.team_perks(&id));
                Ok::<_, zrzur_core::ApiError>((team?, perks.ok()))
            },
            |this: &mut Self, r, cx| {
                this.loading = false;
                match r {
                    Ok((team, perks)) => {
                        this.state.update(cx, |s, _| kit::keep_users(s, &team));
                        let mut team = team
                            .get("team")
                            .filter(|t| t.is_object())
                            .cloned()
                            .unwrap_or(team);
                        if let Some(p) = perks {
                            let (level, wings, lim) = read_perks(&p);
                            if let Some(o) = team.as_object_mut() {
                                o.insert("level".into(), json!(level));
                                o.insert("wings".into(), json!(wings));
                                let mut merged = lim.as_object().cloned().unwrap_or_default();
                                if let Some(own) = o.get("limits").and_then(|l| l.as_object()) {
                                    merged.extend(own.clone());
                                }
                                o.insert("limits".into(), Value::Object(merged));
                            }
                        }
                        this.original = Some(team);
                        this.pending_fill = true;
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// `draftOf`: the form from the team (once its inputs can be set).
    fn fill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(team) = self.original.clone() else {
            return;
        };
        let text = |k: &str| kit::js(&team, k).unwrap_or_default().to_owned();
        let strings = |v: Option<&Value>| -> Vec<String> {
            v.and_then(|x| x.as_array())
                .into_iter()
                .flatten()
                .filter_map(|x| x.as_str().map(str::to_owned))
                .collect()
        };
        self.name
            .update(cx, |s, cx| s.set_value(text("name"), window, cx));
        self.tag
            .update(cx, |s, cx| s.set_value(text("tag"), window, cx));
        self.description
            .update(cx, |s, cx| s.set_value(text("description"), window, cx));
        let recruiting = team.get("recruiting").cloned().unwrap_or(Value::Null);
        self.note.update(cx, |s, cx| {
            s.set_value(
                kit::js(&recruiting, "note").unwrap_or_default().to_owned(),
                window,
                cx,
            )
        });
        self.games = strings(team.get("games"));
        self.region = kit::js(&team, "region")
            .filter(|r| !r.is_empty())
            .unwrap_or("All")
            .to_owned();
        self.languages = strings(team.get("languages"));
        self.logo = file_id(team.get("logo"));
        self.banner = file_id(team.get("banner"));
        self.crest = team
            .get("crest")
            .and_then(Crest::from_value)
            .unwrap_or_else(Crest::default_new);
        self.list_crests(cx);
        self.show_crest();
        // a home that is gone (`server` but no `home`) is no home
        self.server = if team.get("home").is_some_and(|h| !h.is_null()) {
            text("server")
        } else {
            String::new()
        };
        self.tag_colour = text("tag_colour");
        self.open = recruiting
            .get("open")
            .and_then(|o| o.as_bool())
            .unwrap_or(false);
        self.questions = strings(recruiting.get("questions"))
            .into_iter()
            .map(|q| {
                let input = cx.new(|cx| InputState::new(window, cx));
                input.update(cx, |s, cx| s.set_value(q, window, cx));
                input
            })
            .collect();
        for q in self.questions.clone() {
            self._subs.push(cx.subscribe_in(
                &q,
                window,
                |_: &mut Self, _, _: &InputEvent, _, cx| cx.notify(),
            ));
        }
    }

    /// A new team has no Wings yet: level 0 (the server may say more).
    fn limits(&self) -> Limits {
        match &self.original {
            Some(t) => crest::limits_of(t),
            None => crest::limits_of(&json!({ "level": 0 })),
        }
    }

    fn locked(&self) -> bool {
        self.original
            .as_ref()
            .is_some_and(|t| t.get("home").is_some_and(|h| !h.is_null()))
    }

    fn add_game(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name: String = self
            .game
            .read(cx)
            .value()
            .trim()
            .chars()
            .take(limits::GAME)
            .collect();
        if name.is_empty() || self.games.len() >= limits::GAMES {
            return;
        }
        if !self
            .games
            .iter()
            .any(|g| g.to_lowercase() == name.to_lowercase())
        {
            self.games.push(name);
        }
        self.game.update(cx, |s, cx| s.set_value("", window, cx));
        cx.notify();
    }

    fn add_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx));
        self._subs.push(cx.subscribe_in(
            &input,
            window,
            |_: &mut Self, _, _: &InputEvent, _, cx| cx.notify(),
        ));
        self.questions.push(input);
        cx.notify();
    }

    /// `teamDraftProblems`: (name, tag, description, games, questions).
    fn problems(&self, cx: &gpui::App) -> [Option<&'static str>; 5] {
        let name = self.name.read(cx).value().trim().chars().count();
        let tag = normalise_tag(&self.tag.read(cx).value());
        [
            (!(limits::NAME_MIN..=limits::NAME_MAX).contains(&name)).then_some("name_length"),
            (!tag_ok(&tag)).then_some("tag_format"),
            (self.description.read(cx).value().chars().count() > limits::DESCRIPTION)
                .then_some("description_length"),
            (self.games.len() > limits::GAMES).then_some("games_count"),
            self.questions
                .iter()
                .any(|q| q.read(cx).value().chars().count() > limits::QUESTION)
                .then_some("question_length"),
        ]
    }

    /// `bodyOf`
    fn body(&self, cx: &gpui::App) -> Value {
        let before = self.original.as_ref();
        let limits = self.limits();
        let questions: Vec<String> = self
            .questions
            .iter()
            .map(|q| q.read(cx).value().trim().to_owned())
            .filter(|q| !q.is_empty())
            .take(limits.questions.max(0) as usize)
            .collect();
        let mut body = json!({
            "name": self.name.read(cx).value().trim(),
            "tag": normalise_tag(&self.tag.read(cx).value()),
            "description": self.description.read(cx).value().trim(),
            "games": self.games,
            "region": self.region,
            "languages": self.languages,
            "recruiting": {
                "open": self.open,
                "games": self.games,
                "note": self.note.read(cx).value().trim(),
                "questions": questions,
            },
        });
        let mut remove: Vec<&str> = vec![];
        let old_crest = before
            .and_then(|t| t.get("crest"))
            .and_then(Crest::from_value);
        if crest_changed(old_crest.as_ref(), &self.crest) {
            body["crest"] = self.crest.to_value();
        }
        let old_server = before
            .and_then(|t| kit::js(t, "server"))
            .unwrap_or_default();
        if !self.server.is_empty() && self.server != old_server {
            body["server"] = json!(self.server);
        }
        let old_logo = file_id(before.and_then(|t| t.get("logo")));
        if let Some(l) = &self.logo
            && Some(l) != old_logo.as_ref()
        {
            body["logo"] = json!(l);
        }
        let old_banner = file_id(before.and_then(|t| t.get("banner")));
        if let Some(b) = &self.banner
            && Some(b) != old_banner.as_ref()
        {
            body["banner"] = json!(b);
        }
        if old_logo.is_some() && self.logo.is_none() {
            remove.push("Logo");
        }
        if old_banner.is_some() && self.banner.is_none() {
            remove.push("Banner");
        }
        if !self.tag_colour.is_empty() && limits.tag_colour {
            body["tag_colour"] = json!(self.tag_colour);
        }
        if before
            .and_then(|t| kit::js(t, "tag_colour"))
            .is_some_and(|c| !c.is_empty())
            && self.tag_colour.is_empty()
        {
            remove.push("TagColour");
        }
        if !remove.is_empty() {
            body["remove"] = json!(remove);
        }
        body
    }

    /// Whether something in `step` needs a look before the team can be saved.
    fn step_wrong(&self, step: usize, cx: &gpui::App) -> bool {
        (step == 0 && self.server.is_empty())
            || self
                .problems(cx)
                .iter()
                .zip(PROBLEM_STEPS)
                .any(|(problem, at)| at == step && problem.is_some())
    }

    fn go_step(&mut self, step: usize, cx: &mut Context<Self>) {
        self.step = step.min(LAST_STEP);
        self.reached = self.reached.max(self.step);
        self.tried = false;
        self.scroll.set_offset(gpui::point(px(0.), px(0.)));
        cx.notify();
    }

    fn next_step(&mut self, cx: &mut Context<Self>) {
        if self.step_wrong(self.step, cx) {
            self.tried = true;
            cx.notify();
        } else {
            self.go_step(self.step + 1, cx);
        }
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        self.tried = true;
        let wrong = (0..=LAST_STEP).find(|s| self.step_wrong(*s, cx));
        if wrong.is_some() || self.pending || self.uploading {
            // the first step with something to fix opens
            if let Some(step) = wrong {
                self.go_step(step, cx);
                self.tried = true;
            }
            cx.notify();
            return;
        }
        self.pending = true;
        self.error = None;
        let body = self.body(cx);
        let edit = self
            .original
            .as_ref()
            .and_then(|t| kit::js(t, "_id"))
            .map(str::to_owned);
        cx.notify();
        kit::load(
            &self.state,
            cx,
            move |api| async move {
                let saved = match edit {
                    Some(id) => {
                        api.team_edit(&id, &body).await?;
                        id
                    }
                    None => {
                        // `teamApi.create`: what POST /teams takes, then the rest
                        let mut first = body.clone();
                        let mut rest = serde_json::Map::new();
                        if let Some(o) = first.as_object_mut() {
                            o.remove("remove");
                            for k in ["recruiting", "banner", "tag_colour", "tag_badge"] {
                                if let Some(v) = o.remove(k) {
                                    rest.insert(k.into(), v);
                                }
                            }
                        }
                        let team = api.team_create(&first).await?;
                        let team = team
                            .get("team")
                            .filter(|t| t.is_object())
                            .cloned()
                            .unwrap_or(team);
                        let id = kit::js(&team, "_id").unwrap_or_default().to_owned();
                        if !rest.is_empty() && !id.is_empty() {
                            api.team_edit(&id, &Value::Object(rest)).await?;
                        }
                        id
                    }
                };
                Ok::<_, zrzur_core::ApiError>(saved)
            },
            |this: &mut Self, r, cx| {
                this.pending = false;
                match r {
                    Ok(id) => this.saved(id, cx),
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// Picks a picture and uploads it to `banners`.
    fn pick_banner(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.uploading {
            return;
        }
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Upload a picture").into_owned().into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| this.upload_banner(path, cx));
            }
        })
        .detach();
    }

    fn upload_banner(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.banner_problem = None;
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                self.error = Some(e.to_string());
                cx.notify();
                return;
            }
        };
        let Some((mime, ext)) = picture_type(&bytes) else {
            self.banner_problem = Some(
                t("This file is not a picture. Choose a PNG, JPEG, GIF or WebP file.").into_owned(),
            );
            cx.notify();
            return;
        };
        let limit = super::settings::server::layout::upload_limit(self.state.read(cx), "banners");
        if limit > 0 && bytes.len() as u64 > limit {
            self.banner_problem =
                Some(t("This picture is too large. Choose a smaller one.").into_owned());
            cx.notify();
            return;
        }
        let files = self
            .state
            .read(cx)
            .config
            .as_ref()
            .and_then(|c| c.files_url())
            .map(|u| u.to_string())
            .unwrap_or_default();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("banner.{ext}"));
        self.uploading = true;
        self.error = None;
        cx.notify();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.upload(&files, "banners", &name, &bytes, mime).await },
            move |this: &mut Self, r, cx| {
                this.uploading = false;
                match r {
                    Ok(id) => {
                        this.banner = Some(id);
                        this.banner_preview = Some(path);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

/// The picture types the server takes, from the file's first bytes.
fn picture_type(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(("image/png", "png"))
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(("image/jpeg", "jpg"))
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(("image/gif", "gif"))
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(("image/webp", "webp"))
    } else {
        None
    }
}

/// The words of a draft problem (`labels.problem`).
fn problem_label(key: &str) -> String {
    match key {
        "name_length" => t("A team name has 2 to 32 characters."),
        "tag_format" => t("A short name has 2 to 4 letters (A–Z or Arabic) or digits."),
        "description_length" => t("The description is too long."),
        "games_count" => t("A team lists at most 5 games."),
        _ => t("A question has at most 100 characters."),
    }
    .into_owned()
}

/// The section of the row at `y` px; `gone_to` if the list cannot go further
/// than `end` and its heading is under that row.
fn section_at(rows: &[picker::Row], gone_to: &'static str, y: f32, end: f32) -> &'static str {
    let top = ((y / CREST_ROW) + 0.5) as usize;
    let at = |s: &'static str| rows.iter().position(|r| *r == picker::Row::Heading(s));
    if y + 1. >= end && at(gone_to).is_some_and(|row| row >= top) {
        return gone_to;
    }
    rows.iter()
        .take(top + 1)
        .rev()
        .find_map(|r| {
            if let picker::Row::Heading(s) = r {
                Some(*s)
            } else {
                None
            }
        })
        .unwrap_or(gone_to)
}

/// `CrestChoice`: a square choice with a ring when chosen.
fn choice(id: SharedString, chosen: bool, size: f32) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .min_w(px(size))
        .h(px(size))
        .rounded(px(8.))
        .cursor_pointer()
        .border_2()
        .border_color(if chosen {
            tok::accent()
        } else {
            gpui::transparent_black()
        })
        .when(!chosen, |d| d.hover(|d| d.bg(tok::nav_hover())))
}

impl Render for TeamForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.pending_fill {
            self.pending_fill = false;
            self.fill(window, cx);
        }
        let p = super::colors(cx);
        let view = cx.entity();
        let editing = self.team_id.is_some();
        let cancel = || {
            Action::cancel()
                .variant(ActionVariant::Secondary)
                .on_click(|window, cx| {
                    forget(cx);
                    frame::close(window, cx);
                })
        };
        let card = Frame::new("team-form")
            .creation()
            .track_scroll(&self.scroll);
        if self.loading || (editing && self.original.is_none()) {
            let mut card = card
                .title(
                    if editing {
                        t("Edit team")
                    } else {
                        t("Create a team")
                    }
                    .into_owned(),
                )
                .action(cancel());
            if self.loading {
                card = card.child(
                    v_flex()
                        .w_full()
                        .items_center()
                        .py(px(36.))
                        .child(kit::progress()),
                );
            } else if let Some(e) = &self.error {
                card = card.child(problem(e));
            }
            return card;
        }
        let body = self.render_form(window, cx, &p, &view);
        let step = self.step;
        let (title, line) = match step {
            0 => (
                t("What is your team called?"),
                t("Its name and its home server."),
            ),
            DESIGN_STEP => (
                t("How should your crest look?"),
                t("Pick a symbol, then a shape and a colour."),
            ),
            2 => (
                t("What is your team about?"),
                t("Games, region and languages."),
            ),
            _ => (
                t("Are you looking for players?"),
                t("Players can apply from the team's page."),
            ),
        };
        let v = view.clone();
        let mut card = card
            .title(title.into_owned())
            .description(line.into_owned())
            .steps(event_parts::steps_line(
                &p,
                vec![
                    t("Name").into_owned(),
                    t("Design").into_owned(),
                    t("About the team").into_owned(),
                    t("Recruiting").into_owned(),
                ],
                step,
                self.reached,
                move |to, _, cx| v.update(cx, |f, cx| f.go_step(to, cx)),
            ))
            .disabled(self.pending)
            .error(self.error.clone())
            .child(body);
        let on = |f: fn(&mut Self, &mut Context<Self>)| {
            let v = view.clone();
            move |_: &mut Window, cx: &mut gpui::App| v.update(cx, f)
        };
        if step > 0 {
            card = card.action(
                Action::new(t("Back").into_owned())
                    .variant(ActionVariant::Text)
                    .start()
                    .on_click(on(|f, cx| f.go_step(f.step.saturating_sub(1), cx))),
            );
        }
        card.action(cancel()).action(if step < LAST_STEP {
            Action::new(t("Next").into_owned()).on_click(on(Self::next_step))
        } else {
            Action::new(if editing { t("Save") } else { t("Create team") }.into_owned())
                .loading(self.pending)
                .disabled(self.uploading)
                .on_click(on(Self::submit))
        })
    }
}

impl TeamForm {
    fn render_form(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        p: &crate::theme::Palette,
        view: &Entity<Self>,
    ) -> AnyElement {
        let limits = self.limits();
        let problems = self.problems(cx);
        let s = self.state.read(cx);
        let original = self.original.as_ref();

        // the crest maker
        let logo_url = self
            .logo
            .as_ref()
            .and_then(|_| original.and_then(|t| crest::team_file(s, t, "logo", "icons")));
        let name_now = self.name.read(cx).value().to_string();
        // a team's own picture stands in for the crest until it is let go
        let own_picture = self.logo.is_some().then(|| {
            let v = view.clone();
            v_flex()
                .w_full()
                .items_center()
                .gap(px(8.))
                .child(super::frame::square_avatar(
                    logo_url,
                    if name_now.is_empty() { "?" } else { &name_now },
                    96.,
                ))
                .child(
                    parts::button(
                        p,
                        "team-logo-remove",
                        t("Use a crest instead").into_owned(),
                        Variant::Text,
                    )
                    .on_click(move |_, _, cx| {
                        v.update(cx, |this, cx| {
                            this.logo = None;
                            cx.notify();
                        })
                    }),
                )
        });
        let mut shapes = div()
            .flex()
            .flex_wrap()
            .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
            .gap(px(4.));
        for (shape, ..) in crest::shapes() {
            let chosen = self.crest.shape == *shape;
            // a frame the symbol gets too small on is not offered
            if !chosen && !crest::suits(&self.crest.symbol, shape) {
                continue;
            }
            let v = view.clone();
            shapes = shapes.child(
                choice(
                    SharedString::from(format!("team-crest-shape-{shape}")),
                    chosen,
                    56.,
                )
                .child(crest::crest(
                    &Crest {
                        shape: (*shape).to_owned(),
                        ..self.crest.clone()
                    },
                    48.,
                ))
                .on_click(move |_, _, cx| {
                    v.update(cx, |this, cx| {
                        this.crest.shape = (*shape).to_owned();
                        cx.notify();
                    })
                }),
            );
        }
        let v = view.clone();
        // how the names are written: the words on the crest, not the app
        let written = picker::writings()
            .into_iter()
            .find(|w| w.0 == self.crest_writing)
            .map(|w| w.1)
            .unwrap_or_default();
        let w = view.clone();
        let writing = parts::select(
            p,
            "team-crest-writing",
            written,
            event_parts::HALF,
            move |mut menu, _, _| {
                for (id, name) in picker::writings() {
                    let w = w.clone();
                    menu = menu.item(SelectItem::new(name).on_click(move |_, _, cx| {
                        w.update(cx, |this, cx| {
                            this.write_crest(id);
                            cx.notify();
                        })
                    }));
                }
                menu
            },
        );
        // the section in sight; choosing one brings the list to it
        let collection = parts::select(
            p,
            "team-crest-set",
            picker::title(self.section_in_sight()).into_owned(),
            event_parts::HALF,
            move |mut menu, _, _| {
                for section in picker::SECTIONS {
                    let v = v.clone();
                    menu = menu.item(
                        SelectItem::new(picker::title(section).into_owned()).on_click(
                            move |_, window, cx| {
                                v.update(cx, |this, cx| this.go_section(section, window, cx));
                            },
                        ),
                    );
                }
                menu
            },
        );
        let room = design_room(f32::from(window.viewport_size().height));
        let symbols: AnyElement = if self.crest_rows.is_empty() {
            div()
                .h(px(room - DESIGN_SELECTS))
                .flex()
                .items_center()
                .justify_center()
                .text_color(p.fg_muted)
                .child(t("Nothing found").into_owned())
                .into_any_element()
        } else {
            gpui::uniform_list(
                "team-crest-list",
                self.crest_rows.len(),
                cx.processor(|this: &mut Self, range: std::ops::Range<usize>, _, cx| {
                    let p = super::colors(cx);
                    let rows = range
                        .filter_map(|ix| this.crest_row(ix, &p, cx))
                        .collect::<Vec<_>>();
                    // their pictures in the app's bounded cache
                    crate::image_cache::held_rows(rows, cx)
                }),
            )
            .track_scroll(&self.crest_scroll)
            .h(px(room - DESIGN_SELECTS))
            .into_any_element()
        };
        let swatches = |accent: bool| {
            let mut row = div()
                .flex()
                .flex_wrap()
                .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
                .gap(px(8.))
                .items_center();
            if accent {
                let v = view.clone();
                let chosen = self.crest.accent.is_none();
                row = row.child(
                    choice("team-crest-accent-auto".into(), chosen, 36.)
                        .px(px(8.))
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(t_ctx("crest colour", "Automatic").into_owned())
                        .on_click(move |_, _, cx| {
                            v.update(cx, |this, cx| {
                                this.crest.accent = None;
                                cx.notify();
                            })
                        }),
                );
            }
            for colour in data::COLOURS {
                let chosen = if accent {
                    self.crest.accent.as_deref() == Some(*colour)
                } else {
                    self.crest.colour == *colour
                };
                // a second colour that cannot be seen on the first is not offered
                if accent && !chosen && !crest::colours_suit(&self.crest.colour, colour) {
                    continue;
                }
                let dark = matches!(*colour, "obsidian" | "night");
                let v = view.clone();
                row = row.child(
                    div()
                        .id(SharedString::from(format!(
                            "team-crest-{}-{colour}",
                            if accent { "accent" } else { "colour" }
                        )))
                        .size(px(36.))
                        .rounded_full()
                        .cursor_pointer()
                        .when(!chosen, |d| {
                            d.hover(|d| d.border_color(tok::fg_primary().opacity(0.6)))
                        })
                        .bg(crest::colour_flat(colour))
                        .border_2()
                        .border_color(match (chosen, dark) {
                            (true, _) => tok::fg_primary(),
                            // the darkest ones would be lost on the card
                            (_, true) => tok::fg_primary().opacity(0.22),
                            _ => gpui::transparent_black(),
                        })
                        .on_click(move |_, _, cx| {
                            v.update(cx, |this, cx| {
                                if accent {
                                    this.crest.accent = Some((*colour).to_owned());
                                } else {
                                    this.crest.colour = (*colour).to_owned();
                                    if this
                                        .crest
                                        .accent
                                        .as_deref()
                                        .is_some_and(|a| !crest::colours_suit(colour, a))
                                    {
                                        this.crest.accent = None;
                                    }
                                }
                                cx.notify();
                            })
                        }),
                );
            }
            row
        };
        // the crest stays over whichever part is open
        let tabs = hrow().w_full().gap(px(4.)).children(
            [
                (Part::Symbol, "symbol", t("Symbol")),
                (Part::Shape, "shape", t("Shape")),
                (Part::Colour, "colour", t("Colour")),
            ]
            .map(|(part, id, word)| {
                let v = view.clone();
                let chosen = self.crest_part == part;
                choice(
                    SharedString::from(format!("team-crest-part-{id}")),
                    chosen,
                    36.,
                )
                .flex_1()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if chosen {
                    tok::fg_primary()
                } else {
                    tok::fg_secondary()
                })
                .child(word.into_owned())
                .on_click(move |_, _, cx| {
                    v.update(cx, |this, cx| {
                        this.crest_part = part;
                        cx.notify();
                    })
                })
            }),
        );
        let beside: AnyElement = if self.crest_part == Part::Symbol {
            fields::field("team-crest-search", &self.crest_search)
                .card()
                .render(window, cx)
                .into_any_element()
        } else {
            // the team as people will see it
            // as tall as the search, so the tabs stay where they are
            kit::start(
                div()
                    .w_full()
                    .h(px(44.))
                    .pt(px(8.))
                    .truncate()
                    .text_size(px(20.))
                    .line_height(px(28.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.header_primary),
            )
            .child(kit::auto_dir(&name_now))
            .into_any_element()
        };
        let part = match self.crest_part {
            Part::Symbol => v_flex()
                .child(
                    hrow()
                        .w_full()
                        .h(px(DESIGN_SELECTS))
                        .items_start()
                        .gap(px(16.))
                        .child(
                            event_parts::labelled(p, t("Section").into_owned(), false, collection)
                                .w(px(event_parts::half())),
                        )
                        .child(
                            event_parts::labelled(
                                p,
                                t_ctx("crest writing", "Names written in").into_owned(),
                                false,
                                writing,
                            )
                            .w(px(event_parts::half())),
                        ),
                )
                .child(symbols),
            Part::Shape => v_flex().child(shapes),
            Part::Colour => v_flex()
                .gap(px(16.))
                .child(event_parts::labelled(
                    p,
                    t("Colour").into_owned(),
                    false,
                    swatches(false),
                ))
                .child(event_parts::labelled(
                    p,
                    t("Second colour").into_owned(),
                    false,
                    swatches(true),
                )),
        };
        let design = match own_picture {
            Some(picture) => picture,
            None => v_flex()
                .w_full()
                .gap(px(DESIGN_GAP))
                .child(
                    hrow()
                        .w_full()
                        .h(px(DESIGN_CREST))
                        .items_center()
                        .gap(px(16.))
                        .child(
                            div()
                                .flex_none()
                                .child(crest::crest(&self.crest, DESIGN_CREST)),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap(px(12.))
                                .child(tabs)
                                .child(beside),
                        ),
                )
                .child(part.w_full().h(px(room))),
        };

        // the home server
        let me = s.store.me.clone().unwrap_or_default();
        let locked = self.locked();
        let mut servers: Vec<(String, String)> = match original
            .and_then(|t| t.get("home"))
            .filter(|h| !h.is_null())
        {
            Some(home) => vec![(
                kit::js(home, "_id").unwrap_or_default().to_owned(),
                kit::js(home, "name").unwrap_or_default().to_owned(),
            )],
            None => s
                .store
                .servers
                .values()
                .filter(|sv| sv.owner == me)
                .map(|sv| (sv.id.clone(), sv.name.clone()))
                .collect(),
        };
        servers.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
        let server_label = servers
            .iter()
            .find(|(id, _)| *id == self.server)
            .map(|(_, n)| n.clone())
            .unwrap_or_else(|| t("Choose a server").into_owned());
        let home_missing = self.server.is_empty();
        let v = view.clone();
        let server_select = if locked {
            div()
                .h(px(40.))
                .px(px(12.))
                .flex()
                .items_center()
                .rounded(px(crate::ui::kit::shape::field()))
                .border_1()
                .border_color(tok::border_strong())
                .opacity(0.6)
                .child(kit::auto_dir(&server_label))
                .into_any_element()
        } else {
            parts::select(
                p,
                "team-field-server",
                server_label,
                event_parts::WIDE,
                move |mut menu, _, _| {
                    for (id, name) in &servers {
                        let (v, id) = (v.clone(), id.clone());
                        menu =
                            menu.item(SelectItem::new(name.clone()).on_click(move |_, _, cx| {
                                let id = id.clone();
                                v.update(cx, |this, cx| {
                                    this.server = id;
                                    cx.notify();
                                })
                            }));
                    }
                    menu
                },
            )
        };
        let server_note = if self.tried && home_missing {
            kit::start(div().text_size(px(12.)).text_color(tok::danger()).child(
                crate::ui::dir_text::says(t("Choose the server your team belongs to.")),
            ))
        } else if locked {
            kit::start(div().text_size(px(12.)).text_color(tok::fg_muted()).child(
                crate::ui::dir_text::says(t("A team belongs to its server and stays with it.")),
            ))
        } else {
            kit::start(div().text_size(px(12.)).text_color(tok::fg_muted()).child(
                crate::ui::dir_text::says(t(
                    "Only a server's owner can make a team for it, one team per server.",
                )),
            ))
        };

        let tag_text = self.tag.read(cx).value().to_string();
        let name_problem = if self.tried { problems[0] } else { None };
        let tag_problem = if self.tried || !tag_text.is_empty() {
            problems[1]
        } else {
            None
        };
        let identity = v_flex()
            .w_full()
            .gap(px(16.))
            .child(
                hrow()
                    .w_full()
                    .items_start()
                    .gap(px(16.))
                    .child(
                        div().flex_1().min_w_0().child(
                            fields::field("team-field-name", &self.name)
                                .label(t("Team name").into_owned())
                                .card()
                                .counter(limits::NAME_MAX)
                                .invalid(name_problem.is_some())
                                .pipe_helper(name_problem.map(problem_label))
                                .render(window, cx),
                        ),
                    )
                    .child(
                        div().flex_none().w(px(event_parts::half())).child(
                            fields::field("team-field-tag", &self.tag)
                                .label(t("Short name").into_owned())
                                .card()
                                .invalid(tag_problem.is_some())
                                .helper(match tag_problem {
                                    Some(k) => problem_label(k),
                                    None => t("Shown in tournament brackets. Not the server tag.")
                                        .into_owned(),
                                })
                                .render(window, cx),
                        ),
                    ),
            )
            .child(
                v_flex()
                    .gap(px(8.))
                    .child(event_parts::label(p, t("Home server").into_owned(), false))
                    .child(server_select)
                    .child(server_note),
            );

        // the banner
        let mut banner_box = v_flex().w_full().gap(px(8.)).child(event_parts::label(
            p,
            t("Banner").into_owned(),
            false,
        ));
        if limits.banner {
            let preview: Option<AnyElement> = match (&self.banner_preview, &self.banner) {
                (Some(path), _) => Some(
                    img(path.clone())
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .into_any_element(),
                ),
                (None, Some(_)) => original
                    .and_then(|t| crest::team_file(s, t, "banner", "banners"))
                    .map(|u| {
                        img(u)
                            .size_full()
                            .object_fit(ObjectFit::Cover)
                            .into_any_element()
                    }),
                _ => None,
            };
            if let Some(pic) = preview {
                banner_box = banner_box.child(
                    div()
                        .h(px(120.))
                        .w_full()
                        .rounded(px(12.))
                        .overflow_hidden()
                        .child(pic),
                );
            }
            let (v1, v2) = (view.clone(), view.clone());
            banner_box = banner_box.child(
                hrow()
                    .gap(px(8.))
                    .items_center()
                    .child(
                        parts::button(
                            p,
                            "team-banner-upload",
                            if self.uploading {
                                t("Uploading…")
                            } else {
                                t("Upload banner")
                            }
                            .into_owned(),
                            Variant::Tonal,
                        )
                        .child(icon("upload-simple", 16., tok::fg_primary()))
                        .flex_row_reverse()
                        .when(self.uploading, |d| d.opacity(0.5))
                        .on_click(move |_, window, cx| {
                            v1.update(cx, |this, cx| this.pick_banner(window, cx))
                        }),
                    )
                    .when(self.banner.is_some(), |d| {
                        d.child(
                            parts::button(
                                p,
                                "team-banner-remove",
                                t("Remove").into_owned(),
                                Variant::Text,
                            )
                            .on_click(move |_, _, cx| {
                                v2.update(cx, |this, cx| {
                                    this.banner = None;
                                    this.banner_preview = None;
                                    cx.notify();
                                })
                            }),
                        )
                    }),
            );
            if let Some(e) = &self.banner_problem {
                banner_box = banner_box.child(kit::start(
                    div()
                        .text_size(px(12.))
                        .text_color(tok::danger())
                        .child(e.clone()),
                ));
            }
        } else if let Some(team) = original {
            banner_box = banner_box.child(level_lock(&self.state, Some(team), lock_wings(team)));
        } else {
            banner_box = banner_box.child(note(super::tf(
                "{0, plural, one {A banner comes with # Wing on the team, or a home server with Wings. Without one, Discover draws one from the team colour.} other {A banner comes with # Wings on the team, or a home server with Wings. Without one, Discover draws one from the team colour.}}",
                &[kit::n(2)],
            )));
        }

        // about
        let mut chips = div()
            .flex()
            .flex_wrap()
            .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
            .gap(px(6.));
        for g in &self.games {
            let v = view.clone();
            let name = g.clone();
            chips = chips.child(
                hrow()
                    .gap(px(4.))
                    .items_center()
                    .min_h(px(24.))
                    .pl(px(8.))
                    .pr(px(4.))
                    .rounded(px(999.))
                    .border_1()
                    .border_color(tok::border_strong())
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(kit::auto_dir(g))
                    .child(
                        div()
                            .id(SharedString::from(format!("team-game-remove-{g}")))
                            .rounded(px(4.)) // (lane buttons) no icon in a circle
                            .cursor_pointer()
                            .hover(|d| d.bg(tok::nav_hover()))
                            .tooltip({
                                let label = super::tf("Remove {0}", &[kit::s(g.clone())]);
                                move |window, cx| {
                                    crate::ui::kit::tooltip::tooltip(label.clone())(window, cx)
                                }
                            })
                            .child(icon("x", 14., tok::fg_muted()))
                            .on_click(move |_, _, cx| {
                                let name = name.clone();
                                v.update(cx, |this, cx| {
                                    this.games.retain(|x| *x != name);
                                    cx.notify();
                                })
                            }),
                    ),
            );
        }
        let v = view.clone();
        let game_row = (self.games.len() < limits::GAMES).then(|| {
            hrow()
                .gap(px(8.))
                .items_end()
                .child(
                    div().flex_1().min_w_0().child(
                        fields::field("team-game-add", &self.game)
                            .card()
                            .counter(limits::GAME)
                            .render(window, cx),
                    ),
                )
                .child(
                    parts::button(
                        p,
                        "team-game-add-button",
                        t("Add").into_owned(),
                        Variant::Tonal,
                    )
                    .h(px(44.))
                    .on_click(move |_, window, cx| {
                        v.update(cx, |this, cx| this.add_game(window, cx))
                    }),
                )
        });
        let v = view.clone();
        let region_select = parts::select(
            p,
            "team-field-region",
            region_label(&self.region),
            event_parts::WIDE,
            move |mut menu, _, _| {
                for r in REGIONS {
                    let v = v.clone();
                    menu = menu.item(SelectItem::new(region_label(r)).on_click(move |_, _, cx| {
                        v.update(cx, |this, cx| {
                            this.region = (*r).to_owned();
                            cx.notify();
                        })
                    }));
                }
                menu
            },
        );
        let mut langs = div()
            .flex()
            .flex_wrap()
            .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
            .gap(px(6.));
        for code in PLAY_LANGUAGES {
            let on = self.languages.iter().any(|l| l == code);
            let v = view.clone();
            langs = langs.child(
                div()
                    .id(SharedString::from(format!("team-language-{code}")))
                    .min_h(px(28.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded(px(999.))
                    .cursor_pointer()
                    .border_1()
                    .border_color(if on {
                        tok::accent()
                    } else {
                        tok::border_strong()
                    })
                    .when(on, |d| d.bg(tok::accent_14()))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if on {
                        tok::fg_primary()
                    } else {
                        tok::fg_secondary()
                    })
                    .child(super::language_names::language_name(code))
                    .on_click(move |_, _, cx| {
                        v.update(cx, |this, cx| {
                            if let Some(i) = this.languages.iter().position(|l| l == code) {
                                this.languages.remove(i);
                            } else {
                                this.languages.push((*code).to_owned());
                            }
                            cx.notify();
                        })
                    }),
            );
        }
        let written = self.description.read(cx).value().chars().count();
        let about = v_flex()
            .w_full()
            .gap(px(16.))
            .child(event_parts::text_part(
                p,
                t("Description").into_owned(),
                false,
                (written, limits::DESCRIPTION),
                super::kit::text_field::textarea_field(
                    "team-field-description",
                    &self.description,
                    super::kit::text_field::FieldLook::default()
                        .invalid(problems[2].is_some() || written > limits::DESCRIPTION),
                    window,
                    cx,
                ),
                problems[2].map(problem_label),
            ))
            .child(
                v_flex()
                    .gap(px(8.))
                    .child(event_parts::label(p, t("Games").into_owned(), false))
                    .when(!self.games.is_empty(), |d| d.child(chips))
                    .children(game_row)
                    .child(kit::start(
                        div().text_size(px(12.)).text_color(tok::fg_muted()).child(
                            crate::ui::dir_text::says(super::tf(
                                "{0, plural, one {Up to # game.} other {Up to # games.}}",
                                &[kit::n(limits::GAMES as i64)],
                            )),
                        ),
                    )),
            )
            .child(
                v_flex()
                    .gap(px(8.))
                    .child(event_parts::label(p, t("Region").into_owned(), false))
                    .child(region_select),
            )
            .child(
                v_flex()
                    .gap(px(8.))
                    .child(event_parts::label(p, t("Languages").into_owned(), false))
                    .child(langs),
            );

        // recruiting
        let v = view.clone();
        let mut recruiting = v_flex().w_full().gap(px(16.)).child(switch_box(
            p,
            "team-field-open",
            None,
            t("Open for applications").into_owned(),
            t("The team shows in \"Recruiting now\" on Discover, and players can apply from its page.").into_owned(),
            self.open,
            move |on, _, cx| {
                v.update(cx, |this, cx| {
                    this.open = on;
                    cx.notify();
                })
            },
        ));
        if self.open {
            recruiting = recruiting.child(
                fields::field("team-field-note", &self.note)
                    .label(t("Note for players (optional)").into_owned())
                    .card()
                    .counter(limits::NOTE)
                    .render(window, cx),
            );
            for (i, q) in self.questions.iter().enumerate() {
                let v = view.clone();
                let long = q.read(cx).value().chars().count() > limits::QUESTION;
                recruiting = recruiting.child(
                    hrow()
                        .gap(px(8.))
                        .items_end()
                        .child(
                            div().flex_1().min_w_0().child(
                                fields::field(SharedString::from(format!("team-question-{i}")), q)
                                    .label(super::tf("Question {0}", &[kit::n(i as i64 + 1)]))
                                    .card()
                                    .counter(limits::QUESTION)
                                    .invalid(long)
                                    .pipe_helper(long.then(|| problem_label("question_length")))
                                    .render(window, cx),
                            ),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("team-question-remove-{i}")))
                                .p(px(8.))
                                .rounded(px(6.))
                                .cursor_pointer()
                                .hover(|d| d.bg(tok::nav_hover()))
                                .tooltip({
                                    let label =
                                        super::tf("Remove question {0}", &[kit::n(i as i64 + 1)]);
                                    move |window, cx| {
                                        crate::ui::kit::tooltip::tooltip(label.clone())(window, cx)
                                    }
                                })
                                .child(icon("x", 16., tok::fg_secondary()))
                                .on_click(move |_, _, cx| {
                                    v.update(cx, |this, cx| {
                                        if i < this.questions.len() {
                                            this.questions.remove(i);
                                        }
                                        cx.notify();
                                    })
                                }),
                        ),
                );
            }
            let mut actions = hrow().gap(px(8.)).items_center().flex_wrap();
            if (self.questions.len() as i64) < limits.questions {
                let v = view.clone();
                actions = actions.child(
                    parts::button(
                        p,
                        "team-question-add",
                        t("Add a question").into_owned(),
                        Variant::Tonal,
                    )
                    .child(icon("plus", 16., tok::fg_primary()))
                    .flex_row_reverse()
                    .on_click(move |_, window, cx| {
                        v.update(cx, |this, cx| this.add_question(window, cx))
                    }),
                );
            }
            if limits.questions < crest::top_limits().questions
                && let Some(team) = original
            {
                actions = actions.child(
                    v_flex()
                        .gap(px(2.))
                        .child(note(super::tf(
                            "{0, plural, one {Up to # question with Wings.} other {Up to # questions with Wings.}}",
                            &[kit::n(crest::top_limits().questions)],
                        )))
                        .child(level_lock(&self.state, Some(team), lock_wings(team))),
                );
            }
            recruiting = recruiting.child(actions);
        }

        let step = self.step;
        let mut out = v_flex()
            .w_full()
            .gap(px(16.))
            .when(step == 0, |d| d.child(identity))
            .when(step == DESIGN_STEP, |d| d.child(design))
            .when(step == 2, |d| d.child(about).child(banner_box))
            .when(step == LAST_STEP, |d| d.child(recruiting));
        if original.is_none() && step == LAST_STEP {
            out = out.child(event_parts::hint(
                p,
                super::tf(
                    "{0, plural, one {You become the captain. A person can be in up to # team.} other {You become the captain. A person can be in up to # teams.}}",
                    &[kit::n(limits::TEAMS_PER_USER)],
                ),
            ));
        }
        out.into_any_element()
    }
}

/// The Wings of the first level (`teamLevelWings(unlockLevel(…))`), 2 by default.
fn lock_wings(team: &Value) -> i64 {
    team.get("levels")
        .and_then(|l| l.as_array())
        .and_then(|l| l.first())
        .and_then(|l| l.get("wings"))
        .and_then(|w| w.as_i64())
        .unwrap_or(2)
}

/// A field's helper line only when there is one.
trait PipeHelper {
    fn pipe_helper(self, helper: Option<String>) -> Self;
}

impl PipeHelper for fields::Field {
    fn pipe_helper(self, helper: Option<String>) -> Self {
        match helper {
            Some(h) => self.helper(h),
            None => self,
        }
    }
}

#[cfg(test)]
mod crest_symbol_tests {
    use super::*;

    /// The design step fits its card, so only the symbol list scrolls.
    #[test]
    fn the_design_fits_the_card() {
        for viewport in [700., 768., 808., 860., 1080., 1440.] {
            let card = f32::min(viewport - 96., frame::CREATION_HEIGHT);
            let room = design_room(viewport);
            assert!(
                DESIGN_AROUND + DESIGN_CREST + DESIGN_GAP + room <= card + 0.1,
                "{viewport}"
            );
            // three rows of symbols or more, and every shape
            assert!(room - DESIGN_SELECTS >= CREST_ROW * 2., "{viewport}");
            assert!(room >= 180., "{viewport}");
        }
    }

    #[test]
    fn the_section_in_sight_is_named() {
        let rows = picker::rows("", None);
        let row = |s| {
            rows.iter()
                .position(|r| *r == picker::Row::Heading(s))
                .unwrap() as f32
                * CREST_ROW
        };
        let end = rows.len() as f32 * CREST_ROW - 300.;
        assert_eq!(section_at(&rows, "arabian", 0., end), "arabian");
        assert_eq!(section_at(&rows, "arabian", row("ghouta"), end), "ghouta");
        assert_eq!(
            section_at(&rows, "ghouta", row("ghouta") + 200., end),
            "ghouta"
        );
        // a search leaves the sections it found
        let found = picker::rows("jordan", None);
        assert_eq!(section_at(&found, "arabian", 0., 0.), "arab-flags");
        // the last one cannot reach the top
        assert_eq!(section_at(&rows, "classic", end, end), "classic");
    }

    #[test]
    fn every_crest_part_counts_as_a_change() {
        let saved = Crest::from_value(&serde_json::json!({ "shape": "blade", "symbol": "crossed-swords", "colour": "raspberry" })).unwrap();
        assert!(!crest_changed(Some(&saved), &saved.clone()));
        // a team without a crest sends the form's
        assert!(crest_changed(None, &saved));
        for edit in [
            Crest {
                shape: "round".into(),
                ..saved.clone()
            },
            Crest {
                symbol: "cup".into(),
                ..saved.clone()
            },
            Crest {
                colour: "violet".into(),
                ..saved.clone()
            },
            // the second colour alone (was never sent)
            Crest {
                accent: Some("gold".into()),
                ..saved.clone()
            },
        ] {
            assert!(crest_changed(Some(&saved), &edit), "{edit:?}");
        }
        // and back to "Automatic"
        let with_accent = Crest {
            accent: Some("gold".into()),
            ..saved.clone()
        };
        assert!(crest_changed(Some(&with_accent), &saved));
    }
}
