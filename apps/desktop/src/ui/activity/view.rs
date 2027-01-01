//! What is drawn of the activities (the button and the box are in
//! `ui/room_apps`): the line that says one is running, and the place in the
//! call with the page, the video's controls and its list. Everything around
//! the page is drawn here, in the app's own look and language; the page only
//! shows the video or the game.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, canvas, div, px,
};
use gpui_component::v_flex;
use serde_json::json;
use zrzur_core::room_activity::{RoomActivity, RoomActivityKind as Kind, WatchItem};
use zrzur_i18n::{t, t_ctx};

use crate::ui::room_apps::apart;

use super::{Session, may_steer, seek, server_now, set_volume, steer, trial, ui, watch};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::avatar::{avatar, user_avatar};
use crate::ui::dir_text::{auto_one, says_line};
use crate::ui::frame::tok;
use crate::ui::kit::button::{Button, ButtonVariant};
use crate::ui::kit::hrow;
use crate::ui::kit::slider::Slider;
use crate::ui::menus::hooks::{self, Dialog};
use crate::ui::modals::frame;
use crate::ui::people;
use crate::ui::voice::tile::TileData;
use crate::voice::{Phase, VoiceState};

/// The list stands beside the video from this width of the stage on (the chat
/// and the channels take their part of the window).
const WIDE: f32 = 760.;
/// Windows lower than this do without the row of people
const LOW: f32 = 700.;
/// The corners of its place, and in the call's small card
const RADIUS: f32 = 12.;
const SMALL_RADIUS: f32 = 8.;

/// Faces beside the name of what others play
const MOST_FACES: usize = 5;

/// [`named`], and that it is a test
pub(super) fn title(a: &RoomActivity) -> String {
    if is_test(a) {
        format!("{} · {}", named(a), t("In testing"))
    } else {
        named(a)
    }
}

fn is_test(a: &RoomActivity) -> bool {
    a.kind == Kind::App && a.app.as_ref().is_some_and(|app| app.test)
}

/// The activity's name; a bot's has the developer's name after it
fn named(a: &RoomActivity) -> String {
    match &a.app {
        Some(app) if a.kind == Kind::App => {
            // each part by itself: names of another script keep their order
            let mut s = apart(&app.name);
            if !app.developer.is_empty() {
                s = format!("{s} · {}", apart(&app.developer));
            }
            s
        }
        _ => name(a.kind),
    }
}

pub(super) fn name(kind: Kind) -> String {
    match kind {
        Kind::App => t("Activities"),
        Kind::Watch => t("Watch together"),
        Kind::Draw => t("Draw and guess"),
    }
    .into_owned()
}

pub(super) fn sign(kind: Kind, size: f32, color: gpui::Hsla) -> AnyElement {
    crate::ui::kit::icon(
        match kind {
            Kind::Watch => "play",
            Kind::Draw => "paint-brush",
            Kind::App => crate::ui::room_apps::SIGN,
        },
        size,
        color,
    )
    .into_any_element()
}

// ----------------------------------------------------------- the line

pub(super) fn faces(
    state: &AppState,
    activity: &RoomActivity,
    server: Option<&str>,
    p: &Palette,
) -> AnyElement {
    let more = activity.people.len().saturating_sub(MOST_FACES);
    hrow()
        .flex_none()
        .gap(px(4.))
        .children(
            activity
                .people
                .iter()
                .take(MOST_FACES)
                .enumerate()
                .map(|(i, id)| {
                    div()
                        .id(("activity-face", i))
                        .tooltip(crate::ui::kit::tooltip::tooltip(people::name_in(
                            &state.store,
                            id,
                            server,
                        )))
                        .child(avatar(user_avatar(state, id, server), 24., p, None))
                }),
        )
        .when(more > 0, |r| {
            r.child(
                div()
                    .text_size(px(13.))
                    .text_color(p.fg_secondary)
                    .child(format!("+{more}")),
            )
        })
        .into_any_element()
}

