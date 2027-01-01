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
//! (`call.rs`), or a widget (`widgets.rs`). They stand in rows, one to four
//! beside each other (`grid.rs`: the rules; `board.rs`: the drawing;
//! `arrange.rs`: moving them by hand; `gallery.rs`: adding one). The lines
//! between them drag; a row folds to its 30 px bar. On while
//! Settings › Appearance › Screen layout is "Automatic" and the window is
//! tall (at least 900 px high, at most 5/6 as wide as high). The choices
//! are kept by `ui/settings/screen_layout.rs` (lane setx) on this device.
//!
//! Wiring: the shell draws [`render`] instead of the page while [`on`], and
//! hides its own channel list while [`list_in_parts`].

pub mod arrange;
mod board;
pub mod call;
pub mod gallery;
pub mod grid;
pub mod tower;
pub mod widgets;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window, anchored,
    canvas, deferred, div, point, prelude::FluentBuilder, px,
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
use crate::ui::settings::screen_layout::{self as store, MAX_PARTS, MAX_ROWS, MIN_PARTS, Part};
use crate::ui::tabs::side::PlaceView;

use grid::BAR;

thread_local! {
    static TALL: Cell<bool> = const { Cell::new(false) };
    /// `screen-parts force`: drawn on any window (development)
    static FORCE: Cell<bool> = const { Cell::new(false) };
    /// the part choosing its place
    static PICKING: RefCell<Option<String>> = const { RefCell::new(None) };
    static PICKER: RefCell<Option<Entity<PlacePicker>>> = const { RefCell::new(None) };
    /// the place parts, by part id
    static PLACES: RefCell<HashMap<String, Entity<PlaceView>>> = RefCell::new(HashMap::new());
    /// the line under the hand
    static RESIZE: Cell<Option<Line>> = const { Cell::new(None) };
    /// the split view's side tab, last seen (kept in step with its part)
    static SIDE_SEEN: RefCell<Option<String>> = const { RefCell::new(None) };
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

/// A line between two rows, or after part `cell` of a row, while it drags
#[derive(Clone, Copy)]
struct Line {
    row: usize,
    cell: Option<usize>,
    last: f32,
    moved: bool,
}

/// (lane tall) A part bar control's tooltip, placed by the control's own
/// box (above the whole control, hidden while its menu is open) so it never
/// covers the control or the menu it opens. `key` is the control's id;
/// [`control_probe`] in the control records its box.
fn control_tip(
    key: &str,
    text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    let key = key.to_owned();
    crate::ui::kit::tooltip::tooltip_at(text, move || {
        CONTROL_BOX.with(|m| m.borrow().get(&key).copied())
    })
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
    canvas(
        move |b, _, _| CONTROL_BOX.with(|m| m.borrow_mut().insert(key, b)),
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// (lane tall) The keys that switch wide and tall (Ctrl+Shift+L is
/// streamer mode, so the free Y is used; Command on a Mac)
pub const TOGGLE_KEYS: [&str; 3] = if cfg!(target_os = "macos") {
    ["Cmd", "Shift", "Y"]
} else {
    ["Ctrl", "Shift", "Y"]
};

/// (lane tall) Whether a key press is the wide/tall shortcut
pub fn is_toggle_key(k: &gpui::Keystroke) -> bool {
    let main = if cfg!(target_os = "macos") {
        k.modifiers.platform
    } else {
        k.modifiers.control
    };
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
            let (x, y, w, h) = (
                f32::from(b.origin.x) as i32,
                f32::from(b.origin.y) as i32,
                f32::from(b.size.width) as i32,
                f32::from(b.size.height) as i32,
            );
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
    let Some(target) = parts.iter().find(|p| p.id == id).cloned() else {
        return parts.to_vec();
    };
    let path = if kind == "place" {
        path.or(target.path.clone())
    } else {
        None
    };
    if kind == "here" && target.kind != "here" {
        return parts
            .iter()
            .map(|p| {
                if p.id == id {
                    Part {
                        kind: "here".into(),
                        path: None,
                        ..p.clone()
                    }
                } else if p.kind == "here" {
                    Part {
                        kind: target.kind.clone(),
                        path: target.path.clone(),
                        ..p.clone()
                    }
                } else {
                    p.clone()
                }
            })
            .collect();
    }
    if target.kind == "here" && kind != "here" {
        let other = parts
            .iter()
            .find(|p| p.id != id)
            .map(|p| p.id.clone())
            .unwrap_or_default();
        return parts
            .iter()
            .map(|p| {
                if p.id == id {
                    Part {
                        kind: kind.into(),
                        path: path.clone(),
                        ..p.clone()
                    }
                } else if p.id == other {
                    Part {
                        kind: "here".into(),
                        path: None,
                        ..p.clone()
                    }
                } else {
                    p.clone()
                }
            })
            .collect();
    }
    parts
        .iter()
        .map(|p| {
            if p.id == id {
                Part {
                    kind: kind.into(),
                    path: path.clone(),
                    ..p.clone()
                }
            } else {
                p.clone()
            }
        })
        .collect()
}

/// `withSidePart`: split view on a tall window shows the side tab in the
/// first `place` part (made when there is none)
fn with_side_part(parts: &[Part], path: &str) -> Vec<Part> {
    if parts.iter().any(|p| p.kind == "place") {
        return parts.to_vec();
    }
    if let Some(here) = parts.iter().find(|p| p.kind == "here")
        && parts.len() < MAX_PARTS
        && grid::rows(parts).len() < MAX_ROWS
    {
        return grid::split(parts, &here.id.clone(), "place", Some(path.to_owned()));
    }
    match parts.iter().rev().find(|p| p.kind != "here") {
        Some(last) => set_kind(parts, &last.id.clone(), "place", Some(path.to_owned())),
        None => parts.to_vec(),
    }
}

/// `sidePartId`
fn side_part_id(parts: &[Part]) -> Option<String> {
    parts
        .iter()
        .find(|p| p.kind == "place")
        .map(|p| p.id.clone())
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
pub fn set_window(window: &Window, cx: &mut App) {
    let size = window.viewport_size();
    let (w, h) = (f32::from(size.width), f32::from(size.height));
    let tall = store::is_tall(w, h);
    TALL.with(|t| t.set(tall));
    let screen = window.display(cx).map(|d| {
        let b = d.bounds();
        store::screen_key(
            f32::from(b.origin.x) as i32,
            f32::from(b.origin.y) as i32,
            f32::from(b.size.width) as i32,
            f32::from(b.size.height) as i32,
        )
    });
    let l = store::get();
    let next = if FORCE.with(Cell::get) {
        Some(l.arrangement.clone())
    } else {
        store::effective(&l, screen.as_deref(), tall)
    };
    // this screen remembers another arrangement than the one in use: its
    // parts come too (they stayed those of the other screen)
    if let Some(id) = next.as_deref().filter(|id| *id != l.arrangement) {
        store::change(|l| store::apply_arrangement(l, id));
    }
    // no parts on screen: what they held goes
    if next.as_deref().is_none_or(|id| id == store::TOWER) {
        forget_parts(&[], cx);
    }
    let was = ARR.with(|a| a.borrow().is_some());
    // the first time it turns tall by itself: a small note (once)
    if next.is_some() && !was && !l.noted && !FORCE.with(Cell::get) && tall {
        tower::note_now();
        store::change(|l| l.noted = true);
    }
    let off = next.is_none();
    SCREEN.with(|s| *s.borrow_mut() = screen);
    ARR.with(|a| *a.borrow_mut() = next);
    if off {
        arrange::stop(cx);
    }
}

/// Lets go of the views of parts that are not in `parts`
fn forget_parts(parts: &[Part], cx: &mut App) {
    let gone: Vec<Entity<PlaceView>> = PLACES.with(|m| {
        let mut m = m.borrow_mut();
        let ids: Vec<String> = m
            .keys()
            .filter(|id| !parts.iter().any(|p| &p.id == *id && p.kind == "place"))
            .cloned()
            .collect();
        ids.iter().filter_map(|id| m.remove(id)).collect()
    });
    for view in gone {
        view.update(cx, |v, cx| v.release(cx));
    }
    let has = |kind: &str| parts.iter().any(|p| p.kind == kind);
    if !has("mentions") {
        MENTIONS.with(|m| m.borrow_mut().take());
    }
    if !has("callchat") {
        CALL_CHAT.with(|m| m.borrow_mut().take());
    }
    widgets::keep(parts);
    board::keep(parts);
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
    on() && !matches!(
        route,
        Route::Discover | Route::Designs { .. } | Route::Developers { .. } | Route::Video { .. }
    )
}

/// The tall frame (strip on top, account bar below) is there: the parts, and
/// the full pages that are read in it, Discover and Designs, which would
/// else bring the server rail back at the side.
pub fn framed(route: &Route) -> bool {
    on_for(route) || (on() && matches!(route, Route::Discover | Route::Designs { .. }))
}

/// `screen-parts force|auto|<preset>|split <n>|fold <n>|kind <n> <kind>|place <n> <path>|pick <n>`
pub fn dev(arg: &str, cx: &mut App) {
    let mut it = arg.split_whitespace();
    let cmd = it.next().unwrap_or_default();
    let a = it.next().unwrap_or_default().to_owned();
    let b = it.next().map(str::to_owned);
    let c = it.next();
    let parts = store::get().parts;
    let nth = |n: &str| {
        parts
            .get(n.parse::<usize>().unwrap_or(0))
            .map(|p| p.id.clone())
    };
    match cmd {
        "force" => FORCE.with(|f| f.set(a != "off")),
        // (lane tall) `screen-parts arr <id>`, `mode <off|auto|always>`, `toggle`
        "arr" => store::change(|l| store::apply_arrangement(l, &a)),
        "mode" => store::change(|l| l.mode = a.clone()),
        "toggle" => toggle(cx),
        "note" => tower::note_now(),
        // the ☰ button, without a click (Arabic mirrors the window)
        "list" => tower::toggle_list(cx),
        "chat" | "rooms" | "call" | "stream" => {
            let second = parts
                .iter()
                .find(|p| p.kind == "place")
                .and_then(|p| p.path.clone());
            save(store::preset(cmd, second), cx)
        }
        "split" => {
            if let Some(id) = nth(&a) {
                save(
                    grid::split(&parts, &id, b.as_deref().unwrap_or("members"), None),
                    cx,
                )
            }
        }
        "fold" => {
            if let Some(id) = nth(&a) {
                save(grid::fold(&parts, &id), cx)
            }
        }
        // `add <kind> [path]`, `beside <n> <row> <cell>`, `items <n> <a,b,c>`
        "add" => {
            if let Some((next, _)) = grid::add(&parts, &a, b, board::area().w.max(600.)) {
                arrange::commit(next, cx)
            }
        }
        "beside" => {
            let n = |v: Option<&str>| v.and_then(|v| v.parse().ok()).unwrap_or(0);
            if let Some(id) = nth(&a) {
                save(
                    grid::put(
                        &parts,
                        &id,
                        grid::Spot::Beside {
                            row: n(b.as_deref()),
                            cell: n(c),
                        },
                    ),
                    cx,
                )
            }
        }
        "size" => {
            if let (Some(id), Some(size)) = (nth(&a), b.and_then(|b| b.parse().ok())) {
                save(update_part(&parts, &id, |p| p.size = size), cx)
            }
        }
        "items" => {
            if let (Some(id), Some(list)) = (nth(&a), b) {
                save(
                    update_part(&parts, &id, |p| {
                        p.items = list.split(',').map(str::to_owned).collect()
                    }),
                    cx,
                )
            }
        }
        #[cfg(debug_assertions)]
        "picture" => {
            if let (Some(id), Some(path)) = (nth(&a), b) {
                cx.spawn(async move |cx| widgets::set_picture(id, path.into(), cx).await)
                    .detach();
            }
        }
        #[cfg(debug_assertions)]
        "arrange" | "lift" | "hand" | "drop" | "back" | "key" | "undo" => {
            arrange::dev(cmd, &a, b.as_deref(), c, cx)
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
        "chips" => (t("Channels in one line").into_owned(), "dots-three"),
        "clock" => (t("Clock and date").into_owned(), "clock"),
        "picture" => (t("Picture").into_owned(), "image"),
        "shortcuts" => (t("Shortcuts").into_owned(), "squares-four"),
        "voice" => (t("In voice now").into_owned(), "speaker-high"),
        "friends" => (t("Friends online").into_owned(), "users"),
        "chats" => (t("Conversations").into_owned(), "chat-circle"),
        "events" => (t("Coming events").into_owned(), "calendar"),
        _ => place_name(s, part.path.as_deref()),
    }
}

fn place_name(s: &AppState, path: Option<&str>) -> (String, &'static str) {
    let Some(path) = path else {
        return (t("A place").into_owned(), "compass");
    };
    match crate::ui::tabs::path_route(path) {
        Route::Channel { server, channel } => {
            let name = match s.store.channels.get(&channel) {
                Some(v0::Channel::TextChannel { name, .. }) => name.clone(),
                _ => return (t("A channel").into_owned(), "hash"),
            };
            let server = s
                .store
                .servers
                .get(&server)
                .map(|sv| sv.name.clone())
                .unwrap_or_default();
            let glyph = if crate::ui::voice_channel::is_voice(s, &channel) {
                "speaker-high"
            } else {
                "hash"
            };
            (format!("{name} · {server}"), glyph)
        }
        Route::Conversation(channel) => match s.store.channels.get(&channel) {
            Some(v0::Channel::SavedMessages { .. }) => {
                (t("Saved notes").into_owned(), "chat-circle")
            }
            Some(_) => {
                let name = crate::ui::tabs::label(s, path, false).name;
                (
                    if name.is_empty() {
                        t("Conversation").into_owned()
                    } else {
                        name
                    },
                    "chat-circle",
                )
            }
            None => (t("A channel").into_owned(), "hash"),
        },
        Route::Friends => (t("Friends").into_owned(), "users-three"),
        Route::Video { site, .. } => (site.unwrap_or_else(|| t("Video").into_owned()), "play"),
        Route::Browse { page } => (page.unwrap_or_else(|| t("Web page").into_owned()), "globe"),
        Route::Server(server) => (
            s.store
                .servers
                .get(&server)
                .map(|sv| sv.name.clone())
                .unwrap_or_else(|| t("Server").into_owned()),
            "house",
        ),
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
                    .on(move |_: &mut Window, cx: &mut App| {
                        save(set_kind(&store::get().parts, &id, k, None), cx)
                    }),
            )
        };
        let mut e = vec![
            Entry::Heading(t("Location").into_owned().into()),
            kind("here", t("Where I am (main page)").into_owned(), "compass"),
            Entry::Item(
                Item::new(
                    "part-place",
                    t("A place of its own: channel or chat").into_owned(),
                )
                .icon("at")
                .selected(now == "place")
                .on({
                    let id = id.clone();
                    move |_, cx| {
                        PICKING.with(|p| *p.borrow_mut() = Some(id.clone()));
                        cx.refresh_windows();
                    }
                }),
            ),
            Entry::Heading(t("Call").into_owned().into()),
            kind("call", t("People and buttons").into_owned(), "users"),
            kind("stage", t("Screen share").into_owned(), "monitor"),
            kind(
                "callchat",
                t("Call chat").into_owned(),
                "chat-centered-text",
            ),
            Entry::Heading(t("Server and mine").into_owned().into()),
            kind("channels", t("Channel list").into_owned(), "list"),
            kind(
                "chips",
                t("Channels in one line").into_owned(),
                "dots-three",
            ),
            kind("members", t("Members").into_owned(), "users-three"),
            kind("mentions", t("Mentions").into_owned(), "at"),
        ];
        // (lane tall) a video (YouTube and the other players of the video
        // tab) in a part of its own: watch on the tall screen
        {
            let id = id.clone();
            let video = part.kind == "place"
                && part
                    .path
                    .as_deref()
                    .is_some_and(|p| p.starts_with("/video"));
            e.push(Entry::Heading(t("Watch").into_owned().into()));
            e.push(Entry::Item(
                Item::new("part-video", t("Video (YouTube and more)").into_owned())
                    .icon("play")
                    .selected(video)
                    .on(move |_, cx| {
                        save(
                            set_kind(&store::get().parts, &id, "place", Some("/video".into())),
                            cx,
                        )
                    }),
            ));
        }
        let mut menu = Menu::new(e);
        menu.min_w = 300.;
        menu
    })
}

/// (lane tall) "More": split, move up or down, remove, the saved setups,
/// back to the usual layout, the settings
fn more_menu(state: &Entity<AppState>, part: &Part) -> Build {
    let (st, part) = (state.clone(), part.clone());
    std::rc::Rc::new(move |_, _| {
        let id = part.id.clone();
        let mut e = Vec::new();
        if part.kind == "place"
            && let Some(path) = part.path.clone()
        {
            if crate::ui::tabs::bar_visible() {
                let path = path.clone();
                e.push(Entry::Item(
                    Item::new("part-tab", t("Open in a new tab").into_owned())
                        .icon("plus")
                        .on(move |_, cx| {
                            crate::ui::tabs::open_path(&path, cx);
                        }),
                ));
            }
            if crate::ui::menus::prefs::own_window() {
                let st = st.clone();
                e.push(Entry::Item(
                    Item::new("part-window", t("Open in a new window").into_owned())
                        .icon("arrow-square-out")
                        .on(move |_, cx| {
                            crate::ui::screens::windows::open_place(&st, path.clone(), cx);
                        }),
                ));
            }
            e.push(Entry::Divider);
        }
        e.push(arrange_entry());
        let parts = store::get().parts;
        let rows = grid::rows(&parts);
        if parts.len() < MAX_PARTS && rows.len() < MAX_ROWS {
            let id = id.clone();
            e.push(Entry::Item(
                Item::new("part-split", t("Split the part").into_owned())
                    .icon("arrows-out-line-vertical")
                    .on(move |_, cx| {
                        arrange::commit(grid::split(&store::get().parts, &id, "members", None), cx)
                    }),
            ));
        }
        let at = rows
            .iter()
            .position(|r| r.cells.iter().any(|p| p.id == id))
            .unwrap_or(0);
        let shared = rows.get(at).is_some_and(|r| r.cells.len() > 1);
        for (key, label, glyph, dir, can) in [
            (
                "part-up",
                t("Move up"),
                "caret-up",
                grid::Dir::Up,
                at > 0 || shared,
            ),
            (
                "part-down",
                t("Move down"),
                "caret-down",
                grid::Dir::Down,
                at + 1 < rows.len() || shared,
            ),
        ] {
            if can {
                let id = id.clone();
                e.push(Entry::Item(
                    Item::new(key, label.into_owned())
                        .icon(glyph)
                        .on(move |_, cx| {
                            arrange::commit(
                                grid::step(&store::get().parts, &id, dir, board::area().w),
                                cx,
                            )
                        }),
                ));
            }
        }
        if parts.len() > MIN_PARTS && part.kind != "here" {
            e.push(remove_entry(&id));
        }
        let setups = store::get().setups;
        if !setups.is_empty() {
            e.push(Entry::Divider);
            for setup in setups {
                let sid = setup.id.clone();
                e.push(Entry::Item(
                    Item::new(
                        SharedString::from(format!("part-setup-{}", setup.id)),
                        setup.name.clone(),
                    )
                    .icon("squares-four")
                    .on(move |_, cx| {
                        store::change(|l| store::apply_setup(l, &sid));
                        cx.refresh_windows();
                    }),
                ));
            }
        }
        e.push(Entry::Divider);
        e.push(Entry::Item(
            Item::new("part-off", t("Use wide").into_owned())
                .icon("monitor")
                .on(|_, cx| toggle(cx)),
        ));
        let st2 = st.clone();
        e.push(Entry::Item(
            Item::new("part-settings", t("Screen layout settings").into_owned())
                .icon("sliders-horizontal")
                .on(move |_, cx| {
                    st2.update(cx, |s, cx| {
                        s.open_settings(
                            crate::state::SettingsTarget::User("screen-layout".into()),
                            cx,
                        )
                    });
                }),
        ));
        let mut menu = Menu::new(e);
        menu.min_w = 230.;
        menu
    })
}

/// "Arrange Zrzur": the mode that moves everything by hand
fn arrange_entry() -> Entry {
    Entry::Item(
        Item::new("part-arrange", t("Arrange Zrzur").into_owned())
            .icon("squares-four")
            .on(|_, cx| arrange::start(cx)),
    )
}

fn remove_entry(id: &str) -> Entry {
    let id = id.to_owned();
    Entry::Item(
        Item::new("part-remove", t("Remove the part").into_owned())
            .icon("trash")
            .destructive()
            .on(move |_, cx| arrange::commit(grid::remove(&store::get().parts, &id), cx)),
    )
}

/// A widget's menu (right click): what it shows, arrange, remove
fn widget_menu(state: &Entity<AppState>, part: &Part) -> Build {
    let (st, part) = (state.clone(), part.clone());
    std::rc::Rc::new(move |_, _| {
        let mut e = vec![];
        if matches!(part.kind.as_str(), "picture" | "shortcuts") {
            let (st, p) = (st.clone(), part.clone());
            let label = if part.kind == "picture" {
                t("Choose a picture")
            } else {
                t("Choose shortcuts")
            };
            e.push(Entry::Item(
                Item::new("widget-set", label.into_owned())
                    .icon("pencil-simple")
                    .on(move |window, cx| change_content(&st, &p, window, cx)),
            ));
        }
        e.push(arrange_entry());
        e.push(Entry::Divider);
        e.push(remove_entry(&part.id));
        let mut menu = Menu::new(e);
        menu.min_w = 200.;
        menu
    })
}

/// Asks what a place, picture or shortcuts part shows
fn change_content(state: &Entity<AppState>, part: &Part, window: &mut Window, cx: &mut App) {
    match part.kind.as_str() {
        "place" => {
            PICKING.with(|p| *p.borrow_mut() = Some(part.id.clone()));
            cx.refresh_windows();
        }
        "picture" => widgets::choose_picture(part.id.clone(), cx),
        "shortcuts" => gallery::open_shortcuts(state, &part.id, window, cx),
        _ => {}
    }
}

/// The slim part bar (design "part-bar"): grip, what it shows and from
/// where, the size while a line is dragged, "Shows", fold, more. Away from
/// the mouse everything but the title is quieter.
fn bar(state: &Entity<AppState>, part: &Part, at: grid::Rect, cx: &App) -> AnyElement {
    let (name, glyph) = part_name(state.read(cx), part);
    let (title, sub) = match name.split_once(" · ") {
        Some((a, b)) => (a.to_owned(), Some(b.to_owned())),
        None => (name.clone(), None),
    };
    let folded = part.folded;
    let group = SharedString::from(format!("part-bar-{}", part.id));
    let quiet =
        |d: gpui::Stateful<gpui::Div>| d.opacity(0.6).group_hover(group.clone(), |d| d.opacity(1.));
    let (st, st2, p, p2, id) = (
        state.clone(),
        state.clone(),
        part.clone(),
        part.clone(),
        part.id.clone(),
    );
    let grip = part.id.clone();
    // beside others there is less room: "Shows" is its arrow alone
    let narrow = at.w < 330.;
    let fold_label = if folded {
        t("Unfold this part")
    } else {
        t("Fold this part")
    }
    .into_owned();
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
        .when(!folded, |d| {
            d.border_b_1().border_color(tok::border_subtle())
        })
        .child(
            quiet(div().id(SharedString::from(format!("part-grip-{}", part.id))))
                .relative()
                .child(control_probe(&format!("part-grip-{}", part.id)))
                .flex_none()
                .cursor_grab()
                .tooltip(control_tip(
                    &format!("part-grip-{}", part.id),
                    t("Drag the part to move it").into_owned(),
                ))
                .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                    cx.stop_propagation();
                    arrange::press(&grip, ev.position, cx);
                })
                .child(icon("dots-six-vertical", 14., tok::fg_muted())),
        )
        .child(icon(glyph, 15., tok::fg_secondary()))
        .child(
            crate::ui::kit::hrow()
                .min_w_0()
                .flex_1()
                .gap(px(6.))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(13.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(tok::fg_primary())
                        .child(title),
                )
                .children(sub.map(|s| {
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(tok::fg_muted())
                        .child(s)
                })),
        )
        .when(dragging && !folded, |d| {
            d.child(
                div()
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(tok::fg_muted())
                    .child(format!("{:.0} × {:.0}", at.w, at.h)),
            )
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
                .tooltip(control_tip(
                    &format!("part-shows-{}", part.id),
                    t_args(
                        "Change what this part shows: {0}",
                        &[("0", Arg::Str(name.clone().into()))],
                    ),
                ))
                .when(!narrow, |d| d.child(t("Shows").into_owned()))
                .child(icon("caret-down", 12., tok::fg_muted()))
                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                    cx.stop_propagation();
                    open_at(ev.position, Some(&st), shows_menu(&st, &p), window, cx)
                }),
        )
        .child(
            quiet(small(SharedString::from(format!("part-fold-{}", part.id))))
                .tooltip(control_tip(&format!("part-fold-{}", part.id), fold_label))
                .child(icon(
                    if folded { "caret-down" } else { "caret-up" },
                    15.,
                    tok::fg_muted(),
                ))
                .on_click(move |_, _, cx| {
                    arrange::commit(grid::fold(&store::get().parts, &id), cx)
                }),
        )
        .child(
            quiet(small(SharedString::from(format!("part-more-{}", part.id))))
                .tooltip(control_tip(
                    &format!("part-more-{}", part.id),
                    t("More").into_owned(),
                ))
                .child(icon("dots-three", 16., tok::fg_muted()))
                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                    cx.stop_propagation();
                    open_at(ev.position, Some(&st2), more_menu(&st2, &p2), window, cx)
                }),
        )
        .into_any_element()
}

