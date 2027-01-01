//! Context menus, ported from the web's `components/app/menus/*`: one file
//! per web menu, and here the shared look (`ContextMenu.tsx`: `ContextMenu`,
//! `ContextMenuDivider`, `ContextMenuButton`, `ContextMenuSubMenu`).
//!
//! A menu is a list of [`Entry`] rows built from the app's state each time it
//! draws (so a mute or a permission change shows at once), floated at the
//! pointer by one [`MenuHost`] that the window root draws ([`overlay`]).
//! Owners open a menu from a right click with the `open_*_menu` functions of
//! the menu files, e.g. [`server::open_server_menu`].
//!
//! | web | here |
//! |---|---|
//! | `ContextMenu.tsx` | this file: [`Entry`], [`Item`], [`MenuHost`] |
//! | `ServerContextMenu.tsx` | [`server`] |
//! | `ServerSidebarContextMenu.tsx` | [`server_sidebar`] |
//! | `ServerFolderContextMenu.tsx` | [`server_folder`] |
//! | `ChannelContextMenu.tsx` | [`channel`] |
//! | `CategoryContextMenu.tsx` | [`category`] |
//! | `MessageContextMenu.tsx` | [`message`] |
//! | `DraftMessageContextMenu.tsx` | [`draft_message`] |
//! | `UserContextMenu.tsx` | [`user`] |
//! | `VoiceParticipantContextMenu.tsx` (+ `voice-menu.css`) | [`voice_participant`] |
//! | `shared/*` | [`shared`] |
//! | the synced stores the menus change (notifications, folders, pins, ignored) | [`prefs`] |
//! | the dialogs the menus open | [`hooks`] |

pub mod account;
pub mod category;
pub mod channel;
#[cfg(debug_assertions)]
pub mod dev;
pub mod draft_message;
pub mod hooks;
pub mod icons;
pub mod message;
pub mod prefs;
pub mod server;
pub mod server_folder;
pub mod server_sidebar;
pub mod shared;
pub mod user;
pub mod voice_participant;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext, BoxShadow, ClickEvent, Context, Entity, FocusHandle, Focusable,
    FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Point,
    Render, SharedString, StatefulInteractiveElement, Styled, Window, anchored, canvas, deferred,
    div, point, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;

use crate::state::AppState;
use crate::ui::frame::{mix, tok};

pub use account::open_account_menu;
pub use category::open_category_menu;
pub use channel::open_channel_menu;
pub use draft_message::open_draft_message_menu;
pub use message::{MessageMenuTarget, open_message_menu};
pub use server::open_server_menu;
pub use server_folder::open_server_folder_menu;
pub use server_sidebar::open_server_sidebar_menu;
pub use user::{UserMenuTarget, open_user_menu};
pub use voice_participant::open_voice_participant_menu;

// ------------------------------------------------------------------ tokens

/// The menu's colours (`zrzurTheme.ts`; lane kit: read from the theme in effect).
pub mod look {
    use super::*;
    /// `--z-popover-bg` (= `--z-bg-popover`, `bgFloating`)
    pub fn popover_bg() -> Hsla {
        tint().map_or_else(
            || crate::ui::frame::tok::current().popover_bg.flat(),
            |t| t.bg,
        )
    }
    /// `--z-popover-border` (`floatBorder`)
    pub fn popover_border() -> Hsla {
        tint().map_or_else(
            || crate::ui::frame::tok::current().popover_border,
            |t| t.border,
        )
    }
    /// `--z-float-divider`
    pub fn float_divider() -> Hsla {
        tint().map_or_else(
            || crate::ui::frame::tok::current().float_divider,
            |t| t.line,
        )
    }
    /// `--z-float-hover`: the row under the pointer
    pub fn float_hover() -> Hsla {
        tint().map_or_else(|| crate::ui::frame::tok::current().float_hover, |t| t.hover)
    }
    /// `--z-float-button-hover`: the row pressed
    pub fn float_button_hover() -> Hsla {
        tint().map_or_else(
            || crate::ui::frame::tok::current().float_button_hover,
            |t| t.press,
        )
    }
    /// `--z-nav-selected`
    pub fn nav_selected() -> Hsla {
        crate::ui::frame::tok::current().nav_selected
    }
    /// `--z-danger` (text) and `--z-icon-danger`
    pub fn danger() -> Hsla {
        crate::ui::frame::tok::current().danger
    }
    /// `--z-focus`
    pub fn focus() -> Hsla {
        crate::ui::frame::tok::current().focus
    }
    /// The row's words: `color-mix(fg-primary 86%, fg-secondary)`
    pub fn row_text() -> Hsla {
        mix(fg_primary(), fg_secondary(), 0.86)
    }
    /// `--z-icon-muted`
    pub fn icon_muted() -> Hsla {
        tint().map_or_else(tok::icon_muted, |t| t.ink3)
    }
    pub fn fg_primary() -> Hsla {
        tint().map_or_else(tok::fg_primary, |t| t.ink)
    }
    pub fn fg_secondary() -> Hsla {
        tint().map_or_else(tok::fg_secondary, |t| t.ink2)
    }
    pub fn fg_muted() -> Hsla {
        tint().map_or_else(tok::fg_muted, |t| t.ink3)
    }

