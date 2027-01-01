//! (lane tall) The frame of the tall layout and its default arrangement,
//! the chat tower (design board `docs/design/portrait-native`, design 1,
//! Maher 2026-12-18).
//!
//! On a tall screen the width is precious: the server rail becomes one
//! strip across the top (the same pictures, badges and menus as the rail),
//! the account card sits under everything at full width, and between them
//! comes either the chat tower or the stacked parts (`super::render`).
//!
//! The chat tower: one line of channel chips (the list button on the start
//! side opens the whole channel list over the page), the page at full
//! width, and the member list as a slim column of pictures
//! (`members::slim`). The interface language decides where everything
//! starts: Arabic from the right, English from the left.

use std::cell::{Cell, RefCell};

use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, StyledImage, Window, div, img,
    prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use crate::state::{AppState, Route};
use crate::ui::frame::tok;
use crate::ui::kit::hrow;
use crate::ui::menus::icons::icon;

thread_local! {
    /// The channel list opened over the page, with the page it was opened on
    static LIST: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The first switch's note: when it appeared
    static NOTE_AT: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
    static NOTE_TIMER: Cell<bool> = const { Cell::new(false) };
    /// The chips' scroll, brought to the open channel when it changes
    static CHIPS: gpui::ScrollHandle = gpui::ScrollHandle::new();
    static CHIPS_AT: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The chips dragged sideways: where the press started, the offset
    /// then, and whether it moved enough to be a drag
    static DRAG: Cell<Option<(f32, f32, bool)>> = const { Cell::new(None) };
}

/// How long the first switch's note stays
const NOTE_FOR: std::time::Duration = std::time::Duration::from_secs(14);

/// The first time the layout turns tall by itself: a small note with
/// "Use wide" and "Settings" (design "switch-wide-to-tall").
pub fn note_now() {
    NOTE_AT.with(|n| n.set(Some(std::time::Instant::now())));
}

fn route_key(s: &AppState) -> String {
    crate::ui::tabs::route_path(&s.route)
}

// ---------------------------------------------------------------- the frame

/// The tall frame: the server strip (on top, at the bottom or hidden, as
/// the person chose), `body`, the account card (or not), and the server
/// and channel lists over them while the ☰ button is on.
pub fn frame(
    state: &Entity<AppState>,
    body: AnyElement,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let arranging = super::arrange::on();
    let note = if arranging {
        None
    } else {
        note(state, window, cx)
    };
    let list = list_over(state, cx);
    let l = crate::ui::settings::screen_layout::get();
    let strip_at = l.strip.clone();
    // while arranging its bar stands in the strip's place
    let strip_el = if arranging {
        Some(super::arrange::bar(state, window))
    } else {
        (strip_at != "off").then(|| strip(state, cx))
    };
    let (top, bottom) = if strip_at == "bottom" && !arranging {
        (None, strip_el)
    } else {
        (strip_el, None)
    };
    v_flex()
        .id("tall-frame")
        .size_full()
        .min_w_0()
        .bg(tok::bg_frame())
        .children(top)
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .flex()
                .px(px(8.))
                .when(strip_at != "top" && !arranging, |d| d.pt(px(8.)))
                .child(body)
                .children(note)
                .children(list),
        )
        .children(bottom)
        .when(l.account, |d| {
            d.child(
                div()
                    .flex_none()
                    .p(px(8.))
                    .child(crate::ui::dock::render(state, cx)),
            )
        })
        .when(!l.account, |d| d.child(div().flex_none().h(px(8.))))
        .into_any_element()
}