pub(super) fn server_of(state: &AppState, channel: &str) -> Option<String> {
    match state.store.channels.get(channel) {
        Some(zrzur_core::models::Channel::TextChannel { server, .. }) => Some(server.clone()),
        _ => None,
    }
}

/// Above the people: an activity you are not in, or why yours ended.
pub fn banner(
    state: &Entity<AppState>,
    vs: &VoiceState,
    p: &Palette,
    cx: &App,
) -> Option<AnyElement> {
    banner_in(state, vs.channel.as_deref()?, Some(vs), p, cx)
}

/// The same line in a room (`vs`: its call) or above a chat
pub(super) fn banner_in(
    state: &Entity<AppState>,
    channel: &str,
    vs: Option<&VoiceState>,
    p: &Palette,
    cx: &App,
) -> Option<AnyElement> {
    let (all, error, busy) = ui(|u| {
        let inside = u.session.as_ref().is_some_and(|s| s.channel == channel);
        let all: Vec<_> = if inside {
            vec![]
        } else {
            trial::all(u, channel).cloned().collect()
        };
        (
            all,
            u.error.clone().filter(|_| u.error_in == channel),
            u.busy,
        )
    });
    if all.is_empty() && error.is_none() {
        return None;
    }
    let row = || {
        hrow()
            .flex_none()
            .self_center()
            .max_w_full()
            .min_h(px(48.))
            .px(px(16.))
            .py(px(8.))
            .gap(px(12.))
            .rounded(px(12.))
            .bg(tok::bg_raised())
            .text_size(px(14.))
            .text_color(p.fg_primary)
    };
    let mut said = error.map(|e| {
        div()
            .min_w_0()
            .text_color(tok::danger())
            .child(says_line(&e))
    });
    // what went wrong stands before the first one, or alone
    if all.is_empty() {
        let at = channel.to_owned();
        let close = small(
            "activity-error-ok",
            "x",
            t("Close").into_owned(),
            false,
            move |_, cx| {
                ui(|u| u.error = None);
                super::repaint(&at, cx);
            },
        );
        return Some(row().children(said).child(close).into_any_element());
    }
    let mut rows: Vec<_> = all
        .iter()
        .enumerate()
        .map(|(i, a)| {
            running(
                state,
                channel,
                vs,
                a,
                i,
                busy,
                row().children(said.take()),
                p,
                cx,
            )
        })
        .collect();
    if rows.len() == 1 {
        return rows.pop().map(|r| r.into_any_element());
    }
    Some(
        v_flex()
            .flex_none()
            .self_center()
            .max_w_full()
            .gap(px(8.))
            .children(rows)
            .into_any_element(),
    )
}

/// One that runs there, with who is in it and the way in
#[allow(clippy::too_many_arguments)]
fn running(
    state: &Entity<AppState>,
    channel: &str,
    vs: Option<&VoiceState>,
    a: &RoomActivity,
    i: usize,
    busy: bool,
    row: gpui::Div,
    p: &Palette,
    cx: &App,
) -> gpui::Div {
    let s = state.read(cx);
    let server = server_of(s, channel);
    let (st, at, this) = (state.clone(), channel.to_owned(), a.clone());
    let full = super::shown::full(a);
    let may = vs.is_some() || super::chat::may_join(s, channel);
    row.child(sign(a.kind, 20., p.fg_primary))
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(says_line(named(a))),
        )
        // stays when the name has no room
        .when(is_test(a), |d| {
            d.child(
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_size(px(13.))
                    .text_color(p.fg_secondary)
                    .child(says_line(t("In testing"))),
            )
        })
        // the last one went out: it waits a moment for somebody
        .when(a.people.is_empty(), |d| {
            d.child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(p.fg_secondary)
                    .child(says_line(t("Nobody is in it now"))),
            )
        })
        .child(faces(s, a, server.as_deref(), p))
        .children(
            vs.filter(|_| full)
                .and_then(|vs| super::shown::on_show(vs, a))
                .map(|who| {
                    Button::new(("activity-watch", i))
                        .label(t("Watch").into_owned())
                        .on_click(move |_, _, cx| crate::voice::watch(&who, cx))
                }),
        )
        .children(may.then(|| {
            Button::new(("activity-join", i))
                .label(
                    if full {
                        t_ctx("activity", "Full")
                    } else {
                        t("Join")
                    }
                    .into_owned(),
                )
                .when(full, |b| b.variant(ButtonVariant::Tonal))
                .loading(busy)
                .disabled(full || vs.is_some_and(|vs| vs.phase != Phase::Connected))
                .on_click(move |_, _, cx| super::join_running(&st, &at, &this, cx))
        }))
}

