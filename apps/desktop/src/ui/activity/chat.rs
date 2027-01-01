//! Activities in text channels, private chats and groups (proposal 0072, C).
//! The same state, start card and stage as in a voice room; what is
//! different is here:
//!
//! - there is no call below it, so the app says every 25 s that the person is
//!   still in it ([`stay`]), and asks again after a new connection ([`back`]);
//! - its place is above the chat, where a private call stands too
//!   ([`above`]); while the person looks at something else the page goes on in
//!   a small card ([`card`]);
//! - what runs in the chats is asked for once per connection ([`connected`]).
//!
//! Nothing is written into a chat because somebody plays or starts: who plays
//! is seen in these places alone. The page never gets anything of the chat.

use std::cell::{Cell, RefCell};

use gpui::{
    AnyElement, EntityId, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px,
};
use gpui_component::v_flex;
use zrzur_core::models::Channel;
use zrzur_core::permissions::{Permission, can};
use zrzur_core::room_app::{DataStartRoomApp, RoomAppPlace, RoomAppPlatform, RoomAppStarted};

use super::*;
use crate::state::{Connection, Route};
use crate::theme::Palette;
use crate::ui::frame::tok;
use crate::ui::kit::hrow;
use crate::ui::voice::{dm_call, float};

/// A sign of life so often; the server waits for 75 s
const SIGN: Duration = Duration::from_secs(25);

/// It runs in a chat, not in a voice room
pub fn is_chat(a: &RoomActivity) -> bool {
    matches!(a.place, Some(RoomAppPlace::Chat | RoomAppPlace::Private))
}

/// A text channel, a private chat or a group in which one may run: the host
/// and the server have it. What may be started is the server's answer
/// ([`may_start`]).
pub fn may_be_here(s: &AppState, channel: &str) -> bool {
    let on = |name: &str| s.config.as_ref().is_some_and(|c| c.feature(name));
    let (apps, own) = (on("room_apps"), on("room_activities"));
    if !supported() || !on("room_activity_chats") || !(apps || own) {
        return false;
    }
    match s.store.channels.get(channel) {
        // a forum is none, its posts are
        Some(Channel::TextChannel {
            server,
            voice: None,
            forum: None,
            ..
        }) => server_has(server, apps, own),
        Some(c @ Channel::DirectMessage { .. }) => {
            s.store.dm_partner(c).is_some_and(|u| u.bot.is_none())
                && !crate::ui::requests::is_pending_request(s, c)
        }
        Some(Channel::Group { .. }) => true,
        _ => false,
    }
}

fn server_has(server: &str, apps: bool, own: bool) -> bool {
    (apps && zrzur_core::room_app::of_server(server).enabled)
        || (own && zrzur_core::room_activity::enabled_in(server))
}

/// Something may be opened there; before the server said so it is assumed
pub fn may_start(s: &AppState, channel: &str) -> bool {
    may_be_here(s, channel) && ui(|u| u.available.get(channel).is_none_or(|a| !a.is_empty()))
}

/// "Join" is shown: the person may write there, as far as this app knows
pub(super) fn may_join(s: &AppState, channel: &str) -> bool {
    !matches!(
        s.store.channels.get(channel),
        Some(Channel::TextChannel { .. })
    ) || can(&s.store, channel, Permission::SendMessage)
}

/// The place of an activity in the app
pub fn route_of(s: &AppState, room: &str) -> Route {
    match view::server_of(s, room) {
        Some(server) => Route::Channel {
            server,
            channel: room.to_owned(),
        },
        None => Route::Conversation(room.to_owned()),
    }
}

// ------------------------------------------------- what runs in the chats

/// A new connection: what runs is asked for once, afterwards the events say
/// it. And if the person was in one, whether they still are.
pub(super) fn connected(state: &Entity<AppState>, cx: &mut App) {
    if !supported() {
        return;
    }
    back(state, cx);
    let s = state.read(cx);
    let on = |name: &str| s.config.as_ref().is_some_and(|c| c.feature(name));
    let (apps, own) = (on("room_apps"), on("room_activities"));
    let Some(api) = s.api.clone().filter(|_| apps || own) else {
        return;
    };
    let private = on("room_activity_chats");
    let servers: Vec<String> = s
        .store
        .servers
        .keys()
        .filter(|id| server_has(id, apps, own))
        .cloned()
        .collect();
    let (state, me) = (state.clone(), s.store.me.clone());
    cx.spawn(async move |cx| {
        // one after the other: there is no hurry
        for server in private
            .then_some(None)
            .into_iter()
            .chain(servers.into_iter().map(Some))
        {
            let api = api.clone();
            let r = crate::runtime::run(async move {
                match server {
                    Some(id) => api.server_activities(&id).await,
                    None => api.private_activities().await,
                }
            })
            .await;
            // an older server does not know the question
            let Ok(Ok(all)) = r else { continue };
            let mut same = false;
            let _ = cx.update(|cx| {
                same = state.read(cx).store.me == me;
                if same {
                    learn(all.activities, cx);
                }
            });
            if !same {
                return;
            }
        }
    })
    .detach();
}

