//! (lane voicex) Screen layout (proposal 0038): the window in parts on top
//! of each other, ported from the web's
//! `src/interface/screenLayout/ScreenParts.tsx` and `screenLayoutActive.ts`,
//! with the part rules of `state/stores/screenLayoutLogic.ts` that the
//! frame needs (`updatePart`, `setKind` with a place, `splitPart`,
//! `resizeAt`, `withSidePart`, `sidePartId`).
//!
//! Each part shows what its owner chose: where you are (the page itself), a
//! place of its own (any channel, conversation, Friends…), the channel list
//! of your server, who is in your channel, or the call you are in
//! (`call.rs`). The lines between parts drag (arrow-free here; a double
//! click folds the part above); a part folds to its 30 px bar. On while
//! Settings › Appearance › Screen layout is "Automatic" and the window is
//! tall (at least 900 px high, at most 5/6 as wide as high). The choices
//! are kept by `ui/settings/screen_layout.rs` (lane setx) on this device.
//!
//! Wiring: the shell draws [`render`] instead of the page while [`on`], and
//! hides its own channel list while [`list_in_parts`].

pub mod call;
pub mod tower;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Window, anchored, canvas, deferred, div, point, prelude::FluentBuilder, px,
};
use gpui_component::{
    input::{InputEvent, InputState},
    v_flex,
};
use zrzur_core::models as v0;
use zrzur_core::permissions::Permission;
use zrzur_i18n::{Arg, t, t_args};

use crate::state::{AppState, Route};
use crate::ui::frame::tok;
use crate::ui::menus::icons::icon;
use crate::ui::menus::{Build, Entry, Item, Menu, open_at};
use crate::ui::settings::screen_layout::{self as store, MAX_PARTS, MIN_PARTS, Part};
use crate::ui::tabs::side::PlaceView;

/// `BAR`: height of a part's bar
const BAR: f32 = 30.;
/// `MIN_SIZE`: the least share either part beside a line keeps (of 100)
const MIN_SIZE: f64 = 6.;

thread_local! {
    static TALL: Cell<bool> = const { Cell::new(false) };
    /// `screen-parts force`: drawn on any window (development)
    static FORCE: Cell<bool> = const { Cell::new(false) };
    /// the part choosing its place
    static PICKING: RefCell<Option<String>> = const { RefCell::new(None) };
    static PICKER: RefCell<Option<Entity<PlacePicker>>> = const { RefCell::new(None) };
    /// the place parts, by part id
    static PLACES: RefCell<HashMap<String, Entity<PlaceView>>> = RefCell::new(HashMap::new());
    /// dragging the line under part `index`: (index, last y)
    static RESIZE: Cell<Option<(usize, f32)>> = const { Cell::new(None) };
    static COLUMN_H: Cell<f32> = const { Cell::new(1.) };
    /// the split view's side tab, last seen (kept in step with its part)
    static SIDE_SEEN: RefCell<Option<String>> = const { RefCell::new(None) };
    /// the width each part was drawn at (the channel list's columns)
    static PART_W: RefCell<HashMap<String, f32>> = RefCell::new(HashMap::new());
    /// (lane tall) the arrangement drawn now (`None`: the usual layout)
    static ARR: RefCell<Option<String>> = const { RefCell::new(None) };
    /// (lane tall) the screen the window is on (`store::screen_key`)
    static SCREEN: RefCell<Option<String>> = const { RefCell::new(None) };
    /// (lane tall) the mentions part's list and the call chat part's view
    static MENTIONS: RefCell<Option<Entity<crate::ui::inbox::Inbox>>> = const { RefCell::new(None) };
    static CALL_CHAT: RefCell<Option<(String, Entity<crate::ui::chat::ChatView>)>> = const { RefCell::new(None) };
    /// (lane tall) where each part bar control was painted, for its tooltip
    static CONTROL_BOX: RefCell<HashMap<String, gpui::Bounds<gpui::Pixels>>> = RefCell::new(HashMap::new());
}

/// (lane tall) A part bar control's tooltip, placed by the control's own
/// box (above the whole control, hidden while its menu is open) so it never
/// covers the control or the menu it opens. `key` is the control's id;
/// [`control_probe`] in the control records its box.
fn control_tip(key: &str, text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    let key = key.to_owned();
    crate::ui::kit::tooltip::tooltip_at(text, move || CONTROL_BOX.with(|m| m.borrow().get(&key).copied()))
}

/// (fixS) A part's rounded corners, painted over everything in it. GPUI
/// clips a box's children to its rectangle, not to its rounding, so a
/// square background inside (the part bar, a page header, the call's
/// background, a composer) showed in the corners within the rounded border:
/// "round and square at the same time" (Maher 2026-12-19). Over the
/// box's inside (`radius`: the box's own, `border`: its border width), last
/// child: the frame's colour outside the rounding, then the border's
/// rounded corners again. Plain divs: no hitbox, the pointer goes through.
pub fn round_corners(radius: f32, border: f32) -> AnyElement {
    const RING: f32 = 16.;
    // the box's inside (where its children paint) has the inner rounding
    let inner = (radius - border).max(0.);
    div()
        .absolute()
        .inset_0()
        .child(
            div()
                .absolute()
                .top(px(-RING))
                .left(px(-RING))
                .right(px(-RING))
                .bottom(px(-RING))
                .rounded(px(inner + RING))
                .border(px(RING))
                .border_color(tok::bg_frame()),
        )
        .child(
            div()
                .absolute()
                .top(px(-border))
                .left(px(-border))
                .right(px(-border))
                .bottom(px(-border))
                .rounded(px(radius))
                .border(px(border))
                .border_color(tok::border_subtle()),
        )
        .into_any_element()
}

/// (lane tall) Records where the control `key` is painted (see [`control_tip`])
fn control_probe(key: &str) -> impl IntoElement {
    let key = key.to_owned();
    canvas(move |b, _, _| CONTROL_BOX.with(|m| m.borrow_mut().insert(key, b)), |_, _, _, _| {}).absolute().top_0().left_0().size_full()
}

/// (lane tall) The keys that switch wide and tall (Ctrl+Shift+L is
/// streamer mode, so the free Y is used; Command on a Mac)
pub const TOGGLE_KEYS: [&str; 3] = if cfg!(target_os = "macos") { ["Cmd", "Shift", "Y"] } else { ["Ctrl", "Shift", "Y"] };

/// (lane tall) Whether a key press is the wide/tall shortcut
pub fn is_toggle_key(k: &gpui::Keystroke) -> bool {
    let main = if cfg!(target_os = "macos") { k.modifiers.platform } else { k.modifiers.control };
    k.key.eq_ignore_ascii_case("y") && main && k.modifiers.shift && !k.modifiers.alt
}

/// (lane tall) The shortcut: wide to tall or back, on this screen
pub fn toggle(cx: &mut App) {
    FORCE.with(|f| f.set(false));
    let screen = SCREEN.with(|s| s.borrow().clone());
    let tall = TALL.with(Cell::get);
    store::change(|l| store::toggle(l, screen.as_deref(), tall));
    cx.refresh_windows();
}

