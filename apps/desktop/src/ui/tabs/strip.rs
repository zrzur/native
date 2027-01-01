//! (lane voicex) The tab bar in the title bar, ported from the web's
//! `components/app/interface/desktop/tabs/TabStrip.tsx`: back and forward
//! over the server rail (where the mark was), the tabs sharing the width
//! (each at most 232 px, at least 96), and + for a new one. A tab shows its
//! place's picture, its name, and for a tab behind the others its mentions,
//! an unread dot, or the running time of the call it is in. Right click:
//! the tab's menu; on the bar: the bar's menu. Middle click closes. A tab
//! dragged moves along the row; pulled down into the page it opens there in
//! split view. In Arabic the bar mirrors and starts at the right. On a Mac
//! there are no arrows (Maher, 2026-12-22): the tabs follow the system's
//! buttons; Command+[ and ] and the View menu go back and forward.

use std::cell::{Cell, RefCell};

use gpui::{
    AnyElement, App, Bounds, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels,
    StatefulInteractiveElement, Styled, Window, anchored, canvas, deferred, div, point,
    prelude::FluentBuilder, px,
};
use zrzur_i18n::{Arg, t, t_args};
use zrzur_logic::state::tabs_logic::{MAX_TABS, Tab, tab_path};

use crate::state::AppState;
use crate::ui::frame::tok;
use crate::ui::menus::icons::icon;
use crate::ui::menus::{Build, Entry, Item, Menu, open_at};

/// `callTime`: "12:05" or "1:02:03"
pub fn call_time(ms: u64) -> String {
    let s = ms / 1000;
    let (h, m) = (s / 3600, (s % 3600) / 60);
    if h > 0 {
        format!("{h}:{m:02}:{:02}", s % 60)
    } else {
        format!("{m}:{:02}", s % 60)
    }
}

#[derive(Clone)]
struct Drag {
    id: String,
    x: f32,
    y: f32,
    moved: bool,
    /// (lane dnd) where on the tab it was picked up (px from its left edge)
    grab: f32,
    /// (lane dnd) the pointer's x now
    at: f32,
}

/// (lane dnd) `TabStrip.tsx` motion: the other tabs slide to their new
/// places (180 ms, EASE_OUT), the dragged one glides into its place when let
/// go (160 ms, cubic-bezier(0.2, 0.8, 0.2, 1))
const SLIDE_MS: u64 = 180;
const EASE_OUT: (f32, f32, f32, f32) = (0.23, 1., 0.32, 1.);
const LAND_MS: u64 = 160;
const LAND_EASE: (f32, f32, f32, f32) = (0.2, 0.8, 0.2, 1.);

fn slide_key(id: &str) -> String {
    format!("tab-slide:{id}")
}

/// (lane dnd) the dragged tab's left edge under the pointer, kept inside the strip (`follow`)
fn follow(d: &Drag) -> Option<f32> {
    let width = PLACES.with(|p| {
        p.borrow()
            .iter()
            .find(|(id, _)| *id == d.id)
            .map(|(_, b)| f32::from(b.size.width))
    })?;
    let bar = STRIP_B.with(Cell::get)?;
    let (lo, hi) = (
        f32::from(bar.origin.x),
        f32::from(bar.origin.x + bar.size.width) - width,
    );
    Some((d.at - d.grab).clamp(lo, hi.max(lo)))
}

/// (lane dnd) a close with the pointer: the tabs after it slide into its place
fn slide_soon() {
    SLIDE_UNTIL.with(|c| {
        c.set(Some(
            std::time::Instant::now() + std::time::Duration::from_millis(300),
        ))
    });
}

thread_local! {
    /// each tab on screen (for the drag)
    static PLACES: RefCell<Vec<(String, Bounds<Pixels>)>> = const { RefCell::new(Vec::new()) };
    static BAR: Cell<Option<Bounds<Pixels>>> = const { Cell::new(None) };
    static DRAG: RefCell<Option<Drag>> = const { RefCell::new(None) };
    /// the tab is pulled into the page: split view on release
    static DROP: Cell<bool> = const { Cell::new(false) };
    /// (lane dnd) the strip's box (the dragged tab stays inside it)
    static STRIP_B: Cell<Option<Bounds<Pixels>>> = const { Cell::new(None) };
    /// (lane dnd) dev: a simulated tab drag runs
    static DEV_TAB: Cell<bool> = const { Cell::new(false) };
    /// (lane dnd) tabs slide while a close settles
    static SLIDE_UNTIL: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
}