fn note(state: &Entity<AppState>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let at = NOTE_AT.with(Cell::get)?;
    if at.elapsed() >= NOTE_FOR {
        NOTE_AT.with(|n| n.set(None));
        return None;
    }
    if !NOTE_TIMER.with(|t| t.replace(true)) {
        let left = NOTE_FOR.saturating_sub(at.elapsed());
        window
            .spawn(cx, async move |cx| {
                cx.background_executor().timer(left).await;
                NOTE_TIMER.with(|t| t.set(false));
                let _ = cx.update(|_, cx| cx.refresh_windows());
            })
            .detach();
    }
    let accent = crate::ui::colors(cx).accent_text;
    let link = |id: &'static str, label: String| {
        div()
            .id(id)
            .cursor_pointer()
            .text_color(accent)
            .font_weight(FontWeight::SEMIBOLD)
            .hover(|d| d.underline())
            .child(label)
    };
    let st = state.clone();
    // it says what is tall: the monitor, or only the window on a wide one
    let monitor_tall = window.display(cx).is_some_and(|d| {
        let b = d.bounds();
        crate::ui::settings::screen_layout::is_tall(
            f32::from(b.size.width),
            f32::from(b.size.height),
        )
    });
    let said = if monitor_tall {
        t("Tall layout on: this screen is tall")
    } else {
        t("Tall layout on: the window is tall")
    };
    Some(
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(96.))
            .flex()
            .justify_center()
            .child(
                hrow()
                    .id("tall-note")
                    .gap(px(12.))
                    .px(px(14.))
                    .py(px(8.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(tok::border_strong())
                    .bg(tok::bg_raised())
                    .text_size(px(13.))
                    .text_color(tok::fg_primary())
                    .child(
                        div()
                            .size(px(8.))
                            .rounded_full()
                            .bg(crate::ui::colors(cx).live),
                    )
                    .child(said.into_owned())
                    .child(link("tall-note-wide", t("Use wide").into_owned()).on_click(
                        |_, _, cx| {
                            NOTE_AT.with(|n| n.set(None));
                            super::toggle(cx);
                        },
                    ))
                    .child(
                        link("tall-note-settings", t("Settings").into_owned()).on_click(
                            move |_, _, cx| {
                                NOTE_AT.with(|n| n.set(None));
                                st.update(cx, |s, cx| {
                                    s.open_settings(
                                        crate::state::SettingsTarget::User("screen-layout".into()),
                                        cx,
                                    )
                                });
                            },
                        ),
                    ),
            )
            .into_any_element(),
    )
}

/// A bar under a picture of the strip: long under the open server, a dot
/// under one with news (the rail's state bar, turned on its side).
fn under(selected: bool, unread: bool) -> AnyElement {
    let w = if selected {
        20.
    } else if unread {
        6.
    } else {
        0.
    };
    div()
        .absolute()
        .bottom(px(-9.))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(div().w(px(w)).h(px(4.)).rounded(px(2.)).bg(if selected {
            tok::fg_primary()
        } else {
            tok::fg_secondary()
        }))
        .into_any_element()
}