fn empty(
    text: String,
    action: Option<(String, Box<dyn Fn(&mut Window, &mut App) + 'static>)>,
    cx: &App,
) -> AnyElement {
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
                .on_click(move |_, window, cx| f(window, cx))
        }))
        .into_any_element()
}

// ---------------------------------------------------------------- the parts

/// (lane tall) The tall layout: the server strip on top, the account card
/// under everything, and between them the chat tower (the default) or the
/// parts on top of each other; `page` is the page you are on
pub fn render(
    state: &Entity<AppState>,
    page: AnyElement,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    if !on_for(&state.read(cx).route) {
        // a full page: nothing of the parts is on screen
        arrange::stop(cx);
        forget_parts(&[], cx);
        let body = div()
            .relative()
            .size_full()
            .min_w_0()
            .flex()
            .overflow_hidden()
            .rounded(px(10.))
            .border_1()
            .border_color(tok::border_subtle())
            .child(page)
            .child(round_corners(10., 1.))
            .into_any_element();
        return tower::frame(state, body, window, cx);
    }
    let body = if tower_on() {
        tower::body(state, page, cx)
    } else {
        parts_column(state, page, window, cx)
    };
    tower::frame(state, body, window, cx)
}

/// The window in parts, `page` (the page you are on) in the "here" part
fn parts_column(
    state: &Entity<AppState>,
    page: AnyElement,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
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
    // what parts no longer shown held goes
    forget_parts(&parts, cx);

    let rtl = crate::ui::is_rtl();
    let arranging = arrange::on();
    let carried = arrange::carried(window);
    let parts = arrange::shown(parts);
    let area = {
        let a = board::area();
        let v = window.viewport_size();
        // (nothing drawn yet: about right, corrected in the same frame)
        if a.w > 0. {
            a
        } else {
            grid::Rect {
                w: f32::from(v.width) - 16.,
                h: f32::from(v.height) - 180.,
                ..a
            }
        }
    };
    let places = grid::places(&parts, area.w, area.h, rtl);
    let mut board = board::board(parts.clone(), rtl);
    let mut page = Some(page);
    if let Some((id, at)) = &carried {
        board.put(board::Slot::Open(id.clone()), arrange::open_place());
        board.carry(id.clone(), *at);
    }
    for part in parts.iter() {
        let id = part.id.clone();
        let held = carried
            .as_ref()
            .filter(|(c, _)| *c == id)
            .map(|(_, at)| *at);
        let at = held.or_else(|| places.of(&id)).unwrap_or_default();
        let widget = grid::is_widget(&part.kind);
        // a large part in the hand is a card with its name
        let as_card = held.is_some() && !widget;
        let body: Option<AnyElement> = (!part.folded && !as_card).then(|| {
            if picking.as_deref() == Some(id.as_str()) {
                return picker(state, &id, window, cx);
            }
            match part.kind.as_str() {
                "here" => page.take().unwrap_or_else(|| div().into_any_element()),
                "place" => {
                    let path = if side_id.as_deref() == Some(id.as_str()) {
                        side.clone()
                    } else {
                        part.path.clone()
                    };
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
                                .when(is_side, |d| {
                                    d.on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        crate::ui::tabs::focus(true, cx)
                                    })
                                })
                                .child(view)
                                .into_any_element()
                        }
                        None => {
                            let pid = id.clone();
                            empty(
                                t("This part shows a place of its own.").into_owned(),
                                Some((
                                    t("Choose a place").into_owned(),
                                    Box::new(move |_: &mut Window, cx: &mut App| {
                                        PICKING.with(|p| *p.borrow_mut() = Some(pid.clone()));
                                        cx.refresh_windows();
                                    }),
                                )),
                                cx,
                            )
                        }
                    }
                }
                "chips" => tower::chips(state, false, cx),
                _ if widget => widgets::render(state, part, at, cx),
                "channels" => {
                    let server = state.read(cx).current_server().map(str::to_owned);
                    div()
                        .relative()
                        .size_full()
                        .flex()
                        .flex_col()
                        .min_h_0()
                        // a wide part fills its width in columns (`ListColumns`)
                        .child(crate::ui::sidebar::channel_list_columns(
                            state,
                            server.as_deref(),
                            at.w - 2.,
                            cx,
                        ))
                        .into_any_element()
                }
                "call" => call::render(state, cx),
                // (lane tall) the call's own page: the shared screen, the
                // tiles (green while speaking) and the buttons
                "stage" => match crate::voice::current_channel(cx) {
                    Some(room) => crate::ui::voice_channel::render(state, &room, None, window, cx),
                    None => empty(
                        t("Join a voice room: its shared screen and people show here.")
                            .into_owned(),
                        None,
                        cx,
                    ),
                },
                // (lane tall) the chat of the call you are in, in big text
                "callchat" => match crate::voice::current_channel(cx) {
                    Some(room) => {
                        let linked =
                            crate::ui::voice_channel::room_chat_of(state.read(cx), &room).0;
                        let view = CALL_CHAT.with(|c| {
                            let mut c = c.borrow_mut();
                            if c.as_ref().is_none_or(|(id, _)| id != &linked) {
                                let (st, ch) = (state.clone(), linked.clone());
                                *c = Some((
                                    linked.clone(),
                                    cx.new(|cx| {
                                        crate::ui::chat::ChatView::room_chat(st, ch, window, cx)
                                    }),
                                ));
                            }
                            c.as_ref().map(|(_, v)| v.clone())
                        });
                        match view {
                            Some(v) => div().size_full().flex().child(v).into_any_element(),
                            None => div().into_any_element(),
                        }
                    }
                    None => empty(
                        t("Join a voice room: its chat shows here.").into_owned(),
                        None,
                        cx,
                    ),
                },
                // (lane tall) the mentions, as the inbox lists them
                "mentions" => {
                    let view = MENTIONS.with(|m| {
                        m.borrow_mut()
                            .get_or_insert_with(|| {
                                let st = state.clone();
                                cx.new(|cx| {
                                    let mut inbox = crate::ui::inbox::Inbox::new(
                                        st,
                                        crate::ui::inbox::View::Mentions,
                                        window,
                                        cx,
                                    );
                                    inbox.fill = true;
                                    inbox
                                })
                            })
                            .clone()
                    });
                    // the inbox scrolls its own list (a scroll around it would
                    // give it no height to scroll in)
                    div()
                        .id("part-mentions")
                        .size_full()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .child(view)
                        .into_any_element()
                }
                _ => {
                    let open = state.read(cx).current_channel().is_some_and(|c| {
                        matches!(
                            state.read(cx).store.channels.get(&c),
                            Some(v0::Channel::TextChannel { .. } | v0::Channel::Group { .. })
                        )
                    });
                    // (lane screens) a wide part fills its width in columns (`membersClass`)
                    match open
                        .then(|| crate::ui::members::panel_columns(state, at.w - 2., cx))
                        .flatten()
                    {
                        Some(list) => div()
                            .id("part-members")
                            .relative()
                            .size_full()
                            .pt(px(4.))
                            .child(list)
                            .into_any_element(),
                        None => empty(
                            t("Open a channel to see who is in it.").into_owned(),
                            None,
                            cx,
                        ),
                    }
                }
            }
        });
        let (name, glyph) = part_name(state.read(cx), part);
        let bare = widget || part.kind == "chips";
        let boxed = v_flex()
            .id(SharedString::from(format!("part-box-{id}")))
            .size_full()
            .min_h_0()
            .overflow_hidden()
            .bg(tok::bg_sidebar())
            .rounded(px(10.))
            .border_1()
            .border_color(tok::border_subtle())
            .when(held.is_some(), arrange::lift)
            .when(as_card, |d| d.child(arrange::card(name.clone(), glyph)))
            // widgets and the line of channels have no bar of their own
            .when(!as_card && (!bare || part.folded), |d| {
                // while arranging the cover has the name and the buttons
                d.child(if arranging {
                    div()
                        .flex_none()
                        .w_full()
                        .h(px(BAR))
                        .bg(tok::bg_raised().opacity(0.6))
                        .into_any_element()
                } else {
                    bar(state, part, at, cx)
                })
            })
            .children(body.map(|b| div().flex_1().min_h_0().min_w_0().flex().child(b)))
            .when(bare && !arranging, |d| {
                let (st, p) = (state.clone(), part.clone());
                d.on_mouse_down(MouseButton::Right, move |ev, window, cx| {
                    cx.stop_propagation();
                    open_at(ev.position, Some(&st), widget_menu(&st, &p), window, cx)
                })
            });
        // (lane screens) asked for a channel this part already shows: it flashes
        let pane = if part.kind == "here" {
            crate::ui::screens::unique::Pane::Main
        } else if side_id.as_deref() == Some(id.as_str()) {
            crate::ui::screens::unique::Pane::Side
        } else {
            crate::ui::screens::unique::Pane::Part(id.clone())
        };
        let cover = (arranging && held.is_none() && picking.as_deref() != Some(id.as_str()))
            .then(|| arrange::cover(state, part, at, name, glyph));
        let boxed = boxed
            .relative()
            .children(crate::ui::screens::unique::overlay(&pane, window, cx))
            .children(cover)
            .when(held.is_none(), |d| d.child(round_corners(10., 1.)));
        board.put(board::Slot::Part(id), boxed);
    }
    let rows = grid::rows(&parts);
    let moves = |r: &grid::Row| r.fixed().is_none();
    for (row, _) in &places.rows {
        // between rows that cannot change there is nothing to drag
        if rows[..=*row].iter().any(moves) && rows[row + 1..].iter().any(moves) {
            board.put(
                board::Slot::Row(*row),
                line(*row, None, rows[*row].cells.first().map(|p| p.id.clone())),
            );
        }
    }
    for (row, cell, _) in &places.cells {
        if !rows[*row].folded() {
            board.put(
                board::Slot::Cell(*row, *cell),
                line(*row, Some(*cell), None),
            );
        }
    }
    // dragging a line: the whole window follows the pointer
    let drag = RESIZE.with(Cell::get).map(|drags| {
        let size = window.viewport_size();
        deferred(
            anchored().position(point(px(0.), px(0.))).child(
                div()
                    .id("parts-drag")
                    .w(size.width)
                    .h(size.height)
                    .map(|d| {
                        if drags.cell.is_some() {
                            d.cursor_col_resize()
                        } else {
                            d.cursor_row_resize()
                        }
                    })
                    .on_mouse_move(|ev, _, cx| {
                        let Some(line) = RESIZE.with(Cell::get) else {
                            return;
                        };
                        if !ev.dragging() {
                            return line_end(cx);
                        }
                        line_to(
                            line,
                            if line.cell.is_some() {
                                f32::from(ev.position.x)
                            } else {
                                f32::from(ev.position.y)
                            },
                            cx,
                        );
                    })
                    .on_mouse_up(MouseButton::Left, |_, _, cx| line_end(cx)),
            ),
        )
        .with_priority(3)
    });
    div()
        .id("screen-parts")
        .relative()
        .size_full()
        .min_w_0()
        .min_h_0()
        .bg(tok::bg_frame())
        .child(board)
        .children(arrange::follow())
        .children(drag)
        .into_any_element()
}

