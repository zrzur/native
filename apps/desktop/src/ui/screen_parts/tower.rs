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
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Window, div, img, prelude::FluentBuilder, px,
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

/// The tall frame: the server strip, `body`, the account card.
pub fn frame(state: &Entity<AppState>, body: AnyElement, window: &mut Window, cx: &mut App) -> AnyElement {
    let note = note(state, window, cx);
    v_flex()
        .id("tall-frame")
        .size_full()
        .min_w_0()
        .bg(tok::bg_frame())
        .child(strip(state, cx))
        .child(div().relative().flex_1().min_h_0().flex().px(px(8.)).child(body).children(note))
        .child(div().flex_none().p(px(8.)).child(crate::ui::dock::render(state, cx)))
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
                    .child(div().size(px(8.)).rounded_full().bg(crate::ui::colors(cx).live))
                    .child(t("Tall layout on: this screen is tall").into_owned())
                    .child(link("tall-note-wide", t("Use wide").into_owned()).on_click(|_, _, cx| {
                        NOTE_AT.with(|n| n.set(None));
                        super::toggle(cx);
                    }))
                    .child(link("tall-note-settings", t("Settings").into_owned()).on_click(move |_, _, cx| {
                        NOTE_AT.with(|n| n.set(None));
                        st.update(cx, |s, cx| s.open_settings(crate::state::SettingsTarget::User("screen-layout".into()), cx));
                    })),
            )
            .into_any_element(),
    )
}

/// A bar under a picture of the strip: long under the open server, a dot
/// under one with news (the rail's state bar, turned on its side).
fn under(selected: bool, unread: bool) -> AnyElement {
    let w = if selected { 20. } else if unread { 6. } else { 0. };
    div()
        .absolute()
        .bottom(px(-9.))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(div().w(px(w)).h(px(4.)).rounded(px(2.)).bg(if selected { tok::fg_primary() } else { tok::fg_secondary() }))
        .into_any_element()
}

/// The server rail as one strip across the top: Home, the conversations
/// with news, the servers in the person's order, then Discover.
fn strip(state: &Entity<AppState>, cx: &App) -> AnyElement {
    let s = state.read(cx);
    let rtl = crate::ui::is_rtl();
    let current = s.current_server().map(str::to_owned);
    let home_selected = current.is_none() && !matches!(s.route, Route::Discover);
    let mut row = hrow().id("tall-strip").flex_1().min_w_0().h_full().items_center().gap(px(10.)).px(px(12.)).overflow_x_scroll();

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
                    .bg(if home_selected { tok::bg_raised() } else { tok::bg_sidebar() })
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(img("frame/mark-white.svg").size(px(40.)).object_fit(gpui::ObjectFit::Contain))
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
    for channel in s.store.conversations().into_iter().filter(|c| s.store.is_unread(channel_id(c))).take(6) {
        let id = channel_id(channel).to_owned();
        let (name, url, person) = match channel {
            v0::Channel::DirectMessage { .. } => {
                let partner = s.store.dm_partner(channel);
                (
                    partner.map(|u| crate::ui::people::name_in(&s.store, &u.id, None)).unwrap_or_default(),
                    partner.and_then(|u| crate::ui::avatar::user_avatar(s, &u.id, None)),
                    true,
                )
            }
            v0::Channel::Group { name, icon, .. } => (name.clone(), icon.as_ref().and_then(|f| crate::ui::avatar::file_url(s, f)), false),
            _ => continue,
        };
        let mentions = s.store.mention_count(&id);
        let st = state.clone();
        let pic = if person { crate::ui::frame::round_icon(url, &name, 48.) } else { crate::ui::frame::server_icon(url, &name, 48.) };
        row = row.child(
            div()
                .id(SharedString::from(format!("tall-dm:{id}")))
                .relative()
                .flex_none()
                .cursor_pointer()
                .tooltip(crate::ui::kit::tooltip::tooltip(name.clone()))
                .on_click({
                    let id = id.clone();
                    move |_, _, cx| st.update(cx, |s, cx| s.navigate(Route::Conversation(id.clone()), cx))
                })
                .child(crate::ui::rail::with_badge(pic, &format!("tall-dm:{id}"), mentions, true, rtl, cx)),
        );
    }
    row = row.child(div().flex_none().w(px(1.)).h(px(28.)).bg(tok::border_strong()));
    for server in s.store.ordered_servers() {
        let id = server.id.clone();
        let selected = current.as_deref() == Some(id.as_str());
        let (unread, mentions) = s.store.server_unread(&id);
        let url = server.icon.as_ref().and_then(|f| crate::ui::avatar::file_url(s, f));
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
                .child(crate::ui::rail::with_badge(crate::ui::frame::server_icon(url, &server.name, 48.), &format!("tall:{id}"), mentions, false, rtl, cx))
                .child(under(selected, unread)),
        );
    }
    let st = state.clone();
    let discover = matches!(s.route, Route::Discover);
    let end = hrow()
        .flex_none()
        .gap(px(4.))
        .px(px(8.))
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
                .tooltip(crate::ui::kit::tooltip::tooltip(t("Find new servers to join").into_owned()))
                .on_click(move |_, _, cx| st.update(cx, |s, cx| s.navigate(Route::Discover, cx)))
                .child(icon("compass", 22., if discover { tok::fg_primary() } else { tok::fg_muted() })),
        );
    hrow().flex_none().h(px(70.)).w_full().pb(px(6.)).child(row).child(end).into_any_element()
}

