//! (lane tall) Arranging Zrzur by hand, as apps and widgets are moved on a
//! phone: while it is on, every part wears a cover that takes the hand. A
//! press that moves lifts the part, the others make room for it, letting go
//! drops it where its open place is. Over the upper or lower edge of a row
//! it gets a row of its own, held over the middle it goes beside. The lines
//! between parts resize, the bin takes a part away, Undo brings back.
//!
//! Keys: Tab to a part, the arrows move it, with Shift they resize it,
//! Delete takes it away; Escape puts a lifted part back, then leaves.
//! Everything is saved as it is done.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, BoxShadow, DispatchPhase, Entity, FontWeight, InteractiveElement, IntoElement,
    MouseButton, MouseMoveEvent, MouseUpEvent, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, canvas, div, point, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_i18n::t;

use super::board;
use super::grid::{self, Dir, Rect, Spot};
use crate::state::AppState;
use crate::ui::frame::tok;
use crate::ui::kit::button::{Button, ButtonSize, ButtonVariant};
use crate::ui::kit::{hrow, motion, presence};
use crate::ui::menus::icons::icon;
use crate::ui::menus::{Entry, Item, Menu, open_at};
use crate::ui::settings::screen_layout::{self as store, Part};

/// A press becomes a lift after this many pixels
const START: f32 = 5.;
const LIFT_MS: u64 = 140;
/// How long the hand stays before a row opens, or before a row is shared
const ROW_WAIT: Duration = Duration::from_millis(60);
const BESIDE_WAIT: Duration = Duration::from_millis(180);
/// The others finish making room before the next change
const REST: Duration = Duration::from_millis(200);
const UNDO: usize = 30;

struct Drag {
    id: String,
    kind: String,
    /// the arrangement as it is shown while carrying
    parts: Vec<Part>,
    /// where it stood when it was lifted (board coordinates)
    from: Rect,
    /// where in it the hand holds, as a share of its size
    hold: (f32, f32),
    /// the hand (window coordinates)
    hand: (f32, f32),
    at: Instant,
    wish: Option<(Spot, Instant)>,
    changed: Instant,
}

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    static PRESS: RefCell<Option<(String, f32, f32)>> = const { RefCell::new(None) };
    static DRAG: RefCell<Option<Drag>> = const { RefCell::new(None) };
    static PAST: RefCell<Vec<Vec<Part>>> = const { RefCell::new(vec![]) };
    /// a development command moves the hand (no real pointer)
    static DEV: Cell<bool> = const { Cell::new(false) };
}

pub fn on() -> bool {
    ON.with(Cell::get)
}

/// The arranging starts, on this screen, whatever layout it had
pub fn start(cx: &mut App) {
    let (screen, tall) = (super::current_screen(), super::window_tall());
    store::change(|l| store::begin(l, screen.as_deref(), tall));
    PAST.with(|p| p.borrow_mut().clear());
    ON.with(|o| o.set(true));
    cx.refresh_windows();
}

pub fn stop(cx: &mut App) {
    if !on() {
        return;
    }
    ON.with(|o| o.set(false));
    PRESS.with(|p| p.borrow_mut().take());
    DRAG.with(|d| d.borrow_mut().take());
    PAST.with(|p| *p.borrow_mut() = vec![]);
    super::widgets::sweep_pictures();
    cx.refresh_windows();
}

/// The hand presses the part (its cover, or the grip in its bar)
pub fn press(id: &str, at: gpui::Point<gpui::Pixels>, cx: &mut App) {
    PRESS.with(|p| *p.borrow_mut() = Some((id.to_owned(), f32::from(at.x), f32::from(at.y))));
    cx.refresh_windows();
}

/// Escape: a lifted part goes back, else the arranging ends (true: used)
pub fn escape(cx: &mut App) -> bool {
    if DRAG.with(|d| d.borrow().is_some()) {
        release(false, cx);
        return true;
    }
    let was = on();
    stop(cx);
    was
}

/// A change made while arranging: it can be undone, and it moves
pub fn commit(parts: Vec<Part>, cx: &mut App) {
    let now = store::get().parts;
    if parts == now {
        return;
    }
    remember(now);
    board::arm();
    super::save(parts, cx);
}