// ----------------------------------------------------------- the place

/// A small quiet button: the icon alone, its place lit under the pointer.
pub(super) fn small(
    id: impl Into<gpui::ElementId>,
    glyph: &'static str,
    label: String,
    off: bool,
    on: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .flex_none()
        .size(px(36.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(10.))
        .when(off, |d| d.opacity(0.4))
        .when(!off, |d| {
            d.cursor_pointer()
                .hover(|d| d.bg(tok::nav_hover()))
                .on_click(move |_, window, cx| on(window, cx))
        })
        .child(crate::ui::kit::icon(glyph, 20., tok::fg_primary()))
        .aria_label(label.clone())
        .tooltip(crate::ui::kit::tooltip::tooltip(label))
        .into_any_element()
}

/// In the call, instead of the large tiles: the activity you are in, with
/// the people (`list`) small under it.
///
/// The place is there from the first moment, with what it is while the page
/// loads, and nothing around it moves it: the row of people has one height,
/// notices (`notes`) lie over it. `headed`: no head of the room above it (the
/// call's own window). On the whole screen (`whole`) it goes to the edges.
#[allow(clippy::too_many_arguments)]
pub fn stage(
    state: &Entity<AppState>,
    vs: &VoiceState,
    tiles: &[TileData],
    notes: &mut Vec<AnyElement>,
    look: (bool, bool),
    p: &Palette,
    window: &Window,
    cx: &App,
) -> Option<AnyElement> {
    stage_in(
        state,
        vs.channel.as_deref()?,
        Some(tiles),
        notes,
        look,
        p,
        window,
        cx,
    )
}

/// The same place in a room (`tiles`: the people of its call) or a chat
#[allow(clippy::too_many_arguments)]
pub(super) fn stage_in(
    state: &Entity<AppState>,
    channel: &str,
    tiles: Option<&[TileData]>,
    notes: &mut Vec<AnyElement>,
    (headed, whole): (bool, bool),
    p: &Palette,
    window: &Window,
    cx: &App,
) -> Option<AnyElement> {
    let s = state.read(cx);
    let me = s.store.me.clone().unwrap_or_default();
    let (activity, view) = ui(|u| {
        let session = u.session.as_ref().filter(|x| x.channel == channel)?;
        let a = super::mine(u)?;
        // where the place is narrow the picture has all of it, but an empty
        // list keeps its field for the first video
        let empty = a.watch.as_ref().is_none_or(|w| w.current.is_none());
        Some((
            a.clone(),
            Shown {
                loaded: session.loaded,
                length: session.length.clone(),
                failed: session.failed.clone(),
                volume: session.volume,
                list: session.list.unwrap_or(empty || u.width >= WIDE),
                seeking: session.seeking.map(|(to, _)| to),
                may: may_steer(u, &me),
                error: u.error.clone().filter(|_| u.error_in == channel),
                link: u.link.as_ref().map(|(i, ..)| i.clone()),
            },
        ))
    })?;
    let server = server_of(s, channel);
    let wide = ui(|u| u.width) >= WIDE;
    let head = headed.then(|| {
        hrow()
            .flex_none()
            .w_full()
            .h(px(36.))
            .gap(px(8.))
            // the pin of the call's own window lies there
            .when(crate::ui::is_rtl(), |d| d.pl(px(40.)))
            .when(!crate::ui::is_rtl(), |d| d.pr(px(40.)))
            .child(super::shown::called(state, &activity, p, cx))
            .children(tools(state, channel, cx))
    });

    let nothing_on =
        activity.kind == Kind::Watch && activity.watch.as_ref().is_none_or(|w| w.current.is_none());
    let failed = view.failed.is_some();
    let said = if failed {
        Some(t("This video can't be played here. The others may still see it.").into_owned())
    } else if nothing_on {
        Some(
            if view.may {
                t("Nothing is on. Add a video.")
            } else {
                t("Nothing is on. The host adds a video.")
            }
            .into_owned(),
        )
    } else {
        None
    };
    let there = view.loaded && said.is_none();
    let radius = if whole { 0. } else { RADIUS };
    let place = div()
        .relative()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius))
        // under a page nothing of the ground may reach its smoothed edge: it
        // ends before it, and is there only for the moment the page appears
        .child(if there {
            div()
                .absolute()
                .inset(px(2.))
                .rounded(px((radius - 2.).max(0.)))
                .bg(tok::bg_raised())
        } else {
            div()
                .absolute()
                .inset_0()
                .rounded(px(radius))
                .bg(tok::bg_raised())
        })
        .when(!there, |d| match said {
            Some(w) => d.child(
                div()
                    .relative()
                    .px(px(24.))
                    .text_center()
                    .text_size(px(16.))
                    .text_color(p.fg_secondary)
                    .child(says_line(&w)),
            ),
            None => d.child(coming(s, &activity, p)),
        })
        // the page only where there is something to see
        .when(!failed && !nothing_on, |d| {
            d.child(surface(false, radius, crate::ui::voice::tok::call_bg()))
        })
        .when(!notes.is_empty(), |d| {
            d.child(
                v_flex()
                    .absolute()
                    .top(px(12.))
                    .left(px(12.))
                    .right(px(12.))
                    .items_center()
                    .gap(px(8.))
                    .children(
                        std::mem::take(notes)
                            .into_iter()
                            .map(|n| div().max_w_full().rounded(px(12.)).occlude().child(n)),
                    ),
            )
        });

    let mut middle = div().flex().flex_1().min_h_0().w_full().gap(px(12.));
    middle = if wide {
        middle.when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
    } else {
        middle.flex_col()
    };
    middle = middle.child(place);
    if activity.kind == Kind::Watch && view.list {
        middle = middle.child(list(
            state,
            &activity,
            &view,
            wide,
            server.as_deref(),
            p,
            window,
            cx,
        ));
    }
    // a low window leaves the place to the activity
    let people = f32::from(window.viewport_size().height) >= LOW;
    Some(
        v_flex()
            .id("activity-stage")
            .flex_1()
            .min_h_0()
            .w_full()
            .gap(px(8.))
            .relative()
            .child(measure())
            .children(head)
            .child(middle)
            .when(activity.kind == Kind::Watch, |v| {
                v.child(bar(state, &activity, &view, p))
            })
            .children(
                tiles
                    .filter(|_| people)
                    .map(|tiles| super::crowd::row(state, channel, tiles, ui(|u| u.width), p, cx)),
            )
            .into_any_element(),
    )
}