/// Takes from a list what no event has told since
fn learn(all: impl IntoIterator<Item = (String, RoomActivity)>, cx: &mut App) {
    let mut new = false;
    for (channel, a) in all {
        if ui(|u| takes(u, &channel, &a)) {
            invite::heard(&channel, Some(&a));
            ui(|u| u.rooms.insert(channel, a));
            new = true;
        }
    }
    if new {
        cx.refresh_windows();
    }
}

fn takes(u: &Ui, channel: &str, a: &RoomActivity) -> bool {
    !u.since.contains(channel) && !trial::sits(u, channel, None) && newer(u.rooms.get(channel), a)
}

// ----------------------------------------------------------- staying in it

/// Says that the person is still in it: at once, then every 25 s, and at once
/// when the connection is back. Ends when the chat is gone, or another
/// account is open.
pub(super) fn stay(state: &Entity<AppState>, cx: &mut App) {
    let (turn, state, me) = (
        ui(|u| u.turn),
        state.clone(),
        state.read(cx).store.me.clone(),
    );
    cx.spawn(async move |cx| {
        let mut said: Option<Instant> = None;
        loop {
            let mut on = false;
            let _ = cx.update(|cx| {
                let Some((channel, session)) = ui(|u| {
                    u.session
                        .as_ref()
                        .filter(|_| u.turn == turn)
                        .map(|s| (s.channel.clone(), s.id.clone()))
                }) else {
                    return;
                };
                let s = state.read(cx);
                if s.store.me != me || !s.store.channels.contains_key(&channel) {
                    return end(None, cx);
                }
                on = true;
                let online = matches!(s.connection, Connection::Online);
                if due(&mut said, online, Instant::now()) {
                    s.core.activity_here(&channel, &session);
                }
            });
            if !on {
                return;
            }
            cx.background_executor().timer(Duration::from_secs(1)).await;
        }
    })
    .detach();
}

/// Whether to say it now; without a connection it is said as soon as there is
/// one again
fn due(said: &mut Option<Instant>, online: bool, now: Instant) -> bool {
    if !online {
        *said = None;
        return false;
    }
    let due = said.is_none_or(|at| now.saturating_duration_since(at) >= SIGN);
    if due {
        *said = Some(now);
    }
    due
}

/// After a new connection
#[derive(Debug, PartialEq, Eq)]
enum Seat {
    /// still in it
    Kept,
    /// it runs, the seat ran out: in again
    Lost,
    /// over, or another one
    Gone,
}

fn seat(now: Option<&RoomActivity>, session: &str, me: &str) -> Seat {
    match now {
        Some(a) if a.id != session => Seat::Gone,
        Some(a) if a.people.iter().any(|p| p == me) => Seat::Kept,
        Some(_) => Seat::Lost,
        None => Seat::Gone,
    }
}

