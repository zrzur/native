//! The server rail on the start side (the web's `ServerList.tsx`): the Home
//! mark with its Beta badge, the conversations with something unread, a
//! divider, the servers in the person's own order (synced `ordering`
//! setting) with their state bar, unread and mention marks, then "Create or
//! join a server" and Discover.

use gpui::prelude::*;

use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, img, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_i18n::t;
use zrzur_logic::state::ordering::ResolvedEntry;

use super::avatar::file_url;
use super::frame::{icon, tok};
use crate::state::{AppState, Route};
use crate::theme::sizes;

/// Room the floating account card keeps clear under the lists
/// (`--z-account-panel-space` 64 + `--z-dock-gap` 8).
pub const DOCK_SPACE: f32 = 72.;

thread_local! {
    /// The account card's height as last drawn: the voice section makes it
    /// taller, and the lists' last rows were under it, out of reach.
    static DOCK_H: std::cell::Cell<f32> = const { std::cell::Cell::new(0.) };
}

/// The room the lists keep for the card over them, as it is now
pub fn dock_space() -> f32 {
    dock_space_for(DOCK_H.with(std::cell::Cell::get))
}

fn dock_space_for(card: f32) -> f32 {
    (card + 2. * super::dock::GAP).max(DOCK_SPACE)
}