/// What Undo goes back to
pub fn remember(parts: Vec<Part>) {
    if !on() {
        return;
    }
    PAST.with(|p| {
        let mut p = p.borrow_mut();
        if p.len() >= UNDO {
            p.remove(0);
        }
        p.push(parts);
    });
}

fn undo(cx: &mut App) {
    if let Some(parts) = PAST.with(|p| p.borrow_mut().pop()) {
        board::arm();
        super::save(parts, cx);
    }
}

/// The parts to draw: as saved, or as the carried part has them
pub fn shown(parts: Vec<Part>) -> Vec<Part> {
    DRAG.with(|d| d.borrow().as_ref().map(|d| d.parts.clone()))
        .unwrap_or(parts)
}

/// The size a part has in the hand: a widget nearly as it is, a large part
/// as a card with its name
pub fn in_hand(kind: &str, w: f32, h: f32) -> (f32, f32) {
    if grid::is_widget(kind) {
        (w.min(440.), h.min(240.))
    } else {
        (w.min(300.), h.min(64.))
    }
}

fn held_at(d: &Drag) -> Rect {
    let t = if presence::css_still() {
        1.
    } else {
        d.at.elapsed().as_secs_f32() * 1000. / motion::slow(LIFT_MS) as f32
    };
    let t = motion::cubic_bezier(0.2, 0., 0., 1.)(t.clamp(0., 1.));
    let (tw, th) = in_hand(&d.kind, d.from.w, d.from.h);
    let (w, h) = (
        d.from.w + (tw - d.from.w) * t,
        d.from.h + (th - d.from.h) * t,
    );
    let a = board::area();
    Rect {
        x: d.hand.0 - a.x - d.hold.0 * w,
        y: d.hand.1 - a.y - d.hold.1 * h,
        w,
        h,
    }
}

/// The carried part and where it is; finds its open place on the way
pub fn carried(window: &mut Window) -> Option<(String, Rect)> {
    DRAG.with(|d| {
        let mut d = d.borrow_mut();
        let d = d.as_mut()?;
        let a = board::area();
        let rtl = crate::ui::is_rtl();
        let spot = grid::spot_at(
            &d.parts,
            &d.id,
            d.hand.0 - a.x,
            d.hand.1 - a.y,
            a.w,
            a.h,
            rtl,
        )
        .map(|s| (s, grid::put(&d.parts, &d.id, s)))
        .filter(|(_, next)| grid::shape(next) != grid::shape(&d.parts));
        match spot {
            None => d.wish = None,
            Some((spot, next)) => {
                let since = match d.wish {
                    Some((s, at)) if s == spot => at,
                    _ => Instant::now(),
                };
                d.wish = Some((spot, since));
                let wait = if matches!(spot, Spot::Row(_)) {
                    ROW_WAIT
                } else {
                    BESIDE_WAIT
                };
                if since.elapsed() >= wait && d.changed.elapsed() >= REST {
                    d.parts = next;
                    d.changed = Instant::now();
                    d.wish = None;
                    board::arm();
                }
                window.request_animation_frame();
            }
        }
        if d.at.elapsed() < Duration::from_millis(motion::slow(LIFT_MS)) {
            window.request_animation_frame();
        }
        Some((d.id.clone(), held_at(d)))
    })
}

fn hand_at(x: f32, y: f32, cx: &mut App) {
    let moving = DRAG.with(|d| d.borrow_mut().as_mut().map(|d| d.hand = (x, y)).is_some());
    if !moving {
        let Some((id, x0, y0)) = PRESS.with(|p| p.borrow().clone()) else {
            return;
        };
        if (x - x0).abs().max((y - y0).abs()) < START {
            return;
        }
        PRESS.with(|p| p.borrow_mut().take());
        let a = board::area();
        let parts = store::get().parts;
        let from = grid::places(&parts, a.w, a.h, crate::ui::is_rtl()).of(&id);
        let (Some(from), Some(kind)) = (
            from,
            parts.iter().find(|p| p.id == id).map(|p| p.kind.clone()),
        ) else {
            return;
        };
        let share = |v: f32, size: f32| (v / size.max(1.)).clamp(0.05, 0.95);
        DRAG.with(|d| {
            *d.borrow_mut() = Some(Drag {
                hold: (
                    share(x0 - a.x - from.x, from.w),
                    share(y0 - a.y - from.y, from.h),
                ),
                id,
                kind,
                parts,
                from,
                hand: (x, y),
                at: Instant::now(),
                wish: None,
                changed: Instant::now() - REST,
            })
        });
    }
    cx.refresh_windows();
}