/// The connection was away: the page goes on if the seat is still there or
/// can be had again, else it closes. Never opens a new one.
fn back(state: &Entity<AppState>, cx: &mut App) {
    let here = ui(|u| {
        let turn = u.turn;
        let app = mine(u)
            .and_then(|a| a.app.as_ref())
            .map(|a| a.app_id.clone());
        let s = u.session.as_mut().filter(|s| s.chat)?;
        s.back = true;
        Some((
            turn,
            s.channel.clone(),
            s.id.clone(),
            s.kind,
            app,
            s.test.is_some(),
        ))
    });
    let (Some((turn, channel, session, kind, app, test)), Some(api)) =
        (here, state.read(cx).api.clone())
    else {
        return;
    };
    let (state, me) = (
        state.clone(),
        state.read(cx).store.me.clone().unwrap_or_default(),
    );
    cx.spawn(async move |cx| {
        let room = channel.clone();
        let since = Instant::now();
        let again = crate::runtime::run(async move {
            let info = api.room_activity(&room).await?;
            let now = if test {
                info.tests.iter().find(|a| a.id == session)
            } else {
                info.activity.as_ref()
            };
            Ok::<_, zrzur_core::ApiError>(match (seat(now, &session, &me), kind) {
                (Seat::Kept, _) => Some(info),
                (Seat::Gone, _) => None,
                (Seat::Lost, Kind::App) => {
                    let Some(app) = app else { return Ok(None) };
                    let data = DataStartRoomApp {
                        join: Some(session),
                        platform: Some(RoomAppPlatform::Desktop),
                        lang: Some(zrzur_i18n::locale().code().to_owned()),
                        test,
                        ..Default::default()
                    };
                    match api.start_room_app(&room, &app, &data).await? {
                        RoomAppStarted::Opened(o) => {
                            let (mut info, seat) =
                                (info, serde_json::from_value::<RoomActivity>(o.session).ok());
                            if test {
                                info.tests
                                    .retain(|a| seat.as_ref().is_none_or(|s| s.id != a.id));
                                info.tests.extend(seat);
                            } else {
                                info.activity = seat;
                            }
                            Some(info)
                        }
                        // something new to ask: by the start card, not from here
                        RoomAppStarted::ConsentNeeded { .. } => None,
                    }
                }
                (Seat::Lost, _) => {
                    let info = api.join_room_activity(&room, kind).await?;
                    if info.activity.as_ref().is_some_and(|a| a.id == session) {
                        Some(info)
                    } else {
                        // it ended just now, and this began another one
                        api.leave_room_activity(&room).await?;
                        None
                    }
                }
            })
        })
        .await;
        let took = since.elapsed().as_millis() as u64;
        let _ = cx.update(|cx| {
            let same = ui(|u| {
                u.turn == turn
                    && u.session
                        .as_mut()
                        .is_some_and(|s| std::mem::replace(&mut s.back, false))
            });
            if !same {
                return;
            }
            match again {
                Ok(Ok(Some(mut info))) => {
                    let tests = std::mem::take(&mut info.tests);
                    super::take(&state, &channel, info, took, cx);
                    trial::take(&state, &channel, tests, cx);
                }
                // away again, or a fault: the next connection asks once more,
                // and an event says when it is over
                Ok(Err(e)) if e.status().is_none_or(|s| s >= 500 || s == 429) => {}
                Err(_) => {}
                _ => end(
                    Some(t("This activity is not open any more.").into_owned()),
                    cx,
                ),
            }
        });
    })
    .detach();
}

// --------------------------------------------------------- above the chat

thread_local! {
    /// The view that shows the page, and when it was drawn last: with the same
    /// chat twice in the window (split view) only one can
    static HOLDS: Cell<Option<(EntityId, Instant)>> = const { Cell::new(None) };
}

fn holds(view: EntityId, now: Instant) -> bool {
    let free = HOLDS.get().is_none_or(|(v, at)| {
        v == view || now.saturating_duration_since(at) > Duration::from_millis(150)
    });
    if free {
        HOLDS.set(Some((view, now)));
    }
    free
}

/// What stands above the messages of this chat: the activity the person is in
/// (`true`), or the line that says what runs, with "Join".
pub fn above(
    state: &Entity<AppState>,
    channel: &str,
    view: EntityId,
    window: &mut Window,
    cx: &mut App,
) -> Option<(AnyElement, bool)> {
    let here = ui(|u| {
        u.session
            .as_ref()
            .is_some_and(|s| s.chat && s.channel == channel)
    });
    let shown = above_in(state, channel, here, view, window, cx);
    if shown.is_none() && !here {
        TOP.with(|t| drop(t.borrow_mut().take_if(|(chat, _)| chat == channel)));
    }
    shown
}