    /// (lane profile) A menu opened from a profile wears the profile's
    /// glass: its tinted fill, edge, row hover and inks.
    #[derive(Clone, Copy)]
    pub struct Tint {
        pub bg: Hsla,
        pub border: Hsla,
        pub line: Hsla,
        pub hover: Hsla,
        pub press: Hsla,
        pub ink: Hsla,
        pub ink2: Hsla,
        pub ink3: Hsla,
    }
    thread_local! {
        pub(super) static NEXT: std::cell::Cell<Option<Tint>> = const { std::cell::Cell::new(None) };
        pub(super) static NOW: std::cell::Cell<Option<Tint>> = const { std::cell::Cell::new(None) };
    }
    /// The tint of the menu being drawn now
    pub fn tint() -> Option<Tint> {
        NOW.with(|c| c.get())
    }
    /// The next menu opened (by `open_at`) wears `tint`
    pub fn tint_next(tint: Option<Tint>) {
        NEXT.with(|c| c.set(tint))
    }
    /// The fill of a menu: the popover colour, flat
    pub fn sheen() -> gpui::Background {
        popover_bg().into()
    }
    /// `0 18px 40px -12px rgb(0 0 0 / .6), 0 2px 6px rgb(0 0 0 / .25)`
    /// (the inset light edge is drawn as a 1 px line inside the top)
    pub fn shadow() -> Vec<BoxShadow> {
        // on a light page the same black was a dirty cloud round the menu
        if !crate::ui::frame::tok::current().dark {
            return crate::ui::frame::tok::current().popover_lift();
        }
        vec![
            BoxShadow {
                color: gpui::black().opacity(0.6),
                offset: point(px(0.), px(18.)),
                blur_radius: px(40.),
                spread_radius: px(-12.),
                inset: false,
            },
            BoxShadow {
                color: gpui::black().opacity(0.25),
                offset: point(px(0.), px(2.)),
                blur_radius: px(6.),
                spread_radius: px(0.),
                inset: false,
            },
        ]
    }
}

// ------------------------------------------------------------------ entries