/// (lane tall) Whether Zrzur's window is tall now
pub fn window_tall() -> bool {
    TALL.with(Cell::get)
}

/// (lane tall) The screen Zrzur's window is on now
pub fn current_screen() -> Option<String> {
    SCREEN.with(|s| s.borrow().clone())
}

/// (lane tall) Every screen: its key, width and height, left to right
pub fn screens(cx: &App) -> Vec<(String, i32, i32)> {
    let mut list: Vec<(i32, i32, String, i32, i32)> = cx
        .displays()
        .iter()
        .map(|d| {
            let b = d.bounds();
            let (x, y, w, h) = (f32::from(b.origin.x) as i32, f32::from(b.origin.y) as i32, f32::from(b.size.width) as i32, f32::from(b.size.height) as i32);
            (x, y, store::screen_key(x, y, w, h), w, h)
        })
        .collect();
    list.sort();
    list.into_iter().map(|(_, _, k, w, h)| (k, w, h)).collect()
}

/// (lane tall) The arrangement drawn now, if the tall layout is on
pub fn arrangement() -> Option<String> {
    if crate::ui::screens::phone() {
        return None;
    }
    ARR.with(|a| a.borrow().clone())
}

/// (lane tall) The member list as the slim column of pictures
pub fn slim_members() -> bool {
    on()
}

/// (lane tall) The text size of the tall layout, as a factor of the
/// person's own size (Normal, Large, Larger)
pub fn text_factor() -> f32 {
    if !on() {
        return 1.;
    }
    match store::get().text.as_deref() {
        Some("large") => 1.15,
        Some("larger") => 1.3,
        _ => 1.,
    }
}

// ---------------------------------------------------------------- rules

static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn part_id() -> String {
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("p{ms:x}v{n:x}")
}

fn make(kind: &str, size: f64, path: Option<String>) -> Part {
    Part { id: part_id(), kind: kind.into(), path, size, folded: false }
}

/// `updatePart`
fn update_part(parts: &[Part], id: &str, change: impl Fn(&mut Part)) -> Vec<Part> {
    parts
        .iter()
        .map(|p| {
            let mut p = p.clone();
            if p.id == id {
                change(&mut p);
                if p.kind != "place" {
                    p.path = None;
                }
            }
            p
        })
        .collect()
}

/// `setKind`: making a part `here` makes the part that was `here` show
/// what this one showed (there is always exactly one)
fn set_kind(parts: &[Part], id: &str, kind: &str, path: Option<String>) -> Vec<Part> {
    let Some(target) = parts.iter().find(|p| p.id == id).cloned() else { return parts.to_vec() };
    let path = if kind == "place" { path.or(target.path.clone()) } else { None };
    if kind == "here" && target.kind != "here" {
        return parts
            .iter()
            .map(|p| {
                if p.id == id {
                    Part { kind: "here".into(), path: None, ..p.clone() }
                } else if p.kind == "here" {
                    Part { kind: target.kind.clone(), path: target.path.clone(), ..p.clone() }
                } else {
                    p.clone()
                }
            })
            .collect();
    }
    if target.kind == "here" && kind != "here" {
        let other = parts.iter().find(|p| p.id != id).map(|p| p.id.clone()).unwrap_or_default();
        return parts
            .iter()
            .map(|p| {
                if p.id == id {
                    Part { kind: kind.into(), path: path.clone(), ..p.clone() }
                } else if p.id == other {
                    Part { kind: "here".into(), path: None, ..p.clone() }
                } else {
                    p.clone()
                }
            })
            .collect();
    }
    parts.iter().map(|p| if p.id == id { Part { kind: kind.into(), path: path.clone(), ..p.clone() } } else { p.clone() }).collect()
}

/// `splitPart`
fn split_part(parts: &[Part], id: &str, kind: &str, path: Option<String>) -> Vec<Part> {
    if parts.len() >= MAX_PARTS {
        return parts.to_vec();
    }
    let Some(at) = parts.iter().position(|p| p.id == id) else { return parts.to_vec() };
    let half = parts[at].size / 2.;
    let mut next = parts.to_vec();
    next[at] = Part { size: half, folded: false, ..parts[at].clone() };
    next.insert(at + 1, make(if kind == "here" { "members" } else { kind }, half, path));
    next
}

/// `removePart`: its height goes to the one before it; never where you are
fn remove_part(parts: &[Part], id: &str) -> Vec<Part> {
    if parts.len() <= MIN_PARTS {
        return parts.to_vec();
    }
    let Some(at) = parts.iter().position(|p| p.id == id) else { return parts.to_vec() };
    if parts[at].kind == "here" {
        return parts.to_vec();
    }
    let mut next: Vec<Part> = parts.iter().filter(|p| p.id != id).cloned().collect();
    let heir = at.saturating_sub(1);
    next[heir].size += parts[at].size;
    next
}

/// `movePart`
fn move_part(parts: &[Part], id: &str, by: isize) -> Vec<Part> {
    let Some(at) = parts.iter().position(|p| p.id == id) else { return parts.to_vec() };
    let to = at as isize + by;
    if to < 0 || to as usize >= parts.len() {
        return parts.to_vec();
    }
    let mut next = parts.to_vec();
    next.swap(at, to as usize);
    next
}

/// `resizeAt`: move the line under part `index` by `delta` (of 100); both
/// neighbours keep at least `MIN_SIZE`
fn resize_at(parts: &[Part], index: usize, delta: f64) -> Vec<Part> {
    if index + 1 >= parts.len() {
        return parts.to_vec();
    }
    let total: f64 = parts.iter().map(|p| p.size).sum::<f64>().max(f64::MIN_POSITIVE);
    let scale = total / 100.;
    let (a, b) = (parts[index].size, parts[index + 1].size);
    let least = MIN_SIZE * scale;
    let next_a = (a + delta * scale).min(a + b - least).max(least);
    let mut next = parts.to_vec();
    next[index] = Part { size: next_a, folded: false, ..parts[index].clone() };
    next[index + 1] = Part { size: a + b - next_a, folded: false, ..parts[index + 1].clone() };
    next
}

/// `withSidePart`: split view on a tall window shows the side tab in the
/// first `place` part (made when there is none)
fn with_side_part(parts: &[Part], path: &str) -> Vec<Part> {
    if parts.iter().any(|p| p.kind == "place") {
        return parts.to_vec();
    }
    if let Some(here) = parts.iter().find(|p| p.kind == "here")
        && parts.len() < MAX_PARTS
    {
        return split_part(parts, &here.id.clone(), "place", Some(path.to_owned()));
    }
    match parts.iter().rev().find(|p| p.kind != "here") {
        Some(last) => set_kind(parts, &last.id.clone(), "place", Some(path.to_owned())),
        None => parts.to_vec(),
    }
}