/// Laid over the card: tells the lists its height, and draws again when it
/// changed (a call began or ended, its section grew)
pub fn dock_probe() -> impl IntoElement {
    gpui::canvas(
        |b, window, cx| {
            let h = f32::from(b.size.height);
            if (DOCK_H.with(|c| c.replace(h)) - h).abs() > 0.5 {
                super::kit::remeasure::redraw(window, cx);
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The small card (no lists beside the rail)
pub fn dock_small() {
    DOCK_H.with(|c| c.set(0.));
}

#[cfg(test)]
mod dock_tests {
    #[test]
    fn the_lists_end_above_the_card() {
        // the account row alone, then with a call's section over it
        assert_eq!(super::dock_space_for(0.), super::DOCK_SPACE);
        assert_eq!(
            super::dock_space_for(super::super::dock::BAR_H),
            super::DOCK_SPACE
        );
        assert_eq!(super::dock_space_for(150.), 166.);
    }
}

pub fn render(state: &Entity<AppState>, cx: &App) -> impl IntoElement {
    let s = state.read(cx);
    let rtl = super::is_rtl();
    let home_selected = s.current_server().is_none() && !matches!(s.route, Route::Discover);
    let current = s.current_server().map(str::to_owned);

    // listBase: a column, 8 px apart, 12 px above and under
    let mut list = v_flex()
        .id("rail")
        .w_full()
        .flex_1()
        .min_h_0()
        .items_center()
        .gap(px(8.))
        .pt(px(12.))
        .pb(px(12. + dock_space()))
        .overflow_y_scroll()
        .track_scroll(&super::scrolling::handle("rail"));

    // Home: the bare mark on a tile, its pending friend requests, Beta under it
    let requests = s.store.incoming_requests().len();
    let st = state.clone();
    let home_tip = if requests > 0 {
        t("Friend requests").into_owned()
    } else {
        format!(
            "{} · {}",
            t("Home"),
            t("Beta version: some things may still change.")
        )
    };
    list = list.child(
        entry(
            "home",
            if home_selected {
                Bar::Selected
            } else {
                Bar::None
            },
            rtl,
        )
        .group("rail-home")
        .cursor_pointer()
        .tooltip(crate::ui::kit::tooltip::tooltip(home_tip.clone()))
        .on_click(move |_, _, cx| st.update(cx, |s, cx| s.navigate(Route::Home, cx)))
        .child(crate::ui::kit::presence::hovered(
            "rail-home-hover",
            150,
            move |hover_t| {
                div()
                    .relative()
                    .size(px(48.))
                    .rounded(super::frame::server_radius(48.))
                    .bg(crate::ui::kit::presence::lerp_color(
                        tok::bg_sidebar(),
                        tok::bg_raised(),
                        if home_selected { 1. } else { hover_t },
                    ))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        crate::ui::kit::icon::brand_mark(44.).opacity(if home_selected {
                            1.
                        } else {
                            0.9 + 0.1 * hover_t
                        }),
                    )
                    .when(requests > 0, |d| {
                        d.child(
                            // one clean ring in the frame colour (lane detailA)
                            div()
                                .absolute()
                                .top_0()
                                .when(rtl, |d| d.left_0())
                                .when(!rtl, |d| d.right_0())
                                .child(crate::ui::kit::badge::ringed(
                                    crate::ui::kit::badge::count_pill(
                                        requests.to_string(),
                                        tok::danger_strong(),
                                        18.,
                                        5.,
                                        11.,
                                    )
                                    .font_weight(FontWeight::EXTRA_BOLD),
                                    2.,
                                    tok::bg_frame(),
                                )),
                        )
                    })
                    // ReleaseBadge overlay: 16 px pill, 6 px under the tile
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom(px(-6.))
                            .flex()
                            .justify_center()
                            .child(
                                div()
                                    .h(px(16.))
                                    .px(px(6.))
                                    .rounded_full()
                                    .border_1()
                                    .border_color(tok::border_soft())
                                    .bg(tok::bg_raised())
                                    .text_color(tok::fg_secondary())
                                    .text_size(px(11.))
                                    .line_height(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .flex()
                                    .items_center()
                                    // (lane rtlfix) GPUI sets the line on the Latin
                                    // font's metrics, so Arabic (deeper dots) sat
                                    // 2 px low; the browser centres it in the pill
                                    .child({
                                        let label = t("Beta").into_owned();
                                        let arabic = crate::ui::dir_text::has_arabic(&label);
                                        div()
                                            .when(arabic, |d| d.relative().top(px(-2.)))
                                            .child(label)
                                    }),
                            ),
                    )
                    .into_any_element()
            },
        )),
    );

    // conversations with something unread (at most 9)
    let unread: Vec<&v0::Channel> = s
        .store
        .conversations()
        .into_iter()
        .filter(|c| s.store.is_unread(channel_id(c)))
        .collect();
    for channel in unread.iter().take(9) {
        let id = channel_id(channel).to_owned();
        let (name, url, person) = match channel {
            v0::Channel::DirectMessage { .. } => {
                let partner = s.store.dm_partner(channel);
                (
                    partner
                        .map(|u| crate::ui::people::name_in(&s.store, &u.id, None))
                        .unwrap_or_default(),
                    partner.and_then(|u| super::avatar::user_avatar(s, &u.id, None)),
                    true,
                )
            }
            v0::Channel::Group { name, icon, .. } => (
                name.clone(),
                icon.as_ref().and_then(|f| file_url(s, f)),
                false,
            ),
            _ => continue,
        };
        // streamer mode where windows cannot be hidden: that there is one, not whose
        let masked = super::stream_privacy::masked();
        let name = if masked {
            t("Private conversation").into_owned()
        } else {
            name
        };
        let mentions = s.store.mention_count(&id);
        let key = id.clone();
        let st = state.clone();
        let tip = name.clone();
        list = list.child(
            entry(SharedString::from(format!("rail-dm:{id}")), Bar::None, rtl)
                .cursor_pointer()
                .tooltip(crate::ui::kit::tooltip::tooltip(tip.clone()))
                .on_click(move |_, _, cx| {
                    st.update(cx, |s, cx| s.navigate(Route::Conversation(id.clone()), cx))
                })
                // a person stays round, as every avatar; a group takes the
                // rail's rounded square
                .child(with_badge(
                    if masked {
                        private_picture()
                    } else if person {
                        super::frame::round_icon(url, &name, 48.)
                    } else {
                        super::frame::server_icon(url, &name, 48.)
                    },
                    &key,
                    mentions,
                    true,
                    rtl,
                    cx,
                )),
        );
    }

    // LineDivider: 24 x 1, 4 px above and under
    list = list.child(
        div()
            .flex_none()
            .w(px(24.))
            .h(px(1.))
            .my(px(4.))
            .bg(tok::border_strong()),
    );

    // the servers and folders in the person's order (`ordering` and
    // `server-folders`, the synced settings)
    let known: Vec<String> = s
        .store
        .ordered_servers()
        .iter()
        .map(|sv| sv.id.clone())
        .collect();
    let entries = {
        let st = crate::logic::stores().lock();
        st.ordering
            .ordered_entries(&known, st.server_folders.list())
    };
    // (lane motion) railParting: while an entry is dragged, the two
    // neighbours of the drop line move 8 px apart (180 ms standard)
    let order: Vec<String> = entries.iter().map(|e| e.id().to_owned()).collect();
    let line = parting_line(&order, cx);
    for (i, item) in entries.into_iter().enumerate() {
        let shift = match line {
            Some(p) if p == i => 8.,
            Some(p) if p == i + 1 => -8.,
            _ => 0.,
        };
        match item {
            ResolvedEntry::Server { id } => {
                if let Some(e) = server_entry(state, s, &id, current.as_deref(), rtl, true, cx) {
                    list = list.child(settling(&id, parted(&id, shift, e.into_any_element())));
                }
            }
            ResolvedEntry::Folder {
                id,
                folder,
                servers,
            } => {
                let e = folder_entry(
                    state,
                    s,
                    &id,
                    &folder,
                    &servers,
                    current.as_deref(),
                    rtl,
                    cx,
                );
                list = list.child(settling(&id, parted(&id, shift, e.into_any_element())));
            }
        }
    }

    // Create or join a server: a quiet action, a tile only on hover
    let st = state.clone();
    let end_state = state.clone();
    list = list.child(
        // background-color 120ms ease (ServerList.tsx `&[role='button']`)
        crate::ui::kit::presence::hovered("rail-add-hover", 120, move |hover_t| {
            div()
                .id("rail-add")
                .drag_over::<RailDrag>(|d, _, _, _| d.border_t_2().border_color(tok::accent()))
                .on_drag_move::<RailDrag>(|ev, window, _| part_over(ev, "", window))
                .on_drop(move |d: &RailDrag, window, cx| {
                    part_dropped();
                    move_entry(&end_state, &d.id, None, cx);
                    window.refresh();
                })
                .flex_none()
                .size(px(48.))
                .rounded(super::frame::server_radius(48.))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .text_color(crate::ui::kit::presence::lerp_color(
                    tok::icon_neutral(),
                    tok::fg_primary(),
                    hover_t,
                ))
                .bg({
                    let mut c = tok::bg_raised();
                    c.a *= hover_t;
                    c
                })
                .active(|d| d.bg(tok::nav_selected()))
                .tooltip(crate::ui::kit::tooltip::tooltip(
                    t("Create or join a server").into_owned(),
                ))
                .on_click(move |_, window, cx| {
                    super::modals::add_server(window, cx, &st);
                })
                .child(icon("plus", 30.))
                .into_any_element()
        }),
    );
    // Discover (Zrzur's own: servers and bots)
    let discover_selected = matches!(s.route, Route::Discover);
    let st = state.clone();
    list = list.child(
        entry(
            "rail-discover",
            if discover_selected {
                Bar::Selected
            } else {
                Bar::None
            },
            rtl,
        )
        .group("rail-discover")
        .cursor_pointer()
        .tooltip(crate::ui::kit::tooltip::tooltip(
            t("Find new servers to join").into_owned(),
        ))
        .on_click(move |_, _, cx| st.update(cx, |s, cx| s.navigate(Route::Discover, cx)))
        .child(crate::ui::kit::presence::hovered(
            "rail-discover-hover",
            120,
            move |hover_t| {
                div()
                    .size(px(48.))
                    .rounded(super::frame::server_radius(48.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(if discover_selected {
                        tok::fg_primary()
                    } else {
                        crate::ui::kit::presence::lerp_color(
                            tok::icon_neutral(),
                            tok::fg_primary(),
                            hover_t,
                        )
                    })
                    .bg(if discover_selected {
                        tok::bg_raised()
                    } else {
                        {
                            let mut c = tok::bg_raised();
                            c.a *= hover_t;
                            c
                        }
                    })
                    .child(icon("compass", 24.))
                    .into_any_element()
            },
        )),
    );

    v_flex()
        .w(px(sizes::RAIL))
        .h_full()
        .flex_none()
        .bg(tok::bg_frame())
        .text_color(tok::fg_primary())
        .child(list)
}

/// `ServerEntry`: a server's picture with its state bar, mention badge,
/// name tooltip and menu.
fn server_entry(
    state: &Entity<AppState>,
    s: &AppState,
    id: &str,
    current: Option<&str>,
    rtl: bool,
    top: bool,
    cx: &App,
) -> Option<AnyElement> {
    let server = s.store.servers.get(id)?;
    let selected = current == Some(id);
    let (unread, mentions) = s.store.server_unread(id);
    let url = server.icon.as_ref().and_then(|f| file_url(s, f));
    let bar = if selected {
        Bar::Selected
    } else if unread {
        Bar::Alert
    } else {
        Bar::None
    };
    let (st, open_id) = (state.clone(), id.to_owned());
    let name = server.name.clone();
    let (mst, mid) = (state.clone(), id.to_owned());
    let drag = RailDrag {
        id: id.to_owned(),
        url: url.clone(),
        name: server.name.clone(),
    };
    Some(
        reorderable(
            entry(SharedString::from(format!("rail-server:{id}")), bar, rtl),
            state,
            top.then_some(drag),
            id,
        )
        .cursor_pointer()
        .tooltip(crate::ui::kit::tooltip::tooltip(name.clone()))
        .on_click(move |_, _, cx| st.update(cx, |s, cx| s.open_server(&open_id, cx)))
        .on_mouse_down(gpui::MouseButton::Right, move |ev, window, cx| {
            cx.stop_propagation();
            crate::ui::menus::open_server_menu(&mst, &mid, None, ev.position, window, cx)
        })
        .child(with_badge(
            super::frame::server_icon(url, &server.name, 48.),
            id,
            mentions,
            false,
            rtl,
            cx,
        ))
        .into_any_element(),
    )
}

/// `FolderEntry`: a folder of servers, opened and closed in place. Closed:
/// up to four of its servers in a 2 x 2 grid on a tint of its colour, the
/// state bar and the mentions of them all; open: the open-folder glyph in
/// its colour, then its servers, the group on a lighter tint.
fn folder_entry(
    state: &Entity<AppState>,
    s: &AppState,
    id: &str,
    folder: &zrzur_logic::state::server_folders::ServerFolder,
    servers: &[String],
    current: Option<&str>,
    rtl: bool,
    cx: &App,
) -> AnyElement {
    let collapsed = folder.is_collapsed();
    let colour = folder
        .colour
        .as_deref()
        .and_then(super::chat::css_colour)
        .unwrap_or_else(tok::accent);
    let name = if folder.name.is_empty() {
        t("Folder").into_owned()
    } else {
        folder.name.clone()
    };
    let mentions: usize = servers.iter().map(|sid| s.store.server_unread(sid).1).sum();
    let unread = servers.iter().any(|sid| s.store.server_unread(sid).0);
    let holds_selected = servers.iter().any(|sid| Some(sid.as_str()) == current);
    let bar = if collapsed && holds_selected {
        Bar::Selected
    } else if collapsed && unread {
        Bar::Alert
    } else {
        Bar::None
    };

    // the picture: 48, the rounded square of a server
    let picture = if collapsed && !servers.is_empty() {
        div()
            .size(px(48.))
            .rounded(super::frame::server_radius(48.))
            .overflow_hidden()
            .bg(colour.opacity(0.28))
            .p(px(6.))
            .flex()
            .flex_wrap()
            .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
            .content_center()
            .justify_center()
            .gap(px(3.))
            .children(servers.iter().take(4).filter_map(|sid| {
                let sv = s.store.servers.get(sid)?;
                let url = sv.icon.as_ref().and_then(|f| file_url(s, f));
                Some(super::frame::server_icon(url, &sv.name, 16.5))
            }))
            .into_any_element()
    } else {
        div()
            .size(px(48.))
            .flex()
            .items_center()
            .justify_center()
            .child(
                gpui::svg()
                    .path("frame/folder-open.svg")
                    .size(px(24.))
                    .text_color(colour),
            )
            .into_any_element()
    };

    let fid = folder.id.clone();
    let (mst, mid) = (state.clone(), folder.id.clone());
    let tip = name.clone();
    let first = servers.first().and_then(|sid| s.store.servers.get(sid));
    let drag = RailDrag {
        id: id.to_owned(),
        url: first
            .and_then(|sv| sv.icon.as_ref())
            .and_then(|f| file_url(s, f)),
        name: name.clone(),
    };
    let head = reorderable(
        entry(SharedString::from(format!("rail-folder:{id}")), bar, rtl),
        state,
        Some(drag),
        id,
    )
    .cursor_pointer()
    .tooltip(crate::ui::kit::tooltip::tooltip(tip.clone()))
    .on_click(move |_, window, _| {
        crate::logic::stores()
            .lock()
            .update("server-folders", |st| st.server_folders.toggle(&fid));
        window.refresh();
    })
    .on_mouse_down(gpui::MouseButton::Right, move |ev, window, cx| {
        cx.stop_propagation();
        crate::ui::menus::open_server_folder_menu(&mst, &mid, ev.position, window, cx)
    })
    .child(with_badge(
        picture,
        id,
        if collapsed { mentions } else { 0 },
        false,
        rtl,
        cx,
    ));

    // FolderGroup: the folder and, while open, its servers, 8 px apart
    v_flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .when(!collapsed, |d| {
            d.py(px(6.)).rounded(px(12.)).bg(colour.opacity(0.14))
        })
        .child(head)
        .when(!collapsed, |d| {
            d.children(
                servers
                    .iter()
                    .filter_map(|sid| server_entry(state, s, sid, current, rtl, false, cx)),
            )
        })
        .into_any_element()
}

/// A server or folder being dragged along the rail (`railDrag`): its id, and
/// what the copy under the pointer shows.
#[derive(Clone)]
struct RailDrag {
    id: String,
    url: Option<String>,
    name: String,
}

impl gpui::Render for RailDrag {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        // lifted: a little transparent, as the web's railGhost
        div()
            .opacity(0.95)
            .child(super::frame::server_icon(self.url.clone(), &self.name, 48.))
    }
}

/// A top-level entry of the rail: it can be picked up (`drag`), and a
/// dragged one dropped on it moves to its place (the drop line shows above).
fn reorderable(
    el: gpui::Stateful<gpui::Div>,
    state: &Entity<AppState>,
    drag: Option<RailDrag>,
    target: &str,
) -> gpui::Stateful<gpui::Div> {
    let Some(drag) = drag else { return el };
    let (st, target) = (state.clone(), target.to_owned());
    el.on_drag(drag, |d, _, _, cx| cx.new(|_| d.clone()))
        .drag_over::<RailDrag>(|d, _, _, _| d.border_t_2().border_color(tok::accent()))
        .on_drag_move::<RailDrag>({
            let target = target.clone();
            move |ev, window, _| part_over(ev, &target, window)
        })
        .on_drop(move |d: &RailDrag, window, cx| {
            part_dropped();
            move_entry(&st, &d.id, Some(&target), cx);
            window.refresh();
        })
}

thread_local! {
    /// (lane motion) the entry the drop line sits above ("" = the end)
    static PART_AT: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    /// when the last drop landed: that frame nothing glides back (`data-instant`)
    /// test only: the line stays without a drag (`dev_part`)
    static PART_HOLD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static PART_DROP: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

/// A drag moves over a drop target: when the pointer is inside it, the
/// line is above `target`.
fn part_over(ev: &gpui::DragMoveEvent<RailDrag>, target: &str, window: &mut gpui::Window) {
    if !ev.bounds.contains(&ev.event.position) {
        return;
    }
    let changed = PART_AT.with(|p| {
        let mut p = p.borrow_mut();
        let changed = p.as_deref() != Some(target);
        if changed {
            *p = Some(target.to_owned());
        }
        changed
    });
    if changed {
        window.refresh();
    }
}

/// Test only (`kit-motion-part-<entry id>|end|off`): holds the drop line
/// above an entry as if one were dragged, for shots without a pointer.
pub fn dev_part(at: Option<&str>) {
    PART_HOLD.with(|h| h.set(at.is_some()));
    PART_AT.with(|p| {
        *p.borrow_mut() = at.map(|a| {
            if a == "end" {
                String::new()
            } else {
                a.to_owned()
            }
        })
    });
}

fn part_dropped() {
    PART_AT.with(|p| p.borrow_mut().take());
    PART_DROP.with(|d| d.set(Some(std::time::Instant::now())));
}

/// The index of the entry under the drop line (`order.len()`: the end), while a rail entry is dragged.
fn parting_line(order: &[String], cx: &App) -> Option<usize> {
    if !cx.has_active_drag() && !PART_HOLD.with(std::cell::Cell::get) {
        PART_AT.with(|p| p.borrow_mut().take());
        return None;
    }
    let at = PART_AT.with(|p| p.borrow().clone())?;
    Some(order.iter().position(|x| *x == at).unwrap_or(order.len()))
}

/// An entry moved `shift` px along the rail (`translate`, so nothing reflows).
fn parted(id: &str, shift: f32, el: AnyElement) -> AnyElement {
    let instant = PART_DROP
        .with(|d| d.get())
        .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(120));
    crate::ui::kit::presence::tweened(
        SharedString::from(format!("rail-part:{id}")),
        shift,
        if instant { 0 } else { 180 },
        crate::ui::kit::presence::Curve::Standard,
        move |v| {
            div()
                .flex_none()
                .relative()
                .top(px(v))
                .child(el)
                .into_any_element()
        },
    )
    .into_any_element()
}

/// (lane dnd) railDrag's `SETTLE_MS`: after a drop the entries glide into
/// their new places (200 ms, cubic-bezier(0.2, 0, 0, 1)) instead of jumping.
fn settling(id: &str, el: AnyElement) -> AnyElement {
    let armed = PART_DROP
        .with(|d| d.get())
        .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(300));
    crate::ui::dnd::glide::glide(
        format!("rail-settle:{id}"),
        el,
        crate::ui::dnd::glide::Axis::Vertical,
        armed,
        0.,
        200,
        crate::ui::dnd::channels::EASE,
    )
    .into_any_element()
}

/// `setServerOrder`: moves a top-level entry before `before` (or to the end).
fn move_entry(state: &Entity<AppState>, moved: &str, before: Option<&str>, cx: &App) {
    if Some(moved) == before {
        return;
    }
    let known: Vec<String> = state
        .read(cx)
        .store
        .ordered_servers()
        .iter()
        .map(|sv| sv.id.clone())
        .collect();
    let mut stores = crate::logic::stores().lock();
    let folders = stores.server_folders.list().to_vec();
    let mut ids: Vec<String> = stores
        .ordering
        .ordered_entries(&known, &folders)
        .iter()
        .map(|e| e.id().to_owned())
        .collect();
    let Some(from) = ids.iter().position(|i| i == moved) else {
        return;
    };
    let item = ids.remove(from);
    let at = before
        .and_then(|b| ids.iter().position(|i| i == b))
        .unwrap_or(ids.len());
    ids.insert(at, item);
    stores.update("ordering", |st| {
        st.ordering.set_server_order(&ids, &folders)
    });
}

/// The state bar on the rail edge (`entryContainer`'s `:before`).
#[derive(Clone, Copy, PartialEq)]
enum Bar {
    None,
    /// unread: a short bar
    Alert,
    /// the open one: full, in the action colour
    Selected,
}

/// `entryContainer`: 54 x 48, the bar 3 px wide on the rail's start edge
/// (9 px out of the entry), 20 px tall on hover.
fn entry(id: impl Into<gpui::ElementId>, bar: Bar, rtl: bool) -> gpui::Stateful<gpui::Div> {
    let id: gpui::ElementId = id.into();
    let group: SharedString = format!("entry:{id:?}").into();
    let (h, color) = match bar {
        Bar::Selected => (32., tok::accent()),
        Bar::Alert => (8., tok::unread()),
        Bar::None => (0., tok::unread()),
    };
    div()
        .id(id.clone())
        .group(group.clone())
        .relative()
        .flex_none()
        .w(px(54.))
        .h(px(48.))
        .flex()
        .items_center()
        .justify_center()
        // the bar grows with a small overshoot (220ms bouncy, colour 160ms)
        .child(crate::ui::kit::presence::EdgePill::new(
            (id, "edge"),
            h,
            (bar != Bar::Selected).then_some(20.),
            color,
            48.,
            9.,
            rtl,
        ))
}

/// A conversation whose person viewers may not see: the sign only
pub(crate) fn private_picture() -> AnyElement {
    div()
        .size(px(48.))
        .flex()
        .items_center()
        .justify_center()
        .child(super::voice::icon("eye-slash", 24., tok::icon_neutral()))
        .into_any_element()
}

/// The mention count (or the unread dot) on the top-end corner of a 48 px
/// picture (`Unreads.Graphic`: r 5 at 27,5 of 32 units, with the cut-out).
/// (lane pagesx) `key` names the counter, so a new mention rolls it (`RollingCount` in `Unreads`).
pub(crate) fn with_badge(
    picture: AnyElement,
    key: &str,
    mentions: usize,
    dot: bool,
    _rtl: bool,
    cx: &App,
) -> AnyElement {
    if mentions == 0 && !dot {
        return picture;
    }
    let (fill, text) = if mentions > 0 {
        (
            tok::mention_badge(),
            Some(if mentions > 99 {
                "99+".to_string()
            } else {
                mentions.to_string()
            }),
        )
    } else {
        (tok::unread(), None)
    };
    // 15 px badge, 3 px cut-out ring in the frame colour; it pops in
    // (Unreads.tsx zBadgePop, here a fade)
    let kind = if text.is_some() { "count" } else { "dot" };
    // (lane rtlfix) Avatar holepunch="top-right" + Unreads.Graphic: an SVG
    // overlay (circle cx 27 cy 5 r 5 of 32, cut r 7), so it stays at the
    // top right in Arabic too, and the cut never reaches past the tile
    // (it covered the Beta label above)
    div()
        .relative()
        .size(px(48.))
        .child(picture)
        .child(
            div().absolute().inset_0().overflow_hidden().child(
                crate::ui::kit::presence::badge_pop(
                    // one clean 3 px ring in the frame colour (lane detailA)
                    div().absolute().top(px(-3.)).right(px(-3.)).child(
                        crate::ui::kit::badge::ringed(
                            div()
                                .min_w(px(15.))
                                .h(px(15.))
                                .bg(fill)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_color(gpui::white())
                                .text_size(px(10.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .children(text.map(|text| -> AnyElement {
                                    if mentions < 100 {
                                        crate::ui::pages::design_bits::rolling_count(
                                            &format!("rail:{key}"),
                                            mentions as u64,
                                            10.,
                                            15.,
                                            gpui::white(),
                                            cx,
                                        )
                                    } else {
                                        text.into_any_element()
                                    }
                                })),
                            3.,
                            tok::bg_frame(),
                        ),
                    ),
                    "rail",
                    kind,
                ),
            ),
        )
        .into_any_element()
}

fn channel_id(c: &zrzur_core::models::Channel) -> &str {
    use zrzur_core::models::Channel::*;
    match c {
        SavedMessages { id, .. }
        | DirectMessage { id, .. }
        | Group { id, .. }
        | TextChannel { id, .. } => id,
    }
}