/// The hand moved a line to `now` (its place along the way it moves)
fn line_to(line: Line, now: f32, cx: &mut App) {
    let delta = now - line.last;
    if delta == 0. {
        return;
    }
    let parts = store::get().parts;
    if !line.moved {
        arrange::remember(parts.clone());
    }
    let a = board::area();
    let next = match line.cell {
        Some(cell) => grid::resize_cell(
            &parts,
            line.row,
            cell,
            if crate::ui::is_rtl() { -delta } else { delta },
            a.w,
        ),
        None => grid::resize_row(&parts, line.row, delta, a.h),
    };
    RESIZE.with(|r| {
        r.set(Some(Line {
            last: now,
            moved: true,
            ..line
        }))
    });
    // on disk once, when the hand lets go
    store::change_live(|l| l.parts = next);
    cx.refresh_windows();
}

fn line_end(cx: &mut App) {
    if RESIZE.with(Cell::take).is_some_and(|l| l.moved) {
        store::change(|_| {});
    }
    cx.refresh_windows();
}

/// The line under row `row`, or after part `cell` of it. A double click on
/// a line under a row folds the row (`first`: its first part).
fn line(row: usize, cell: Option<usize>, first: Option<String>) -> impl IntoElement {
    let across = cell.is_some();
    let group = SharedString::from(format!("part-line-{row}-{}", cell.map_or(-1, |c| c as i64)));
    let color = if arrange::on() {
        tok::accent().opacity(0.6)
    } else {
        tok::border_strong()
    };
    div()
        .id(group.clone())
        .group(group.clone())
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .map(|d| {
            if across {
                d.cursor_col_resize()
            } else {
                d.cursor_row_resize()
            }
        })
        // (lane tall) the line takes the keyboard too: Tab to it, then the
        // arrows (Shift: larger steps)
        .tab_index(0)
        .focus_visible(|d| d.bg(tok::nav_hover()))
        .on_key_down(move |ev, _, cx| {
            let step = if ev.keystroke.modifiers.shift {
                120.
            } else {
                24.
            };
            let by = match (ev.keystroke.key.as_str(), across) {
                ("up", false) | ("left", true) => -step,
                ("down", false) | ("right", true) => step,
                _ => return,
            };
            cx.stop_propagation();
            line_to(
                Line {
                    row,
                    cell,
                    last: 0.,
                    moved: false,
                },
                by,
                cx,
            );
            line_end(cx);
        })
        .child(
            div()
                .map(|d| {
                    if across {
                        d.w(px(3.)).h(px(44.))
                    } else {
                        d.w(px(44.)).h(px(3.))
                    }
                })
                .rounded(px(2.))
                .bg(color)
                .group_hover(group, |d| d.bg(tok::accent())),
        )
        .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
            let last = f32::from(if across { ev.position.x } else { ev.position.y });
            RESIZE.with(|r| {
                r.set(Some(Line {
                    row,
                    cell,
                    last,
                    moved: false,
                }))
            });
            cx.refresh_windows();
        })
        .on_click(move |ev, _, cx| {
            if ev.click_count() >= 2
                && let Some(first) = &first
            {
                arrange::commit(grid::fold(&store::get().parts, first), cx)
            }
        })
}