/// `sidePartId`
fn side_part_id(parts: &[Part]) -> Option<String> {
    parts.iter().find(|p| p.kind == "place").map(|p| p.id.clone())
}

fn save(parts: Vec<Part>, cx: &mut App) {
    store::change(|l| l.parts = parts);
    cx.refresh_windows();
}

// ---------------------------------------------------------------- on or off

/// (lane tall) The window's size and screen, from the shell's render: tall
/// is a window at least 1.2 times as high as wide (Maher 2026-12-18), read
/// every frame, so a resize or a monitor turned on its side switches at
/// once, with no reload (the page keeps its place: it is the same view).
pub fn set_window(window: &Window, cx: &App) {
    let size = window.viewport_size();
    let (w, h) = (f32::from(size.width), f32::from(size.height));
    let tall = store::is_tall(w, h);
    TALL.with(|t| t.set(tall));
    let screen = window.display(cx).map(|d| {
        let b = d.bounds();
        store::screen_key(f32::from(b.origin.x) as i32, f32::from(b.origin.y) as i32, f32::from(b.size.width) as i32, f32::from(b.size.height) as i32)
    });
    let l = store::get();
    let next = if FORCE.with(Cell::get) { Some(l.arrangement.clone()) } else { store::effective(&l, screen.as_deref(), tall) };
    let was = ARR.with(|a| a.borrow().is_some());
    // the first time it turns tall by itself: a small note (once)
    if next.is_some() && !was && !l.noted && !FORCE.with(Cell::get) && tall {
        tower::note_now();
        store::change(|l| l.noted = true);
    }
    SCREEN.with(|s| *s.borrow_mut() = screen);
    ARR.with(|a| *a.borrow_mut() = next);
}

/// `useScreenLayoutOn`: the tall layout is on for this window
pub fn on() -> bool {
    // never on phones, which have their own layout (`useScreenLayoutOn`)
    arrangement().is_some()
}

/// The chat tower (not a stack of parts) is drawn
pub fn tower_on() -> bool {
    arrangement().as_deref() == Some(store::TOWER)
}

/// `useChannelListInParts`: the tall layout has its own channel list (the
/// tower's chips, or a part), so the one beside the server list steps aside
pub fn list_in_parts() -> bool {
    on()
}

/// Full pages keep their own layout (`partsOn`); the video tab is the
/// video alone (Maher 2026-12-18: no channel or conversation list part)
pub fn on_for(route: &Route) -> bool {
    on() && !matches!(route, Route::Discover | Route::Designs { .. } | Route::Developers { .. } | Route::Video { .. })
}

/// `screen-parts force|auto|<preset>|split <n>|fold <n>|kind <n> <kind>|place <n> <path>|pick <n>`
pub fn dev(arg: &str, cx: &mut App) {
    let mut it = arg.split_whitespace();
    let cmd = it.next().unwrap_or_default();
    let a = it.next().unwrap_or_default().to_owned();
    let b = it.next().map(str::to_owned);
    let parts = store::get().parts;
    let nth = |n: &str| parts.get(n.parse::<usize>().unwrap_or(0)).map(|p| p.id.clone());
    match cmd {
        "force" => FORCE.with(|f| f.set(a != "off")),
        // (lane tall) `screen-parts arr <id>`, `mode <off|auto|always>`, `toggle`
        "arr" => store::change(|l| store::apply_arrangement(l, &a)),
        "mode" => store::change(|l| l.mode = a.clone()),
        "toggle" => toggle(cx),
        "note" => tower::note_now(),
        "chat" | "rooms" | "call" | "stream" => {
            let second = parts.iter().find(|p| p.kind == "place").and_then(|p| p.path.clone());
            save(store::preset(cmd, second), cx)
        }
        "split" => {
            if let Some(id) = nth(&a) {
                save(split_part(&parts, &id, b.as_deref().unwrap_or("members"), None), cx)
            }
        }
        "fold" => {
            if let Some(id) = nth(&a) {
                save(update_part(&parts, &id, |p| p.folded = !p.folded), cx)
            }
        }
        "kind" => {
            if let (Some(id), Some(kind)) = (nth(&a), b) {
                save(set_kind(&parts, &id, &kind, None), cx)
            }
        }
        "place" => {
            if let (Some(id), Some(path)) = (nth(&a), b) {
                save(set_kind(&parts, &id, "place", Some(path)), cx)
            }
        }
        "pick" => {
            if let Some(id) = nth(&a) {
                PICKING.with(|p| *p.borrow_mut() = Some(id));
            }
        }
        _ => {}
    }
    cx.refresh_windows();
}

// ---------------------------------------------------------------- names

/// `usePartName`
fn part_name(s: &AppState, part: &Part) -> (String, &'static str) {
    match part.kind.as_str() {
        "here" => (t("Where I am").into_owned(), "compass"),
        "channels" => (t("Channel list").into_owned(), "list"),
        "members" => (t("Members").into_owned(), "users-three"),
        "call" => (t("The call").into_owned(), "waveform"),
        "stage" => (t("Screen share").into_owned(), "monitor"),
        "mentions" => (t("Mentions").into_owned(), "at"),
        "callchat" => (t("Call chat").into_owned(), "chat-centered-text"),
        _ => place_name(s, part.path.as_deref()),
    }
}

fn place_name(s: &AppState, path: Option<&str>) -> (String, &'static str) {
    let Some(path) = path else { return (t("A place").into_owned(), "compass") };
    match crate::ui::tabs::path_route(path) {
        Route::Channel { server, channel } => {
            let name = match s.store.channels.get(&channel) {
                Some(v0::Channel::TextChannel { name, .. }) => name.clone(),
                _ => return (t("A channel").into_owned(), "hash"),
            };
            let server = s.store.servers.get(&server).map(|sv| sv.name.clone()).unwrap_or_default();
            let glyph = if crate::ui::voice_channel::is_voice(s, &channel) { "speaker-high" } else { "hash" };
            (format!("{name} · {server}"), glyph)
        }
        Route::Conversation(channel) => match s.store.channels.get(&channel) {
            Some(v0::Channel::SavedMessages { .. }) => (t("Saved notes").into_owned(), "chat-circle"),
            Some(_) => {
                let name = crate::ui::tabs::label(s, path, false).name;
                (if name.is_empty() { t("Conversation").into_owned() } else { name }, "chat-circle")
            }
            None => (t("A channel").into_owned(), "hash"),
        },
        Route::Friends => (t("Friends").into_owned(), "users-three"),
        Route::Video { site, .. } => (site.unwrap_or_else(|| t("Video").into_owned()), "play"),
        Route::Browse { page } => (page.unwrap_or_else(|| t("Web page").into_owned()), "globe"),
        Route::Server(server) => (s.store.servers.get(&server).map(|sv| sv.name.clone()).unwrap_or_else(|| t("Server").into_owned()), "house"),
        Route::Home => (t("Home").into_owned(), "house"),
        // the pages: the tab's own name and icon (`placeLabel`)
        _ => {
            let l = crate::ui::tabs::label(s, path, false);
            (l.name, l.icon.unwrap_or("compass"))
        }
    }
}

