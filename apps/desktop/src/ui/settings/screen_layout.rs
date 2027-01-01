//! (lane setx) Appearance → Screen layout (`screen-layout`), ported from
//! the web's `settings/user/appearance/ScreenLayoutSettings.tsx`, with the
//! store logic of `state/stores/screenLayoutLogic.ts` (presets, setups,
//! split / move / remove a part) and `ScreenLayout.ts` (saved on this
//! device under the web's key, `<data dir>/state/screenLayout.json`).
//!
//! The frame reads these choices with [`get`]: `ui/screen_parts/` draws
//! the parts and `ui/screens/` the windows (lane gaps: this said "no native
//! backend yet", which stopped being true).

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

use gpui::{
    AnyElement, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px, relative,
};
use gpui_component::{
    Icon,
    input::{InputEvent, InputState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use zrzur_i18n::t;

use super::parts::{self, border_subtle, hrow, row, section, text};
use super::setx_kit::start;
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::colors;

pub const MAX_SETUPS: usize = 6;
pub const MAX_SETUP_NAME: usize = 32;
/// (lane tall, Maher 2026-12-18) one part at least: nothing is forced
pub const MIN_PARTS: usize = 1;
/// (Maher 2026-12-23) rows from top to bottom, parts beside each other in one
pub const MAX_PARTS: usize = 12;
pub const MAX_ROWS: usize = 8;
pub const MAX_CELLS: usize = 4;

/// What a part can show: where I am, a place of its own, the channel list,
/// the members, the call (people and buttons), the call's stage (shared
/// screen, tiles and buttons), the call's chat, the mentions, the channels
/// in one line; then the widgets (`screen_parts/widgets.rs`).
pub const PART_KINDS: [&str; 16] = [
    "here",
    "place",
    "channels",
    "members",
    "call",
    "stage",
    "callchat",
    "mentions",
    "chips",
    "clock",
    "picture",
    "shortcuts",
    "voice",
    "friends",
    "chats",
    "events",
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Part {
    pub id: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub size: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub folded: bool,
    /// Stands in the row of the part before it (`screen_parts/grid.rs`)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub beside: bool,
    /// Its share of the row's width (of 100)
    #[serde(default = "whole", skip_serializing_if = "is_whole")]
    pub wide: f64,
    /// The places of a shortcuts part
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<String>,
    /// The kept copy a picture part shows
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

fn whole() -> f64 {
    100.
}

fn is_whole(w: &f64) -> bool {
    *w == 100.
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Setup {
    pub id: String,
    pub name: String,
    pub parts: Vec<Part>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// `ScreenLayoutState`
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Layout {
    pub mode: String,
    pub parts: Vec<Part>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub setups: Vec<Setup>,
    /// The ready arrangement in use on a tall screen (`TOWER` by default)
    #[serde(default = "tower")]
    pub arrangement: String,
    /// The parts each arrangement had when it was left (sizes per arrangement)
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub kept: BTreeMap<String, Vec<Part>>,
    /// Remember a layout per screen (the main screen wide, the side one tall)
    #[serde(default = "yes")]
    pub per_screen: bool,
    /// What each screen shows: `WIDE` or an arrangement, by [`screen_key`]
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub screens: BTreeMap<String, String>,
    /// The first switch to tall showed its note
    #[serde(default)]
    pub noted: bool,
    /// The server strip of the tall layout: "top", "bottom" or "off"
    #[serde(default = "top")]
    pub strip: String,
    /// The account card at the bottom of the tall layout
    #[serde(default = "yes")]
    pub account: bool,
}

fn top() -> String {
    "top".into()
}

fn tower() -> String {
    TOWER.into()
}

fn yes() -> bool {
    true
}

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// `partId`
fn part_id() -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    format!(
        "p{}{}",
        radix36(ms),
        radix36(COUNTER.fetch_add(1, AtomicOrdering::Relaxed))
    )
}

fn radix36(mut n: u64) -> String {
    const D: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if n == 0 {
        return "0".into();
    }
    let mut out = Vec::new();
    while n > 0 {
        out.push(D[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

pub fn make(kind: &str, size: f64, path: Option<String>) -> Part {
    Part {
        id: part_id(),
        kind: kind.into(),
        path,
        size,
        folded: false,
        beside: false,
        wide: whole(),
        items: vec![],
        file: None,
    }
}

/// `preset`
pub fn preset(id: &str, second: Option<String>) -> Vec<Part> {
    match id {
        "rooms" => vec![
            make("here", 46., None),
            make("place", 38., second),
            make("members", 16., None),
        ],
        "call" => vec![
            make("members", 18., None),
            make("here", 50., None),
            make("place", 32., second),
        ],
        "stream" => vec![
            make("call", 22., None),
            make("here", 56., None),
            make("channels", 22., None),
        ],
        _ => vec![
            make("channels", 24., None),
            make("here", 52., None),
            make("members", 24., None),
        ],
    }
}

impl Default for Layout {
    fn default() -> Self {
        // (lane screens, Maher 2026-12-15) the channel list keeps its side
        // (beside the rail; the right in Arabic) until an arrangement that
        // moves it is picked: the first parts are the page and the members
        Self {
            mode: "off".into(),
            parts: vec![make("here", 66., None), make("members", 34., None)],
            text: None,
            setups: vec![],
            arrangement: TOWER.into(),
            kept: BTreeMap::new(),
            per_screen: true,
            screens: BTreeMap::new(),
            noted: false,
            strip: top(),
            account: true,
        }
    }
}

// ------------------------------------------------- tall screens (portrait)

/// The ready arrangement that is not a stack of parts: the server strip
/// on top, channel chips, the chat at full width and a slim member column
/// (design 1, Maher 2026-12-18: the default tall arrangement).
pub const TOWER: &str = "tower";
/// Build your own: the parts as the person set them.
pub const OWN: &str = "own";
/// What a screen shows when it keeps the usual (wide) layout.
pub const WIDE: &str = "wide";
/// The ready arrangements, in the order the settings show them.
pub const ARRANGEMENTS: [&str; 6] = [TOWER, "gamer", "two", "streamer", "reader", OWN];
/// The least share (of 100) a row keeps when sizes are cleaned (what it
/// needs in pixels is `grid::least_height`).
pub const MIN_SHARE: f64 = 2.;

/// What a screen's line in "Your screens" says: the monitor's own shape,
/// then, where Zrzur is open (`window_tall`), the window's shape when it
/// differs from the monitor's.
pub fn screen_about(monitor_tall: bool, window_tall: Option<bool>) -> String {
    let shape = if monitor_tall { t("Tall") } else { t("Wide") };
    match window_tall {
        None => shape.into_owned(),
        // on a line of its own: a wrapped right-to-left line keeps its order
        Some(w) if w == monitor_tall => format!("{shape}\n{}", t("Zrzur is open here")),
        Some(true) => format!("{shape}\n{}", t("Zrzur is open here, in a tall window")),
        Some(false) => format!("{shape}\n{}", t("Zrzur is open here, in a wide window")),
    }
}

/// Tall: the window (or screen) is at least 1.2 times as high as wide.
pub fn is_tall(width: f32, height: f32) -> bool {
    width > 0. && height >= width * 1.2
}

/// A monitor as remembered: its size and place on the desktop, so a screen
/// turned on its side is a new entry (and follows the "tall" rule again).
pub fn screen_key(x: i32, y: i32, w: i32, h: i32) -> String {
    format!("{w}x{h}@{x},{y}")
}

/// The parts of a ready arrangement (`second`: a place to keep).
pub fn arrangement_parts(id: &str, second: Option<String>) -> Vec<Part> {
    match id {
        // design 2: the call's stage (shared screen, tiles, buttons) over
        // the call's chat in big text
        // ("where I am" folded under them: one click away)
        "gamer" => vec![
            make("stage", 54., None),
            make("callchat", 40., None),
            Part {
                folded: true,
                ..make("here", 6., None)
            },
        ],
        // design 3: two channels on top of each other
        "two" => vec![make("here", 50., None), make("place", 50., second)],
        // design 4: who speaks, the mentions, then the chat
        "streamer" => vec![
            make("call", 20., None),
            make("mentions", 24., None),
            make("here", 56., None),
        ],
        // design 5: the channel list (forum posts open in place) over the page
        "reader" => vec![make("channels", 34., None), make("here", 66., None)],
        _ => preset("chat", second),
    }
}

/// The arrangement a screen shows, or `None` for the usual wide layout.
/// Off always wins; then what this screen remembers; then the rule
/// (Always, or When the screen is tall).
pub fn effective(l: &Layout, screen: Option<&str>, tall: bool) -> Option<String> {
    if l.mode == "off" {
        return None;
    }
    if l.per_screen
        && let Some(kept) = screen.and_then(|s| l.screens.get(s))
    {
        return (kept != WIDE).then(|| kept.clone());
    }
    (l.mode == "always" || tall).then(|| l.arrangement.clone())
}

/// The shortcut: wide to tall or back on this screen. With Off it turns
/// the layout on first; a screen that is remembered keeps the choice.
pub fn toggle(l: &mut Layout, screen: Option<&str>, tall: bool) {
    let now = effective(l, screen, tall);
    if l.mode == "off" {
        l.mode = "auto".into();
    }
    match screen.filter(|_| l.per_screen) {
        Some(key) => {
            let next = if now.is_some() {
                WIDE.to_owned()
            } else {
                l.arrangement.clone()
            };
            l.screens.insert(key.to_owned(), next);
        }
        None => {
            l.mode = if now.is_some() {
                "off".into()
            } else {
                "always".into()
            };
        }
    }
}

/// Switch to a ready arrangement: the parts (and sizes) of the one left are
/// kept, the one picked comes back as it was left, or fresh.
pub fn apply_arrangement(l: &mut Layout, id: &str) {
    if !ARRANGEMENTS.contains(&id) || l.arrangement == id {
        return;
    }
    let second = l
        .parts
        .iter()
        .find(|x| x.kind == "place")
        .and_then(|x| x.path.clone());
    if l.arrangement != TOWER {
        let old = l.arrangement.clone();
        l.kept.insert(old, l.parts.clone());
    }
    l.arrangement = id.to_owned();
    if id != TOWER {
        l.parts = match l.kept.get(id) {
            Some(kept) => kept.clone(),
            None if id == OWN => l.parts.clone(),
            None => arrangement_parts(id, second),
        };
    }
}

/// Takes a ready arrangement (or the usual layout) for the screen Zrzur is on
pub fn pick(l: &mut Layout, id: &str, screen: Option<&str>) {
    apply_arrangement(l, id);
    if l.mode == "off" {
        l.mode = "auto".into();
    }
    if let Some(key) = screen
        && l.per_screen
        && l.screens.get(key).is_some_and(|v| v != WIDE)
    {
        l.screens.insert(key.to_owned(), id.to_owned());
    }
}

/// Arranging starts on this screen: the tall layout is on there, and the
/// chat tower, which has no parts, becomes "Build your own" with the same
/// things in it. What was built before comes back.
pub fn begin(l: &mut Layout, screen: Option<&str>, tall: bool) {
    if l.arrangement == TOWER {
        let built = l.kept.contains_key(OWN);
        apply_arrangement(l, OWN);
        if !built {
            l.parts = fresh(OWN);
        }
    }
    if effective(l, screen, tall).as_deref() == Some(l.arrangement.as_str()) {
        return;
    }
    if l.mode == "off" {
        l.mode = "auto".into();
    }
    match screen.filter(|_| l.per_screen) {
        Some(key) => {
            l.screens.insert(key.to_owned(), l.arrangement.clone());
        }
        None if !tall => l.mode = "always".into(),
        None => {}
    }
}

/// An arrangement as it is before anyone changes it
pub fn fresh(id: &str) -> Vec<Part> {
    if id == OWN {
        vec![make("chips", 5., None), make("here", 95., None)]
    } else {
        arrangement_parts(id, None)
    }
}

/// The picture copies some arrangement, setup or kept one still shows
pub fn pictures_used() -> std::collections::HashSet<String> {
    let l = get();
    l.parts
        .iter()
        .chain(l.kept.values().flatten())
        .chain(l.setups.iter().flat_map(|s| &s.parts))
        .filter_map(|p| p.file.clone())
        .collect()
}

/// The parts as they may be drawn: known kinds, exactly one "where I am"
/// (first if it was lost), one to twelve parts in at most eight rows, sizes
/// finite and no row under `MIN_SHARE` of the whole.
pub fn clean_parts(mut parts: Vec<Part>) -> Vec<Part> {
    parts.retain(|p| PART_KINDS.contains(&p.kind.as_str()));
    let mut seen = false;
    parts.retain(|p| {
        if p.kind == "here" {
            !std::mem::replace(&mut seen, true)
        } else {
            true
        }
    });
    if !seen {
        parts.insert(0, make("here", 50., None));
    }
    // too many: drop from the end, never "where I am"
    while parts.len() > MAX_PARTS {
        let Some(at) = parts.iter().rposition(|p| p.kind != "here") else {
            break;
        };
        parts.remove(at);
    }
    if parts.len() < MIN_PARTS {
        return preset("chat", None);
    }
    for p in parts.iter_mut() {
        if p.kind != "place" {
            p.path = None;
        }
        if p.kind != "shortcuts" {
            p.items.clear();
        }
        p.items
            .truncate(crate::ui::screen_parts::gallery::MAX_SHORTCUTS);
        if p.kind != "picture"
            || !p
                .file
                .as_deref()
                .is_some_and(crate::ui::screen_parts::widgets::own_file)
        {
            p.file = None;
        }
    }
    crate::ui::screen_parts::grid::tidy(parts)
}

/// `cleanScreenLayout` (the parts of it a saved file needs)
fn clean(mut l: Layout) -> Layout {
    l.mode = match l.mode.as_str() {
        "auto" | "tall" => "auto".into(),
        "always" => "always".into(),
        _ => "off".into(),
    };
    if !matches!(l.text.as_deref(), Some("large" | "larger")) {
        l.text = None;
    }
    l.parts = clean_parts(std::mem::take(&mut l.parts));
    if !ARRANGEMENTS.contains(&l.arrangement.as_str()) {
        l.arrangement = TOWER.into();
    }
    l.kept
        .retain(|id, _| ARRANGEMENTS.contains(&id.as_str()) && id != TOWER);
    for parts in l.kept.values_mut() {
        *parts = clean_parts(std::mem::take(parts));
    }
    l.screens
        .retain(|_, v| v == WIDE || ARRANGEMENTS.contains(&v.as_str()));
    if !matches!(l.strip.as_str(), "top" | "bottom" | "off") {
        l.strip = top();
    }
    l.setups.truncate(MAX_SETUPS);
    for s in l.setups.iter_mut() {
        s.parts = clean_parts(std::mem::take(&mut s.parts));
    }
    l
}

/// The folder the layout is kept in
pub fn folder() -> std::path::PathBuf {
    file()
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_default()
}

fn file() -> std::path::PathBuf {
    // (test builds) `ZRZUR_LAYOUT_FILE`: a layout file of its own, so a test
    // run never changes the person's own arrangement
    if cfg!(debug_assertions)
        && let Some(own) = std::env::var_os("ZRZUR_LAYOUT_FILE").filter(|v| !v.is_empty())
    {
        return own.into();
    }
    crate::session::data_dir()
        .join("state")
        .join("screenLayout.json")
}

static LAYOUT: Mutex<Option<Layout>> = Mutex::new(None);

/// The saved layout (read once from disk).
pub fn get() -> Layout {
    let mut g = LAYOUT.lock();
    g.get_or_insert_with(|| {
        std::fs::read(file())
            .ok()
            .and_then(|b| serde_json::from_slice::<Layout>(&b).ok())
            .map(clean)
            .unwrap_or_default()
    })
    .clone()
}

/// A change on the way (a line under the hand): not written to disk until
/// the next [`change`]
pub fn change_live(f: impl FnOnce(&mut Layout)) {
    let mut l = get();
    f(&mut l);
    *LAYOUT.lock() = Some(clean(l));
}

pub fn set(l: Layout) {
    let l = clean(l);
    if let Ok(json) = serde_json::to_vec_pretty(&l) {
        let path = file();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, json);
    }
    *LAYOUT.lock() = Some(l);
}

pub fn change(f: impl FnOnce(&mut Layout)) {
    let mut l = get();
    f(&mut l);
    set(l);
}

/// `saveSetup`
fn save_setup(l: &mut Layout, name: &str) {
    let clean: String = name.trim().chars().take(MAX_SETUP_NAME).collect();
    if clean.is_empty() {
        return;
    }
    let same = l
        .setups
        .iter()
        .position(|s| s.name.to_lowercase() == clean.to_lowercase());
    let setup = Setup {
        id: same.map(|i| l.setups[i].id.clone()).unwrap_or_else(part_id),
        name: clean,
        parts: l.parts.clone(),
        text: l.text.clone(),
    };
    match same {
        Some(i) => l.setups[i] = setup,
        None if l.setups.len() < MAX_SETUPS => l.setups.push(setup),
        None => {}
    }
}

/// `applySetup`
pub fn apply_setup(l: &mut Layout, id: &str) {
    if let Some(s) = l.setups.iter().find(|s| s.id == id).cloned() {
        // the tower has no parts to show them in
        if l.arrangement == TOWER {
            apply_arrangement(l, OWN);
            for v in l.screens.values_mut().filter(|v| *v == TOWER) {
                *v = OWN.into();
            }
        }
        l.parts = s
            .parts
            .into_iter()
            .map(|p| Part { id: part_id(), ..p })
            .collect();
        l.text = s.text;
    }
}

/// The name of a ready arrangement.
pub fn arrangement_name(id: &str) -> String {
    match id {
        TOWER => t("Chat tower"),
        "gamer" => t("Gamer second screen"),
        "two" => t("Two channels stacked"),
        "streamer" => t("Streamer"),
        "reader" => t("Forum reader"),
        WIDE => t("Usual layout"),
        _ => t("Build your own"),
    }
    .into_owned()
}

pub struct ScreenLayoutPage {
    state: Entity<AppState>,
    draft: Entity<InputState>,
}

impl ScreenLayoutPage {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let draft = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t("Name, such as Stream").into_owned())
        });
        cx.subscribe_in(
            &draft,
            window,
            |this, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { .. } => this.save(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            },
        )
        .detach();
        Self { state, draft }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.draft.read(cx).value().trim().to_owned();
        if name.is_empty() {
            return;
        }
        change(|l| save_setup(l, &name));
        self.draft.update(cx, |d, cx| d.set_value("", window, cx));
        cx.notify();
    }
}

/// A ready arrangement's little tall picture: the rows by their height and
/// the parts in them by their width, on a 9:16 screen.
fn mini_tall(p: &Palette, rows: &[(f64, Vec<f64>)]) -> AnyElement {
    let total: f64 = rows.iter().map(|r| r.0).sum::<f64>().max(1.);
    let mut col = v_flex()
        .w_full()
        .h(px(150.))
        .p(px(4.))
        .gap(px(3.))
        .rounded(px(7.))
        .bg(p.bg_input);
    for (s, cells) in rows {
        let mut line = hrow()
            .w_full()
            .gap(px(3.))
            .h(relative((*s / total) as f32 * 0.94));
        for w in cells {
            line = line.child(
                div()
                    .h_full()
                    .flex_basis(px(0.))
                    .flex_grow(*w as f32)
                    .rounded(px(3.))
                    .bg(crate::ui::frame::tok::border_strong()),
            );
        }
        col = col.child(line);
    }
    col.into_any_element()
}

fn mini_rows(parts: &[Part]) -> Vec<(f64, Vec<f64>)> {
    crate::ui::screen_parts::grid::rows(parts)
        .into_iter()
        .map(|r| (r.size, r.cells.iter().map(|c| c.wide).collect()))
        .collect()
}

/// `iconButton`: 30px, radius 6, muted, hover nav colour; disabled 0.35.
fn icon_btn(
    p: &Palette,
    id: SharedString,
    icon: L,
    disabled: bool,
    on: impl Fn(&mut gpui::App) + 'static,
) -> AnyElement {
    let hover = p.hover;
    let fg = p.fg_primary;
    div()
        .id(id)
        .flex_none()
        .size(px(30.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .text_color(p.fg_muted)
        .when(disabled, |d| d.opacity(0.35))
        .when(!disabled, |d| {
            d.cursor_pointer()
                .hover(move |d| d.bg(hover).text_color(fg))
                .on_click(move |_, _, cx| on(cx))
        })
        .child(Icon::new(icon).size(px(16.)))
        .into_any_element()
}

/// `addButton`: accent text, 14/600, underline on hover.
fn add_btn(
    p: &Palette,
    id: &'static str,
    label: String,
    disabled: bool,
    on: impl Fn(&mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .flex_none()
        .py(px(6.))
        .px(px(2.))
        .text_size(px(14.))
        .line_height(px(20.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.accent_text)
        .when(disabled, |d| d.opacity(0.4))
        .when(!disabled, |d| {
            d.cursor_pointer()
                .hover(|d| d.underline())
                .on_click(move |_, w, cx| on(w, cx))
        })
        .child(label)
        .into_any_element()
}

/// `PartRow`: padding 8/12, gap 10, radius 6, subtle border, card colour.
fn part_row(p: &Palette) -> gpui::Div {
    hrow()
        .w_full()
        .items_center()
        .gap(px(10.))
        .px(px(12.))
        .py(px(8.))
        .mb(px(8.))
        .rounded(px(6.))
        .border_1()
        .border_color(border_subtle())
        .bg(p.card)
}

/// `Note`: 13px muted, 1.5 line height, 4px above and 8 below.
fn note(p: &Palette, s: impl Into<SharedString>) -> gpui::Div {
    start(
        div()
            .mt(px(4.))
            .mb(px(8.))
            .text_size(px(13.))
            .line_height(px(19.5))
            .text_color(p.fg_muted)
            .child(s.into()),
    )
}

impl Render for ScreenLayoutPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // (lane tall) the window's shape and screen as they are now (the
        // settings cover the shell, which reads them otherwise)
        crate::ui::screen_parts::set_window(window, cx);
        let p = colors(cx);
        let l = get();
        let view = cx.entity().downgrade();

        let mode = l.mode.clone();
        let text_size = l.text.clone().unwrap_or_else(|| "normal".into());
        // Tall layout: Off, When the screen is tall, Always (design board,
        // "settings-screen-layout")
        let mut first = section(t("Tall layout"))
            .description(t("For a monitor turned on its side or a window taller than wide. Saved on this device only."))
            .bare()
            .child(parts::choices(
            &p,
            "sl-mode-c",
            "",
            &mode,
            vec![
                ("off".to_owned(), t("Off").into_owned().into(), t("Always the usual layout").into_owned().into()),
                ("auto".to_owned(), t("When the screen is tall").into_owned().into(), t("Switches by itself when you turn it").into_owned().into()),
                ("always".to_owned(), t("Always").into_owned().into(), t("Even on a wide screen").into_owned().into()),
            ],
            {
                let view = view.clone();
                move |m, _, cx| {
                    change(|l| l.mode = m);
                    cx.refresh_windows();
                    let _ = view.update(cx, |_, cx| cx.notify());
                }
            },
        ));
        if l.mode == "auto" {
            first = first.child(note(&p, t("Turn the screen on its side, or make the window taller than wide, and the tall layout appears at once. Turn it back and the usual layout returns.")));
        }

        // Your screens: remember a layout per screen, then each screen
        let here = crate::ui::screen_parts::current_screen();
        let mut screens = section(t("Your screens")).row(
            row("sl-per-screen", t("Remember a layout per screen"))
                .icon(L::Monitor)
                .description(t("The main screen stays wide, the side one tall."))
                .control(parts::toggle(&p, "sl-per-screen-t", l.per_screen, {
                    let view = view.clone();
                    move |on, _, cx| {
                        change(|l| l.per_screen = on);
                        cx.refresh_windows();
                        let _ = view.update(cx, |_, cx| cx.notify());
                    }
                })),
        );
        if l.per_screen {
            for (i, (key, w, h)) in crate::ui::screen_parts::screens(cx).into_iter().enumerate() {
                // the label and icon describe the monitor; the layout a
                // screen shows by itself follows the window's shape where
                // Zrzur is open (said in the line when the two differ)
                let open_here = here.as_deref() == Some(key.as_str());
                let monitor_tall = is_tall(w as f32, h as f32);
                let tall = if open_here {
                    crate::ui::screen_parts::window_tall()
                } else {
                    monitor_tall
                };
                let shown = l.screens.get(&key).cloned().unwrap_or_else(|| {
                    match effective(
                        &Layout {
                            per_screen: false,
                            ..l.clone()
                        },
                        None,
                        tall,
                    ) {
                        Some(a) => a,
                        None => WIDE.to_owned(),
                    }
                });
                let about = screen_about(monitor_tall, open_here.then_some(tall));
                let menu_view = view.clone();
                let menu_key = key.clone();
                let current = shown.clone();
                screens = screens.row(
                    row(
                        SharedString::from(format!("sl-screen-{i}")),
                        crate::ui::tf(
                            "Screen {0} · {1}",
                            &[
                                crate::ui::arg((i + 1).to_string()),
                                crate::ui::arg(crate::ui::dir_text::w_by_h(w, h)),
                            ],
                        ),
                    )
                    .icon(if monitor_tall {
                        L::Smartphone
                    } else {
                        L::Monitor
                    })
                    .description(about)
                    .control(parts::select(
                        &p,
                        SharedString::from(format!("sl-screen-s-{i}")),
                        arrangement_name(&shown),
                        220.,
                        move |mut menu, _, _| {
                            for id in std::iter::once(WIDE).chain(ARRANGEMENTS) {
                                let (k, v) = (menu_key.clone(), menu_view.clone());
                                menu = menu.item(
                                    SelectItem::new(arrangement_name(id))
                                        .checked(current == id)
                                        .on_click(move |_, _, cx| {
                                            change(|l| {
                                                if l.mode == "off" {
                                                    l.mode = "auto".into();
                                                }
                                                if id != WIDE {
                                                    apply_arrangement(l, id);
                                                }
                                                l.screens.insert(k.clone(), id.to_owned());
                                            });
                                            cx.refresh_windows();
                                            let _ = v.update(cx, |_, cx| cx.notify());
                                        }),
                                );
                            }
                            menu
                        },
                    )),
                );
            }
        }

        // Ready arrangement: a small picture of each, the one in use with
        // the accent border
        let accent = p.accent;
        let hover = p.fg_muted;
        let mut grid = hrow().w_full().flex_wrap().items_start().gap(px(12.));
        for id in ARRANGEMENTS {
            // the one built by hand is drawn as it is
            let own = if l.arrangement == OWN {
                Some(&l.parts)
            } else {
                l.kept.get(OWN)
            };
            let sizes: Vec<(f64, Vec<f64>)> = match (id, own) {
                (TOWER, _) => vec![(8., vec![1.]), (6., vec![1.]), (86., vec![1.])],
                (OWN, Some(parts)) => mini_rows(parts),
                _ => mini_rows(&fresh(id)),
            };
            let chosen = l.arrangement == id;
            let view = view.clone();
            let key = here.clone();
            grid = grid.child(
                v_flex()
                    .id(SharedString::from(format!("sl-arr-{id}")))
                    .w(px(132.))
                    .gap(px(8.))
                    .items_center()
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        change(|l| pick(l, id, key.as_deref()));
                        cx.refresh_windows();
                        let _ = view.update(cx, |_, cx| cx.notify());
                    })
                    .child(
                        div()
                            .w(px(96.))
                            .p(px(3.))
                            .rounded(px(10.))
                            .border_2()
                            .border_color(if chosen { accent } else { border_subtle() })
                            .when(!chosen, |d| d.hover(move |d| d.border_color(hover)))
                            .child(mini_tall(&p, &sizes)),
                    )
                    .child(div().text_center().child(text(
                        arrangement_name(id),
                        13.,
                        18.,
                        if chosen {
                            FontWeight::BOLD
                        } else {
                            FontWeight::NORMAL
                        },
                        if chosen { p.fg_primary } else { p.fg_secondary },
                    ))),
            );
        }
        let ready = section(t("Ready arrangement")).bare().child(grid);

        // (lane tall) the frame around the parts: nothing is forced
        let strip_now = l.strip.clone();
        let frame = section(t("Around the parts"))
            .row(
                row("sl-strip", t("Server strip"))
                    .icon(L::Columns2)
                    .description(t("The servers as one line. Hidden, the ☰ button still opens the servers and channels."))
                    .control(parts::segmented(
                        &p,
                        "sl-strip-s",
                        &strip_now,
                        vec![
                            ("top".to_owned(), t("On top").into_owned().into(), None),
                            ("bottom".to_owned(), t("At the bottom").into_owned().into(), None),
                            ("off".to_owned(), t("Hidden").into_owned().into(), None),
                        ],
                        {
                            let view = view.clone();
                            move |v, _, cx| {
                                change(|l| l.strip = v);
                                cx.refresh_windows();
                                let _ = view.update(cx, |_, cx| cx.notify());
                            }
                        },
                    )),
            )
            .row(
                row("sl-account", t("Account bar at the bottom"))
                    .icon(L::CircleUser)
                    .description(t("Your picture, status, microphone and headphones."))
                    .control(parts::toggle(&p, "sl-account-t", l.account, {
                        let view = view.clone();
                        move |on, _, cx| {
                            change(|l| l.account = on);
                            cx.refresh_windows();
                            let _ = view.update(cx, |_, cx| cx.notify());
                        }
                    })),
            );

        // Text size in the parts, and the shortcut
        let sample = match text_size.as_str() {
            "large" => 17.,
            "larger" => 19.,
            _ => 15.,
        };
        let size_row = hrow()
            .w_full()
            .flex_wrap()
            .items_center()
            .gap(px(16.))
            .child(parts::segmented(
                &p,
                "sl-text-s",
                &text_size,
                vec![
                    ("normal".to_owned(), t("Normal").into_owned().into(), None),
                    ("large".to_owned(), t("Large").into_owned().into(), None),
                    ("larger".to_owned(), t("Larger").into_owned().into(), None),
                ],
                {
                    let view = view.clone();
                    move |v, _, cx| {
                        change(|l| l.text = (v != "normal").then_some(v));
                        cx.refresh_windows();
                        let _ = view.update(cx, |_, cx| cx.notify());
                    }
                },
            ))
            .child(start(text(
                t("This is how messages read from afar"),
                sample,
                sample * 1.4,
                FontWeight::NORMAL,
                p.fg_primary,
            )));
        let keys = hrow()
            .items_center()
            .gap(px(6.))
            .child(text(
                t("Toggle wide and tall"),
                13.,
                18.,
                FontWeight::NORMAL,
                p.fg_muted,
            ))
            // always left to right (keys are not text)
            .child(div().flex().flex_row().gap(px(4.)).children(
                crate::ui::screen_parts::TOGGLE_KEYS.iter().map(|k| {
                    div()
                        .px(px(7.))
                        .h(px(22.))
                        .flex()
                        .items_center()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(border_subtle())
                        .bg(p.card)
                        .text_size(px(12.))
                        .text_color(p.fg_secondary)
                        .child(*k)
                }),
            ));
        let sizes = section(t("Text size in the parts"))
            .bare()
            .child(size_row)
            .child(div().pt(px(12.)).child(keys));
        let first = v_flex()
            .w_full()
            .gap(px(24.))
            .child(first.render(&p))
            .child(screens.render(&p))
            .child(sizes.render(&p));

        // Your setups
        let mut setups = section(t("Your setups")).bare().child(note(&p, t("Save the parts as they are now under a name, such as Stream or Moderation, and switch back with one click. Each part's menu lists them too.")));
        for s in &l.setups {
            let (use_id, rm_id) = (s.id.clone(), s.id.clone());
            let (v1, v2) = (view.clone(), view.clone());
            setups = setups.child(
                part_row(&p)
                    .child(
                        Icon::new(L::LayoutGrid)
                            .size(px(16.))
                            .text_color(p.fg_secondary),
                    )
                    .child(
                        crate::ui::settings::parts::text_one(
                            s.name.clone(),
                            14.,
                            20.,
                            FontWeight::BOLD,
                            p.fg_primary,
                        )
                        .truncate(),
                    )
                    .child(div().flex_1())
                    .child(add_btn(
                        &p,
                        "sl-use",
                        t("Use").into_owned(),
                        false,
                        move |_, cx| {
                            change(|l| apply_setup(l, &use_id));
                            let _ = v1.update(cx, |_, cx| cx.notify());
                        },
                    ))
                    .child(icon_btn(
                        &p,
                        SharedString::from(format!("sl-forget-{}", s.id)),
                        L::Trash,
                        false,
                        move |cx| {
                            change(|l| l.setups.retain(|x| x.id != rm_id));
                            let _ = v2.update(cx, |_, cx| cx.notify());
                        },
                    )),
            );
        }
        let draft = self.draft.read(cx).value().trim().to_owned();
        let full = l.setups.len() >= MAX_SETUPS
            && !l
                .setups
                .iter()
                .any(|s| s.name.to_lowercase() == draft.to_lowercase());
        let save_view = view.clone();
        setups = setups.child(
            hrow()
                .w_full()
                .flex_wrap()
                .items_center()
                .gap(px(12.))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(200.))
                        .child(crate::ui::kit::TextField::new(
                            "screen-layout-draft",
                            &self.draft,
                        )),
                )
                .child(add_btn(
                    &p,
                    "sl-save",
                    t("Save the parts as a setup").into_owned(),
                    draft.is_empty() || full,
                    move |w, cx| {
                        let _ = save_view.update(cx, |this, cx| this.save(w, cx));
                    },
                )),
        );
        if l.setups.len() >= MAX_SETUPS {
            setups = setups.child(note(&p, t("Six setups is the most. Forget one to save another, or save under the same name to replace it.")));
        }

        // Arranging by hand, on the window itself
        let st = self.state.clone();
        let arrange = section(t("Arrange it yourself"))
            .description(t("Move and resize every part of Zrzur, put parts beside each other, add widgets such as a clock, a picture or shortcuts."))
            .bare()
            .child(hrow().w_full().child(
                crate::ui::kit::button::Button::new("sl-arrange").size(crate::ui::kit::button::ButtonSize::Md).icon("squares-four").label(t("Arrange Zrzur").into_owned()).on_click(move |_, _, cx| {
                    st.update(cx, |s, cx| s.close_settings(cx));
                    crate::ui::screen_parts::arrange::start(cx);
                }),
            ));
        v_flex()
            .w_full()
            .gap(px(24.))
            .child(first)
            .child(ready.render(&p))
            .child(arrange.render(&p))
            .child(frame.render(&p))
            .child(setups.render(&p))
    }
}

#[cfg(test)]
mod tall_tests {
    use super::*;

    fn on(mode: &str) -> Layout {
        Layout {
            mode: mode.into(),
            ..Layout::default()
        }
    }

    #[test]
    fn a_screen_line_names_the_monitor_not_the_window() {
        // a wide monitor with a tall window on it stays "Wide"
        let wide_tall_window = screen_about(false, Some(true));
        assert!(wide_tall_window.starts_with(&*t("Wide")));
        assert!(wide_tall_window.ends_with(&*t("Zrzur is open here, in a tall window")));
        assert_eq!(
            screen_about(true, Some(true)),
            format!("{}\n{}", t("Tall"), t("Zrzur is open here"))
        );
        assert!(
            screen_about(true, Some(false)).ends_with(&*t("Zrzur is open here, in a wide window"))
        );
        assert_eq!(screen_about(false, None), t("Wide").into_owned());
    }

    #[test]
    fn tall_is_height_over_1_2_width() {
        assert!(is_tall(864., 1536.));
        assert!(is_tall(1000., 1200.));
        assert!(!is_tall(1000., 1199.));
        assert!(!is_tall(1440., 900.));
        assert!(!is_tall(0., 900.));
    }

    #[test]
    fn off_never_shows_and_always_does() {
        assert_eq!(effective(&on("off"), Some("s"), true), None);
        assert_eq!(effective(&on("auto"), Some("s"), false), None);
        assert_eq!(
            effective(&on("auto"), Some("s"), true).as_deref(),
            Some(TOWER)
        );
        assert_eq!(
            effective(&on("always"), Some("s"), false).as_deref(),
            Some(TOWER)
        );
    }

    #[test]
    fn each_screen_remembers_its_own() {
        let mut l = on("auto");
        l.screens.insert("main".into(), WIDE.into());
        l.screens.insert("side".into(), "gamer".into());
        // the main screen stays wide even with a tall window on it
        assert_eq!(effective(&l, Some("main"), true), None);
        // the side one is tall even while the window is wide on it
        assert_eq!(effective(&l, Some("side"), false).as_deref(), Some("gamer"));
        // a screen not yet seen follows the rule
        assert_eq!(effective(&l, Some("new"), true).as_deref(), Some(TOWER));
        // without the memory, the rule alone
        l.per_screen = false;
        assert_eq!(effective(&l, Some("main"), true).as_deref(), Some(TOWER));
    }

    #[test]
    fn the_shortcut_flips_this_screen_only() {
        let mut l = on("off");
        toggle(&mut l, Some("a"), false);
        assert_eq!(l.mode, "auto");
        assert_eq!(effective(&l, Some("a"), false).as_deref(), Some(TOWER));
        assert_eq!(effective(&l, Some("b"), false), None);
        toggle(&mut l, Some("a"), false);
        assert_eq!(effective(&l, Some("a"), true), None);
        // no memory: the whole rule flips
        let mut l = on("auto");
        l.per_screen = false;
        toggle(&mut l, None, true);
        assert_eq!(l.mode, "off");
        toggle(&mut l, None, false);
        assert_eq!(l.mode, "always");
    }

    #[test]
    fn arrangements_keep_their_sizes() {
        let mut l = on("auto");
        apply_arrangement(&mut l, "two");
        assert_eq!(l.arrangement, "two");
        assert_eq!(
            l.parts.iter().map(|p| p.kind.as_str()).collect::<Vec<_>>(),
            ["here", "place"]
        );
        l.parts[0].size = 70.;
        l.parts[1].size = 30.;
        apply_arrangement(&mut l, "gamer");
        assert!(l.parts.iter().any(|p| p.kind == "stage"));
        apply_arrangement(&mut l, "two");
        assert_eq!(l.parts[0].size, 70.);
        // the tower keeps the parts aside, untouched
        apply_arrangement(&mut l, TOWER);
        assert_eq!(l.arrangement, TOWER);
        apply_arrangement(&mut l, "two");
        assert_eq!(l.parts[1].size, 30.);
        // unknown names change nothing
        apply_arrangement(&mut l, "nope");
        assert_eq!(l.arrangement, "two");
    }

    #[test]
    fn every_arrangement_has_one_where_i_am() {
        for id in ARRANGEMENTS {
            let parts = arrangement_parts(id, None);
            assert_eq!(parts.iter().filter(|p| p.kind == "here").count(), 1, "{id}");
            assert!((MIN_PARTS..=MAX_PARTS).contains(&parts.len()), "{id}");
            assert!(
                parts.iter().all(|p| PART_KINDS.contains(&p.kind.as_str())),
                "{id}"
            );
        }
    }

    #[test]
    fn cleaning_keeps_the_part_rules() {
        // two "here", an unknown kind, five parts, a broken size
        let parts = vec![
            make("members", 10., None),
            make("here", 10., None),
            make("weird", 10., None),
            make("here", 10., None),
            make("call", f64::NAN, None),
            make("channels", 0.001, None),
            make("mentions", 500., None),
        ];
        let c = clean_parts(parts);
        assert_eq!(c.iter().filter(|p| p.kind == "here").count(), 1);
        assert!(c.len() <= MAX_PARTS && c.len() >= MIN_PARTS);
        let total: f64 = c.iter().map(|p| p.size).sum();
        assert!((total - 100.).abs() < 1e-6);
        assert!(c.iter().all(|p| p.size >= MIN_SHARE * 0.5));
        // lost "where I am" comes back first; one part becomes a fresh set
        let c = clean_parts(vec![make("members", 50., None)]);
        assert_eq!(c[0].kind, "here");
        assert!(c.len() >= MIN_PARTS);
    }

    #[test]
    fn old_files_read_with_the_new_defaults() {
        let old = r#"{"mode":"auto","parts":[{"id":"a","kind":"here","size":40},{"id":"b","kind":"members","size":60}]}"#;
        let l = clean(serde_json::from_str::<Layout>(old).unwrap());
        assert_eq!(l.arrangement, TOWER);
        assert!(l.per_screen);
        assert!(!l.noted);
        assert_eq!(l.parts.len(), 2);
        assert!(
            l.parts
                .iter()
                .all(|p| !p.beside && p.wide == 100. && p.items.is_empty() && p.file.is_none())
        );
        assert_eq!((l.parts[0].size, l.parts[1].size), (40., 60.));
    }

    #[test]
    fn an_arrangement_is_read_as_it_was_saved() {
        use crate::ui::screen_parts::grid;
        let mut parts = fresh(OWN);
        for kind in ["clock", "shortcuts", "picture"] {
            parts = grid::add(&parts, kind, None, 1000.).unwrap().0;
        }
        parts = grid::put(&parts, &parts[3].id, grid::Spot::Beside { row: 2, cell: 1 });
        let (s, f) = (
            parts.iter().position(|p| p.kind == "shortcuts").unwrap(),
            parts.iter().position(|p| p.kind == "picture").unwrap(),
        );
        parts[s].items = vec!["/friends".into(), "/server/a/channel/b".into()];
        parts[f].file = Some("p1-2.jpg".into());
        let l = clean(Layout {
            mode: "auto".into(),
            arrangement: OWN.into(),
            parts,
            ..Layout::default()
        });
        let back =
            clean(serde_json::from_slice::<Layout>(&serde_json::to_vec(&l).unwrap()).unwrap());
        assert_eq!(grid::shape(&back.parts), grid::shape(&l.parts));
        assert_eq!(back.parts[s].items, l.parts[s].items);
        assert_eq!(back.parts[f].file, l.parts[f].file);
        assert!(
            back.parts
                .iter()
                .zip(&l.parts)
                .all(|(a, b)| (a.size - b.size).abs() < 1e-6 && (a.wide - b.wide).abs() < 1e-6)
        );
    }

    #[test]
    fn a_picture_name_cannot_leave_our_folder() {
        let mut p = make("picture", 50., None);
        p.file = Some("../../secret.png".into());
        assert_eq!(clean_parts(vec![make("here", 50., None), p])[1].file, None);
    }

    #[test]
    fn arranging_starts_from_what_is_on_screen() {
        // off, a wide window: this screen gets the arrangement, no other
        let mut l = on("off");
        begin(&mut l, Some("main"), false);
        assert_eq!(effective(&l, Some("main"), false).as_deref(), Some(OWN));
        assert_eq!(effective(&l, Some("other"), false), None);
        assert_eq!(
            l.parts.iter().map(|p| p.kind.as_str()).collect::<Vec<_>>(),
            ["chips", "here"]
        );
        // a ready arrangement is arranged as it stands
        let mut l = on("auto");
        apply_arrangement(&mut l, "streamer");
        let was = l.parts.clone();
        begin(&mut l, Some("side"), true);
        assert_eq!((l.arrangement.as_str(), &l.parts), ("streamer", &was));
        // what was built before comes back from the tower
        let mut l = on("auto");
        begin(&mut l, None, true);
        l.parts.push(make("clock", 9., None));
        apply_arrangement(&mut l, TOWER);
        begin(&mut l, None, true);
        assert!(l.parts.iter().any(|p| p.kind == "clock"));
    }

    #[test]
    fn a_setup_shows_from_the_tower_too() {
        let mut l = on("auto");
        l.setups.push(Setup {
            id: "s".into(),
            name: "Stream".into(),
            parts: arrangement_parts("streamer", None),
            text: None,
        });
        l.screens.insert("side".into(), TOWER.into());
        apply_setup(&mut l, "s");
        assert_eq!(l.arrangement, OWN);
        assert_eq!(l.screens["side"], OWN);
        assert!(l.parts.iter().any(|p| p.kind == "mentions"));
    }
}