fn release(keep: bool, cx: &mut App) {
    PRESS.with(|p| p.borrow_mut().take());
    let Some(d) = DRAG.with(|d| d.borrow_mut().take()) else {
        return;
    };
    // from the hand to its place
    board::from(&d.id, held_at(&d));
    let now = store::get().parts;
    if keep && grid::shape(&d.parts) != grid::shape(&now) {
        commit(d.parts, cx);
    }
    cx.refresh_windows();
}

/// Follows the hand while a part is pressed or carried
pub fn follow() -> Option<AnyElement> {
    let busy = PRESS.with(|p| p.borrow().is_some()) || DRAG.with(|d| d.borrow().is_some());
    busy.then(|| {
        canvas(
            |_, _, _| {},
            |_, _, window, _| {
                window.on_mouse_event(|ev: &MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Capture || DEV.with(Cell::get) {
                        return;
                    }
                    if ev.pressed_button != Some(MouseButton::Left) {
                        // let go outside the window
                        release(true, cx);
                        return;
                    }
                    hand_at(f32::from(ev.position.x), f32::from(ev.position.y), cx);
                });
                window.on_mouse_event(|ev: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture
                        && ev.button == MouseButton::Left
                        && !DEV.with(Cell::get)
                    {
                        release(true, cx);
                    }
                });
            },
        )
        .absolute()
        .size_0()
        .into_any_element()
    })
}

/// The open place of the carried part
pub fn open_place() -> AnyElement {
    div()
        .size_full()
        .rounded(px(10.))
        .bg(tok::accent().opacity(0.1))
        .border_1()
        .border_color(tok::accent().opacity(0.55))
        .into_any_element()
}

/// The look of what is in the hand, around its content
pub fn lift(d: gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div> {
    d.border_color(tok::accent()).shadow(vec![BoxShadow {
        color: gpui::black().opacity(0.4),
        offset: point(px(0.), px(12.)),
        blur_radius: px(30.),
        spread_radius: px(0.),
        inset: false,
    }])
}

/// A large part in the hand: its icon and name
pub fn card(name: String, glyph: &'static str) -> AnyElement {
    hrow()
        .size_full()
        .px(px(16.))
        .gap(px(10.))
        .bg(tok::bg_raised())
        .child(icon(glyph, 20., tok::fg_secondary()))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_primary())
                .child(crate::ui::dir_text::auto_one(&name)),
        )
        .into_any_element()
}