// ---------------------------------------------------------------- the bar

/// (lane tall) "Shows": what the part shows, grouped as on the design
/// board (a place, the call, the server and mine)
fn shows_menu(state: &Entity<AppState>, part: &Part) -> Build {
    let part = part.clone();
    let _ = state;
    std::rc::Rc::new(move |_, _| {
        let id = part.id.clone();
        let now = part.kind.clone();
        let kind = |k: &'static str, label: String, glyph: &'static str| {
            let id = id.clone();
            Entry::Item(
                Item::new(SharedString::from(format!("part-{k}")), label)
                    .icon(glyph)
                    .selected(now == k)
                    .on(move |_: &mut Window, cx: &mut App| save(set_kind(&store::get().parts, &id, k, None), cx)),
            )
        };
        let mut e = vec![
            Entry::Heading(t("Place").into_owned().into()),
            kind("here", t("Where I am (main page)").into_owned(), "compass"),
            Entry::Item(Item::new("part-place", t("A place of its own: channel or chat").into_owned()).icon("at").selected(now == "place").on({
                let id = id.clone();
                move |_, cx| {
                    PICKING.with(|p| *p.borrow_mut() = Some(id.clone()));
                    cx.refresh_windows();
                }
            })),
            Entry::Heading(t("Call").into_owned().into()),
            kind("call", t("People and buttons").into_owned(), "users"),
            kind("stage", t("Screen share").into_owned(), "monitor"),
            kind("callchat", t("Call chat").into_owned(), "chat-centered-text"),
            Entry::Heading(t("Server and mine").into_owned().into()),
            kind("channels", t("Channel list").into_owned(), "list"),
            kind("members", t("Members").into_owned(), "users-three"),
            kind("mentions", t("Mentions").into_owned(), "at"),
        ];
        // (lane tall) a video (YouTube and the other players of the video
        // tab) in a part of its own: watch on the tall screen
        {
            let id = id.clone();
            let video = part.kind == "place" && part.path.as_deref().is_some_and(|p| p.starts_with("/video"));
            e.push(Entry::Heading(t("Watch").into_owned().into()));
            e.push(Entry::Item(
                Item::new("part-video", t("Video (YouTube and more)").into_owned())
                    .icon("play")
                    .selected(video)
                    .on(move |_, cx| save(set_kind(&store::get().parts, &id, "place", Some("/video".into())), cx)),
            ));
        }
        let mut menu = Menu::new(e);
        menu.min_w = 300.;
        menu
    })
}

/// (lane tall) "More": split, move up or down, remove, the saved setups,
/// back to the usual layout, the settings
fn more_menu(state: &Entity<AppState>, part: &Part, index: usize, count: usize) -> Build {
    let (st, part) = (state.clone(), part.clone());
    std::rc::Rc::new(move |_, _| {
        let id = part.id.clone();
        let mut e = Vec::new();
        if part.kind == "place"
            && let Some(path) = part.path.clone()
        {
            if crate::ui::tabs::bar_visible() {
                let path = path.clone();
                e.push(Entry::Item(Item::new("part-tab", t("Open in a new tab").into_owned()).icon("plus").on(move |_, cx| {
                    crate::ui::tabs::open_path(&path, cx);
                })));
            }
            if crate::ui::menus::prefs::own_window() {
                let st = st.clone();
                e.push(Entry::Item(Item::new("part-window", t("Open in a new window").into_owned()).icon("arrow-square-out").on(move |_, cx| {
                    crate::ui::screens::windows::open_place(&st, path.clone(), cx);
                })));
            }
            e.push(Entry::Divider);
        }
        if count < MAX_PARTS {
            let id = id.clone();
            e.push(Entry::Item(
                Item::new("part-split", t("Split the part").into_owned())
                    .icon("arrows-out-line-vertical")
                    .on(move |_, cx| save(split_part(&store::get().parts, &id, "members", None), cx)),
            ));
        }
        if index > 0 {
            let id = id.clone();
            e.push(Entry::Item(Item::new("part-up", t("Move up").into_owned()).icon("caret-up").on(move |_, cx| save(move_part(&store::get().parts, &id, -1), cx))));
        }
        if index + 1 < count {
            let id = id.clone();
            e.push(Entry::Item(
                Item::new("part-down", t("Move down").into_owned()).icon("caret-down").on(move |_, cx| save(move_part(&store::get().parts, &id, 1), cx)),
            ));
        }
        if count > MIN_PARTS && part.kind != "here" {
            let id = id.clone();
            e.push(Entry::Item(
                Item::new("part-remove", t("Remove the part").into_owned())
                    .icon("trash")
                    .destructive()
                    .on(move |_, cx| save(remove_part(&store::get().parts, &id), cx)),
            ));
        }
        let setups = store::get().setups;
        if !setups.is_empty() {
            e.push(Entry::Divider);
            for setup in setups {
                let sid = setup.id.clone();
                e.push(Entry::Item(Item::new(SharedString::from(format!("part-setup-{}", setup.id)), setup.name.clone()).icon("squares-four").on(
                    move |_, cx| {
                        store::change(|l| store::apply_setup(l, &sid));
                        cx.refresh_windows();
                    },
                )));
            }
        }
        e.push(Entry::Divider);
        e.push(Entry::Item(Item::new("part-off", t("Use wide").into_owned()).icon("monitor").on(|_, cx| toggle(cx))));
        let st2 = st.clone();
        e.push(Entry::Item(Item::new("part-settings", t("Screen layout settings").into_owned()).icon("sliders-horizontal").on(move |_, cx| {
            st2.update(cx, |s, cx| s.open_settings(crate::state::SettingsTarget::User("screen-layout".into()), cx));
        })));
        let mut menu = Menu::new(e);
        menu.min_w = 230.;
        menu
    })
}

/// (lane tall) A part being dragged by its grip
#[derive(Clone)]
pub struct PartDrag {
    id: String,
    name: String,
}

struct PartGhost(String);

impl Render for PartGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        crate::ui::kit::hrow()
            .gap(px(6.))
            .px(px(10.))
            .h(px(28.))
            .rounded(px(8.))
            .border_1()
            .border_color(tok::accent())
            .bg(tok::bg_raised())
            .text_size(px(13.))
            .text_color(tok::fg_primary())
            .child(icon("dots-six-vertical", 14., tok::fg_muted()))
            .child(self.0.clone())
    }
}

/// `moveTo`: the part with `id` goes to place `to`
fn move_to(parts: &[Part], id: &str, to: usize) -> Vec<Part> {
    let Some(at) = parts.iter().position(|p| p.id == id) else { return parts.to_vec() };
    let mut next = parts.to_vec();
    let part = next.remove(at);
    next.insert(to.min(next.len()), part);
    next
}