// ---------------------------------------------------------------- the tower

/// One chip: the channel's glyph and name, the accent border when open,
/// brighter with news, the mention count.
fn chip(id: SharedString, glyph: &'static str, name: String, open: bool, unread: bool, mentions: usize) -> gpui::Stateful<gpui::Div> {
    hrow()
        .id(id)
        .flex_none()
        .h(px(30.))
        .gap(px(6.))
        .px(px(12.))
        .rounded_full()
        .border_1()
        .border_color(if open { tok::accent() } else { gpui::transparent_black() })
        .bg(tok::bg_raised())
        .cursor_pointer()
        .text_size(px(13.5))
        .whitespace_nowrap()
        .text_color(if open || unread { tok::fg_primary() } else { tok::fg_muted() })
        .when(unread && !open, |d| d.font_weight(FontWeight::SEMIBOLD))
        .hover(|d| d.text_color(tok::fg_primary()).bg(tok::nav_hover()))
        .child(icon(glyph, 15., if open || unread { tok::fg_secondary() } else { tok::fg_muted() }))
        .child(name)
        .when(unread && mentions == 0 && !open, |d| d.child(div().size(px(6.)).rounded_full().bg(tok::fg_primary())))
        .when(mentions > 0, |d| {
            d.child(crate::ui::kit::badge::count_pill(if mentions > 99 { "99+".into() } else { mentions.to_string() }, tok::mention_badge(), 18., 5., 10.5))
        })
}