fn tool(
    id: SharedString,
    glyph: &'static str,
    tip: String,
    color: gpui::Hsla,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .size(px(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .cursor_pointer()
        .bg(tok::bg_raised())
        .border_1()
        .border_color(tok::border_strong())
        .hover(|d| d.bg(tok::nav_hover()))
        .tooltip(crate::ui::kit::tooltip::tooltip(tip))
        // a press on it does not lift the part
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(icon(glyph, 15., color))
}

/// The cover of a part while arranging
pub fn cover(
    state: &Entity<AppState>,
    part: &Part,
    at: Rect,
    name: String,
    glyph: &'static str,
) -> AnyElement {
    let (pid, kid, rid) = (part.id.clone(), part.id.clone(), part.id.clone());
    let low = at.h < 60.;
    let widget = grid::is_widget(&part.kind);
    // a low clock or line of shortcuts says itself what it is, and a name
    // would lie over it
    let itself = matches!(part.kind.as_str(), "clock" | "shortcuts") && at.h < 120.;
    let title = hrow()
        .min_w_0()
        .h(px(28.))
        .px(px(10.))
        .gap(px(7.))
        .rounded(px(8.))
        .bg(tok::bg_raised())
        .border_1()
        .border_color(tok::border_strong())
        .child(icon(glyph, 15., tok::fg_secondary()))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_primary())
                .child(crate::ui::dir_text::auto_one(&name)),
        );
    let options = matches!(part.kind.as_str(), "picture" | "shortcuts" | "place").then(|| {
        let (st, p) = (state.clone(), part.clone());
        tool(
            SharedString::from(format!("arrange-set-{}", part.id)),
            "pencil-simple",
            t("Change").into_owned(),
            tok::fg_secondary(),
        )
        .on_click(move |_, window, cx| super::change_content(&st, &p, window, cx))
    });
    let bin = (part.kind != "here").then(|| {
        tool(
            SharedString::from(format!("arrange-remove-{}", part.id)),
            "trash",
            t("Remove the part").into_owned(),
            tok::danger(),
        )
        .on_click(move |_, _, cx| commit(grid::remove(&store::get().parts, &rid), cx))
    });
    div()
        .id("arrange-cover")
        .absolute()
        .inset_0()
        .occlude()
        .rounded(px(9.))
        .bg(tok::bg_frame().opacity(if widget { 0.25 } else { 0.55 }))
        .cursor_grab()
        .hover(|d| d.bg(tok::bg_frame().opacity(if widget { 0.1 } else { 0.4 })))
        .tab_index(0)
        .border_1()
        .border_color(gpui::transparent_black())
        .focus_visible(|d| d.border_color(tok::accent()))
        .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
            press(&pid, ev.position, cx);
        })
        .on_key_down(move |ev, _, cx| {
            if key(
                &kid,
                ev.keystroke.key.as_str(),
                ev.keystroke.modifiers.shift,
                cx,
            ) {
                cx.stop_propagation();
            }
        })
        .child(
            hrow()
                .w_full()
                .px(px(8.))
                .gap(px(6.))
                .when(low, |d| d.h_full())
                .when(!low, |d| d.pt(px(if widget { 2. } else { 1. })))
                .when(!itself, |d| d.child(title))
                .child(div().flex_1())
                .children(options)
                .children(bin),
        )
        .into_any_element()
}

fn key(id: &str, key: &str, shift: bool, cx: &mut App) -> bool {
    let a = board::area();
    let parts = store::get().parts;
    let rtl = crate::ui::is_rtl();
    let next = match key {
        "delete" | "backspace" => grid::remove(&parts, id),
        "up" if shift => grid::grow(&parts, id, 0., -40., a.w, a.h),
        "down" if shift => grid::grow(&parts, id, 0., 40., a.w, a.h),
        "left" | "right" if shift => grid::grow(
            &parts,
            id,
            if (key == "right") != rtl { 40. } else { -40. },
            0.,
            a.w,
            a.h,
        ),
        "up" => grid::step(&parts, id, Dir::Up, a.w),
        "down" => grid::step(&parts, id, Dir::Down, a.w),
        "left" | "right" => grid::step(
            &parts,
            id,
            if (key == "right") != rtl {
                Dir::End
            } else {
                Dir::Start
            },
            a.w,
        ),
        _ => return false,
    };
    commit(next, cx);
    true
}

/// The bar in the server strip's place while arranging
pub fn bar(state: &Entity<AppState>, window: &Window) -> AnyElement {
    let width = f32::from(window.viewport_size().width);
    let roomy = width >= 620.;
    let empty = PAST.with(|p| p.borrow().is_empty());
    let (st, st2) = (state.clone(), state.clone());
    let button = |id: &'static str, glyph: &'static str, label: String| {
        let b = Button::new(id)
            .size(ButtonSize::Md)
            .variant(ButtonVariant::Tonal)
            .icon(glyph);
        if roomy {
            b.label(label)
        } else {
            b.aria_label(label)
        }
    };
    hrow()
        .id("arrange-bar")
        .flex_none()
        .w_full()
        .h(px(70.))
        .pb(px(6.))
        .px(px(16.))
        .gap(px(8.))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .when(crate::ui::is_rtl(), |d| d.items_end())
                .child(
                    div()
                        .max_w_full()
                        .truncate()
                        .text_size(px(16.))
                        .line_height(px(22.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(tok::fg_primary())
                        .child(t("Arrange Zrzur").into_owned()),
                )
                .when(width >= 860., |d| {
                    d.child(
                        div()
                            .max_w_full()
                            .truncate()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(tok::fg_muted())
                            .child(crate::ui::dir_text::says_line(
                                t("Drag a part to move it, drag the lines to resize.").into_owned(),
                            )),
                    )
                }),
        )
        .child(
            button("arrange-undo", "arrow-u-up-left", t("Undo").into_owned())
                .disabled(empty)
                .on_click(|_, _, cx| undo(cx)),
        )
        .child(
            button("arrange-add", "plus", t("Add").into_owned())
                .on_click(move |_, window, cx| super::gallery::open(&st, window, cx)),
        )
        .child(
            div()
                .id("arrange-more")
                .flex_none()
                .size(px(36.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|d| d.bg(tok::nav_hover()))
                .tooltip(crate::ui::kit::tooltip::tooltip(t("More").into_owned()))
                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                    cx.stop_propagation();
                    open_at(ev.position, Some(&st2), more(&st2), window, cx)
                })
                .child(icon("dots-three", 20., tok::fg_secondary())),
        )
        .child(
            Button::new("arrange-done")
                .size(ButtonSize::Md)
                .label(t("Done").into_owned())
                .on_click(|_, _, cx| stop(cx)),
        )
        .into_any_element()
}