/// The slim part bar (design "part-bar"): grip, what it shows and from
/// where, the size while a line is dragged, "Shows", fold, more. Away from
/// the mouse everything but the title is quieter.
fn bar(state: &Entity<AppState>, part: &Part, index: usize, count: usize, total: f64, cx: &App) -> AnyElement {
    let (name, glyph) = part_name(state.read(cx), part);
    let (title, sub) = match name.split_once(" · ") {
        Some((a, b)) => (a.to_owned(), Some(b.to_owned())),
        None => (name.clone(), None),
    };
    let folded = part.folded;
    let group = SharedString::from(format!("part-bar-{}", part.id));
    let quiet = |d: gpui::Stateful<gpui::Div>| d.opacity(0.6).group_hover(group.clone(), |d| d.opacity(1.));
    let (st, st2, p, p2, id) = (state.clone(), state.clone(), part.clone(), part.clone(), part.id.clone());
    let fold_label = if folded { t("Unfold this part") } else { t("Fold this part") }.into_owned();
    let dragging = RESIZE.with(Cell::get).is_some();
    let small = |id: SharedString| {
        div()
            .child(control_probe(&id))
            .id(id)
            .relative()
            .flex_none()
            .size(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|d| d.bg(tok::nav_hover()))
    };
    crate::ui::kit::hrow()
        .id(group.clone())
        .group(group.clone())
        .flex_none()
        .h(px(BAR))
        .gap(px(6.))
        .px(px(6.))
        .bg(tok::bg_raised())
        .when(!folded, |d| d.border_b_1().border_color(tok::border_subtle()))
        .child(
            quiet(div().id(SharedString::from(format!("part-grip-{}", part.id))))
                .relative()
                .child(control_probe(&format!("part-grip-{}", part.id)))
                .flex_none()
                .cursor_grab()
                .tooltip(control_tip(&format!("part-grip-{}", part.id), t("Drag the part up or down").into_owned()))
                .on_drag(PartDrag { id: part.id.clone(), name: title.clone() }, |d, _, _, cx| cx.new(|_| PartGhost(d.name.clone())))
                .child(icon("dots-six-vertical", 14., tok::fg_muted())),
        )
        .child(icon(glyph, 15., tok::fg_secondary()))
        .child(
            crate::ui::kit::hrow()
                .min_w_0()
                .flex_1()
                .gap(px(6.))
                .child(div().min_w_0().truncate().text_size(px(13.)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(tok::fg_primary()).child(title))
                .children(sub.map(|s| div().min_w_0().truncate().text_size(px(12.)).text_color(tok::fg_muted()).child(s))),
        )
        .when(dragging && !folded, |d| {
            d.child(div().flex_none().text_size(px(12.)).text_color(tok::fg_muted()).child(format!("{:.0}%", part.size / total.max(1.) * 100.)))
        })
        .child(
            quiet(div().id(SharedString::from(format!("part-shows-{}", part.id))))
                .relative()
                .child(control_probe(&format!("part-shows-{}", part.id)))
                .flex_none()
                .h(px(24.))
                .px(px(8.))
                .gap(px(4.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .border_1()
                .border_color(tok::border_strong())
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(tok::fg_secondary())
                .hover(|d| d.bg(tok::nav_hover()).text_color(tok::fg_primary()))
                .tooltip(control_tip(&format!("part-shows-{}", part.id), t_args("Change what this part shows: {0}", &[("0", Arg::Str(name.clone().into()))])))
                .child(t("Shows").into_owned())
                .child(icon("caret-down", 12., tok::fg_muted()))
                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                    cx.stop_propagation();
                    open_at(ev.position, Some(&st), shows_menu(&st, &p), window, cx)
                }),
        )
        .child(
            quiet(small(SharedString::from(format!("part-fold-{}", part.id))))
                .tooltip(control_tip(&format!("part-fold-{}", part.id), fold_label))
                .child(icon(if folded { "caret-down" } else { "caret-up" }, 15., tok::fg_muted()))
                .on_click(move |_, _, cx| save(update_part(&store::get().parts, &id, |p| p.folded = !p.folded), cx)),
        )
        .child(
            quiet(small(SharedString::from(format!("part-more-{}", part.id))))
                .tooltip(control_tip(&format!("part-more-{}", part.id), t("More").into_owned()))
                .child(icon("dots-three", 16., tok::fg_muted()))
                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                    cx.stop_propagation();
                    open_at(ev.position, Some(&st2), more_menu(&st2, &p2, index, count), window, cx)
                }),
        )
        .into_any_element()
}