/// The tower's chips: the open server's channels (the conversations off a
/// server), the list button on the start side.
fn chips(state: &Entity<AppState>, cx: &App) -> AnyElement {
    let s = state.read(cx);
    let here = s.current_channel();
    let list_open = LIST.with(|l| l.borrow().is_some());
    let key = route_key(s);
    let mut row = hrow().id("tall-chips").flex_1().min_w_0().gap(px(8.)).overflow_x_scroll();
    let mut open_at = None;
    let mut n = 0usize;
    match s.current_server().map(str::to_owned) {
        Some(server) => {
            for id in crate::ui::sidebar::visible_channels(s, &server) {
                let Some(v0::Channel::TextChannel { name, .. }) = s.store.channels.get(&id) else { continue };
                let glyph = if crate::ui::voice_channel::is_voice(s, &id) { "speaker-high" } else { "hash" };
                let open = here.as_deref() == Some(id.as_str());
                if open {
                    open_at = Some(n);
                }
                n += 1;
                let (st, sv, ch) = (state.clone(), server.clone(), id.clone());
                row = row.child(
                    chip(SharedString::from(format!("tall-chip:{id}")), glyph, name.clone(), open, s.store.is_unread(&id), s.store.mention_count(&id))
                        .on_click(move |_, _, cx| st.update(cx, |s, cx| s.navigate(Route::Channel { server: sv.clone(), channel: ch.clone() }, cx))),
                );
            }
        }
        None => {
            for c in s.store.conversations().into_iter().take(12) {
                let id = channel_id(c).to_owned();
                let name = crate::ui::tabs::label(s, &format!("/channel/{id}"), false).name;
                let glyph = if matches!(c, v0::Channel::SavedMessages { .. }) { "note-pencil" } else { "chat-circle" };
                let open = here.as_deref() == Some(id.as_str());
                if open {
                    open_at = Some(n);
                }
                n += 1;
                let st = state.clone();
                let ch = id.clone();
                row = row.child(
                    chip(SharedString::from(format!("tall-chip:{id}")), glyph, name, open, s.store.is_unread(&id), s.store.mention_count(&id))
                        .on_click(move |_, _, cx| st.update(cx, |s, cx| s.navigate(Route::Conversation(ch.clone()), cx))),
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
    let row = row.track_scroll(&handle);
    hrow()
        .flex_none()
        .w_full()
        .gap(px(8.))
        .px(px(10.))
        .py(px(8.))
        .border_b_1()
        .border_color(tok::border_subtle())
        .child(
            div()
                .id("tall-list-button")
                .flex_none()
                .size(px(30.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .cursor_pointer()
                .when(list_open, |d| d.bg(tok::nav_selected()))
                .hover(|d| d.bg(tok::nav_hover()))
                .tooltip(crate::ui::kit::tooltip::tooltip(t("Channel list").into_owned()))
                .on_click(move |_, _, cx| {
                    LIST.with(|l| {
                        let mut l = l.borrow_mut();
                        *l = if l.is_some() { None } else { Some(key.clone()) };
                    });
                    cx.refresh_windows();
                })
                .child(icon("list", 20., tok::fg_secondary())),
        )
        .child(row)
        .into_any_element()
}

/// The chat tower: chips over the page, the whole channel list over the
/// page while its button is on (it closes when a channel is picked).
pub fn body(state: &Entity<AppState>, page: AnyElement, cx: &mut App) -> AnyElement {
    let key = route_key(state.read(cx));
    // a page picked in the list closes it
    let open = LIST.with(|l| {
        let mut l = l.borrow_mut();
        if l.as_deref().is_some_and(|k| k != key) {
            *l = None;
        }
        l.is_some()
    });
    let server = state.read(cx).current_server().map(str::to_owned);
    let rtl = crate::ui::is_rtl();
    let list = open.then(|| {
        div()
            .absolute()
            .inset_0()
            .child(
                div().id("tall-list-scrim").absolute().inset_0().on_mouse_down(MouseButton::Left, |_, _, cx| {
                    LIST.with(|l| l.borrow_mut().take());
                    cx.refresh_windows();
                }),
            )
            .child(
                div()
                    .id("tall-list")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .when(!rtl, |d| d.left_0().border_r_1())
                    .when(rtl, |d| d.right_0().border_l_1())
                    .w(px(300.))
                    .flex()
                    .flex_col()
                    .bg(tok::bg_sidebar())
                    .border_color(tok::border_subtle())
                    .occlude()
                    .child(crate::ui::sidebar::channel_list(state, server.as_deref(), cx)),
            )
    });
    v_flex()
        .size_full()
        .min_w_0()
        .overflow_hidden()
        .rounded(px(10.))
        .border_1()
        .border_color(tok::border_subtle())
        .bg(tok::bg_sidebar())
        .child(chips(state, cx))
        .child(div().relative().flex_1().min_h_0().flex().child(page).children(list))
        .into_any_element()
}

fn channel_id(c: &v0::Channel) -> &str {
    match c {
        v0::Channel::SavedMessages { id, .. } | v0::Channel::DirectMessage { id, .. } | v0::Channel::Group { id, .. } | v0::Channel::TextChannel { id, .. } => id,
    }
}