fn above_in(
    state: &Entity<AppState>,
    channel: &str,
    here: bool,
    view: EntityId,
    window: &mut Window,
    cx: &mut App,
) -> Option<(AnyElement, bool)> {
    if !here && !may_be_here(state.read(cx), channel) {
        return None;
    }
    fetch(state, channel, cx);
    invite::arrived(state, channel, cx);
    if here {
        // the page belongs to the main window
        let main = crate::redraw::main_handle(cx)
            .is_some_and(|m| m.window_id() == window.window_handle().window_id());
        if !main || !holds(view, Instant::now()) {
            return None;
        }
        link_field(state, window, cx);
        return stage(state, channel, window, cx).map(|s| (s, true));
    }
    let p = crate::ui::colors(cx);
    let line = view::banner_in(state, channel, None, &p, cx)?;
    Some((
        div()
            .flex_none()
            .w_full()
            .px(px(16.))
            .py(px(8.))
            .flex()
            .flex_col()
            .child(
                v_flex()
                    .relative()
                    .self_center()
                    .max_w_full()
                    .child(line)
                    .child(top_probe(channel)),
            )
            .into_any_element(),
        false,
    ))
}

/// The activity in its place, as high as the person made it
fn stage(state: &Entity<AppState>, channel: &str, window: &Window, cx: &App) -> Option<AnyElement> {
    let p = crate::ui::colors(cx);
    let tall = f32::from(window.viewport_size().height);
    let a = ui(|u| mine(u).cloned())?;
    let s = state.read(cx);
    let st = state.clone();
    let server = view::server_of(s, channel);
    let head = hrow()
        .flex_none()
        .w_full()
        .h(px(48.))
        .gap(px(8.))
        .child(shown::called(state, &a, &p, cx))
        .child(view::faces(s, &a, server.as_deref(), &p))
        .children(view::tools(state, channel, cx))
        .child(view::small(
            "activity-leave",
            "sign-out",
            t("Leave the activity").into_owned(),
            false,
            move |_, cx| leave(&st, cx),
        ));
    let mut notes: Vec<AnyElement> = view::banner_in(state, channel, None, &p, cx)
        .into_iter()
        .collect();
    let place = view::stage_in(
        state,
        channel,
        None,
        &mut notes,
        (false, false),
        &p,
        window,
        cx,
    )?;
    Some(
        v_flex()
            .relative()
            .flex_none()
            .w_full()
            .child(top_probe(channel))
            .child(
                v_flex()
                    .w_full()
                    .h(px(dm_call::activity_height(tall)))
                    .px(px(16.))
                    .pb(px(12.))
                    .bg(crate::ui::voice::tok::call_bg())
                    .text_color(tok::fg_primary())
                    .child(head)
                    .child(place),
            )
            .child(dm_call::divider(tall, true))
            .into_any_element(),
    )
}

// ------------------------------------------------ while it is out of sight

/// The page and the row under it
const CARD: (f32, f32) = (320., 232.);

#[derive(Clone, Copy)]
struct Drag {
    press: (f32, f32),
    off: (f32, f32),
    moved: bool,
}

thread_local! {
    static PLACE: RefCell<Option<float::Place>> = const { RefCell::new(None) };
    static DRAG: Cell<Option<Drag>> = const { Cell::new(None) };
    static DRAGGED: Cell<bool> = const { Cell::new(false) };
    /// What stands above the messages of which chat, in the window: the
    /// activity, or the line with "Join"
    static TOP: RefCell<Option<(String, ((f32, f32), (f32, f32)))>> = const { RefCell::new(None) };
}