fn empty(text: String, action: Option<(String, Box<dyn Fn(&mut App) + 'static>)>, cx: &App) -> AnyElement {
    let accent = crate::ui::colors(cx).accent_text;
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .p(px(16.))
        .text_color(tok::fg_muted())
        .text_size(px(13.))
        .child(div().text_center().child(text))
        .children(action.map(|(label, f)| {
            div()
                .id("part-empty-action")
                .cursor_pointer()
                .text_color(accent)
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .hover(|d| d.underline())
                .child(label)
                .on_click(move |_, _, cx| f(cx))
        }))
        .into_any_element()
}

// ---------------------------------------------------------------- the parts

/// (lane tall) The tall layout: the server strip on top, the account card
/// under everything, and between them the chat tower (the default) or the
/// parts on top of each other; `page` is the page you are on
pub fn render(state: &Entity<AppState>, page: AnyElement, window: &mut Window, cx: &mut App) -> AnyElement {
    let body = if tower_on() { tower::body(state, page, cx) } else { parts_column(state, page, window, cx) };
    tower::frame(state, body, window, cx)
}

/// The window in parts, `page` (the page you are on) in the "here" part
fn parts_column(state: &Entity<AppState>, page: AnyElement, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut parts = store::get().parts;
    // split view: the side tab shows in the first place part, in step
    let side = crate::ui::tabs::side_path();
    let side_changed = SIDE_SEEN.with(|s| {
        let changed = *s.borrow() != side;
        *s.borrow_mut() = side.clone();
        changed
    });
    if let Some(path) = side.as_deref()
        && side_changed
    {
        let mut next = with_side_part(&parts, path);
        if let Some(id) = side_part_id(&next) {
            next = update_part(&next, &id, |p| p.path = Some(path.to_owned()));
        }
        if next != parts {
            store::change(|l| l.parts = next.clone());
            parts = next;
        }
    }
    let side_id = side.as_ref().and_then(|_| side_part_id(&parts));
    let picking = PICKING.with(|p| p.borrow().clone());
    // the place parts no longer shown go
    PLACES.with(|m| m.borrow_mut().retain(|id, _| parts.iter().any(|p| &p.id == id && p.kind == "place")));

    let count = parts.len();
    let total: f64 = parts.iter().filter(|p| !p.folded).map(|p| p.size).sum();
    let mut page = Some(page);
    let mut column = v_flex().id("screen-parts").relative().flex_1().min_w_0().min_h_0().size_full().bg(tok::bg_frame());
    column = column.child(canvas(|b, _, _| COLUMN_H.with(|h| h.set(f32::from(b.size.height).max(1.))), |_, _, _, _| {}).absolute().size_full());
    for (index, part) in parts.iter().enumerate() {
        let id = part.id.clone();
        let body: Option<AnyElement> = (!part.folded).then(|| {
            if picking.as_deref() == Some(id.as_str()) {
                return picker(state, &id, window, cx);
            }
            match part.kind.as_str() {
                "here" => page.take().unwrap_or_else(|| div().into_any_element()),
                "place" => {
                    let path = if side_id.as_deref() == Some(id.as_str()) { side.clone() } else { part.path.clone() };
                    match path {
                        Some(path) => {
                            let view = PLACES.with(|m| {
                                let mut m = m.borrow_mut();
                                if let Some(v) = m.get(&id) {
                                    v.update(cx, |v, cx| v.set_path(&path, cx));
                                    return v.clone();
                                }
                                let (st, p) = (state.clone(), path.clone());
                                let v = cx.new(|cx| PlaceView::new(st, p, cx));
                                m.insert(id.clone(), v.clone());
                                v
                            });
                            let is_side = side_id.as_deref() == Some(id.as_str());
                            div()
                                .size_full()
                                .when(is_side, |d| d.on_mouse_down(MouseButton::Left, |_, _, cx| crate::ui::tabs::focus(true, cx)))
                                .child(view)
                                .into_any_element()
                        }
                        None => {
                            let pid = id.clone();
                            empty(
                                t("This part shows a place of its own.").into_owned(),
                                Some((
                                    t("Choose a place").into_owned(),
                                    Box::new(move |cx: &mut App| {
                                        PICKING.with(|p| *p.borrow_mut() = Some(pid.clone()));
                                        cx.refresh_windows();
                                    }),
                                )),
                                cx,
                            )
                        }
                    }
                }
                "channels" => {
                    let server = state.read(cx).current_server().map(str::to_owned);
                    // a wide part fills its width in columns (`ListColumns`)
                    let width = PART_W.with(|m| m.borrow().get(&id).copied()).unwrap_or(0.);
                    let key = id.clone();
                    let probe = canvas(
                        move |b, window, cx| {
                            let w = f32::from(b.size.width);
                            let old = PART_W.with(|m| m.borrow_mut().insert(key.clone(), w));
                            if old.is_none_or(|o| (o - w).abs() > 0.5) {
                                crate::ui::kit::remeasure::redraw(window, cx);
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full();
                    div()
                        .relative()
                        .size_full()
                        .flex()
                        .flex_col()
                        .min_h_0()
                        .child(probe)
                        .child(crate::ui::sidebar::channel_list_columns(state, server.as_deref(), width, cx))
                        .into_any_element()
                }
                "call" => call::render(state, cx),
                // (lane tall) the call's own page: the shared screen, the
                // tiles (green while speaking) and the buttons
                "stage" => match crate::voice::current_channel(cx) {
                    Some(room) => crate::ui::voice_channel::render(state, &room, None, window, cx),
                    None => empty(t("Join a voice room: its shared screen and people show here.").into_owned(), None, cx),
                },
                // (lane tall) the chat of the call you are in, in big text
                "callchat" => match crate::voice::current_channel(cx) {
                    Some(room) => {
                        let linked = crate::ui::voice_channel::room_chat_of(state.read(cx), &room).0;
                        let view = CALL_CHAT.with(|c| {
                            let mut c = c.borrow_mut();
                            if c.as_ref().is_none_or(|(id, _)| id != &linked) {
                                let (st, ch) = (state.clone(), linked.clone());
                                *c = Some((linked.clone(), cx.new(|cx| crate::ui::chat::ChatView::room_chat(st, ch, window, cx))));
                            }
                            c.as_ref().map(|(_, v)| v.clone())
                        });
                        match view {
                            Some(v) => div().size_full().flex().child(v).into_any_element(),
                            None => div().into_any_element(),
                        }
                    }
                    None => empty(t("Join a voice room: its chat shows here.").into_owned(), None, cx),
                },
                // (lane tall) the mentions, as the inbox lists them
                "mentions" => {
                    let view = MENTIONS.with(|m| {
                        m.borrow_mut()
                            .get_or_insert_with(|| {
                                let st = state.clone();
                                cx.new(|cx| {
                                    let mut inbox = crate::ui::inbox::Inbox::new(st, crate::ui::inbox::View::Mentions, window, cx);
                                    inbox.fill = true;
                                    inbox
                                })
                            })
                            .clone()
                    });
                    // the inbox scrolls its own list (a scroll around it would
                    // give it no height to scroll in)
                    div().id("part-mentions").size_full().min_h_0().flex().flex_col().child(view).into_any_element()
                }
                _ => {
                    let open = state.read(cx).current_channel().is_some_and(|c| {
                        matches!(state.read(cx).store.channels.get(&c), Some(v0::Channel::TextChannel { .. } | v0::Channel::Group { .. }))
                    });
                    // (lane screens) a wide part fills its width in columns (`membersClass`)
                    let width = PART_W.with(|m| m.borrow().get(&id).copied()).unwrap_or(0.);
                    let key = id.clone();
                    let probe = canvas(
                        move |b, window, cx| {
                            let w = f32::from(b.size.width);
                            let old = PART_W.with(|m| m.borrow_mut().insert(key.clone(), w));
                            if old.is_none_or(|o| (o - w).abs() > 0.5) {
                                crate::ui::kit::remeasure::redraw(window, cx);
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full();
                    match open.then(|| crate::ui::members::panel_columns(state, width, cx)).flatten() {
                        Some(list) => div().id("part-members").relative().size_full().pt(px(4.)).child(probe).child(list).into_any_element(),
                        None => empty(t("Open a channel to see who is in it.").into_owned(), None, cx),
                    }
                }
            }
        });
        let boxed = v_flex()
            .min_h_0()
            .overflow_hidden()
            .bg(tok::bg_sidebar())
            .rounded(px(10.))
            .border_1()
            .border_color(tok::border_subtle())
            .when(part.folded, |d| d.flex_none().h(px(BAR)))
            .when(!part.folded, |d| d.flex_grow(part.size as f32).flex_basis(px(0.)).min_h(px(BAR)))
            // (lane tall) a part dropped on another takes its place
            .id(SharedString::from(format!("part-box-{id}")))
            .drag_over::<PartDrag>(|d, _, _, _| d.border_color(tok::accent()))
            .on_drop(move |d: &PartDrag, _, cx| save(move_to(&store::get().parts, &d.id, index), cx))
            .child(bar(state, part, index, count, total, cx))
            .children(body.map(|b| div().flex_1().min_h_0().flex().child(b)));
        // (lane screens) asked for a channel this part already shows: it flashes
        let pane = if part.kind == "here" {
            crate::ui::screens::unique::Pane::Main
        } else if side_id.as_deref() == Some(id.as_str()) {
            crate::ui::screens::unique::Pane::Side
        } else {
            crate::ui::screens::unique::Pane::Part(id.clone())
        };
        let boxed = boxed.relative().children(crate::ui::screens::unique::overlay(&pane, window, cx)).child(round_corners(10., 1.));
        column = column.child(boxed);
        if index + 1 < count {
            let fold_id = id.clone();
            column = column.child(
                div()
                    .id(SharedString::from(format!("part-line-{index}")))
                    .group(SharedString::from(format!("part-line-{index}")))
                    .relative()
                    .flex_none()
                    .h(px(8.))
                    .cursor_row_resize()
                    // (lane tall) the line takes the keyboard too: Tab to it,
                    // then the up and down arrows (Shift: larger steps)
                    .tab_index(0)
                    .focus_visible(|d| d.bg(tok::nav_hover()))
                    .on_key_down(move |ev, _, cx| {
                        let step = if ev.keystroke.modifiers.shift { 10. } else { 2. };
                        let delta = match ev.keystroke.key.as_str() {
                            "up" => -step,
                            "down" => step,
                            _ => return,
                        };
                        cx.stop_propagation();
                        save(resize_at(&store::get().parts, index, delta), cx);
                    })
                    .child(
                        div()
                            .absolute()
                            .top(px(2.5))
                            .left(gpui::relative(0.5))
                            .ml(px(-22.))
                            .w(px(44.))
                            .h(px(3.))
                            .rounded(px(2.))
                            .bg(tok::border_strong())
                            .group_hover(SharedString::from(format!("part-line-{index}")), |d| d.bg(tok::accent())),
                    )
                    .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                        RESIZE.with(|r| r.set(Some((index, f32::from(ev.position.y)))));
                        cx.refresh_windows();
                    })
                    .on_click(move |ev, _, cx| {
                        if ev.click_count() >= 2 {
                            save(update_part(&store::get().parts, &fold_id, |p| p.folded = !p.folded), cx)
                        }
                    }),
            );
        }
    }
    // dragging a line: the whole window follows the pointer
    let drag = RESIZE.with(Cell::get).map(|_| {
        let size = window.viewport_size();
        deferred(
            anchored().position(point(px(0.), px(0.))).child(
                div()
                    .id("parts-drag")
                    .w(size.width)
                    .h(size.height)
                    .cursor_row_resize()
                    .on_mouse_move(|ev, _, cx| {
                        let Some((index, last)) = RESIZE.with(Cell::get) else { return };
                        if !ev.dragging() {
                            RESIZE.with(|r| r.set(None));
                            cx.refresh_windows();
                            return;
                        }
                        let y = f32::from(ev.position.y);
                        let delta = ((y - last) / COLUMN_H.with(Cell::get)) as f64 * 100.;
                        RESIZE.with(|r| r.set(Some((index, y))));
                        if delta != 0. {
                            save(resize_at(&store::get().parts, index, delta), cx);
                        }
                    })
                    .on_mouse_up(MouseButton::Left, |_, _, cx| {
                        RESIZE.with(|r| r.set(None));
                        cx.refresh_windows();
                    }),
            ),
        )
        .with_priority(3)
    });
    column.children(drag).into_any_element()
}

// ---------------------------------------------------------------- the picker

/// `PlacePicker`: any channel of any server, a conversation, Friends
pub struct PlacePicker {
    state: Entity<AppState>,
    part: String,
    input: Entity<InputState>,
}

impl PlacePicker {
    fn new(state: Entity<AppState>, part: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t("Find a channel, a server or a conversation").into_owned()));
        cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        input.update(cx, |i, cx| i.focus(window, cx));
        Self { state, part, input }
    }

    fn pick(&self, path: String, cx: &mut App) {
        PICKING.with(|p| p.borrow_mut().take());
        // (lane screens) one channel, one pane: the pane showing it flashes
        let main = self.state.read(cx).route.clone();
        if let Some(there) = crate::ui::screens::unique::open_elsewhere(&main, &path, &crate::ui::screens::unique::Pane::Part(self.part.clone())) {
            crate::ui::screens::unique::flash(there, cx);
            return;
        }
        save(set_kind(&store::get().parts, &self.part, "place", Some(path)), cx);
    }
}

fn fold(text: &str) -> String {
    text.to_lowercase()
}

impl Render for PlacePicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(crate::ui::stream_privacy::Private::Conversations, window);
        let query = fold(&self.input.read(cx).value());
        let matches = |text: &str| query.is_empty() || fold(text).contains(&query);
        let s = self.state.read(cx);
        let _rtl = crate::ui::is_rtl();
        let row = |id: SharedString, glyph: &'static str, name: String| {
            crate::ui::kit::hrow()
                .id(id)
                .w_full()
                .h(px(32.))
                .gap(px(8.))
                .px(px(8.))
                .rounded(px(6.))
                .cursor_pointer()
                .text_color(tok::fg_secondary())
                .text_size(px(14.))
                .hover(|d| d.bg(tok::nav_hover()).text_color(tok::fg_primary()))
                .child(icon(glyph, 18., tok::fg_muted()))
                .child(div().min_w_0().truncate().child(name))
        };
        let head = |pic: AnyElement, name: String| {
            crate::ui::kit::hrow()
                .gap(px(8.))
                .px(px(6.))
                .py(px(4.))
                .text_size(px(12.))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(tok::fg_muted())
                .child(pic)
                .child(div().min_w_0().truncate().child(name))
        };
        let me = cx.entity().downgrade();
        // (lane screens) places already shown in another pane are greyed out
        let here = crate::ui::screens::unique::Pane::Part(self.part.clone());
        let elsewhere = |path: &str| crate::ui::screens::unique::open_elsewhere(&s.route, path, &here).is_some();
        let mut list = v_flex().id("place-picker-list").flex_1().min_h_0().overflow_y_scroll().px(px(10.)).pt(px(8.)).pb(px(12.)).gap(px(10.));
        let friends = t("Friends").into_owned();
        if matches(&friends) {
            let me = me.clone();
            list = list.child(row("pick-friends".into(), "users-three", friends).on_click(move |_, _, cx| {
                let _ = me.update(cx, |p, cx| p.pick("/friends".into(), cx));
            }));
        }
        for server in s.store.ordered_servers() {
            let channels: Vec<(String, String)> = s
                .store
                .server_layout(server)
                .into_iter()
                .flat_map(|(_, list)| list)
                .filter(|id| zrzur_core::permissions::can(&s.store, id, Permission::ViewChannel))
                .filter_map(|id| match s.store.channels.get(&id) {
                    Some(v0::Channel::TextChannel { name, parent: None, .. }) => Some((id.clone(), name.clone())),
                    _ => None,
                })
                .filter(|(_, name)| matches(name) || matches(&server.name))
                .collect();
            if channels.is_empty() {
                continue;
            }
            let url = server.icon.as_ref().and_then(|f| crate::ui::avatar::file_url(s, f));
            let mut group = v_flex().child(head(crate::ui::frame::server_icon(url, &server.name, 20.), server.name.clone()));
            for (cid, name) in channels {
                let glyph = if crate::ui::voice_channel::is_voice(s, &cid) { "speaker-high" } else { "hash" };
                let path = format!("/server/{}/channel/{cid}", server.id);
                let me = me.clone();
                let taken = elsewhere(&path);
                group = group.child(row(SharedString::from(format!("pick-{cid}")), glyph, name).when(taken, |d| d.opacity(0.45)).on_click(move |_, _, cx| {
                    let path = path.clone();
                    let _ = me.update(cx, |p, cx| p.pick(path, cx));
                }));
            }
            list = list.child(group);
        }
        let conversations: Vec<(String, String)> = s
            .store
            .conversations()
            .into_iter()
            .filter(|c| matches!(c, v0::Channel::DirectMessage { .. } | v0::Channel::Group { .. }))
            .map(|c| {
                let id = channel_id(c);
                let name = crate::ui::tabs::label(s, &format!("/channel/{id}"), false).name;
                (id, name)
            })
            .filter(|(_, name)| matches(name))
            .take(20)
            .collect();
        if !conversations.is_empty() {
            let mut group = v_flex().child(head(icon("chat-circle", 18., tok::fg_muted()).into_any_element(), t("Conversations").into_owned()));
            for (cid, name) in conversations {
                let me = me.clone();
                let taken = elsewhere(&format!("/channel/{cid}"));
                group = group.child(row(SharedString::from(format!("pick-{cid}")), "chat-circle", name).when(taken, |d| d.opacity(0.45)).on_click(move |_, _, cx| {
                    let path = format!("/channel/{cid}");
                    let _ = me.update(cx, |p, cx| p.pick(path, cx));
                }));
            }
            list = list.child(group);
        }
        let accent = crate::ui::colors(cx).accent_text;
        v_flex()
            .size_full()
            .min_h_0()
            .on_key_down(cx.listener(|_, ev: &gpui::KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    PICKING.with(|p| p.borrow_mut().take());
                    cx.stop_propagation();
                    cx.refresh_windows();
                }
            }))
            .child(
                crate::ui::kit::hrow()
                    .flex_none()
                    .gap(px(8.))
                    .px(px(12.))
                    .py(px(10.))
                    .border_b_1()
                    .border_color(tok::border_subtle())
                    .child(icon("magnifying-glass", 16., tok::fg_muted()))
                    .child(div().flex_1().min_w_0().child(crate::ui::kit::TextField::new("screen-part-input", &self.input)))
                    .child(
                        div()
                            .id("place-picker-cancel")
                            .cursor_pointer()
                            .text_color(accent)
                            .text_size(px(13.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .hover(|d| d.underline())
                            .child(t("Cancel").into_owned())
                            .on_click(|_, _, cx| {
                                PICKING.with(|p| p.borrow_mut().take());
                                cx.refresh_windows();
                            }),
                    ),
            )
            .child(list)
    }
}