// ---------------------------------------------------------------- the picker

/// `PlacePicker`: any channel of any server, a conversation, Friends
pub struct PlacePicker {
    state: Entity<AppState>,
    part: String,
    input: Entity<InputState>,
}

impl PlacePicker {
    fn new(
        state: Entity<AppState>,
        part: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("Find a channel, a server or a conversation").into_owned())
        });
        cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        input.update(cx, |i, cx| i.focus(window, cx));
        Self { state, part, input }
    }

    fn pick(&self, path: String, cx: &mut App) {
        PICKING.with(|p| p.borrow_mut().take());
        // (lane screens) one channel, one pane: the pane showing it flashes
        let main = self.state.read(cx).route.clone();
        if let Some(there) = crate::ui::screens::unique::open_elsewhere(
            &main,
            &path,
            &crate::ui::screens::unique::Pane::Part(self.part.clone()),
        ) {
            crate::ui::screens::unique::flash(there, cx);
            return;
        }
        arrange::commit(
            set_kind(&store::get().parts, &self.part, "place", Some(path)),
            cx,
        );
    }
}

fn fold(text: &str) -> String {
    text.to_lowercase()
}

impl Render for PlacePicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(
            crate::ui::stream_privacy::Private::Conversations,
            window,
        );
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
        let elsewhere = |path: &str| {
            crate::ui::screens::unique::open_elsewhere(&s.route, path, &here).is_some()
        };
        let mut list = v_flex()
            .id("place-picker-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(10.))
            .pt(px(8.))
            .pb(px(12.))
            .gap(px(10.));
        let friends = t("Friends").into_owned();
        if matches(&friends) {
            let me = me.clone();
            list = list.child(row("pick-friends".into(), "users-three", friends).on_click(
                move |_, _, cx| {
                    let _ = me.update(cx, |p, cx| p.pick("/friends".into(), cx));
                },
            ));
        }
        for server in s.store.ordered_servers() {
            let channels: Vec<(String, String)> = s
                .store
                .server_layout(server)
                .into_iter()
                .flat_map(|(_, list)| list)
                .filter(|id| zrzur_core::permissions::can(&s.store, id, Permission::ViewChannel))
                .filter_map(|id| match s.store.channels.get(&id) {
                    Some(v0::Channel::TextChannel {
                        name, parent: None, ..
                    }) => Some((id.clone(), name.clone())),
                    _ => None,
                })
                .filter(|(_, name)| matches(name) || matches(&server.name))
                .collect();
            if channels.is_empty() {
                continue;
            }
            let url = server
                .icon
                .as_ref()
                .and_then(|f| crate::ui::avatar::file_url(s, f));
            let mut group = v_flex().child(head(
                crate::ui::frame::server_icon(url, &server.name, 20.),
                server.name.clone(),
            ));
            for (cid, name) in channels {
                let glyph = if crate::ui::voice_channel::is_voice(s, &cid) {
                    "speaker-high"
                } else {
                    "hash"
                };
                let path = format!("/server/{}/channel/{cid}", server.id);
                let me = me.clone();
                let taken = elsewhere(&path);
                group = group.child(
                    row(SharedString::from(format!("pick-{cid}")), glyph, name)
                        .when(taken, |d| d.opacity(0.45))
                        .on_click(move |_, _, cx| {
                            let path = path.clone();
                            let _ = me.update(cx, |p, cx| p.pick(path, cx));
                        }),
                );
            }
            list = list.child(group);
        }
        let conversations: Vec<(String, String)> = s
            .store
            .conversations()
            .into_iter()
            .filter(|c| {
                matches!(
                    c,
                    v0::Channel::DirectMessage { .. } | v0::Channel::Group { .. }
                )
            })
            .map(|c| {
                let id = channel_id(c);
                let name = crate::ui::tabs::label(s, &format!("/channel/{id}"), false).name;
                (id, name)
            })
            .filter(|(_, name)| matches(name))
            .take(20)
            .collect();
        if !conversations.is_empty() {
            let mut group = v_flex().child(head(
                icon("chat-circle", 18., tok::fg_muted()).into_any_element(),
                t("Conversations").into_owned(),
            ));
            for (cid, name) in conversations {
                let me = me.clone();
                let taken = elsewhere(&format!("/channel/{cid}"));
                group = group.child(
                    row(
                        SharedString::from(format!("pick-{cid}")),
                        "chat-circle",
                        name,
                    )
                    .when(taken, |d| d.opacity(0.45))
                    .on_click(move |_, _, cx| {
                        let path = format!("/channel/{cid}");
                        let _ = me.update(cx, |p, cx| p.pick(path, cx));
                    }),
                );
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
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(crate::ui::kit::TextField::new(
                                "screen-part-input",
                                &self.input,
                            )),
                    )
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
        kinds.iter().map(|k| store::make(k, 25., None)).collect()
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
    fn side_part_splits_here() {
        let p = parts(&["here", "members"]);
        let r = with_side_part(&p, "/friends");
        assert_eq!(r.len(), 3);
        assert_eq!(r[1].kind, "place");
        assert_eq!(r[1].path.as_deref(), Some("/friends"));
        assert_eq!(side_part_id(&r), Some(r[1].id.clone()));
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
