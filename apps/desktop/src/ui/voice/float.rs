//! The call while you look at another page (the web's
//! `callCard/VoiceCallCardFloat.tsx`, `VoiceCallCardPiP.tsx` and
//! `floatingDrag.ts`): a small card over the main area with who is in the
//! call (or the focused video), a click goes back to the call, and the
//! call's small buttons. Drag it anywhere in the main area (a press only
//! counts as a drag once the pointer moved 4 px, so a drag never opens the
//! call); it stays where it was put, measured from its nearest corner, and
//! comes in three sizes (right click, or "More" on the small card). Both are
//! remembered on this device.

use std::cell::{Cell, RefCell};

use gpui::{
    AnyElement, App, BoxShadow, Entity, InteractiveElement, IntoElement, ObjectFit, ParentElement,
    Pixels, Point, StatefulInteractiveElement, Styled, StyledImage as _, Window, div, hsla, img,
    point, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::{icon, tok};
use crate::state::{AppState, Route};
use crate::ui::avatar::{avatar, user_avatar};
use crate::ui::colors;
use crate::voice::{self, Phase};

/// Room kept between the card and the main area's edges
pub const EDGE_GAP: f32 = 8.;
/// Where the card starts: this far in from the side...
pub const START_GAP: f32 = 16.;
/// ...and below the channel header
pub const TOP_GAP: f32 = 16. + 56.;
/// How far the pointer moves (px) before a press becomes a drag
pub const DRAG_THRESHOLD: f32 = 4.;

/// A corner: top or bottom, left or right
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Corner {
    Tl,
    Tr,
    Bl,
    Br,
}

impl Corner {
    fn left(self) -> bool {
        matches!(self, Corner::Tl | Corner::Bl)
    }
    fn top(self) -> bool {
        matches!(self, Corner::Tl | Corner::Tr)
    }
}

/// Where the card is: its nearest corner and its distance from that
/// corner's two edges, so it keeps its place when the window changes size
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Place {
    pub corner: Corner,
    pub dx: f32,
    pub dy: f32,
}

/// The card's size, chosen from its menu (Maher 2026-12-19: small first)
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum CardSize {
    #[default]
    Small,
    Medium,
    Large,
}

impl CardSize {
    pub const ALL: [CardSize; 3] = [CardSize::Small, CardSize::Medium, CardSize::Large];

    /// Width and height of the card
    pub fn dims(self) -> (f32, f32) {
        match self {
            CardSize::Small => (184., 92.),
            CardSize::Medium => (256., 136.),
            CardSize::Large => (300., 170.),
        }
    }
    /// One button of the card's row
    fn button(self) -> f32 {
        match self {
            CardSize::Small => 28.,
            CardSize::Medium => 32.,
            CardSize::Large => 34.,
        }
    }
    fn glyph(self) -> f32 {
        match self {
            CardSize::Small => 16.,
            CardSize::Medium => 17.,
            CardSize::Large => 18.,
        }
    }
    fn avatar(self) -> f32 {
        match self {
            CardSize::Small => 24.,
            CardSize::Medium => 28.,
            CardSize::Large => 32.,
        }
    }
    fn gap(self) -> f32 {
        match self {
            CardSize::Small => 6.,
            _ => 8.,
        }
    }
    /// Between the faces: room for the avatar frames, half as wide again
    /// as the picture
    fn face_gap(self) -> f32 {
        match self {
            CardSize::Small => 10.,
            _ => 14.,
        }
    }
    /// The small card keeps mute, deafen and hang up in its row; camera,
    /// screen and its own window go under "More"
    pub fn every_button(self) -> bool {
        self != CardSize::Small
    }
    fn label(self) -> String {
        match self {
            CardSize::Small => t("Small card"),
            CardSize::Medium => t("Medium card"),
            CardSize::Large => t("Large card"),
        }
        .into_owned()
    }
}

/// What is remembered on this device
#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
struct Saved {
    #[serde(default)]
    size: CardSize,
    #[serde(default)]
    place: Option<Place>,
}

/// A press on the card: where it went down (area pixels), the pointer's
/// offset in the card, where the card is now, and whether it became a drag
#[derive(Clone, Copy, PartialEq, Debug)]
struct Drag {
    press: (f32, f32),
    off: (f32, f32),
    pos: (f32, f32),
    moved: bool,
}

thread_local! {
    static SAVED: RefCell<Option<Saved>> = const { RefCell::new(None) };
    static DRAG: Cell<Option<Drag>> = const { Cell::new(None) };
    /// The last press was a drag: the click that ends it is not a click
    static WAS_DRAG: Cell<bool> = const { Cell::new(false) };
    /// The main content area of each window (origin and size, window
    /// pixels), measured by [`area_probe`]: the card stays inside it, never
    /// over the sidebar
    static AREA: RefCell<std::collections::HashMap<gpui::WindowId, ((f32, f32), (f32, f32))>> = RefCell::new(Default::default());
}

/// A box in window pixels: left, top, width, height
type Rect = (f32, f32, f32, f32);

thread_local! {
    /// The strip of a call one can join above a conversation (its channel,
    /// its window and its box), measured by [`strip_probe`]
    static STRIP: RefCell<Option<(String, gpui::WindowId, Rect)>> = const { RefCell::new(None) };
}

/// Put inside a conversation's Join strip (a `relative` box): the card keeps
/// clear of it, its Join button was under the card
pub fn strip_probe(channel: &str) -> impl IntoElement {
    let channel = channel.to_owned();
    gpui::canvas(
        move |b, window, _| {
            let rect = (
                b.origin.x / px(1.),
                b.origin.y / px(1.),
                b.size.width / px(1.),
                b.size.height / px(1.),
            );
            let now = Some((channel, window.window_handle().window_id(), rect));
            if STRIP.with(|s| *s.borrow() != now) {
                STRIP.with(|s| *s.borrow_mut() = now);
                // the card was laid out before the strip was measured
                window.on_next_frame(|window, _| window.refresh());
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// Where a card at `at` goes when it would cover `strip` (both inside the
/// area): right below it, or above it where there is no room below
fn clear_of(at: (f32, f32), card: (f32, f32), strip: Rect, view: (f32, f32)) -> (f32, f32) {
    let (x, y, w, h) = strip;
    if at.0 >= x + w || at.0 + card.0 <= x || at.1 >= y + h || at.1 + card.1 <= y {
        return at;
    }
    let below = y + h + EDGE_GAP;
    let top = if below + card.1 + EDGE_GAP <= view.1 {
        below
    } else {
        y - EDGE_GAP - card.1
    };
    clamp_to_view((at.0, top), card, view)
}

/// Put inside the main content area (a `relative` box) next to the card:
/// measures the area the card lives in, as the web keeps the card in the
/// main content's top-end corner.
pub fn area_probe() -> impl IntoElement {
    gpui::canvas(
        |bounds, window, _| {
            let o = (bounds.origin.x / px(1.), bounds.origin.y / px(1.));
            let sz = (bounds.size.width / px(1.), bounds.size.height / px(1.));
            AREA.with(|a| {
                a.borrow_mut()
                    .insert(window.window_handle().window_id(), (o, sz))
            });
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

fn saved_path() -> std::path::PathBuf {
    crate::session::data_dir().join("voice-card.json")
}

/// The card's place and size as saved (the older corner-only file is read
/// once as the place)
fn saved() -> Saved {
    SAVED.with(|c| {
        *c.borrow_mut().get_or_insert_with(|| {
            std::fs::read(saved_path())
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_else(|| {
                    let corner: Option<Corner> =
                        std::fs::read(crate::session::data_dir().join("voice-card-corner.json"))
                            .ok()
                            .and_then(|b| serde_json::from_slice(&b).ok());
                    Saved {
                        size: CardSize::Small,
                        place: corner.map(|c| Place {
                            corner: c,
                            dx: START_GAP,
                            dy: TOP_GAP,
                        }),
                    }
                })
        })
    })
}

fn store(next: Saved) {
    SAVED.with(|c| *c.borrow_mut() = Some(next));
    let _ = std::fs::create_dir_all(crate::session::data_dir());
    if let Ok(json) = serde_json::to_vec(&next) {
        let _ = std::fs::write(saved_path(), json);
    }
}

/// The card's size now
pub fn card_size() -> CardSize {
    saved().size
}

/// Choose the card's size (kept on this device)
pub fn set_card_size(size: CardSize, cx: &mut App) {
    store(Saved { size, ..saved() });
    cx.refresh_windows();
}

/// The first place: the main area's top-end corner (top left in a
/// right-to-left language)
pub fn default_place(rtl: bool) -> Place {
    Place {
        corner: if rtl { Corner::Tl } else { Corner::Tr },
        dx: START_GAP,
        dy: TOP_GAP,
    }
}

/// Keep a card's top-left point so the whole card stays in the area
pub fn clamp_to_view(p: (f32, f32), card: (f32, f32), view: (f32, f32)) -> (f32, f32) {
    let x = p.0.min(view.0 - card.0 - EDGE_GAP).max(EDGE_GAP);
    let y = p.1.min(view.1 - card.1 - EDGE_GAP).max(EDGE_GAP);
    (x, y)
}

/// The corner nearest to a card's middle
pub fn nearest_corner(top_left: (f32, f32), card: (f32, f32), view: (f32, f32)) -> Corner {
    let left = top_left.0 + card.0 / 2. < view.0 / 2.;
    let top = top_left.1 + card.1 / 2. < view.1 / 2.;
    match (top, left) {
        (true, true) => Corner::Tl,
        (true, false) => Corner::Tr,
        (false, true) => Corner::Bl,
        (false, false) => Corner::Br,
    }
}

/// The card's top-left point for a place
pub fn position_of(place: Place, card: (f32, f32), view: (f32, f32)) -> (f32, f32) {
    let x = if place.corner.left() {
        place.dx
    } else {
        view.0 - place.dx - card.0
    };
    let y = if place.corner.top() {
        place.dy
    } else {
        view.1 - place.dy - card.1
    };
    clamp_to_view((x, y), card, view)
}

/// The place of a card whose top-left point is `pos`
pub fn place_of(pos: (f32, f32), card: (f32, f32), view: (f32, f32)) -> Place {
    let corner = nearest_corner(pos, card, view);
    let dx = if corner.left() {
        pos.0
    } else {
        view.0 - pos.0 - card.0
    };
    let dy = if corner.top() {
        pos.1
    } else {
        view.1 - pos.1 - card.1
    };
    Place { corner, dx, dy }
}

/// Whether the pointer went far enough from where it was pressed to drag
pub fn past_threshold(press: (f32, f32), now: (f32, f32)) -> bool {
    let (dx, dy) = (now.0 - press.0, now.1 - press.1);
    dx * dx + dy * dy >= DRAG_THRESHOLD * DRAG_THRESHOLD
}

/// The pointer moved to `now` during the press `d`: the press becomes a drag
/// once past the threshold, then the card follows, inside the area
fn follow(d: Drag, now: (f32, f32), card: (f32, f32), view: (f32, f32)) -> Drag {
    if !d.moved && !past_threshold(d.press, now) {
        return d;
    }
    Drag {
        moved: true,
        pos: clamp_to_view((now.0 - d.off.0, now.1 - d.off.1), card, view),
        ..d
    }
}

/// The press ends: a drag keeps the card where it was let go
fn end_press(card: (f32, f32), view: (f32, f32)) -> bool {
    let Some(d) = DRAG.with(|c| c.take()) else {
        return false;
    };
    if d.moved {
        WAS_DRAG.with(|w| w.set(true));
        let place = place_of(d.pos, card, view);
        log::info!("voice card: moved to {place:?}");
        store(Saved {
            place: Some(place),
            ..saved()
        });
    }
    true
}

/// A round-cornered button of the card (`VoiceCallCardActions size="xs"`)
#[allow(clippy::too_many_arguments)]
fn small(
    id: &'static str,
    size: CardSize,
    glyph: &'static str,
    label: String,
    fg: gpui::Hsla,
    bg: gpui::Hsla,
    disabled: bool,
    on: impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .size(px(size.button()))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        // (lane buttons) no icon in a circle (Maher): the call bar's rounded square
        .rounded(px(if size == CardSize::Small { 8. } else { 10. }))
        .bg(bg)
        .when(disabled, |d| d.opacity(0.4))
        .when(!disabled, |d| d.cursor_pointer())
        .child(icon(glyph, size.glyph(), fg))
        .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |ev, window, cx| {
            if !disabled {
                on(ev.position(), window, cx)
            }
        })
        .into_any_element()
}

/// Back to the call's page
pub fn back_to_call(state: &Entity<AppState>, cx: &mut App) {
    let Some(channel) = voice::current_channel(cx) else {
        return;
    };
    let route = match state.read(cx).store.channels.get(&channel) {
        Some(v0::Channel::TextChannel { server, .. }) => Route::Channel {
            server: server.clone(),
            channel,
        },
        Some(_) => Route::Conversation(channel),
        None => return,
    };
    state.update(cx, |s, cx| s.navigate(route, cx));
}

/// The three sizes, the one in use marked
fn size_entries() -> Vec<crate::ui::menus::Entry> {
    use crate::ui::menus::{Entry, Item};
    let now = card_size();
    let mut out = vec![Entry::Heading(t("Card size").into_owned().into())];
    for size in CardSize::ALL {
        out.push(
            Item::new(format!("pip-size-{size:?}"), size.label())
                .selected(size == now)
                .on(move |_, cx| set_card_size(size, cx))
                .into(),
        );
    }
    out
}

/// The card's menu: its sizes; on the small card, also the buttons it has
/// no room for
fn open_menu(
    state: &Entity<AppState>,
    at: Point<Pixels>,
    with_buttons: bool,
    window: &mut Window,
    cx: &mut App,
) {
    use crate::ui::menus::{Build, Entry, Item, Menu};
    let st = state.clone();
    let build: Build = std::rc::Rc::new(move |_, cx| {
        let mut entries = Vec::new();
        if with_buttons && let Some(v) = voice::get(cx) {
            let vs = v.read(cx);
            let sharing = vs.sharing();
            let st3 = st.clone();
            let st4 = st.clone();
            entries.push(
                Item::new(
                    "pip-more-camera",
                    if vs.camera_on() {
                        t("Stop camera")
                    } else {
                        t("Start camera")
                    }
                    .into_owned(),
                )
                .icon(if vs.camera_on() {
                    "video-camera"
                } else {
                    "video-camera-slash"
                })
                .disabled(vs.phase != Phase::Connected || vs.camera_busy)
                .on(|_, cx| voice::toggle_camera(cx))
                .into(),
            );
            entries.push(
                Item::new(
                    "pip-more-share",
                    if sharing {
                        t("Stop sharing")
                    } else {
                        t("Share screen")
                    }
                    .into_owned(),
                )
                .icon("monitor-arrow-up")
                .disabled(vs.phase != Phase::Connected || vs.share_busy)
                .on(move |_, cx| super::screen::toggle(&st3, cx))
                .into(),
            );
            entries.push(
                Item::new("pip-more-popout", t("Open in a new window").into_owned())
                    .icon("arrow-square-out")
                    .on(move |_, cx| crate::parity::popout::open(&st4, cx))
                    .into(),
            );
            entries.push(Entry::Divider);
        }
        entries.extend(size_entries());
        Menu::new(entries)
    });
    crate::ui::menus::open_at(at, Some(state), build, window, cx);
}

/// (fixL, Maher 2026-12-19) the call is on screen beside the page already:
/// a part of the tall layout shows it (the call, its screen share, or the
/// room as a place), or split view's side is the room. The card would only
/// repeat it then.
pub fn call_shown_elsewhere(route: &Route, cx: &App) -> bool {
    voice::current_channel(cx).is_some_and(|room| beside(route, &room, true))
}

/// The same for the activity of a chat: its chat is a place of the layout, or
/// split view's side
pub fn shown_beside(route: &Route, chat: &str) -> bool {
    beside(route, chat, false)
}

/// `call`: it is the call's room, which has parts of its own
fn beside(route: &Route, room: &str, call: bool) -> bool {
    let is_room = |path: &str| matches!(crate::ui::tabs::path_route(path), Route::Channel { channel, .. } | Route::Conversation(channel) if channel == room);
    if crate::ui::screen_parts::on_for(route) {
        if crate::ui::screen_parts::tower_on() {
            return false;
        }
        let side = crate::ui::tabs::side_path();
        return crate::ui::settings::screen_layout::get()
            .parts
            .iter()
            .filter(|p| !p.folded)
            .any(|p| match p.kind.as_str() {
                "call" | "stage" => call,
                "place" => {
                    p.path.as_deref().is_some_and(is_room) || side.as_deref().is_some_and(is_room)
                }
                _ => false,
            });
    }
    crate::ui::tabs::split_shown() && crate::ui::tabs::side_path().as_deref().is_some_and(is_room)
}

/// The card; nothing when there is no call or its page is shown
/// (`on_call_page`). The shell draws it over everything.
pub fn render(
    state: &Entity<AppState>,
    on_call_page: bool,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let v = voice::get(cx)?;
    {
        let vs = v.read(cx);
        if vs.phase == Phase::Idle || vs.channel.is_none() || on_call_page || vs.fullscreen {
            return None;
        }
        // (lane parity) the call has a window of its own now
        if crate::parity::popout::is_open() {
            return None;
        }
    }
    // a focused video shows in the card: keep receiving it
    voice::mark_seen(cx);
    Some(card(state, v.read(cx), window, cx))
}

/// Where cards lie in this window: the area's origin and its size
pub fn area(window: &Window) -> ((f32, f32), (f32, f32)) {
    let vp = window.viewport_size();
    AREA.with(|a| a.borrow().get(&window.window_handle().window_id()).copied())
        .unwrap_or(((0., 0.), (vp.width / px(1.), vp.height / px(1.))))
}

/// The call's card as it lies now without a page in it: its corner and size
pub fn rect(window: &Window) -> ((f32, f32), (f32, f32)) {
    let (_, view) = area(window);
    let (w, h) = card_size().dims();
    let card = (
        w.min(view.0 - 2. * EDGE_GAP).max(0.),
        h.min(view.1 - 2. * EDGE_GAP).max(0.),
    );
    let at = match DRAG.with(|d| d.get()) {
        Some(d) => d.pos,
        None => position_of(
            saved()
                .place
                .unwrap_or_else(|| default_place(crate::ui::is_rtl())),
            card,
            view,
        ),
    };
    (at, card)
}

/// The card for the call `vs` (also drawn by the dev-only `voice-fake …
/// float`, where its buttons reach no call)
pub fn card(
    state: &Entity<AppState>,
    vs: &voice::VoiceState,
    window: &mut Window,
    cx: &App,
) -> AnyElement {
    let p = colors(cx);
    let s = state.read(cx);
    // positions are local to the main area (the card is drawn inside it);
    // pointer positions come in window pixels, less the area's origin
    let (origin, view) = area(window);
    let page = crate::ui::activity::small_page(vs);
    // (0067) an activity is worth looking at: 16:9 above the largest buttons
    let size = if page.is_some() {
        CardSize::Large
    } else {
        card_size()
    };
    let (w, h) = if page.is_some() {
        (320., 236.)
    } else {
        size.dims()
    };
    let card = (
        w.min(view.0 - 2. * EDGE_GAP).max(0.),
        h.min(view.1 - 2. * EDGE_GAP).max(0.),
    );
    let drag = DRAG.with(|d| d.get());
    let at = match drag {
        Some(d) => d.pos,
        None => {
            let at = position_of(
                saved()
                    .place
                    .unwrap_or_else(|| default_place(crate::ui::is_rtl())),
                card,
                view,
            );
            let here = window.window_handle().window_id();
            let strip = STRIP.with(|s| s.borrow().clone()).filter(|(channel, on, _)| {
                *on == here
                    && matches!(&s.route, Route::Channel { channel: shown, .. } if shown == channel)
                    && super::dm_call::joinable(s, channel, vs)
            });
            let at = match strip {
                Some((_, _, (x, y, w, h))) => {
                    clear_of(at, card, (x - origin.0, y - origin.1, w, h), view)
                }
                None => at,
            };
            crate::ui::activity::chat::off_the_activity(&s.route, at, card, window)
        }
    };
    let server = match vs.channel.as_deref().and_then(|c| s.store.channels.get(c)) {
        Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
        _ => None,
    };

    // the focused video, or the faces
    let video = vs.focus.as_ref().and_then(|k| vs.images.get(k).cloned());
    // (lane callvideo) the focused video is on screen in the card
    if let Some(k) = vs.focus.as_ref() {
        super::views::shown(k, card.0, card.1);
    }
    let face = size.avatar();
    let inner: AnyElement = match video {
        // (0067) the activity you are in, only to look at
        _ if page.is_some() => div()
            .relative()
            .size_full()
            .children(page)
            .into_any_element(),
        Some(image) => img(image)
            .size_full()
            .rounded(px(8.))
            .object_fit(ObjectFit::Contain)
            .into_any_element(),
        None => {
            let me = vs.me.clone().unwrap_or_default();
            let mut row = crate::ui::kit::hrow()
                .flex_wrap()
                .justify_center()
                .items_center()
                .gap(px(size.face_gap()));
            let mut people: Vec<(String, bool)> =
                vec![(me.clone(), vs.muted() || vs.deafened() || !vs.can_speak)];
            people.extend(vs.people.iter().map(|p| (p.id.clone(), p.muted)));
            let badge = if size == CardSize::Small { 14. } else { 16. };
            for (id, muted) in people {
                let speaking = vs.is_speaking(&id);
                row = row.child(
                    div()
                        .relative()
                        .size(px(face + 4.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .border_2()
                        .border_color(if speaking {
                            tok::presence_online()
                        } else {
                            gpui::transparent_black()
                        })
                        .child(crate::ui::profile::worn::with_still(
                            crate::ui::profile::worn::still_of(s, &id).as_deref(),
                            face,
                            avatar(user_avatar(s, &id, server.as_deref()), face, &p, None)
                                .into_any_element(),
                        ))
                        .when(muted, |d| {
                            d.child(
                                // one clean ring (lane detailA)
                                // (lane buttons) no icon in a circle (Maher): a small
                                // rounded square, its 2 px frame in the card's colour
                                div()
                                    .absolute()
                                    .right(px(-4.))
                                    .bottom(px(-4.))
                                    .size(px(badge))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(5.))
                                    .border_2()
                                    .border_color(tok::bg_raised())
                                    .bg(tok::danger_strong())
                                    .child(icon("call-mic-off", badge - 6., gpui::white())),
                            )
                        }),
                );
            }
            row.into_any_element()
        }
    };
    let st = state.clone();
    let back = div()
        .id("pip-back")
        .flex_1()
        .min_h(px(face + 8.))
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .cursor_pointer()
        .child(inner)
        .tooltip(crate::ui::kit::tooltip::tooltip(
            t("Return to voice channel").into_owned(),
        ))
        .on_click(move |_, _, cx| {
            // a press that moved the card is a drag, not a click
            let dragged = WAS_DRAG.with(|w| w.replace(false))
                || DRAG.with(|d| d.get()).is_some_and(|d| d.moved);
            if !dragged {
                log::info!("voice card: back to the call");
                back_to_call(&st, cx)
            }
        });

    let unmuted = !(vs.muted() || vs.deafened()) && vs.can_speak;
    let deaf = vs.deafened() || !vs.can_hear;
    let neutral = crate::ui::frame::mix(tok::fg_primary(), tok::bg_raised(), 0.10);
    let (st1, st2, st3) = (state.clone(), state.clone(), state.clone());
    let sharing = vs.sharing();
    let every = size.every_button();
    let actions = crate::ui::kit::hrow()
        .flex_none()
        .gap(px(size.gap()))
        .justify_center()
        .child(small(
            "pip-mic",
            size,
            if unmuted { "call-mic" } else { "call-mic-off" },
            if unmuted { t("Mute") } else { t("Unmute") }.into_owned(),
            if unmuted {
                tok::fg_primary()
            } else {
                tok::danger()
            },
            if unmuted {
                neutral
            } else {
                tok::danger_muted()
            },
            !vs.can_speak,
            move |_, _, cx| voice::toggle_mute(&st1, cx),
        ))
        .child(small(
            "pip-deafen",
            size,
            if deaf {
                "call-headphones-off"
            } else {
                "call-headphones"
            },
            if vs.deafened() {
                t("Undeafen")
            } else {
                t("Deafen")
            }
            .into_owned(),
            if deaf {
                tok::danger()
            } else {
                tok::fg_primary()
            },
            if deaf { tok::danger_muted() } else { neutral },
            !vs.can_hear,
            move |_, _, cx| voice::toggle_deafen(&st2, cx),
        ))
        .when(every, |r| {
            r.child(small(
                "pip-camera",
                size,
                if vs.camera_on() {
                    "call-camera"
                } else {
                    "call-camera-off"
                },
                if vs.camera_on() {
                    t("Stop camera")
                } else {
                    t("Start camera")
                }
                .into_owned(),
                if vs.camera_on() {
                    tok::on_accent()
                } else {
                    tok::fg_primary()
                },
                if vs.camera_on() {
                    tok::accent()
                } else {
                    neutral
                },
                vs.phase != Phase::Connected || vs.camera_busy,
                |_, _, cx| voice::toggle_camera(cx),
            ))
            .child(small(
                "pip-share",
                size,
                "call-share",
                if sharing {
                    t("Stop sharing")
                } else {
                    t("Share screen")
                }
                .into_owned(),
                if sharing {
                    tok::on_accent()
                } else {
                    tok::fg_primary()
                },
                if sharing { tok::accent() } else { neutral },
                vs.phase != Phase::Connected || vs.share_busy,
                move |_, _, cx| super::screen::toggle(&st3, cx),
            ))
            // (lane parity) Discord's "Pop Out": the call in a window of its own
            .child({
                let st = state.clone();
                small(
                    "pip-popout",
                    size,
                    "arrow-square-out",
                    t("Open in a new window").into_owned(),
                    tok::fg_primary(),
                    neutral,
                    false,
                    move |_, _, cx| crate::parity::popout::open(&st, cx),
                )
            })
        })
        // the small card: camera, screen, its own window and the sizes
        .when(!every, |r| {
            let st = state.clone();
            r.child(small(
                "pip-more",
                size,
                "dots-three",
                t("More").into_owned(),
                tok::fg_primary(),
                neutral,
                false,
                move |at, window, cx| open_menu(&st, at, true, window, cx),
            ))
        })
        .child(small(
            "pip-leave",
            size,
            "call-end",
            t("Disconnect").into_owned(),
            gpui::white(),
            tok::danger_strong(),
            false,
            |_, _, cx| voice::leave(cx),
        ));

    let dragging = drag.is_some_and(|d| d.moved);
    let st_menu = state.clone();
    let pad = if size == CardSize::Small { 6. } else { 8. };
    v_flex()
        .id("voice-pip")
        // nothing behind it takes a press or a hover
        .occlude()
        .absolute()
        .left(px(at.0))
        .top(px(at.1))
        .w(px(card.0))
        .h(px(card.1))
        .items_center()
        .justify_end()
        .gap(px(size.gap()))
        .p(px(pad))
        .rounded(px(if size == CardSize::Small { 14. } else { 16. }))
        .bg(tok::bg_raised())
        .border_1()
        .border_color(tok::border_subtle())
        .shadow(vec![BoxShadow {
            color: hsla(0., 0., 0., 0.35),
            offset: point(px(0.), px(8.)),
            blur_radius: px(24.),
            spread_radius: px(-6.),
            inset: false,
        }])
        .text_color(tok::fg_primary())
        .when(dragging, |d| d.cursor_grabbing())
        .on_mouse_down(gpui::MouseButton::Left, move |ev, window, _| {
            let press = (
                ev.position.x / px(1.) - origin.0,
                ev.position.y / px(1.) - origin.1,
            );
            WAS_DRAG.with(|w| w.set(false));
            DRAG.with(|d| {
                d.set(Some(Drag {
                    press,
                    off: (press.0 - at.0, press.1 - at.1),
                    pos: at,
                    moved: false,
                }))
            });
            window.refresh();
        })
        // a press let go without moving (before the window listeners below
        // were put in place)
        .on_mouse_up(gpui::MouseButton::Left, move |_, window, _| {
            if end_press(card, view) {
                window.refresh();
            }
        })
        // the size menu
        .on_mouse_down(gpui::MouseButton::Right, move |ev, window, cx| {
            cx.stop_propagation();
            open_menu(&st_menu, ev.position, false, window, cx);
        })
        .child(back)
        .child(actions)
        .child(
            gpui::canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    if DRAG.with(|d| d.get()).is_none() {
                        return;
                    }
                    window.on_mouse_event(move |ev: &gpui::MouseMoveEvent, phase, window, _| {
                        if !phase.bubble() {
                            return;
                        }
                        // the button came up outside the window: the press is over
                        if !ev.dragging() {
                            if end_press(card, view) {
                                window.refresh();
                            }
                            return;
                        }
                        if let Some(d) = DRAG.with(|d| d.get()) {
                            let now = (
                                ev.position.x / px(1.) - origin.0,
                                ev.position.y / px(1.) - origin.1,
                            );
                            let next = follow(d, now, card, view);
                            if next != d {
                                DRAG.with(|c| c.set(Some(next)));
                                window.refresh();
                            }
                        }
                    });
                    window.on_mouse_event(move |_: &gpui::MouseUpEvent, phase, window, _| {
                        if !phase.bubble() {
                            return;
                        }
                        if end_press(card, view) {
                            window.refresh();
                        }
                    });
                },
            )
            .absolute()
            .inset_0(),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: (f32, f32) = (1200., 800.);

    #[test]
    fn a_card_starts_in_the_top_end_corner() {
        let card = CardSize::Small.dims();
        assert_eq!(
            position_of(default_place(false), card, VIEW),
            (1200. - 16. - card.0, 72.)
        );
        assert_eq!(position_of(default_place(true), card, VIEW), (16., 72.));
    }

    #[test]
    fn a_card_keeps_clear_of_the_join_strip() {
        let card = CardSize::Small.dims();
        let strip = (16., 64., 1168., 56.);
        let at = position_of(default_place(true), card, VIEW);
        assert_eq!(clear_of(at, card, strip, VIEW), (at.0, 128.));
        // elsewhere it stays
        let low = (at.0, 400.);
        assert_eq!(clear_of(low, card, strip, VIEW), low);
        // a strip at the bottom: above it
        let strip = (16., 736., 1168., 56.);
        let at = (at.0, VIEW.1 - card.1 - EDGE_GAP);
        assert_eq!(
            clear_of(at, card, strip, VIEW),
            (at.0, 736. - EDGE_GAP - card.1)
        );
    }

    #[test]
    fn a_card_stays_where_it_was_put() {
        let card = CardSize::Medium.dims();
        for pos in [(40., 300.), (700., 90.), (500., 600.), (EDGE_GAP, EDGE_GAP)] {
            let place = place_of(pos, card, VIEW);
            let back = position_of(place, card, VIEW);
            assert!(
                (back.0 - pos.0).abs() < 0.01 && (back.1 - pos.1).abs() < 0.01,
                "{pos:?} -> {back:?}"
            );
        }
        // measured from its nearest corner: it keeps its distance to the
        // bottom-right edges when the window grows
        let place = place_of((900., 600.), card, VIEW);
        assert_eq!(place.corner, Corner::Br);
        assert_eq!(position_of(place, card, (1400., 900.)), (1100., 700.));
    }

    #[test]
    fn a_card_never_leaves_the_area() {
        let card = CardSize::Large.dims();
        assert_eq!(
            clamp_to_view((-50., 5000.), card, VIEW),
            (EDGE_GAP, 800. - card.1 - EDGE_GAP)
        );
        let far = Place {
            corner: Corner::Tl,
            dx: 5000.,
            dy: -20.,
        };
        assert_eq!(
            position_of(far, card, VIEW),
            (1200. - card.0 - EDGE_GAP, EDGE_GAP)
        );
    }

    #[test]
    fn a_small_move_is_still_a_click() {
        assert!(!past_threshold((100., 100.), (100., 100.)));
        assert!(!past_threshold((100., 100.), (102., 103.)));
        assert!(past_threshold((100., 100.), (104., 100.)));
        assert!(past_threshold((100., 100.), (100., 96.)));
        let card = CardSize::Small.dims();
        let press = Drag {
            press: (100., 100.),
            off: (20., 20.),
            pos: (80., 80.),
            moved: false,
        };
        // under the threshold the card does not move and it is not a drag
        let d = follow(press, (102., 101.), card, VIEW);
        assert_eq!(d, press);
        // past it, the card follows the pointer, down and to the right too
        let d = follow(d, (160., 240.), card, VIEW);
        assert!(d.moved);
        assert_eq!(d.pos, (140., 220.));
        // once a drag, small moves follow as well
        let d = follow(d, (161., 240.), card, VIEW);
        assert_eq!(d.pos, (141., 220.));
    }

    #[test]
    fn sizes_go_from_small_to_large() {
        assert_eq!(CardSize::default(), CardSize::Small);
        let [s, m, l] = CardSize::ALL.map(CardSize::dims);
        assert!(s.0 < m.0 && m.0 < l.0 && s.1 < m.1 && m.1 < l.1);
        assert_eq!(l, (300., 170.));
        // the small card keeps mute, deafen, More and hang up on one row
        let row = |n: f32, size: CardSize| n * size.button() + (n - 1.) * size.gap() + 12.;
        assert!(row(4., CardSize::Small) <= s.0);
        assert!(row(6., CardSize::Medium) <= m.0);
        assert!(row(6., CardSize::Large) <= l.0);
        assert!(!CardSize::Small.every_button() && CardSize::Medium.every_button());
    }

    #[test]
    fn saved_choices_read_back() {
        let s = Saved {
            size: CardSize::Large,
            place: Some(Place {
                corner: Corner::Bl,
                dx: 30.,
                dy: 40.,
            }),
        };
        let json = serde_json::to_vec(&s).unwrap();
        assert_eq!(serde_json::from_slice::<Saved>(&json).unwrap(), s);
        // an older file without a size gives the small card
        assert_eq!(
            serde_json::from_slice::<Saved>(b"{}").unwrap().size,
            CardSize::Small
        );
    }
}