fn picker(state: &Entity<AppState>, part: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    let view = PICKER.with(|p| {
        let mut p = p.borrow_mut();
        if let Some(v) = p.as_ref().filter(|v| v.read(cx).part == part) {
            return v.clone();
        }
        let (st, id) = (state.clone(), part.to_owned());
        let v = cx.new(|cx| PlacePicker::new(st, id, window, cx));
        *p = Some(v.clone());
        v
    });
    view.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(kinds: &[&str]) -> Vec<Part> {
        kinds.iter().map(|k| make(k, 25., None)).collect()
    }

    #[test]
    fn a_wide_channel_list_part_keeps_room_under_the_banner() {
        use crate::ui::sidebar::{PART_BANNER_MAX, part_banner_height};
        // a whole-window part: a strip, not a 16:9 picture that hides the list
        assert_eq!(part_banner_height(846.), PART_BANNER_MAX);
        // a narrow part keeps 16:9
        assert!((part_banner_height(160.) - 90.).abs() < 1e-3);
        assert_eq!(part_banner_height(0.), PART_BANNER_MAX);
    }

    #[test]
    fn resize_keeps_both_neighbours() {
        let p = parts(&["here", "members"]);
        let r = resize_at(&p, 0, 80.);
        assert!(r[1].size >= MIN_SIZE * 0.5 - 1e-9);
        assert!((r[0].size + r[1].size - 50.).abs() < 1e-9);
    }

    #[test]
    fn side_part_splits_here() {
        let p = parts(&["here", "members"]);
        let r = with_side_part(&p, "/friends");
        assert_eq!(r.len(), 3);
        assert_eq!(r[1].kind, "place");
        assert_eq!(r[1].path.as_deref(), Some("/friends"));
        assert_eq!(side_part_id(&r), Some(r[1].id.clone()));
    }

    #[test]
    fn resize_clamps_at_the_least_share() {
        let p = parts(&["here", "members", "call"]);
        let r = resize_at(&p, 1, -500.);
        assert!((r[1].size - MIN_SIZE * 0.75).abs() < 1e-9);
        assert!((r.iter().map(|x| x.size).sum::<f64>() - 75.).abs() < 1e-9);
        // the last part has no line under it
        assert_eq!(resize_at(&p, 2, 10.), p);
    }

    #[test]
    fn a_dragged_part_takes_its_place() {
        let p = parts(&["here", "members", "call"]);
        let r = move_to(&p, &p[0].id, 2);
        assert_eq!(r.iter().map(|x| x.kind.as_str()).collect::<Vec<_>>(), ["members", "call", "here"]);
        let r = move_to(&p, &p[2].id, 0);
        assert_eq!(r[0].kind, "call");
        assert_eq!(move_to(&p, "nope", 0), p);
    }

    #[test]
    fn split_and_remove_keep_one_to_four() {
        let mut p = parts(&["here", "members"]);
        for _ in 0..5 {
            p = split_part(&p, &p[0].id.clone(), "call", None);
        }
        assert_eq!(p.len(), MAX_PARTS);
        while let Some(last) = p.iter().rev().find(|x| x.kind != "here").map(|x| x.id.clone()) {
            p = remove_part(&p, &last);
        }
        // "where I am" alone: the page itself, nothing forced around it
        assert_eq!(p.len(), MIN_PARTS);
        assert_eq!(remove_part(&p, &p[0].id.clone()).len(), MIN_PARTS);
    }

    #[test]
    fn here_moves() {
        let p = parts(&["here", "members"]);
        let r = set_kind(&p, &p[1].id, "here", None);
        assert_eq!(r[0].kind, "members");
        assert_eq!(r[1].kind, "here");
    }
}

fn channel_id(c: &v0::Channel) -> String {
    match c {
        v0::Channel::SavedMessages { id, .. }
        | v0::Channel::DirectMessage { id, .. }
        | v0::Channel::Group { id, .. }
        | v0::Channel::TextChannel { id, .. } => id.clone(),
    }
}