/// Notes where it stands. Split view's side has no call's card over it.
fn top_probe(chat: &str) -> impl gpui::IntoElement + use<> {
    let chat = chat.to_owned();
    gpui::canvas(
        move |b, window, cx| {
            // the card is in the main window
            if crate::redraw::main_handle(cx)
                .is_none_or(|m| m.window_id() != window.window_handle().window_id())
            {
                return;
            }
            let at = (
                (f32::from(b.origin.x), f32::from(b.origin.y)),
                (f32::from(b.size.width), f32::from(b.size.height)),
            );
            let (origin, view) = float::area(window);
            let middle = at.0.0 + at.1.0 / 2. - origin.0;
            let now = Some((chat, at));
            if (0. ..view.0).contains(&middle) && TOP.with(|t| *t.borrow() != now) {
                TOP.with(|t| *t.borrow_mut() = now);
                window.refresh();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// Beside the call's card, not over it: under it, else above it
fn clear_of(
    at: (f32, f32),
    size: (f32, f32),
    other: Option<((f32, f32), (f32, f32))>,
    view: (f32, f32),
) -> (f32, f32) {
    const GAP: f32 = 8.;
    let Some((o, os)) = other else { return at };
    let over = at.0 < o.0 + os.0 && o.0 < at.0 + size.0 && at.1 < o.1 + os.1 && o.1 < at.1 + size.1;
    if !over {
        return at;
    }
    let under = o.1 + os.1 + GAP;
    (
        at.0,
        if under + size.1 + GAP <= view.1 {
            under
        } else {
            (o.1 - size.1 - GAP).max(0.)
        },
    )
}

/// The call's card lies below an activity that is open above the messages, or
/// the line with "Join", not over their buttons. On a low window the message box stays free instead.
fn below(
    at: (f32, f32),
    size: (f32, f32),
    stage: ((f32, f32), (f32, f32)),
    view: (f32, f32),
) -> (f32, f32) {
    const WRITE: f32 = 72.;
    let (o, os) = stage;
    let over = at.0 < o.0 + os.0 && o.0 < at.0 + size.0 && at.1 < o.1 + os.1 && o.1 < at.1 + size.1;
    if over {
        (at.0, (o.1 + os.1 + 8.).min(view.1 - WRITE - size.1).max(0.))
    } else {
        at
    }
}

pub fn off_the_activity(
    route: &Route,
    at: (f32, f32),
    size: (f32, f32),
    window: &Window,
) -> (f32, f32) {
    let Some((o, os)) = TOP.with(|t| {
        t.borrow()
            .as_ref()
            .filter(|(chat, _)| shows(route, chat))
            .map(|t| t.1)
    }) else {
        return at;
    };
    let (origin, view) = float::area(window);
    below(at, size, ((o.0 - origin.0, o.1 - origin.1), os), view)
}

/// This chat is the page that is open
fn shows(route: &Route, chat: &str) -> bool {
    matches!(route, Route::Channel { channel, .. } | Route::Conversation(channel) if channel == chat)
}

/// The activity of a chat goes on in a small card while another place is
/// open. `call`: the call's card is there too.
pub fn card(
    state: &Entity<AppState>,
    route: &Route,
    call: bool,
    window: &Window,
    cx: &App,
) -> Option<AnyElement> {
    let (room, a) = ui(|u| {
        Some((
            u.session.as_ref().filter(|s| s.chat)?.channel.clone(),
            mine(u)?.clone(),
        ))
    })?;
    if shows(route, &room) || float::shown_beside(route, &room) {
        return None;
    }
    let (origin, view) = float::area(window);
    let size = (
        CARD.0.min(view.0 - 16.).max(0.),
        CARD.1.min(view.1 - 16.).max(0.),
    );
    let place = PLACE
        .with(|p| *p.borrow())
        .unwrap_or_else(|| float::default_place(crate::ui::is_rtl()));
    let at = clear_of(
        float::position_of(place, size, view),
        size,
        call.then(|| float::rect(window)),
        view,
    );
    let s = state.read(cx);
    let (st, st2, name) = (state.clone(), state.clone(), shown::name(&a));
    let page = view::small_page_of(&room);
    let back_label = t("Return to the activity").into_owned();
    Some(
        v_flex()
            .id("activity-card")
            .occlude()
            .absolute()
            .left(px(at.0))
            .top(px(at.1))
            .w(px(size.0))
            .h(px(size.1))
            .p(px(8.))
            .gap(px(4.))
            .rounded(px(16.))
            .bg(tok::bg_raised())
            .border_1()
            .border_color(tok::border_subtle())
            .text_color(tok::fg_primary())
            .on_mouse_down(gpui::MouseButton::Left, move |ev, window, _| {
                let press = (
                    f32::from(ev.position.x) - origin.0,
                    f32::from(ev.position.y) - origin.1,
                );
                DRAGGED.set(false);
                DRAG.set(Some(Drag {
                    press,
                    off: (press.0 - at.0, press.1 - at.1),
                    moved: false,
                }));
                window.refresh();
            })
            .child(
                div()
                    .id("activity-card-open")
                    .role(gpui::Role::Button)
                    .aria_label(back_label.clone())
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .tooltip(crate::ui::kit::tooltip::tooltip(back_label))
                    .on_click(move |_, _, cx| {
                        if !DRAGGED.replace(false) {
                            shown::go_to(&st, &room, cx);
                        }
                    })
                    .child(match page {
                        Some(page) => page,
                        None => shown::face(s, &a, 48.),
                    }),
            )
            .child(
                hrow()
                    .flex_none()
                    .w_full()
                    .h(px(36.))
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(14.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(crate::ui::dir_text::name_one(name)),
                    )
                    .child(view::small(
                        "activity-card-leave",
                        "sign-out",
                        t("Leave the activity").into_owned(),
                        false,
                        move |_, cx| leave(&st2, cx),
                    )),
            )
            .child(drag(origin, size, view))
            .into_any_element(),
    )
}

/// The card follows the pointer while it is pressed
fn drag(origin: (f32, f32), size: (f32, f32), view: (f32, f32)) -> impl gpui::IntoElement {
    gpui::canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            if DRAG.get().is_none() {
                return;
            }
            window.on_mouse_event(move |ev: &gpui::MouseMoveEvent, phase, window, _| {
                let Some(mut d) = DRAG.get().filter(|_| phase.bubble()) else {
                    return;
                };
                let now = (
                    f32::from(ev.position.x) - origin.0,
                    f32::from(ev.position.y) - origin.1,
                );
                if !d.moved && !float::past_threshold(d.press, now) {
                    return;
                }
                d.moved = true;
                DRAG.set(Some(d));
                let at = float::clamp_to_view((now.0 - d.off.0, now.1 - d.off.1), size, view);
                PLACE.with(|p| *p.borrow_mut() = Some(float::place_of(at, size, view)));
                window.refresh();
            });
            window.on_mouse_event(|_: &gpui::MouseUpEvent, phase, window, _| {
                if phase.bubble()
                    && let Some(d) = DRAG.take()
                {
                    DRAGGED.set(d.moved);
                    window.refresh();
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

/// Without a call, in the card of the account: the line that stands above
/// "Voice connected" else
pub fn dock(state: &Entity<AppState>, p: &Palette, cx: &App) -> Option<AnyElement> {
    let line = shown::line(state, p, cx)?;
    Some(
        div()
            .flex_none()
            .px(px(8.))
            .py(px(8.))
            .border_b_1()
            .border_color(tok::border_subtle())
            .child(line)
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runs(id: &str, revision: u64, people: &[&str]) -> RoomActivity {
        serde_json::from_value(json!({"_id": id, "kind": "watch", "place": "private", "host": people.first().unwrap_or(&""), "people": people, "revision": revision})).unwrap()
    }

    #[test]
    fn a_sign_of_life_every_25_seconds() {
        let t0 = Instant::now();
        let at = |s| t0 + Duration::from_secs(s);
        let mut said = None;
        assert!(due(&mut said, true, at(0)), "at once");
        assert!(
            !due(&mut said, true, at(24))
                && due(&mut said, true, at(25))
                && !due(&mut said, true, at(26))
        );
        assert!(!due(&mut said, false, at(30)), "nobody hears it");
        assert!(due(&mut said, true, at(31)), "back: at once again");
    }

    #[test]
    fn after_a_new_connection() {
        assert_eq!(
            seat(Some(&runs("S", 3, &["lina", "omar"])), "S", "omar"),
            Seat::Kept
        );
        assert_eq!(
            seat(Some(&runs("S", 4, &["lina"])), "S", "omar"),
            Seat::Lost,
            "75 s were over"
        );
        assert_eq!(
            seat(Some(&runs("S", 5, &[])), "S", "omar"),
            Seat::Lost,
            "it waits for somebody"
        );
        assert_eq!(
            seat(Some(&runs("T", 1, &["lina"])), "S", "omar"),
            Seat::Gone,
            "never into another one"
        );
        assert_eq!(seat(None, "S", "omar"), Seat::Gone);
    }

    /// Start, a second person, leaving, the last one out, closed by the server
    #[test]
    fn from_the_start_to_the_end() {
        let (one, two) = (runs("S", 1, &["lina"]), runs("S", 2, &["lina", "omar"]));
        assert!(
            !is_over("S", Some(&one), "lina") && is_over("S", Some(&one), "omar"),
            "it runs, omar is not in it"
        );
        assert!(newer(Some(&one), &two) && !is_over("S", Some(&two), "omar"));
        // lina leaves: for omar it goes on
        let left = runs("S", 3, &["omar"]);
        assert!(
            newer(Some(&two), &left)
                && is_over("S", Some(&left), "lina")
                && !is_over("S", Some(&left), "omar")
        );
        assert!(!newer(Some(&left), &two), "late news brings nobody back");
        // the last one out: it waits for half a minute, then nothing is there
        let mut empty = runs("S", 4, &[]);
        empty.ends_at = Some(30_000);
        assert!(newer(Some(&left), &empty) && is_over("S", Some(&empty), "omar"));
        assert!(is_over("S", None, "omar"), "closed by the server");
        assert!(
            is_over("S", Some(&runs("T", 1, &["omar"])), "omar"),
            "another one is another page"
        );
    }

    #[test]
    fn a_call_and_a_chat_leave_each_other_alone() {
        // the chat's goes on whatever the call does
        for call in [None, Some("VOICE"), Some("DM")] {
            assert!(!ends_with_call(true, "DM", call), "{call:?}");
        }
        assert!(!ends_with_call(false, "VOICE", Some("VOICE")));
        assert!(
            ends_with_call(false, "VOICE", None) && ends_with_call(false, "VOICE", Some("OTHER"))
        );
    }

    #[test]
    fn it_goes_on_in_the_card_while_another_place_is_open() {
        let channel = |c: &str| Route::Channel {
            server: "SV".into(),
            channel: c.into(),
        };
        assert!(shows(&channel("C"), "C") && shows(&Route::Conversation("D".into()), "D"));
        assert!(
            !shows(&channel("X"), "C")
                && !shows(&Route::Conversation("X".into()), "D")
                && !shows(&Route::Friends, "D")
        );
    }

    #[test]
    fn why_it_does_not_start() {
        let other = problem(None);
        for kind in ["MissingPermission", "RateLimited", "FeatureDisabled"] {
            assert_ne!(problem(Some(kind)), other, "{kind}");
        }
    }

    #[test]
    fn a_list_never_undoes_an_event() {
        let mut u = Ui::default();
        assert!(takes(&u, "C", &runs("S", 1, &["lina"])));
        u.rooms.insert("C".into(), runs("S", 3, &["lina", "omar"]));
        assert!(!takes(&u, "C", &runs("S", 2, &["lina"])));
        // it ended while the list was on its way
        u.rooms.clear();
        u.since.insert("C".into());
        assert!(!takes(&u, "C", &runs("S", 3, &["lina"])));
        assert!(takes(&u, "D", &runs("S", 3, &["lina"])));
    }

    #[test]
    fn a_chat_is_no_voice_room() {
        let mut a = runs("S", 1, &["a"]);
        assert!(is_chat(&a));
        for (place, chat) in [
            (None, false),
            (Some(RoomAppPlace::Voice), false),
            (Some(RoomAppPlace::Chat), true),
        ] {
            a.place = place;
            assert_eq!(is_chat(&a), chat);
        }
    }

    #[test]
    fn the_two_cards_do_not_cover_each_other() {
        let (size, view) = ((320., 232.), (1200., 800.));
        assert_eq!(clear_of((860., 72.), size, None, view), (860., 72.));
        assert_eq!(
            clear_of((860., 72.), size, Some(((1000., 72.), (184., 92.))), view),
            (860., 172.),
            "under it"
        );
        assert_eq!(
            clear_of((860., 560.), size, Some(((1000., 600.), (184., 92.))), view),
            (860., 360.),
            "no room under it"
        );
        assert_eq!(
            clear_of((20., 72.), size, Some(((1000., 72.), (184., 92.))), view),
            (20., 72.)
        );
    }

    #[test]
    fn the_call_is_not_over_the_buttons_of_the_activity() {
        let (size, view) = ((184., 92.), (1100., 868.));
        let stage = ((0., 56.), (1100., 540.));
        assert_eq!(below((900., 72.), size, stage, view), (900., 604.));
        assert_eq!(
            below((900., 700.), size, stage, view),
            (900., 700.),
            "it was put there"
        );
        assert_eq!(
            below((900., 72.), size, ((0., 56.), (840., 540.)), view),
            (900., 72.),
            "over the list of people"
        );
        assert_eq!(
            below((900., 72.), size, stage, (1100., 640.)),
            (900., 476.),
            "a low window"
        );
    }

    #[test]
    fn one_place_for_the_page() {
        // the same chat twice in split view: the first keeps it
        let (one, two) = (EntityId::from(1u64), EntityId::from(2u64));
        let t0 = Instant::now();
        HOLDS.set(None);
        assert!(holds(one, t0) && !holds(two, t0) && holds(one, t0 + Duration::from_millis(16)));
        assert!(holds(two, t0 + Duration::from_secs(1)), "the first is gone");
        HOLDS.set(None);
    }
}