/// The ready arrangements to begin from, start again, the settings
fn more(state: &Entity<AppState>) -> crate::ui::menus::Build {
    let st = state.clone();
    std::rc::Rc::new(move |_, _| {
        let now = store::get().arrangement;
        let mut e = vec![Entry::Heading(t("Ready arrangement").into_owned().into())];
        for id in store::ARRANGEMENTS
            .into_iter()
            .filter(|id| *id != store::TOWER)
        {
            e.push(Entry::Item(
                Item::new(
                    SharedString::from(format!("arrange-{id}")),
                    store::arrangement_name(id),
                )
                .selected(now == id)
                .on(move |_, cx| {
                    let screen = super::current_screen();
                    store::change(|l| store::pick(l, id, screen.as_deref()));
                    PAST.with(|p| p.borrow_mut().clear());
                    cx.refresh_windows();
                }),
            ));
        }
        e.push(Entry::Divider);
        e.push(Entry::Item(
            Item::new("arrange-again", t("Start this one again").into_owned())
                .icon("arrow-counter-clockwise")
                .on(|_, cx| {
                    commit(store::fresh(&store::get().arrangement), cx);
                }),
        ));
        let st = st.clone();
        e.push(Entry::Item(
            Item::new("arrange-settings", t("Screen layout settings").into_owned())
                .icon("sliders-horizontal")
                .on(move |_, cx| {
                    stop(cx);
                    st.update(cx, |s, cx| {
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

/// `screen-parts arrange|lift <n>|hand <x> <y>|drop|back|key <n> <key> [shift]|undo`
#[cfg(debug_assertions)]
pub fn dev(cmd: &str, a: &str, b: Option<&str>, c: Option<&str>, cx: &mut App) {
    let parts = store::get().parts;
    let nth = |n: &str| {
        parts
            .get(n.parse::<usize>().unwrap_or(0))
            .map(|p| p.id.clone())
    };
    match cmd {
        "arrange" if a == "off" => stop(cx),
        "arrange" => start(cx),
        "lift" => {
            let Some(id) = nth(a) else { return };
            let r = board::area();
            let Some(at) = grid::places(&parts, r.w, r.h, crate::ui::is_rtl()).of(&id) else {
                return;
            };
            DEV.with(|d| d.set(true));
            let (x, y) = (r.x + at.x + at.w / 2., r.y + at.y + (at.h / 2.).min(30.));
            PRESS.with(|p| *p.borrow_mut() = Some((id, x, y)));
            hand_at(x + 8., y, cx);
        }
        // in the board, from its top left corner
        "hand" => {
            let r = board::area();
            let n = |v: Option<&str>| v.and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.);
            hand_at(r.x + n(Some(a)), r.y + n(b), cx);
        }
        "drop" | "back" => {
            release(cmd == "drop", cx);
            DEV.with(|d| d.set(false));
        }
        "key" => {
            if let (Some(id), Some(k)) = (nth(a), b) {
                key(&id, k, c == Some("shift"), cx);
            }
        }
        "undo" => undo(cx),
        _ => {}
    }
    cx.refresh_windows();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_part_is_a_card_in_the_hand() {
        assert_eq!(in_hand("here", 1064., 900.), (300., 64.));
        assert_eq!(in_hand("clock", 300., 90.), (300., 90.));
        assert_eq!(in_hand("picture", 1064., 700.), (440., 240.));
    }
}