/// The server rail as one strip across the top: Home, the conversations
/// with news, the servers in the person's order, then Discover.
fn strip(state: &Entity<AppState>, cx: &App) -> AnyElement {
    let s = state.read(cx);
    let rtl = crate::ui::is_rtl();
    let current = s.current_server().map(str::to_owned);
    let home_selected = current.is_none() && !matches!(s.route, Route::Discover);
    let mut row = hrow()
        .id("tall-strip")
        .flex_1()
        .min_w_0()
        .h_full()
        .items_center()
        .gap(px(10.))
        .px(px(12.))
        .overflow_x_scroll();

    let st = state.clone();
    let requests = s.store.incoming_requests().len();
    row = row.child(
        div()
            .id("tall-home")
            .relative()
            .flex_none()
            .cursor_pointer()
            .tooltip(crate::ui::kit::tooltip::tooltip(t("Home").into_owned()))
            .on_click(move |_, _, cx| st.update(cx, |s, cx| s.navigate(Route::Home, cx)))
            .child(crate::ui::rail::with_badge(
                div()
                    .size(px(48.))
                    .rounded(crate::ui::frame::server_radius(48.))
                    .bg(if home_selected {
                        tok::bg_raised()
                    } else {
                        tok::bg_sidebar()
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(crate::ui::kit::icon::brand_mark(40.))
                    .into_any_element(),
                "tall-home",
                requests,
                false,
                rtl,
                cx,
            ))
            .child(under(home_selected, false)),
    );
    // conversations with news (at most 6)
    for channel in s
        .store
        .conversations()
        .into_iter()
        .filter(|c| s.store.is_unread(channel_id(c)))
        .take(6)
    {
        let id = channel_id(channel).to_owned();
        let (name, url, person) = match channel {
            v0::Channel::DirectMessage { .. } => {
                let partner = s.store.dm_partner(channel);
                (
                    partner
                        .map(|u| crate::ui::people::name_in(&s.store, &u.id, None))
                        .unwrap_or_default(),
                    partner.and_then(|u| crate::ui::avatar::user_avatar(s, &u.id, None)),
                    true,
                )
            }
            v0::Channel::Group { name, icon, .. } => (
                name.clone(),
                icon.as_ref()
                    .and_then(|f| crate::ui::avatar::file_url(s, f)),
                false,
            ),
            _ => continue,
        };
        let masked = crate::ui::stream_privacy::masked();
        let name = if masked {
            t("Private conversation").into_owned()
        } else {
            name
        };
        let mentions = s.store.mention_count(&id);
        let st = state.clone();
        let pic = if masked {
            crate::ui::rail::private_picture()
        } else if person {
            crate::ui::frame::round_icon(url, &name, 48.)
        } else {
            crate::ui::frame::server_icon(url, &name, 48.)
        };
        row = row.child(
            div()
                .id(SharedString::from(format!("tall-dm:{id}")))
                .relative()
                .flex_none()
                .cursor_pointer()
                .tooltip(crate::ui::kit::tooltip::tooltip(name.clone()))
                .on_click({
                    let id = id.clone();
                    move |_, _, cx| {
                        st.update(cx, |s, cx| s.navigate(Route::Conversation(id.clone()), cx))
                    }
                })
                .child(crate::ui::rail::with_badge(
                    pic,
                    &format!("tall-dm:{id}"),
                    mentions,
                    true,
                    rtl,
                    cx,
                )),
        );
    }
    row = row.child(
        div()
            .flex_none()
            .w(px(1.))
            .h(px(28.))
            .bg(tok::border_strong()),
    );
    // in the person's own order, as in the rail (a folder's servers in a row)
    let known: Vec<String> = s
        .store
        .ordered_servers()
        .iter()
        .map(|sv| sv.id.clone())
        .collect();
    let order: Vec<String> = {
        use zrzur_logic::state::ordering::ResolvedEntry;
        let st = crate::logic::stores().lock();
        st.ordering
            .ordered_entries(&known, st.server_folders.list())
            .into_iter()
            .flat_map(|e| match e {
                ResolvedEntry::Server { id } => vec![id],
                ResolvedEntry::Folder { servers, .. } => servers,
            })
            .collect()
    };
    for server in order.iter().filter_map(|id| s.store.servers.get(id)) {
        let id = server.id.clone();
        let selected = current.as_deref() == Some(id.as_str());
        let (unread, mentions) = s.store.server_unread(&id);
        let url = server
            .icon
            .as_ref()
            .and_then(|f| crate::ui::avatar::file_url(s, f));
        let (st, mst, open_id, mid) = (state.clone(), state.clone(), id.clone(), id.clone());
        row = row.child(
            div()
                .id(SharedString::from(format!("tall-server:{id}")))
                .relative()
                .flex_none()
                .cursor_pointer()
                .tooltip(crate::ui::kit::tooltip::tooltip(server.name.clone()))
                .on_click(move |_, _, cx| st.update(cx, |s, cx| s.open_server(&open_id, cx)))
                .on_mouse_down(MouseButton::Right, move |ev, window, cx| {
                    cx.stop_propagation();
                    crate::ui::menus::open_server_menu(&mst, &mid, None, ev.position, window, cx)
                })
                .child(crate::ui::rail::with_badge(
                    crate::ui::frame::server_icon(url, &server.name, 48.),
                    &format!("tall:{id}"),
                    mentions,
                    false,
                    rtl,
                    cx,
                ))
                .child(under(selected, unread)),
        );
    }
    let st = state.clone();
    row = row.child(
        div()
            .id("tall-add")
            .flex_none()
            .size(px(48.))
            .rounded(crate::ui::frame::server_radius(48.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|d| d.bg(tok::bg_raised()))
            .active(|d| d.bg(tok::nav_selected()))
            .tooltip(crate::ui::kit::tooltip::tooltip(
                t("Create or join a server").into_owned(),
            ))
            .on_click(move |_, window, cx| {
                crate::ui::modals::add_server(window, cx, &st);
            })
            .child(icon("plus", 26., tok::icon_neutral())),
    );
    let st = state.clone();
    let discover = matches!(s.route, Route::Discover);
    let end = hrow()
        .flex_none()
        .gap(px(4.))
        .px(px(8.))
        .child(
            div()
                .id("tall-arrange")
                .size(px(36.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|d| d.bg(tok::nav_hover()))
                .tooltip(crate::ui::kit::tooltip::tooltip(
                    t("Arrange Zrzur").into_owned(),
                ))
                .on_click(|_, _, cx| super::arrange::start(cx))
                .child(icon("squares-four", 22., tok::fg_muted())),
        )
        .child(
            div()
                .id("tall-discover")
                .size(px(36.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|d| d.bg(tok::nav_hover()))
                .tooltip(crate::ui::kit::tooltip::tooltip(
                    t("Find new servers to join").into_owned(),
                ))
                .on_click(move |_, _, cx| st.update(cx, |s, cx| s.navigate(Route::Discover, cx)))
                .child(icon(
                    "compass",
                    22.,
                    if discover {
                        tok::fg_primary()
                    } else {
                        tok::fg_muted()
                    },
                )),
        );
    hrow()
        .flex_none()
        .h(px(70.))
        .w_full()
        .pb(px(6.))
        .child(row)
        .child(end)
        .into_any_element()
}

// ---------------------------------------------------------------- the tower

/// The chips row's own scrolling: the wheel scrolls it sideways (a
/// mouse has no sideways wheel), and it drags like a strip
fn sideways(
    row: gpui::Stateful<gpui::Div>,
    handle: gpui::ScrollHandle,
) -> gpui::Stateful<gpui::Div> {
    let (wheel, down, drag) = (handle.clone(), handle.clone(), handle);
    row.on_scroll_wheel(move |ev, window, cx| {
        let d = ev.delta.pixel_delta(px(40.));
        if d.y.abs() <= d.x.abs() {
            return;
        }
        let max = wheel.max_offset().x;
        let mut o = wheel.offset();
        // in Arabic the row starts on the right: down still goes on
        let step = if crate::ui::is_rtl() { -d.y } else { d.y };
        o.x = (o.x + step).clamp(-max, px(0.));
        wheel.set_offset(o);
        cx.stop_propagation();
        window.refresh();
    })
    .on_mouse_down(MouseButton::Left, move |ev, _, _| {
        DRAG.with(|d| {
            d.set(Some((
                f32::from(ev.position.x),
                f32::from(down.offset().x),
                false,
            )))
        });
    })
    .on_mouse_move(move |ev, window, _| {
        let Some((x0, o0, moved)) = DRAG.with(Cell::get) else {
            return;
        };
        if !ev.dragging() {
            DRAG.with(|d| d.set(None));
            return;
        }
        let dx = f32::from(ev.position.x) - x0;
        if !moved && dx.abs() < 6. {
            return;
        }
        let max = f32::from(drag.max_offset().x);
        let mut o = drag.offset();
        o.x = px((o0 + dx).clamp(-max, 0.));
        drag.set_offset(o);
        DRAG.with(|d| d.set(Some((x0, o0, true))));
        window.refresh();
    })
}

/// A chip was dragged, not clicked
fn dragged() -> bool {
    DRAG.with(|d| d.take()).is_some_and(|(_, _, moved)| moved)
}

/// One chip: the channel list's own row (`menu_button`: the same shape,
/// font, hover and selected look, the accent bar on the open one), on one
/// line, with the mention count.
fn chip(
    id: SharedString,
    glyph: AnyElement,
    name: String,
    open: bool,
    unread: bool,
    mentions: usize,
    in_call: bool,
) -> gpui::Stateful<gpui::Div> {
    use crate::ui::sidebar::Attention;
    let attention = if open {
        Attention::Selected
    } else if unread || in_call {
        Attention::Active
    } else {
        Attention::Normal
    };
    crate::ui::sidebar::menu_button(
        id,
        attention,
        div()
            .when(in_call, |d| d.text_color(tok::presence_online()))
            .child(glyph),
        true,
    )
    .mx_0()
    .whitespace_nowrap()
    .child(
        div()
            .flex_none()
            .child(crate::ui::dir_text::auto_one(&name)),
    )
    .when(mentions > 0, |d| {
        d.child(crate::ui::kit::badge::count_pill(
            if mentions > 99 {
                "99+".into()
            } else {
                mentions.to_string()
            },
            tok::mention_badge(),
            18.,
            5.,
            10.5,
        ))
    })
    .when(unread && mentions == 0 && !open, |d| {
        d.child(
            div()
                .flex_none()
                .size(px(6.))
                .rounded_full()
                .bg(tok::fg_primary()),
        )
    })
}

/// The tower's chips: the open server's channels (the conversations off a
/// server), the list button on the start side.
pub fn chips(state: &Entity<AppState>, line_under: bool, cx: &App) -> AnyElement {
    let s = state.read(cx);
    let here = s.current_channel();
    let list_open = LIST.with(|l| l.borrow().is_some());
    let in_call = crate::voice::current_channel(cx);
    let mut row = hrow()
        .id("tall-chips")
        .flex_1()
        .min_w_0()
        .gap(px(4.))
        .overflow_x_scroll();
    let mut open_at = None;
    let mut n = 0usize;
    match s.current_server().map(str::to_owned) {
        Some(server) => {
            for id in crate::ui::sidebar::visible_channels(s, &server) {
                let Some(v0::Channel::TextChannel { name, .. }) = s.store.channels.get(&id) else {
                    continue;
                };
                let voice = crate::ui::voice_channel::is_voice(s, &id);
                let glyph = crate::ui::channel_glyph::channel_glyph(s, &id);
                let open = here.as_deref() == Some(id.as_str());
                if open {
                    open_at = Some(n);
                }
                n += 1;
                let (st, sv, ch) = (state.clone(), server.clone(), id.clone());
                let calling = in_call.as_deref() == Some(id.as_str());
                row = row.child(
                    chip(
                        SharedString::from(format!("tall-chip:{id}")),
                        icon(glyph, 18., tok::fg_muted()).into_any_element(),
                        name.clone(),
                        open,
                        s.store.is_unread(&id),
                        s.store.mention_count(&id),
                        calling,
                    )
                    .on_click(move |_, _, cx| {
                        if dragged() {
                            return;
                        }
                        st.update(cx, |s, cx| {
                            s.navigate(
                                Route::Channel {
                                    server: sv.clone(),
                                    channel: ch.clone(),
                                },
                                cx,
                            )
                        });
                        // a voice room joins as in the channel list
                        if voice
                            && crate::voice::current_channel(cx).as_deref() != Some(ch.as_str())
                        {
                            crate::voice::join(&st, &ch, cx);
                        }
                    }),
                );
            }
        }
        None => {
            for c in s.store.conversations().into_iter().take(16) {
                let id = channel_id(c).to_owned();
                let label = crate::ui::tabs::label(s, &format!("/channel/{id}"), false);
                let name = label.name;
                // whose conversation it is: two of one name are told apart
                let glyph = match c {
                    v0::Channel::DirectMessage { .. } => crate::ui::avatar::avatar(
                        label.image.flatten(),
                        20.,
                        &crate::ui::colors(cx),
                        None,
                    ),
                    v0::Channel::Group { .. } => {
                        crate::ui::avatar::chat_picture(s, &id, label.image.flatten(), &name, 20.)
                    }
                    _ => icon("note-pencil", 18., tok::fg_muted()).into_any_element(),
                };
                let open = here.as_deref() == Some(id.as_str());
                if open {
                    open_at = Some(n);
                }
                n += 1;
                let st = state.clone();
                let ch = id.clone();
                row = row.child(
                    chip(
                        SharedString::from(format!("tall-chip:{id}")),
                        glyph,
                        name,
                        open,
                        s.store.is_unread(&id),
                        s.store.mention_count(&id),
                        false,
                    )
                    .on_click(move |_, _, cx| {
                        if !dragged() {
                            st.update(cx, |s, cx| s.navigate(Route::Conversation(ch.clone()), cx));
                        }
                    }),
                );
            }
        }
    }
    // the open channel's chip comes into sight when the channel changes
    let handle = CHIPS.with(|h| h.clone());
    let changed = CHIPS_AT.with(|c| {
        let changed = *c.borrow() != here;
        *c.borrow_mut() = here.clone();
        changed
    });
    if changed && let Some(i) = open_at {
        handle.scroll_to_item(i);
    }
    let row = sideways(row.track_scroll(&handle), handle);
    hrow()
        .flex_none()
        .w_full()
        .gap(px(6.))
        .px(px(8.))
        .py(px(6.))
        .when(line_under, |d| d.border_b_1())
        .border_color(tok::border_subtle())
        .child(
            crate::ui::sidebar::menu_button(
                "tall-list-button",
                if list_open {
                    crate::ui::sidebar::Attention::Selected
                } else {
                    crate::ui::sidebar::Attention::Normal
                },
                icon("list", 20., tok::fg_secondary()),
                true,
            )
            .mx_0()
            .tooltip(crate::ui::kit::tooltip::tooltip(
                t("Servers and channels").into_owned(),
            ))
            .on_click(|_, _, cx| toggle_list(cx)),
        )
        .child(row)
        .into_any_element()
}

/// The ☰ button, and the header's sidebar button while tall: the server
/// list and the channel list over the page, in and out
pub fn toggle_list(cx: &mut App) {
    LIST.with(|l| {
        let mut l = l.borrow_mut();
        *l = if l.is_some() {
            None
        } else {
            Some(String::new())
        };
    });
    cx.refresh_windows();
}

/// Escape: the lists over the page close first (true when they were open)
pub fn close_list(cx: &mut App) -> bool {
    let was = LIST.with(|l| l.borrow_mut().take()).is_some();
    if was {
        cx.refresh_windows();
    }
    was
}

/// The server list and the channel list over the page while the ☰ button
/// is on; picking a channel closes them.
fn list_over(state: &Entity<AppState>, cx: &mut App) -> Option<AnyElement> {
    let key = route_key(state.read(cx));
    let open = LIST.with(|l| {
        let mut l = l.borrow_mut();
        match l.as_deref() {
            // just opened: remember the page it opened on
            Some("") => *l = Some(key.clone()),
            Some(k) if k != key => *l = None,
            _ => {}
        }
        l.is_some()
    });
    if !open {
        return None;
    }
    let server = state.read(cx).current_server().map(str::to_owned);
    let rtl = crate::ui::is_rtl();
    // the servers only when the strip does not show them already
    let rail = crate::ui::settings::screen_layout::get().strip == "off";
    Some(
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("tall-list-scrim")
                    .absolute()
                    .inset_0()
                    .bg(gpui::black().opacity(0.35))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        LIST.with(|l| l.borrow_mut().take());
                        cx.refresh_windows();
                    }),
            )
            .child(
                crate::ui::kit::hrow()
                    .id("tall-list")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .when(!rtl, |d| d.left_0().border_r_1())
                    .when(rtl, |d| d.right_0().border_l_1())
                    .w(px(290. + if rail { crate::theme::sizes::RAIL } else { 0. }))
                    .items_start()
                    .rounded(px(10.))
                    .overflow_hidden()
                    .bg(tok::bg_frame())
                    .border_color(tok::border_subtle())
                    .occlude()
                    .when(rail, |d| {
                        d.child(
                            div()
                                .h_full()
                                .flex()
                                .child(crate::ui::rail::render(state, cx)),
                        )
                    })
                    .child(
                        div()
                            .h_full()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .bg(tok::bg_sidebar())
                            .child(crate::ui::sidebar::channel_list(
                                state,
                                server.as_deref(),
                                cx,
                            )),
                    ),
            )
            .into_any_element(),
    )
}

/// The chat tower: chips over the page, the whole channel list over the
/// page while its button is on (it closes when a channel is picked).
pub fn body(state: &Entity<AppState>, page: AnyElement, cx: &mut App) -> AnyElement {
    v_flex()
        .size_full()
        .min_w_0()
        .overflow_hidden()
        .rounded(px(10.))
        .border_1()
        .border_color(tok::border_subtle())
        .bg(tok::bg_sidebar())
        .relative()
        .child(chips(state, true, cx))
        .child(div().relative().flex_1().min_h_0().flex().child(page))
        // (fixS) the page's square backgrounds stay inside the rounding
        .child(super::round_corners(10., 1.))
        .into_any_element()
}

fn channel_id(c: &v0::Channel) -> &str {
    match c {
        v0::Channel::SavedMessages { id, .. }
        | v0::Channel::DirectMessage { id, .. }
        | v0::Channel::Group { id, .. }
        | v0::Channel::TextChannel { id, .. } => id,
    }
}