/// What a tab behind the others has going on
#[derive(Default)]
struct News {
    since: Option<u64>,
    mentions: usize,
    unread: bool,
}

fn news(s: &AppState, tab: &Tab, cx: &App) -> News {
    use crate::state::Route;
    match super::path_route(tab_path(tab)) {
        Route::Channel { channel, .. } | Route::Conversation(channel) => {
            let since = crate::voice::get(cx).and_then(|v| {
                let vs = v.read(cx);
                vs.in_call(&channel)
                    .then_some(vs.joined_at)
                    .flatten()
                    .map(|at| at.elapsed().as_millis() as u64)
            });
            let muted = crate::ui::menus::prefs::is_muted(cx, &s.store, &channel);
            News {
                since,
                mentions: s.store.mention_count(&channel),
                unread: !muted && s.store.is_unread(&channel),
            }
        }
        Route::Server(server) => {
            let (unread, mentions) = s.store.server_unread(&server);
            News {
                since: None,
                mentions,
                unread,
            }
        }
        _ => News::default(),
    }
}

fn icon_button(
    id: &'static str,
    glyph: &'static str,
    size: f32,
    box_size: f32,
    enabled: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .size(px(box_size))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .when(!enabled, |d| d.opacity(0.35))
        .when(enabled, |d| {
            d.cursor_pointer().hover(|d| d.bg(tok::nav_hover()))
        })
        .child(icon(glyph, size, tok::fg_secondary()))
}