/// While its page comes: its picture and its name, where the page will be
fn coming(s: &AppState, a: &RoomActivity, p: &Palette) -> AnyElement {
    v_flex()
        .relative()
        .max_w_full()
        .px(px(24.))
        .items_center()
        .gap(px(16.))
        .child(crate::ui::room_apps::picture(s, a, 288., 162.))
        .child(
            v_flex()
                .max_w_full()
                .items_center()
                .gap(px(4.))
                .child(
                    div()
                        .max_w_full()
                        .truncate()
                        .text_size(px(18.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(p.fg_primary)
                        .child(says_line(super::shown::name(a))),
                )
                .child(
                    div()
                        .text_size(px(14.))
                        .text_color(p.fg_secondary)
                        .child(t("Loading…").into_owned()),
                ),
        )
        .into_any_element()
}

/// Beside its name in the head of the room: show it to the others, invite
pub fn tools(state: &Entity<AppState>, room: &str, cx: &App) -> Vec<AnyElement> {
    if !ui(|u| u.session.as_ref().is_some_and(|s| s.channel == room)) {
        return vec![];
    }
    let (st, room, server) = (
        state.clone(),
        room.to_owned(),
        server_of(state.read(cx), room),
    );
    // a private chat has no link: whoever may join is in it
    let invite = server.map(|server| {
        small(
            "activity-invite",
            "user-plus",
            t("Invite to the activity").into_owned(),
            false,
            move |window, cx| super::open_invite(&st, Some(&server), &room, None, window, cx),
        )
    });
    // in a call its menu has this
    let report = if super::in_chat() {
        to_report(state, cx)
    } else {
        None
    };
    let report = report.map(|(name, report)| {
        small(
            "activity-report",
            "flag",
            zrzur_i18n::t_args("Report {0}", &[("0", name.into())]),
            false,
            report,
        )
    });
    let stream = super::stream::button(state, "activity-stream", 36., cx);
    #[cfg(windows)]
    let whole = Some(small(
        "activity-full-screen",
        "arrows-out",
        t("Full screen").into_owned(),
        false,
        |_, cx| super::full::toggle(cx),
    ));
    #[cfg(not(windows))]
    let whole = None;
    stream
        .into_iter()
        .chain(report)
        .chain(invite)
        .chain(whole)
        .collect()
}

/// What a report about it is about: a game is the bot's activity, which the
/// team watches; of a video it is who added it
fn report_kind(kind: Kind) -> &'static str {
    if kind == Kind::App {
        "Application"
    } else {
        "User"
    }
}

/// Reports what runs here, for the call's menu: its name and the press
pub fn to_report(
    state: &Entity<AppState>,
    cx: &App,
) -> Option<(String, impl Fn(&mut Window, &mut App) + 'static)> {
    let me = state.read(cx).store.me.clone().unwrap_or_default();
    let (name, who, kind) = ui(|u| {
        let a = super::mine(u)?;
        Some((super::shown::name(a), blamed(a, &me)?, a.kind))
    })?;
    let (st, called) = (state.clone(), name.clone());
    Some((name, move |window: &mut Window, cx: &mut App| {
        let label = Some(if kind == Kind::App {
            called.clone()
        } else {
            people::name_in(&st.read(cx).store, &who, None)
        });
        hooks::open(
            Dialog::ReportContent {
                kind: report_kind(kind),
                id: who.clone(),
                message: None,
                label,
            },
            window,
            cx,
            &st,
        )
    }))
}

/// In the call's small card while you look at something else.
pub fn small_page(vs: &VoiceState) -> Option<AnyElement> {
    // an activity of a chat has its own card, also when its call is in the same chat
    if ui(|u| u.session.as_ref().is_some_and(|s| s.chat)) {
        return None;
    }
    small_page_of(vs.channel.as_deref()?)
}

pub(super) fn small_page_of(channel: &str) -> Option<AnyElement> {
    ui(|u| {
        let s = u
            .session
            .as_ref()
            .filter(|s| s.channel == channel && s.loaded && s.failed.is_none())?;
        let a = super::mine(u)?;
        (s.kind != Kind::Watch || a.watch.as_ref().is_some_and(|w| w.current.is_some()))
            .then(|| surface(true, SMALL_RADIUS, tok::bg_raised()).into_any_element())
    })
}

/// Whom a report is about: the bot, or who put this video on. A drawing is
/// reported at the person, in their own menu.
fn blamed(a: &RoomActivity, me: &str) -> Option<String> {
    let who = match a.kind {
        Kind::App => a.app.as_ref()?.app_id.clone(),
        Kind::Watch => a.watch.as_ref()?.current.as_ref()?.added_by.clone(),
        Kind::Draw => return None,
    };
    (!who.is_empty() && who != me).then_some(who)
}

/// What the place shows of [`Session`] and the state around it
struct Shown {
    loaded: bool,
    length: Option<(String, u64)>,
    failed: Option<String>,
    volume: f32,
    list: bool,
    seeking: Option<u64>,
    may: bool,
    error: Option<String>,
    link: Option<Entity<gpui_component::input::InputState>>,
}

/// Notes how wide the stage is, for the next frame.
fn measure() -> impl IntoElement {
    canvas(
        |bounds, _, cx: &mut App| {
            let width = f32::from(bounds.size.width);
            // only the window that shows the call draws this: no two widths take turns
            let turned = ui(|u| (std::mem::replace(&mut u.width, width) - width).abs() >= 1.);
            if turned {
                cx.defer(super::refresh);
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The page follows this element (`host.rs`).
pub(super) fn surface(still: bool, radius: f32, ground: gpui::Hsla) -> impl IntoElement {
    div().absolute().top_0().left_0().size_full().child(
        canvas(
            |bounds, window: &mut Window, _: &mut App| {
                window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal)
            },
            move |bounds, hitbox, window: &mut Window, cx: &mut App| {
                #[cfg(windows)]
                {
                    super::host::seen(bounds, hitbox, still, radius, ground, window);
                    super::drawn(still, cx);
                }
                #[cfg(not(windows))]
                let _ = (bounds, hitbox, still, radius, ground, window, cx);
            },
        )
        .size_full(),
    )
}

/// Under the video: play or pause for everybody, the moment, the sound here.
fn bar(state: &Entity<AppState>, activity: &RoomActivity, v: &Shown, p: &Palette) -> AnyElement {
    let w = activity.watch.clone().unwrap_or_default();
    let on = w.current.is_some();
    let length = v
        .length
        .as_ref()
        .filter(|(id, _)| w.current.as_ref().is_some_and(|c| c.id == *id))
        .map(|(_, ms)| *ms)
        .unwrap_or(0);
    let mut at = watch::moment(&w, server_now());
    if length > 0 {
        at = at.min(length);
    }
    let shown = v.seeking.unwrap_or(at);
    let open = v.list;
    let time = |ms: u64| {
        div()
            .flex_none()
            .text_size(px(13.))
            .text_color(p.fg_secondary)
            .child(watch::clock(ms))
    };
    let (st, st2, st3, st4) = (state.clone(), state.clone(), state.clone(), state.clone());
    let current = w.current.as_ref().map(|c| c.id.clone()).unwrap_or_default();
    let quiet = v.volume <= 0.;
    let volume = v.volume;
    let playing = w.playing;
    hrow()
        .flex_none()
        .w_full()
        .gap(px(8.))
        .px(px(8.))
        .child(small(
            "activity-play",
            if playing { "pause" } else { "play" },
            if playing {
                t("Pause for everyone")
            } else {
                t("Play for everyone")
            }
            .into_owned(),
            !on || !v.may,
            move |_, cx| {
                steer(
                    &st,
                    json!({"do": if playing { "pause" } else { "play" }, "position_ms": at}),
                    cx,
                )
            },
        ))
        .child(small(
            "activity-skip",
            if crate::ui::is_rtl() {
                "caret-double-left"
            } else {
                "caret-double-right"
            },
            t("Skip").into_owned(),
            !on || !v.may,
            move |_, cx| steer(&st2, json!({"do": "next", "id": current}), cx),
        ))
        .child(time(if on { shown } else { 0 }))
        .child(
            div().flex_1().min_w_0().child(
                Slider::new(
                    "activity-moment",
                    if length > 0 {
                        shown as f32 / length as f32 * 1000.
                    } else {
                        0.
                    },
                )
                .range(0., 1000.)
                .disabled(length == 0 || !v.may)
                .on_change(move |x, _, cx| {
                    seek(&st3, (f64::from(x) / 1000. * length as f64) as u64, cx)
                }),
            ),
        )
        .child(time(length))
        .child(small(
            "activity-sound",
            if quiet {
                "speaker-slash"
            } else {
                "speaker-high"
            },
            if quiet { t("Sound on") } else { t("Sound off") }.into_owned(),
            false,
            {
                let st = state.clone();
                move |_, cx| set_volume(&st, if quiet { 1. } else { 0. }, cx)
            },
        ))
        .child(
            div().w(px(96.)).flex_none().child(
                Slider::new("activity-volume", volume * 100.)
                    .range(0., 100.)
                    .on_change(move |x, _, cx| set_volume(&st4, x / 100., cx)),
            ),
        )
        .child(small(
            "activity-list",
            "list-bullets",
            if v.list {
                t("Hide the list")
            } else {
                t("Show the list")
            }
            .into_owned(),
            false,
            move |_, cx| {
                ui(|u| {
                    u.session
                        .iter_mut()
                        .for_each(|s: &mut Session| s.list = Some(!open))
                });
                super::refresh(cx);
            },
        ))
        .into_any_element()
}

/// What is on and what comes next, and the field for a link.
#[allow(clippy::too_many_arguments)]
fn list(
    state: &Entity<AppState>,
    activity: &RoomActivity,
    v: &Shown,
    wide: bool,
    server: Option<&str>,
    p: &Palette,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let w = activity.watch.clone().unwrap_or_default();
    let s = state.read(cx);
    let me = s.store.me.as_deref().unwrap_or_default();
    let host = activity.host == me;
    let row = |i: usize, item: &WatchItem, now: bool| {
        let (st, st2) = (state.clone(), state.clone());
        let (id, id2) = (item.id.clone(), item.id.clone());
        hrow()
            .id(("activity-item", i))
            .w_full()
            .min_h(px(48.))
            .px(px(8.))
            .py(px(4.))
            .gap(px(8.))
            .rounded(px(10.))
            .when(now, |r| r.border_1().border_color(tok::accent()))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(14.))
                            .text_color(p.fg_primary)
                            .child(auto_one(watch::title(item))),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(p.fg_secondary)
                            .child(auto_one(people::name_in(&s.store, &item.added_by, server))),
                    ),
            )
            .when(!now && v.may, |r| {
                r.child(small(
                    ("activity-pick", i),
                    "play",
                    t("Play now").into_owned(),
                    false,
                    move |_, cx| steer(&st, json!({"do": "pick", "id": id}), cx),
                ))
                .child(small(
                    ("activity-remove", i),
                    "trash",
                    t("Remove").into_owned(),
                    false,
                    move |_, cx| steer(&st2, json!({"do": "remove", "id": id2}), cx),
                ))
            })
            .into_any_element()
    };
    let rows: Vec<AnyElement> = w
        .current
        .iter()
        .map(|c| (c, true))
        .chain(w.next.iter().map(|c| (c, false)))
        .enumerate()
        .map(|(i, (c, now))| row(i, c, now))
        .collect();
    let st = state.clone();
    let only = w.host_only;
    v_flex()
        .flex_none()
        .when(wide, |d| d.w(px(300.)).h_full())
        .when(!wide, |d| d.w_full().h(px(168.)))
        .min_h_0()
        .gap(px(12.))
        .p(px(12.))
        .rounded(px(12.))
        .bg(tok::bg_raised())
        .when(v.may, |d| {
            d.children(
                v.link
                    .as_ref()
                    .map(|i| frame::text_field_ltr(window, cx, None, i, None)),
            )
        })
        .children(v.error.clone().map(|e| {
            div()
                .w_full()
                .text_size(px(13.))
                .text_color(tok::danger())
                .child(crate::ui::dir_text::says(&e))
        }))
        .child(
            v_flex()
                .id("activity-rows")
                .flex_1()
                .min_h_0()
                .gap(px(4.))
                .overflow_y_scroll()
                .children(rows),
        )
        .when(host, |d| {
            let on = st.clone();
            d.child(
                hrow()
                    .flex_none()
                    .w_full()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(14.))
                            .text_color(p.fg_primary)
                            .child(says_line(t("Only the host controls what plays"))),
                    )
                    .child(crate::ui::settings::parts::toggle(
                        p,
                        "activity-host-only",
                        only,
                        move |x, _, cx| steer(&on, json!({"do": "host_only", "on": x}), cx),
                    )),
            )
        })
        .into_any_element()
}