/// The picture at the start of a row (`icon` / `symbol` of
/// `ContextMenuButton`) or at its end (`actionIcon` / `actionSymbol`).
#[derive(Clone)]
pub enum Glyph {
    /// A registry icon by name (Hugeicons or a legacy Material name)
    Icon(&'static str),
    /// A registry icon, filled (`<Symbol fill>`)
    Filled(&'static str),
    /// Anything else (an avatar, an emoji), given the row's icon colour
    Any(Rc<dyn Fn(Hsla, &mut Window, &mut App) -> AnyElement>),
}

type Handler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// One `ContextMenuButton`.
#[derive(Clone)]
pub struct Item {
    pub id: SharedString,
    pub label: SharedString,
    /// The second line (`<Text class="label" size="small">`)
    pub sub: Option<SharedString>,
    pub icon: Option<Glyph>,
    pub action: Option<Glyph>,
    pub destructive: bool,
    pub selected: bool,
    /// `aria-disabled`: drawn at half strength, clicks do nothing
    pub disabled: bool,
    /// The menu stays open after a click (the web's `data-persistent-context-menu`
    /// rows and those that stop the click)
    pub keep_open: bool,
    pub on_click: Option<Handler>,
}

impl Item {
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            sub: None,
            icon: None,
            action: None,
            destructive: false,
            selected: false,
            disabled: false,
            keep_open: false,
            on_click: None,
        }
    }
    pub fn icon(mut self, name: &'static str) -> Self {
        self.icon = Some(Glyph::Icon(name));
        self
    }
    pub fn filled_icon(mut self, name: &'static str, filled: bool) -> Self {
        self.icon = Some(if filled {
            Glyph::Filled(name)
        } else {
            Glyph::Icon(name)
        });
        self
    }
    pub fn glyph(mut self, glyph: Glyph) -> Self {
        self.icon = Some(glyph);
        self
    }
    pub fn action(mut self, name: &'static str) -> Self {
        self.action = Some(Glyph::Icon(name));
        self
    }
    pub fn sub(mut self, text: impl Into<SharedString>) -> Self {
        self.sub = Some(text.into());
        self
    }
    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }
    pub fn selected(mut self, on: bool) -> Self {
        self.selected = on;
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    pub fn keep_open(mut self) -> Self {
        self.keep_open = true;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
    /// A click handler that ignores the event.
    pub fn on(self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click(move |_, w, cx| f(w, cx))
    }
}

/// A custom row (`QuickRow`, the volume slider, a heading).
pub type Custom = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

pub enum Entry {
    Item(Item),
    /// `ContextMenuDivider`
    Divider,
    /// `ContextMenuSubMenu`: the row (its `on_click` is the web's `onClick`,
    /// run on a click; without one a click keeps the submenu open) and what
    /// opens beside it
    Sub(Item, Vec<Entry>),
    /// `.z-voice-menu-heading`
    Heading(SharedString),
    /// `.z-voice-feedback`: a status line, red when it is an alert
    Note(SharedString, bool),
    Custom(Custom),
}

impl From<Item> for Entry {
    fn from(item: Item) -> Self {
        Entry::Item(item)
    }
}

/// What a menu builder returns.
pub struct Menu {
    pub entries: Vec<Entry>,
    /// `minWidth` (220, the voice menu 250)
    pub min_w: f32,
    pub max_w: Option<f32>,
    /// `max-height` with its own scroll (the voice menu)
    pub max_h: Option<f32>,
    /// The menu's corner placed at the point (`TopLeft`; the account menu
    /// opens above its card, `top-start`)
    pub anchor: gpui::Anchor,
}

impl Menu {
    pub fn new(entries: Vec<Entry>) -> Self {
        Self {
            entries,
            min_w: 220.,
            max_w: Some(280.),
            max_h: None,
            anchor: gpui::Anchor::TopLeft,
        }
    }
}

/// Builds a menu from the current state, on every draw.
pub type Build = Rc<dyn Fn(&mut Window, &mut App) -> Menu>;

// ------------------------------------------------------------------ host

/// The one floating menu of the window.
pub struct MenuHost {
    open: Option<Open>,
    focus: FocusHandle,
    serial: u64,
    /// (lane profile) the glass of the profile it was opened from
    tint: Option<look::Tint>,
}

struct Open {
    serial: u64,
    at: Point<Pixels>,
    build: Build,
    /// The row under the pointer: (submenu index or None, row index)
    hovered: Option<(Option<usize>, usize)>,
    /// The open submenu (row index) and whether a click pinned it
    sub: Option<(usize, bool)>,
    /// Where the open submenu was last drawn, for clicks inside it
    sub_bounds: Rc<Cell<Option<gpui::Bounds<Pixels>>>>,
    /// (lane fixQ) Where each submenu row was last drawn (window
    /// coordinates): its submenu is placed next to it, outside the menu
    sub_rows: Rc<RefCell<HashMap<usize, gpui::Bounds<Pixels>>>>,
    _watch: Option<gpui::Subscription>,
}

struct HostGlobal(Entity<MenuHost>);
impl gpui::Global for HostGlobal {}

fn host(cx: &mut App) -> Entity<MenuHost> {
    if let Some(h) = cx.try_global::<HostGlobal>() {
        return h.0.clone();
    }
    let h = cx.new(|cx| MenuHost {
        open: None,
        focus: cx.focus_handle(),
        serial: 0,
        tint: None,
    });
    cx.set_global(HostGlobal(h.clone()));
    h
}

/// The floating menu layer. The window root draws it once, after its content:
/// `.child(crate::ui::menus::overlay(cx))`.
pub fn overlay(cx: &mut App) -> Entity<MenuHost> {
    host(cx)
}

/// Opens a menu at `at` (window coordinates, usually the pointer). The menu
/// redraws when `state` changes.
pub fn open_at(
    at: Point<Pixels>,
    state: Option<&Entity<AppState>>,
    build: Build,
    window: &mut Window,
    cx: &mut App,
) {
    // (lane profile) the tint asked for is this menu's, even if it is not opened
    let tint = look::NEXT.with(|c| c.take());
    // a menu with nothing in it is not opened
    if build(window, cx).entries.is_empty() {
        return;
    }
    // the tooltip of what was pressed must not come up over the menu
    crate::ui::kit::tooltip::note_overlay(window);
    let h = host(cx);
    let state = state.cloned();
    h.update(cx, |host, cx| {
        host.serial += 1;
        host.tint = tint;
        let watch = state.map(|s| cx.observe(&s, |_, _, cx| cx.notify()));
        host.open = Some(Open {
            serial: host.serial,
            at,
            build,
            hovered: None,
            sub: None,
            sub_bounds: Rc::new(Cell::new(None)),
            sub_rows: Rc::new(RefCell::new(HashMap::new())),
            _watch: watch,
        });
        cx.notify();
    });
    let focus = h.read(cx).focus.clone();
    window.focus(&focus, cx);
}

/// Closes the open menu (`dismissFloatingElements`).
pub fn close(cx: &mut App) {
    let h = host(cx);
    h.update(cx, |host, cx| {
        if host.open.take().is_some() {
            cx.notify();
        }
    });
}

/// Draws the open menu again (after a change the state does not announce).
pub fn refresh(cx: &mut App) {
    let h = host(cx);
    h.update(cx, |_, cx| cx.notify());
}

/// [`refresh`] from a task.
pub fn refresh_async(cx: &mut gpui::AsyncApp) {
    let _ = cx.update(|cx| refresh(cx));
}

/// Whether a menu is open.
/// Opens the submenu of row `index` of the open menu, as a click does
/// (development command `menu-sub <index>`).
pub fn pin_sub(index: usize, cx: &mut App) {
    let host = overlay(cx);
    host.update(cx, |h, cx| {
        if let Some(open) = h.open.as_mut() {
            open.sub = Some((index, true));
            cx.notify();
        }
    });
}

pub fn is_open(cx: &App) -> bool {
    cx.try_global::<HostGlobal>()
        .is_some_and(|h| h.0.read(cx).open.is_some())
}

/// (lane fixJ) The open menu's number (each opening gets a new one), so a
/// button can tell whether the open menu is the one it opened.
pub fn open_serial(cx: &App) -> Option<u64> {
    cx.try_global::<HostGlobal>()
        .and_then(|h| h.0.read(cx).open.as_ref().map(|o| o.serial))
}

thread_local! {
    static REDRAW_ON_CLOSE: Cell<bool> = const { Cell::new(false) };
}

/// (lane fixJ) Draw the whole window again when the open menu closes (a
/// chevron that turned as its menu opened turns back).
pub fn redraw_on_close() {
    REDRAW_ON_CLOSE.with(|c| c.set(true));
}

impl Focusable for MenuHost {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl MenuHost {
    fn close_if(&mut self, serial: u64, cx: &mut Context<Self>) {
        if self.open.as_ref().is_some_and(|o| o.serial == serial) {
            self.open = None;
            cx.notify();
        }
    }

    fn hover(
        &mut self,
        serial: u64,
        at: (Option<usize>, usize),
        is_sub_row: bool,
        hovered: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = self.open.as_mut().filter(|o| o.serial == serial) else {
            return;
        };
        if hovered {
            open.hovered = Some(at);
            match at {
                // a row of the menu: its submenu opens, any other closes
                // (unless pinned by a click)
                (None, row) => {
                    if is_sub_row {
                        open.sub =
                            Some((row, open.sub.is_some_and(|(r, pinned)| r == row && pinned)));
                    } else if open.sub.is_some_and(|(_, pinned)| !pinned) {
                        open.sub = None;
                    }
                }
                (Some(_), _) => {}
            }
        } else if open.hovered == Some(at) {
            open.hovered = None;
        }
        cx.notify();
    }
}

/// (lane profile) Wears a menu's tint while it is drawn, and takes it off
struct Wearing;
impl Drop for Wearing {
    fn drop(&mut self) {
        look::NOW.with(|c| c.set(None));
    }
}

impl Render for MenuHost {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        look::NOW.with(|c| c.set(self.tint));
        if self.open.is_none() && REDRAW_ON_CLOSE.with(|c| c.replace(false)) {
            window.refresh();
        }
        let _wearing = Wearing;
        // FloatingManager's MotionPresence, area "contextMenus": the menu
        // fades in, and out with its last content (ignoring the pointer)
        let shown = self
            .open
            .as_ref()
            .map(|o| (o.serial, o.at, o.build.clone()));
        let key = shown.as_ref().map(|s| s.0).unwrap_or(self.serial);
        let Some(((serial, at, build), frame)) = crate::ui::kit::presence::presence(
            ("context-menu-motion", key as usize),
            shown,
            crate::ui::kit::motion::MotionArea::ContextMenus,
            true,
            window,
            cx,
        ) else {
            return div().into_any_element();
        };
        let leaving = self.open.is_none();
        let (hovered, sub, sub_bounds, sub_rows) = match self.open.as_ref() {
            Some(open) => (
                open.hovered,
                open.sub,
                open.sub_bounds.clone(),
                open.sub_rows.clone(),
            ),
            None => (
                None,
                None,
                Rc::new(Cell::new(None)),
                Rc::new(RefCell::new(HashMap::new())),
            ),
        };
        let menu = build(window, cx);
        if menu.entries.is_empty() {
            return div().into_any_element();
        }
        let rtl = crate::ui::is_rtl();
        let menu_anchor = menu.anchor;
        // (lane fixQ) the open submenu, drawn after the menu as its own layer
        let mut sub_panel: Option<(usize, AnyElement)> = None;

        let mut rows: Vec<AnyElement> = Vec::new();
        for (ix, entry) in menu.entries.into_iter().enumerate() {
            match entry {
                Entry::Item(item) => {
                    let is_hovered = hovered == Some((None, ix));
                    rows.push(
                        self.row(serial, (None, ix), item, is_hovered, false, window, cx)
                            .into_any_element(),
                    );
                }
                Entry::Sub(item, children) => {
                    let is_hovered = hovered == Some((None, ix));
                    let showing = sub.is_some_and(|(r, _)| r == ix);
                    let measured = sub_rows.clone();
                    let row = div()
                        .relative()
                        .child(
                            canvas(
                                move |b, _, _| {
                                    measured.borrow_mut().insert(ix, b);
                                },
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .size_full(),
                        )
                        .child(self.row(
                            serial,
                            (None, ix),
                            item,
                            is_hovered || showing,
                            true,
                            window,
                            cx,
                        ));
                    if showing {
                        let mut sub_rows: Vec<AnyElement> = Vec::new();
                        for (j, child) in children.into_iter().enumerate() {
                            match child {
                                Entry::Item(item) => {
                                    let h = hovered == Some((Some(ix), j));
                                    sub_rows.push(
                                        self.row(serial, (Some(ix), j), item, h, false, window, cx)
                                            .into_any_element(),
                                    )
                                }
                                other => sub_rows.push(static_entry(other, window, cx)),
                            }
                        }
                        let cell = sub_bounds.clone();
                        let panel = surface(&menu.min_w, Some(280.))
                            .id(SharedString::from(format!("menu-sub-{ix}")))
                            .occlude()
                            .child(
                                canvas(move |b, _, _| cell.set(Some(b)), |_, _, _, _| {})
                                    .absolute()
                                    .size_full(),
                            )
                            .children(sub_rows);
                        // the web's Motion wrapper: leaving the submenu closes it
                        // (unless a click pinned it)
                        let panel = panel.on_hover(cx.listener(move |this, h: &bool, _, cx| {
                            if !*h
                                && let Some(open) =
                                    this.open.as_mut().filter(|o| o.serial == serial)
                                && open.sub.is_some_and(|(r, pinned)| r == ix && !pinned)
                                && open.hovered != Some((None, ix))
                            {
                                open.sub = None;
                                cx.notify();
                            }
                        }));
                        // ContextMenu.tsx: the submenu's <Motion> (opacity 0, x -4 →
                        // 120ms ease-out, mirrored in right-to-left; still when
                        // motion is still). A relative nudge, not a margin: the
                        // anchored layer measures its child without margins.
                        let panel = crate::ui::kit::presence::micro(
                            panel,
                            SharedString::from(format!("menu-sub-in-{serial}-{ix}")),
                            120,
                            crate::ui::kit::presence::Curve::EaseOut,
                            cx,
                            move |d, t| {
                                let k = 1. - t;
                                d.left(px(if rtl { 4. * k } else { -4. * k })).opacity(t)
                            },
                        );
                        sub_panel = Some((ix, panel.into_any_element()));
                    } else {
                        sub_bounds.set(None);
                    }
                    rows.push(row.into_any_element());
                }
                other => rows.push(static_entry(other, window, cx)),
            }
        }

        let focus = self.focus.clone();
        let cell = sub_bounds;
        let body = surface(&menu.min_w, menu.max_w)
            .id("context-menu")
            .track_focus(&focus)
            .key_context("ZrzurMenu")
            .on_key_down(cx.listener(move |this, ev: &gpui::KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    this.close_if(serial, cx);
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down_out(cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                if cell.get().is_some_and(|b| b.contains(&ev.position)) {
                    return;
                }
                this.close_if(serial, cx);
            }))
            .when_some(menu.max_h, |d, h| d.max_h(px(h)).overflow_y_scroll())
            .children(rows);

        // (lane fixQ) The submenu was an absolute child of its row, placed
        // with `right: 0` plus a margin that a second margin call replaced:
        // in right-to-left it sat right on top of the menu (owner's report
        // 2026-12-19, the notification and mute submenus). Now it is its own
        // layer attached to its row's outer side: the left in right-to-left,
        // the right in left-to-right, 4 px clear of the menu's edge (the
        // row sits 7 px in: 6 px padding, 1 px border), its first item level
        // with the row; it moves to the other side when it does not fit,
        // and up when it would run past the bottom of the window.
        const SUB_OUT: f32 = 7. + 4.;
        let sub_layer = sub_panel.and_then(|(ix, panel)| {
            let Some(target) = sub_rows.borrow().get(&ix).copied() else {
                // the row is measured as it is drawn: place it next frame
                window.request_animation_frame();
                return None;
            };
            let (corner, anchor, dx) = if rtl {
                (gpui::Anchor::TopLeft, gpui::Anchor::TopRight, -SUB_OUT)
            } else {
                (gpui::Anchor::TopRight, gpui::Anchor::TopLeft, SUB_OUT)
            };
            Some(
                deferred(
                    anchored()
                        .attach(target, corner)
                        .anchor(anchor)
                        .offset(point(px(dx), px(-7.)))
                        .snap_to_window_with_margin(px(8.))
                        .child(panel),
                )
                .with_priority(201),
            )
        });

        div()
            .child(
                deferred(
                    anchored()
                        .anchor(menu_anchor)
                        .position(at)
                        .snap_to_window_with_margin(px(8.))
                        .child(frame.apply(div().relative()).occlude().child(body).when(
                            leaving,
                            |d| {
                                d.child(
                                    div()
                                        .id("context-menu-leaving")
                                        .absolute()
                                        .top_0()
                                        .left_0()
                                        .size_full()
                                        .occlude(),
                                )
                            },
                        )),
                )
                .with_priority(200),
            )
            .children(sub_layer)
            .into_any_element()
    }
}

/// Its outermost line as it looks on its own ground
pub fn edge() -> gpui::Hsla {
    look::popover_bg().blend(look::popover_border())
}

/// The `Base` box of `ContextMenu.tsx`.
fn surface(min_w: &f32, max_w: Option<f32>) -> gpui::Div {
    v_flex()
        .gap(px(1.))
        .p(px(6.))
        .min_w(px(*min_w))
        .when_some(max_w, |d, w| d.max_w(px(w)))
        .rounded(px(crate::ui::kit::shape::menu()))
        .border_1()
        .border_color(look::popover_border())
        .bg(look::sheen())
        .shadow(look::shadow())
        .text_color(look::fg_primary())
        // the inset light edge: `inset 0 1px 0 rgb(255 255 255 / .05)`
        .child(
            div()
                .absolute()
                .top_0()
                .left(px(10.))
                .right(px(10.))
                .h(px(1.))
                .bg(gpui::white().opacity(0.05)),
        )
}

fn static_entry(entry: Entry, window: &mut Window, cx: &mut App) -> AnyElement {
    match entry {
        Entry::Divider => divider().into_any_element(),
        Entry::Heading(text) => heading(text).into_any_element(),
        Entry::Note(text, alert) => zrzur_ui_kit::start(div())
            .px(px(10.))
            .py(px(8.))
            .text_size(px(12.))
            .line_height(px(18.))
            .text_color(if alert {
                look::danger()
            } else {
                look::fg_secondary()
            })
            .child(crate::ui::dir_text::says(text))
            .into_any_element(),
        Entry::Custom(f) => f(window, cx),
        Entry::Item(_) | Entry::Sub(..) => div().into_any_element(),
    }
}

/// `ContextMenuDivider`: 1 px, 5 px above and below, 10 px in from the sides.
pub fn divider() -> gpui::Div {
    div()
        .h(px(1.))
        .mx(px(10.))
        .my(px(5.))
        .bg(look::float_divider())
}

/// `.z-voice-menu-heading`; (0058) it starts on the language's side, as
/// the rows do (a Latin name under Arabic rows sat on the left)
pub fn heading(text: impl Into<SharedString>) -> gpui::Div {
    div()
        .flex()
        .when(crate::ui::is_rtl(), |d| d.justify_end())
        .px(px(10.))
        .py(px(7.))
        .text_size(px(11.))
        .line_height(px(14.))
        .font_weight(FontWeight::BOLD)
        .text_color(look::fg_muted())
        .child(text.into())
}

fn glyph(g: &Glyph, size: f32, color: Hsla, window: &mut Window, cx: &mut App) -> AnyElement {
    match g {
        Glyph::Icon(name) => icons::icon(name, size, color).into_any_element(),
        Glyph::Filled(name) => icons::filled(name, size, color).into_any_element(),
        Glyph::Any(f) => f(color, window, cx),
    }
}

impl MenuHost {
    /// One `ContextMenuButton` row: 36 px high, 10 px in, 12 px between the
    /// 20 px icon slot (18 px drawing), the words (15 px) and the end icon (16 px).
    fn row(
        &self,
        serial: u64,
        at: (Option<usize>, usize),
        item: Item,
        hovered: bool,
        is_sub_row: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let rtl = crate::ui::is_rtl();
        let (text, icon_color, hover_bg) = match (item.destructive, hovered && !item.disabled) {
            (true, true) => (
                look::danger(),
                look::danger(),
                Some(look::danger().opacity(0.11)),
            ),
            (true, false) => (look::danger(), look::danger(), None),
            (false, true) => (
                look::fg_primary(),
                look::fg_primary(),
                Some(look::float_hover()),
            ),
            (false, false) if item.selected => (look::fg_primary(), look::icon_muted(), None),
            (false, false) => (look::row_text(), look::icon_muted(), None),
        };
        let id = SharedString::from(format!(
            "menu-row-{}-{}-{}",
            at.0.map(|s| s as i64).unwrap_or(-1),
            at.1,
            item.id
        ));
        let on_click = item.on_click.clone();
        let keep_open = item.keep_open;
        let disabled = item.disabled;
        // (lane fixQ) the settings gear turns on hover, as every gear does
        let gear = matches!(&item.icon, Some(Glyph::Icon(n)) if crate::ui::kit::alive::is_gear(n))
            && !item.disabled;
        let icon = if gear {
            Some(
                crate::ui::kit::alive::gear(id.clone(), 18., icon_color, icon_color)
                    .into_any_element(),
            )
        } else {
            item.icon
                .as_ref()
                .map(|g| glyph(g, 18., icon_color, window, cx))
        };
        let action = item
            .action
            .as_ref()
            .map(|g| glyph(g, 16., icon_color, window, cx));
        let label = item.label.clone();
        let sub = item.sub.clone();
        crate::ui::kit::hrow()
            .id(id.clone())
            .relative()
            .gap(px(10.))
            .items_center()
            .min_h(px(36.))
            .px(px(10.))
            .rounded(px(crate::ui::kit::shape::row()))
            .text_size(px(15.))
            .line_height(px(21.))
            .font_weight(FontWeight::NORMAL)
            .text_color(text)
            .cursor_pointer()
            .when(item.selected, |d| d.bg(look::nav_selected()))
            .when_some(hover_bg, |d, bg| d.bg(bg))
            .when(!disabled, |d| {
                d.active(|s| s.bg(look::float_button_hover()))
            })
            .when(disabled, |d| d.opacity(0.5).cursor_default())
            .on_hover(
                cx.listener(move |this, h: &bool, _, cx| {
                    this.hover(serial, at, is_sub_row, *h, cx)
                }),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                if disabled {
                    return;
                }
                match (&on_click, is_sub_row) {
                    (Some(f), _) => {
                        let f = f.clone();
                        if !keep_open {
                            this.close_if(serial, cx);
                        }
                        // (lane functest) after this listener, outside the
                        // host's update: an action that closes or redraws
                        // menus (`profile::open` calls `menus::close`) panicked
                        // "cannot update MenuHost while it is already being
                        // updated" and the app aborted
                        let ev = ev.clone();
                        window.defer(cx, move |window, cx| f(&ev, window, cx));
                        cx.notify();
                    }
                    // a submenu row without its own action: a click keeps the
                    // submenu open; a second click closes it
                    (None, true) => {
                        if let Some(open) = this.open.as_mut().filter(|o| o.serial == serial) {
                            open.sub = match open.sub {
                                Some((r, true)) if r == at.1 => None,
                                _ => Some((at.1, true)),
                            };
                            cx.notify();
                        }
                    }
                    (None, false) => {}
                }
            }))
            .when_some(icon, |d, g| {
                d.child(
                    div()
                        .flex_none()
                        .size(px(20.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(g),
                )
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .mt(px(1.))
                    .when(rtl, |d| d.items_end())
                    // a long device name breaks over two rows: they start on this side too
                    .child(
                        div()
                            .when(rtl, |d| d.text_right())
                            .child(crate::ui::dir_text::says_line(&label)),
                    )
                    .when_some(sub, |d, s| {
                        d.child(
                            div()
                                .text_size(px(11.))
                                .line_height(px(14.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(crate::ui::dir_text::auto_line(&s)),
                        )
                    }),
            )
            // a row that opens a second menu says so (`ContextMenuSubMenu`'s caret)
            .when(is_sub_row && action.is_none(), |d| {
                d.child(icons::icon(
                    if rtl { "caret-left" } else { "caret-right" },
                    14.,
                    look::icon_muted(),
                ))
            })
            .when_some(action, |d, g| d.child(g))
            .when(gear, |d| d.child(crate::ui::kit::alive::sensor(id)))
    }
}

// ------------------------------------------------------------------ helpers

/// The SDK's permission questions (`havePermission`, `owner.self`,
/// `inferiorTo`, `canOpenServerSettings`), answered from the store.
pub mod perm {
    use zrzur_core::permissions::{Permission as P, Perms};

    use crate::state::AppState;

    /// `server.havePermission(p)`
    pub fn server(s: &AppState, server: &str, p: P) -> bool {
        Perms::new(&s.store).can_in_server(server, p)
    }

    /// `channel.havePermission(p)`
    pub fn channel(s: &AppState, channel: &str, p: P) -> bool {
        Perms::new(&s.store).can(channel, p)
    }

    /// `server.owner?.self`
    pub fn is_owner(s: &AppState, server: &str) -> bool {
        s.store
            .servers
            .get(server)
            .is_some_and(|sv| Some(&sv.owner) == s.store.me.as_ref())
    }

    /// `canOpenServerSettings` (`settings/server/access.ts`)
    pub fn can_open_server_settings(s: &AppState, server: &str) -> bool {
        is_owner(s, server)
            || [
                P::ManageServer,
                P::ManageChannel,
                P::ManageRole,
                P::ManagePermissions,
                P::ManageCustomisation,
                P::KickMembers,
                P::BanMembers,
                P::TimeoutMembers,
                P::AssignRoles,
                P::ManageNicknames,
                P::ViewAuditLogs,
            ]
            .into_iter()
            .any(|p| self::server(s, server, p))
    }

    /// `ServerMember.ranking`: the owner first, else the best (lowest) role
    /// rank, else last.
    pub fn ranking(s: &AppState, server: &str, user: &str) -> f64 {
        let Some(sv) = s.store.servers.get(server) else {
            return f64::INFINITY;
        };
        if sv.owner == user {
            return f64::NEG_INFINITY;
        }
        s.store
            .member(server, user)
            .and_then(|m| {
                m.roles
                    .iter()
                    .filter_map(|r| sv.roles.get(r))
                    .map(|r| r.rank)
                    .min()
            })
            .map(|r| r as f64)
            .unwrap_or(f64::INFINITY)
    }

    /// `member.inferiorTo(me)`: `user` ranks below me in `server`.
    pub fn inferior_to_me(s: &AppState, server: &str, user: &str) -> bool {
        let me = s.store.me.clone().unwrap_or_default();
        ranking(s, server, &me) < ranking(s, server, user)
    }
}

/// The SDK's unread questions, with the reader's mutes.
pub mod unread {
    use gpui::App;

    use super::prefs;
    use crate::state::AppState;

    /// `channelUnread(...) || mentions`: something to mark read.
    pub fn channel_has_news(s: &AppState, channel: &str, cx: &App) -> bool {
        (s.store.is_unread(channel) && !prefs::is_muted(cx, &s.store, channel))
            || s.store.mentions_in(channel) > 0
    }

    /// `serverHasNews`
    pub fn server_has_news(s: &AppState, server: &str, cx: &App) -> bool {
        s.store
            .servers
            .get(server)
            .is_some_and(|sv| sv.channels.iter().any(|c| channel_has_news(s, c, cx)))
    }
}

/// Copies text to the clipboard (`navigator.clipboard.writeText`).
pub fn copy(cx: &mut App, text: impl Into<String>) {
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.into()));
}

/// The web's `instance.href(path)`: a place in the app as we hand it out
/// (own_links.rs: zrzur.cc once it serves app paths, the web app until then;
/// never the website, where these paths are 404).
pub fn href(path: &str) -> String {
    crate::ui::own_links::place(path)
}

/// A right click's position, for the `open_*_menu` functions.
pub fn pointer(window: &Window) -> Point<Pixels> {
    window.mouse_position()
}