/// (lane dnd) The web's add button (`iconButton`: 30 px, radius 6,
/// fg-secondary, on hover nav-hover and fg-primary) with a plain plus in
/// clear lines, nothing filled.
fn new_tab_button(enabled: bool) -> gpui::Stateful<gpui::Div> {
    let plus = |c: gpui::Hsla| crate::ui::menus::icons::filled("plus", 16., c);
    div()
        .id("tabs-new")
        .group("tabs-new")
        .relative()
        .flex_none()
        .size(px(30.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .when(!enabled, |d| d.opacity(0.35))
        .when(enabled, |d| {
            d.cursor_pointer().hover(|d| d.bg(tok::nav_hover()))
        })
        .child(
            div()
                .when(enabled, |d| d.group_hover("tabs-new", |d| d.opacity(0.)))
                .child(plus(tok::fg_secondary())),
        )
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .opacity(0.)
                .when(enabled, |d| d.group_hover("tabs-new", |d| d.opacity(1.)))
                .child(plus(tok::fg_primary())),
        )
}

fn menu_for(state: &gpui::Entity<AppState>, tab: &Tab) -> Build {
    let (st, tab) = (state.clone(), tab.clone());
    std::rc::Rc::new(move |_, _| {
        let _ = &st;
        let all = super::tabs();
        let count = all.as_ref().map(|t| t.tabs.len()).unwrap_or(0);
        let split = all.as_ref().and_then(|t| t.split.clone());
        let active = all.as_ref().map(|t| t.active.clone()).unwrap_or_default();
        let parts = crate::ui::screen_parts::on();
        let rtl = crate::ui::is_rtl();
        let path = tab_path(&tab).to_owned();
        let video = path.starts_with("/video");
        let id = tab.id.clone();
        let mut e = vec![];
        let i = id.clone();
        e.push(Entry::Item(
            Item::new(
                "tab-pin",
                if tab.pinned {
                    t("Unpin tab")
                } else {
                    t("Pin tab")
                }
                .into_owned(),
            )
            .icon("push-pin")
            .on(move |_, cx| super::pin(&i, cx)),
        ));
        if !super::full() && !video {
            let i = id.clone();
            e.push(Entry::Item(
                Item::new("tab-dup", t("Duplicate tab").into_owned())
                    .icon("copy")
                    .on(move |_, cx| super::duplicate(&i, cx)),
            ));
        }
        let split_label = || {
            if parts {
                t("Open in a part")
            } else {
                t("Open in split view")
            }
            .into_owned()
        };
        if count == 1 {
            e.push(Entry::Item(
                Item::new("tab-split", split_label())
                    .icon("split-view")
                    .on(|_, cx| super::split(None, cx)),
            ));
            e.push(Entry::Item(
                Item::new("tab-new", t("New tab").into_owned())
                    .icon("plus")
                    .on(|_, cx| super::open_home(cx)),
            ));
        }
        if count > 1 {
            if split.is_some() && (id == active || Some(&id) == split.as_ref()) {
                e.push(Entry::Item(
                    Item::new("tab-swap", t("Swap sides").into_owned())
                        .icon("arrows-left-right")
                        .on(|_, cx| super::swap(cx)),
                ));
                e.push(Entry::Item(
                    Item::new(
                        "tab-unsplit",
                        if parts {
                            t("One tab only")
                        } else {
                            t("Close split view")
                        }
                        .into_owned(),
                    )
                    .icon("split-view")
                    .on(|_, cx| super::close_split(cx)),
                ));
            } else {
                let i = id.clone();
                e.push(Entry::Item(
                    Item::new("tab-split", split_label())
                        .icon("split-view")
                        .on(move |_, cx| super::split(Some(&i), cx)),
                ));
            }
            e.push(Entry::Divider);
            let i = id.clone();
            e.push(Entry::Item(
                Item::new("tab-close", t("Close tab").into_owned())
                    .icon("x")
                    .on(move |_, cx| super::close(&i, cx)),
            ));
            let i = id.clone();
            e.push(Entry::Item(
                Item::new("tab-close-others", t("Close other tabs").into_owned())
                    .on(move |_, cx| super::close_others(&i, cx)),
            ));
            let i = id.clone();
            e.push(Entry::Item(
                Item::new(
                    "tab-close-right",
                    if rtl {
                        t("Close tabs to the left")
                    } else {
                        t("Close tabs to the right")
                    }
                    .into_owned(),
                )
                .on(move |_, cx| super::close_right(&i, cx)),
            ));
        }
        if super::can_reopen() {
            e.push(Entry::Divider);
            e.push(Entry::Item(
                Item::new("tab-reopen", t("Reopen closed tab").into_owned())
                    .icon("arrow-counter-clockwise")
                    .on(|_, cx| super::reopen(cx)),
            ));
        }
        let mut menu = Menu::new(e);
        menu.min_w = 220.;
        menu
    })
}

fn bar_menu() -> Build {
    std::rc::Rc::new(move |_, _| {
        let parts = crate::ui::screen_parts::on();
        let split = super::tabs().is_some_and(|t| t.split.is_some());
        let mut e = vec![];
        if !super::full() {
            e.push(Entry::Item(
                Item::new("bar-new", t("New tab").into_owned())
                    .icon("plus")
                    .on(|_, cx| super::open_home(cx)),
            ));
        }
        if super::can_reopen() {
            e.push(Entry::Item(
                Item::new("bar-reopen", t("Reopen closed tab").into_owned())
                    .icon("arrow-counter-clockwise")
                    .on(|_, cx| super::reopen(cx)),
            ));
        }
        if split {
            e.push(Entry::Item(
                Item::new("bar-swap", t("Swap sides").into_owned())
                    .icon("arrows-left-right")
                    .on(|_, cx| super::swap(cx)),
            ));
            e.push(Entry::Item(
                Item::new(
                    "bar-unsplit",
                    if parts {
                        t("One tab only")
                    } else {
                        t("Close split view")
                    }
                    .into_owned(),
                )
                .icon("split-view")
                .on(|_, cx| super::close_split(cx)),
            ));
        } else {
            e.push(Entry::Item(
                Item::new(
                    "bar-split",
                    if parts {
                        t("A second tab in a part")
                    } else {
                        t("Split view")
                    }
                    .into_owned(),
                )
                .icon("split-view")
                .on(|_, cx| super::split(None, cx)),
            ));
        }
        let mut menu = Menu::new(e);
        menu.min_w = 220.;
        menu
    })
}

/// The tab under `x` (not counting the dragged one), and its index
fn index_at(x: f32, dragged: &str) -> Option<usize> {
    PLACES.with(|p| {
        let p = p.borrow();
        p.iter().position(|(id, b)| {
            id != dragged && x >= f32::from(b.origin.x) && x <= f32::from(b.origin.x + b.size.width)
        })
    })
}

/// The bar while tabs are on (the title bar draws it instead of the place
/// in its centre); `None` while they are off or settings are open
pub fn render(window: &Window, cx: &App) -> Option<AnyElement> {
    let all = super::tabs()?;
    let state = super::state()?;
    let s = state.read(cx);
    if s.settings.is_some() {
        return None;
    }
    let rtl = crate::ui::is_rtl();
    let split = all.split.clone();
    let side_focus = all.side_focus == Some(true);
    let count = all.tabs.len();
    let dragging = DRAG.with(|d| {
        d.borrow()
            .as_ref()
            .filter(|d| d.moved)
            .map(|d| d.id.clone())
    });
    // (lane dnd) where the dragged tab is drawn, and whether the others slide
    let pinned = DRAG.with(|d| d.borrow().as_ref().filter(|d| d.moved).and_then(follow));
    let sliding = dragging.is_some()
        || SLIDE_UNTIL
            .with(Cell::get)
            .is_some_and(|t| std::time::Instant::now() < t);

    // back and forward, as wide as the rail
    let nav = (!crate::ui::frame::mac_frame()).then(|| {
        crate::ui::kit::hrow()
            .flex_none()
            .w(px(crate::theme::sizes::RAIL - 10.))
            .justify_center()
            .gap(px(2.))
            .child(
                icon_button(
                    "tabs-back",
                    if rtl { "arrow-right" } else { "arrow-left" },
                    16.,
                    28.,
                    super::can_go(-1),
                )
                .tooltip(crate::ui::kit::tooltip::tooltip(t("Go back").into_owned()))
                .on_click(|_, _, cx| super::go(-1, cx)),
            )
            .child(
                icon_button(
                    "tabs-forward",
                    if rtl { "arrow-left" } else { "arrow-right" },
                    16.,
                    28.,
                    super::can_go(1),
                )
                .tooltip(crate::ui::kit::tooltip::tooltip(
                    t("Go forward").into_owned(),
                ))
                .on_click(|_, _, cx| super::go(1, cx)),
            )
    });

    let mut strip = crate::ui::kit::hrow()
        .id("tabs-strip")
        .relative()
        .flex_1()
        .min_w_0()
        .h_full()
        .gap(px(6.))
        .overflow_hidden();
    // (lane motion) the front tile gliding to a tab picked with the pointer, under the tabs
    let ghost = PLACES.with(|p| super::glide::ghost(&p.borrow()));
    strip = strip
        .child(super::glide::strip_probe())
        .child(
            canvas(|b, _, _| STRIP_B.with(|c| c.set(Some(b))), |_, _, _, _| {})
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
        )
        .children(ghost);
    PLACES.with(|p| p.borrow_mut().clear());
    for tab in &all.tabs {
        let id = tab.id.clone();
        let front = all.active == id;
        let side = split.as_deref() == Some(id.as_str());
        let focused = split.is_some() && if side_focus { side } else { front };
        let l = super::label(s, tab_path(tab), true);
        let n = if front || side {
            News::default()
        } else {
            news(s, tab, cx)
        };
        let in_call = n.since.is_some();
        let fg = if in_call {
            crate::ui::colors(cx).success
        } else if front || side {
            tok::fg_primary()
        } else {
            tok::fg_muted()
        };
        let group: gpui::SharedString = format!("tab:{id}").into();
        // (lane features) a group tab: the group's picture, else the web's
        // `GroupPicture` fallback (initials), as in the conversations list
        let group_tab = match super::path_route(tab_path(tab)) {
            crate::state::Route::Conversation(c)
                if matches!(
                    s.store.channels.get(&c),
                    Some(zrzur_core::models::Channel::Group { .. })
                ) =>
            {
                Some(c)
            }
            _ => None,
        };
        let picture: AnyElement = match (&l.image, l.icon) {
            _ if group_tab.is_some() => {
                let c = group_tab.clone().unwrap_or_default();
                crate::ui::avatar::chat_picture(s, &c, l.image.clone().flatten(), &l.name, 20.)
            }
            (Some(url), _)
                if l.server_name.is_some()
                    || matches!(
                        super::path_route(tab_path(tab)),
                        crate::state::Route::Server(_)
                    ) =>
            {
                crate::ui::frame::server_icon(url.clone(), &l.name, 20.)
            }
            (Some(url), _) => {
                crate::ui::avatar::avatar(url.clone(), 20., &crate::ui::colors(cx), None)
            }
            // (lane dnd) the web's <Picture>: a 20 px box with the 16 px icon
            // in its middle, so Home lines up with the tabs that show an avatar
            (None, Some(i)) => div()
                .size(px(20.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(icon(i, 16., fg))
                .into_any_element(),
            // a server's page: its icon, the rounded square of every server icon
            (None, None)
                if l.server_name.is_some()
                    || matches!(
                        super::path_route(tab_path(tab)),
                        crate::state::Route::Server(_)
                    ) =>
            {
                crate::ui::frame::server_icon(None, &l.name, 20.)
            }
            (None, None) => {
                crate::ui::kit::avatar::Avatar::new(None::<String>, l.name.clone(), 20.)
                    .into_any_element()
            }
        };
        let title = match &l.server_name {
            Some(sv) => format!("{} · {sv}", l.name),
            None => l.name.clone(),
        };
        let end: Option<AnyElement> = if let Some(ms) = n.since {
            Some(
                crate::ui::kit::tabular(div())
                    .relative()
                    .flex_none()
                    .px(px(4.))
                    .text_size(px(12.))
                    .text_color(fg)
                    // ticks while drawn, sleeps once the tab is in front or gone
                    .child(
                        crate::ui::voice::preview::tick_each_second()
                            .absolute()
                            .size_0(),
                    )
                    // digits read left to right in Arabic too
                    .child(format!("\u{2066}{}\u{2069}", call_time(ms)))
                    .into_any_element(),
            )
        } else if n.mentions > 0 {
            let text = if n.mentions > 99 {
                "99+".to_owned()
            } else {
                n.mentions.to_string()
            };
            Some(
                div()
                    .flex_none()
                    .min_w(px(16.))
                    .h(px(16.))
                    .px(px(4.))
                    .rounded(px(8.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(gpui::white())
                    .bg(tok::mention_badge())
                    .child(text)
                    .into_any_element(),
            )
        } else if n.unread {
            Some(
                div()
                    .flex_none()
                    .size(px(8.))
                    .mx(px(4.))
                    .rounded_full()
                    .bg(tok::fg_primary())
                    .into_any_element(),
            )
        } else {
            None
        };
        let closable = !tab.pinned && count > 1;
        let (st_menu, tab_menu) = (state.clone(), tab.clone());
        let (i_down, i_mid, i_close, i_move) = (id.clone(), id.clone(), id.clone(), id.clone());
        let item = div()
            .id(gpui::SharedString::from(format!("tab-{id}")))
            .group(group.clone())
            .relative()
            .flex()
            .items_center()
            .flex_basis(px(232.))
            .flex_shrink_1()
            .min_w(px(96.))
            .h(px(32.))
            .rounded(px(9.))
            .text_color(fg)
            .when(rtl, |d| d.flex_row_reverse())
            .when((front || side) && !super::glide::arriving(&id), |d| {
                d.bg(tok::bg_sidebar())
                    .border_1()
                    .border_color(tok::border_subtle())
            })
            // (lane motion) the hover colours ease in 120 ms (glide::hover_tab)
            // picked up: lifted over the others, under the pointer (lane dnd: the web's shadow)
            .when(dragging.as_deref() == Some(id.as_str()), |d| {
                d.bg(tok::bg_raised()).cursor_grabbing().shadow(vec![
                    gpui::BoxShadow {
                        color: gpui::black().opacity(0.4),
                        offset: point(px(0.), px(6.)),
                        blur_radius: px(18.),
                        spread_radius: px(0.),
                        inset: false,
                    },
                    gpui::BoxShadow {
                        color: tok::border_subtle(),
                        offset: point(px(0.), px(0.)),
                        blur_radius: px(0.),
                        spread_radius: px(1.),
                        inset: false,
                    },
                ])
            })
            .tooltip(crate::ui::kit::tooltip::tooltip(title))
            // split view: the side the person works in, a quiet line under its tab
            .when(focused, |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px(12.))
                        .right(px(12.))
                        .bottom(px(-4.))
                        .h(px(2.))
                        .rounded(px(2.))
                        .bg(tok::fg_muted().opacity(0.6)),
                )
            })
            .child(
                canvas(
                    move |b, _, _| PLACES.with(|p| p.borrow_mut().push((i_move.clone(), b))),
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                crate::ui::kit::hrow()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap(px(8.))
                    .when(!rtl, |d| d.pl(px(12.)).pr(px(6.)))
                    .when(rtl, |d| d.pr(px(12.)).pl(px(6.)))
                    .text_size(px(13.))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .when(side, |d| d.child(icon("split-view", 13., tok::fg_muted())))
                    .child(
                        div()
                            .flex_none()
                            .size(px(20.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(picture),
                    )
                    .when(l.server_name.is_some(), |d| {
                        d.child(icon(
                            if in_call || l.voice {
                                "speaker-high"
                            } else {
                                "hash"
                            },
                            14.,
                            if in_call { fg } else { tok::fg_muted() },
                        ))
                    })
                    // (lane rtlfix) an Arabic name ends in "…" on its end side, as the web
                    // (dir="auto", text-overflow: ellipsis); a plain cut lost the start
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .when(crate::ui::dir_text::has_arabic(&l.name), |d| {
                                d.flex().when(rtl, |d| d.justify_end())
                            })
                            .child(crate::ui::dir_text::auto_one(&l.name)),
                    )
                    .children(end),
            )
            // (0058) a pinned tab says so where the close button would be (it
            // looked like any other tab and had no close button)
            .when(tab.pinned, |d| {
                d.child(
                    div()
                        .flex_none()
                        .size(px(22.))
                        .when(!rtl, |d| d.mr(px(3.)))
                        .when(rtl, |d| d.ml(px(3.)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon("push-pin", 13., tok::fg_muted())),
                )
            })
            .when(closable, |d| {
                d.child(
                    div()
                        .id(gpui::SharedString::from(format!("tab-x-{id}")))
                        .flex_none()
                        .size(px(22.))
                        .when(!rtl, |d| d.mr(px(3.)))
                        .when(rtl, |d| d.ml(px(3.)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(|d| d.bg(tok::nav_hover()))
                        .when(!front, |d| {
                            d.opacity(0.).group_hover(group.clone(), |d| d.opacity(1.))
                        })
                        .tooltip(crate::ui::kit::tooltip::tooltip(
                            t("Close tab").into_owned(),
                        ))
                        .child(icon("x", 13., tok::fg_muted()))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            slide_soon();
                            super::close(&i_close, cx)
                        }),
                )
            })
            // a tab switches on press, as in a browser
            .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                let x = f32::from(ev.position.x);
                let grab = PLACES
                    .with(|p| {
                        p.borrow()
                            .iter()
                            .find(|(t, _)| *t == i_down)
                            .map(|(_, b)| x - f32::from(b.origin.x))
                    })
                    .unwrap_or(0.);
                DRAG.with(|d| {
                    *d.borrow_mut() = Some(Drag {
                        id: i_down.clone(),
                        x,
                        y: f32::from(ev.position.y),
                        moved: false,
                        grab,
                        at: x,
                    })
                });
                if let Some(from) = super::tabs().map(|t| t.active.clone()) {
                    PLACES.with(|p| super::glide::start(&from, &i_down, &p.borrow()));
                }
                super::activate(&i_down, cx);
            })
            .on_mouse_down(MouseButton::Middle, move |_, _, cx| {
                cx.stop_propagation();
                slide_soon();
                super::close(&i_mid, cx)
            })
            .on_mouse_down(MouseButton::Right, move |ev, window, cx| {
                cx.stop_propagation();
                open_at(
                    ev.position,
                    Some(&st_menu),
                    menu_for(&st_menu, &tab_menu),
                    window,
                    cx,
                )
            });
        let calm = !(front || side);
        // (lane dnd) the dragged tab under the pointer, over the others; the
        // others slide to their new places (`slide`)
        let held = dragging.as_deref() == Some(id.as_str());
        let el = super::glide::hover_tab(&id, calm, in_call, fg, item);
        let el = if held {
            deferred(el).with_priority(1).into_any_element()
        } else {
            el
        };
        strip = strip.child(
            crate::ui::dnd::glide::glide(
                slide_key(&id),
                el,
                crate::ui::dnd::glide::Axis::Horizontal,
                sliding && !held,
                0.,
                SLIDE_MS,
                EASE_OUT,
            )
            .pin(if held { pinned } else { None }),
        );
    }
    let full = count >= MAX_TABS;
    strip = strip.child(
        new_tab_button(!full)
            .when(!rtl, |d| d.ml(px(4.)))
            .when(rtl, |d| d.mr(px(4.)))
            .tooltip(crate::ui::kit::tooltip::tooltip(
                if full {
                    t("You can have up to 9 tabs")
                } else {
                    t("New tab")
                }
                .into_owned(),
            ))
            .on_click(move |_, _, cx| {
                if !full {
                    super::open_home(cx)
                }
            }),
    );
    // (lane detailA) the empty bar after the tabs moves the window (Windows
    // caption: drag, double-click maximises), as the title bar did before tabs
    strip = strip.child(
        crate::ui::frame::drags_window(div().id("tabs-drag-space"))
            .flex_1()
            .min_w(px(0.))
            .h_full(),
    );

    // dragging: the whole window follows the pointer
    let drag = DRAG.with(|d| d.borrow().is_some()).then(|| {
        let size = window.viewport_size();
        let drop_area = DROP.with(Cell::get).then(|| {
            // the end half of the page
            let w = size.width / 2.;
            let left = if rtl { px(0.) } else { size.width - w };
            div()
                .absolute()
                .left(left)
                .top(px(42.))
                .w(w)
                .h(size.height - px(42.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .rounded(px(12.))
                .border_2()
                .border_color(tok::accent())
                .bg(tok::accent().opacity(0.12))
                .text_color(tok::fg_primary())
                .text_size(px(14.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(icon("split-view", 28., tok::fg_primary()))
                .child(t("Drop to open in split view").into_owned())
        });
        deferred(
            anchored().position(point(px(0.), px(0.))).child(
                div()
                    .id("tabs-drag")
                    .relative()
                    .w(size.width)
                    .h(size.height)
                    .children(drop_area)
                    // (lane dnd) not while a dev command drives the drag
                    .on_mouse_move(|ev, _, cx| {
                        if !DEV_TAB.with(Cell::get) {
                            drag_move(
                                f32::from(ev.position.x),
                                f32::from(ev.position.y),
                                ev.dragging(),
                                cx,
                            )
                        }
                    })
                    .on_mouse_up(MouseButton::Left, |_, _, cx| {
                        if !DEV_TAB.with(Cell::get) {
                            drag_up(cx)
                        }
                    }),
            ),
        )
        .with_priority(4)
    });

    let st_bar = state.clone();
    Some(
        crate::ui::kit::hrow()
            .id("tabs-bar")
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .gap(px(6.))
            // a Mac: in line with the page under it (its buttons before it, or
            // in Arabic the window's edge)
            .px(px(match (crate::ui::frame::mac_frame(), rtl) {
                (true, false) => 0.,
                (true, true) => 8.,
                _ => 4.,
            }))
            .child(
                canvas(|b, _, _| BAR.with(|c| c.set(Some(b))), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .children(nav)
            .child(strip)
            .on_mouse_down(MouseButton::Right, move |ev, window, cx| {
                open_at(ev.position, Some(&st_bar), bar_menu(), window, cx)
            })
            .children(drag)
            .into_any_element(),
    )
}

/// A move of the pointer while a tab is held (lane dnd: `onPointerMove`).
fn drag_move(x: f32, y: f32, pressed: bool, cx: &mut App) {
    let Some(mut d) = DRAG.with(|d| d.borrow().clone()) else {
        return;
    };
    if !pressed {
        DRAG.with(|d| d.borrow_mut().take());
        DROP.with(|d| d.set(false));
        cx.refresh_windows();
        return;
    }
    if !d.moved && (x - d.x).abs() < 5. && (y - d.y).abs() < 5. {
        return;
    }
    d.moved = true;
    d.at = x;
    let below = BAR
        .with(Cell::get)
        .is_some_and(|b| y > f32::from(b.origin.y + b.size.height) + 24.);
    let many = super::tabs().is_some_and(|t| t.tabs.len() > 1);
    DROP.with(|c| c.set(below && many));
    // (lane dnd) past the middle of the tab it is over, in the
    // direction it travels (right to left in Arabic)
    if !(below && many)
        && let Some(over) = index_at(x, &d.id)
        && let Some(from) = PLACES.with(|p| p.borrow().iter().position(|(t, _)| *t == d.id))
        && over != from
        // the row as drawn is the row as it is (a move waits for its frame)
        && super::tabs().is_some_and(|t| t.tabs.iter().position(|x| x.id == d.id) == Some(from))
        && let Some(r) = PLACES.with(|p| p.borrow().get(over).map(|(_, b)| *b))
    {
        let middle = f32::from(r.origin.x + r.size.width / 2.);
        let to_right = if crate::ui::is_rtl() {
            over < from
        } else {
            over > from
        };
        if (to_right && x > middle) || (!to_right && x < middle) {
            super::move_to(&d.id, over as i64, cx);
        }
    }
    DRAG.with(|c| *c.borrow_mut() = Some(d));
    cx.refresh_windows();
}

/// The pointer let go of a held tab (`endDrag`).
fn drag_up(cx: &mut App) {
    let d = DRAG.with(|d| d.borrow_mut().take());
    // (lane dnd) the dragged tab glides into its place in the row
    if let Some(d) = d.as_ref().filter(|d| d.moved)
        && let (Some(at), Some(b)) = (
            follow(d),
            crate::ui::dnd::glide::layout_of(&slide_key(&d.id)),
        )
    {
        crate::ui::dnd::glide::kick(
            &slide_key(&d.id),
            at - f32::from(b.origin.x),
            LAND_MS,
            LAND_EASE,
        );
    }
    if DROP.with(|c| c.replace(false))
        && let Some(d) = d
    {
        super::split(Some(&d.id), cx);
    }
    cx.refresh_windows();
}

/// (lane dnd) dev: `dnd-tab-press <n>` (a press in the middle of tab n),
/// `dnd-tab-move <dx> [dy]` (the pointer from there, held), `dnd-tab-up`.
pub fn dev_drag(cmd: &str, rest: &str, cx: &mut App) {
    thread_local! {
        static AT: Cell<(f32, f32)> = const { Cell::new((0., 0.)) };
    }
    match cmd {
        "dnd-tab-press" => {
            let n: usize = rest.trim().parse().unwrap_or(0);
            let Some((id, b)) = PLACES.with(|p| p.borrow().get(n).cloned()) else {
                return;
            };
            let (x, y) = (
                f32::from(b.origin.x + b.size.width / 2.),
                f32::from(b.origin.y + b.size.height / 2.),
            );
            AT.with(|c| c.set((x, y)));
            DEV_TAB.with(|c| c.set(true));
            DRAG.with(|d| {
                *d.borrow_mut() = Some(Drag {
                    id: id.clone(),
                    x,
                    y,
                    moved: false,
                    grab: f32::from(b.size.width) / 2.,
                    at: x,
                })
            });
            if let Some(from) = super::tabs().map(|t| t.active.clone()) {
                PLACES.with(|p| super::glide::start(&from, &id, &p.borrow()));
            }
            super::activate(&id, cx);
            cx.refresh_windows();
        }
        "dnd-tab-move" => {
            let n: Vec<f32> = rest
                .split_whitespace()
                .filter_map(|x| x.parse().ok())
                .collect();
            let (x, y) = AT.with(Cell::get);
            drag_move(
                x + n.first().copied().unwrap_or(0.),
                y + n.get(1).copied().unwrap_or(0.),
                true,
                cx,
            );
        }
        "dnd-tab-up" => {
            drag_up(cx);
            DEV_TAB.with(|c| c.set(false));
        }
        _ => {}
    }
}

#[allow(dead_code)]
fn mentions_label(n: usize) -> String {
    t_args(
        "{0, plural, one {# mention} other {# mentions}}",
        &[("0", Arg::Int(n as i64))],
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn call_time() {
        assert_eq!(super::call_time(65_000), "1:05");
        assert_eq!(super::call_time(3_723_000), "1:02:03");
    }
}
