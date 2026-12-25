//! What is drawn of the activities: the call button and its card, the line
//! that says one is running, and the place in the call with the page, the
//! video's controls and its list. Everything around the page is drawn here,
//! in the app's own look and language; the page only shows the video or the
//! game.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render, StatefulInteractiveElement as _,
    Styled as _, Window, canvas, div, px,
};
use gpui_component::v_flex;
use serde_json::json;
use zrzur_core::room_activity::{RoomActivity, RoomActivityKind as Kind, WatchItem};
use zrzur_i18n::t;

use super::{Session, join, leave, may_steer, seek, server_now, set_volume, steer, ui, watch};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::avatar::{avatar, user_avatar};
use crate::ui::dir_text::{auto_one, says_line};
use crate::ui::frame::tok;
use crate::ui::kit::button::{Button, ButtonSize, ButtonVariant};
use crate::ui::kit::hrow;
use crate::ui::kit::slider::Slider;
use crate::ui::menus::hooks::{self, Dialog};
use crate::ui::modals::event_parts;
use crate::ui::modals::frame::{self, Action, Frame};
use crate::ui::voice::room::{Tone, control};
use crate::ui::{colors, people};
use crate::voice::{Phase, VoiceState};

/// The list stands beside the video from this width of the stage on (the chat
/// and the channels take their part of the window).
const WIDE: f32 = 760.;
/// Windows lower than this do without the row of people
const LOW: f32 = 700.;

/// The activity's name; a bot's has the developer's name after it
fn title(a: &RoomActivity) -> String {
    match &a.app {
        Some(app) if a.kind == Kind::App => {
            let mut s = app.name.clone();
            if !app.developer.is_empty() {
                s = format!("{s} · {}", app.developer);
            }
            if app.test {
                s = format!("{s} · {}", t("In testing"));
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
    crate::ui::kit::icon(match kind { Kind::Watch => "play", Kind::Draw => "paint-brush", Kind::App => "game-controller" }, size, color).into_any_element()
}

/// The call's button (only where something may run).
pub fn button(state: &Entity<AppState>, vs: &VoiceState, _cx: &App) -> Option<AnyElement> {
    let channel = vs.channel.as_deref()?;
    let (any, inside) = ui(|u| (u.available.get(channel).is_some_and(|a| a.iter().any(|k| *k != Kind::App)), u.session.is_some()));
    if !any {
        return None;
    }
    let st = state.clone();
    Some(control(
        "vc-activities",
        "game-controller",
        if inside { t("Leave the activity") } else { t("Activities") }.into_owned(),
        if inside { Tone::On } else { Tone::Neutral },
        vs.phase != Phase::Connected,
        move |cx| {
            if inside {
                return leave(&st, cx);
            }
            if let Some(main) = crate::redraw::main_handle(cx) {
                let st = st.clone();
                cx.defer(move |cx| {
                    let _ = main.update(cx, |_, window, cx| open_picker(&st, window, cx));
                });
            }
        },
    ))
}

// ----------------------------------------------------------- the card

/// "Activities": what to start.
pub fn open_picker(state: &Entity<AppState>, window: &mut Window, cx: &mut App) {
    let Some(channel) = crate::voice::current_channel(cx) else { return };
    if let Some(a) = ui(|u| u.rooms.get(&channel).filter(|a| a.kind == Kind::App).cloned()) {
        return super::join_running(state, &channel, &a, cx);
    }
    let Some(first) = ui(|u| u.rooms.get(&channel).map(|a| a.kind).or_else(|| u.available.get(&channel)?.iter().copied().find(|k| *k != Kind::App))) else { return };
    let view = cx.new(|_| Picker { state: state.clone(), channel, kind: first });
    frame::open(window, cx, frame::CARD, false, view);
}

struct Picker {
    state: Entity<AppState>,
    channel: String,
    kind: Kind,
}

impl Render for Picker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let (kinds, running) = ui(|u| (u.available.get(&self.channel).cloned().unwrap_or_default(), u.rooms.get(&self.channel).map(|a| a.kind)));
        // one at a time in a room
        let kinds: Vec<Kind> = kinds.into_iter().filter(|k| *k != Kind::App && running.is_none_or(|r| r == *k)).collect();
        let mut list = v_flex().w_full().gap(px(16.));
        for kind in kinds {
            let weak = cx.weak_entity();
            let (id, line) = match kind {
                Kind::Watch => ("activity-watch", t("One video at the same moment for everyone in it. YouTube sees your internet address, as on its own site. Not end-to-end encrypted.")),
                Kind::App => continue,
                Kind::Draw => ("activity-draw", t("One draws, the others guess, each in their own language.")),
            };
            list = list.child(event_parts::choice_of(
                &p,
                id,
                sign(kind, 20., p.fg_primary),
                name(kind),
                line.into_owned(),
                self.kind == kind,
                false,
                None,
                move |_, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.kind = kind;
                        cx.notify();
                    });
                },
            ));
        }
        let (st, kind) = (self.state.clone(), self.kind);
        Frame::new("activities")
            .title(t("Activities").into_owned())
            .description(t("Do something together in this room. Only those who join take part.").into_owned())
            .action(Action::cancel())
            .action(Action::new(if running.is_some() { t("Join") } else { t("Start") }.into_owned()).on_click(move |window, cx| {
                frame::close(window, cx);
                join(&st, kind, cx);
            }))
            .child(list)
    }
}

// ----------------------------------------------------------- the line

fn faces(state: &AppState, activity: &RoomActivity, server: Option<&str>, p: &Palette) -> AnyElement {
    const MOST: usize = 5;
    let more = activity.people.len().saturating_sub(MOST);
    hrow()
        .flex_none()
        .gap(px(4.))
        .children(activity.people.iter().take(MOST).enumerate().map(|(i, id)| {
            div()
                .id(("activity-face", i))
                .tooltip(crate::ui::kit::tooltip::tooltip(people::name_in(&state.store, id, server)))
                .child(avatar(user_avatar(state, id, server), 24., p, None))
        }))
        .when(more > 0, |r| r.child(div().text_size(px(13.)).text_color(p.fg_secondary).child(format!("+{more}"))))
        .into_any_element()
}

pub(super) fn server_of(state: &AppState, channel: &str) -> Option<String> {
    match state.store.channels.get(channel) {
        Some(zrzur_core::models::Channel::TextChannel { server, .. }) => Some(server.clone()),
        _ => None,
    }
}

/// Above the people: an activity you are not in, or why yours ended.
pub fn banner(state: &Entity<AppState>, vs: &VoiceState, p: &Palette, cx: &App) -> Option<AnyElement> {
    let channel = vs.channel.as_deref()?;
    let (activity, inside, error, busy) =
        ui(|u| (u.rooms.get(channel).cloned(), u.session.is_some(), u.error.clone().filter(|_| u.available.contains_key(channel)), u.busy));
    let activity = activity.filter(|_| !inside);
    if activity.is_none() && error.is_none() {
        return None;
    }
    let s = state.read(cx);
    let server = server_of(s, channel);
    let mut row = hrow()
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
        .text_color(p.fg_primary);
    if let Some(e) = error {
        row = row.child(div().min_w_0().text_color(tok::danger()).child(says_line(&e)));
        if activity.is_none() {
            row = row.child(small("activity-error-ok", "x", t("Close").into_owned(), false, |_, cx| {
                ui(|u| u.error = None);
                super::refresh(cx);
            }));
        }
    }
    if let Some(a) = activity {
        let (st, at, running) = (state.clone(), channel.to_owned(), a.clone());
        row = row
            .child(sign(a.kind, 20., p.fg_primary))
            .child(div().min_w_0().truncate().font_weight(gpui::FontWeight::SEMIBOLD).child(says_line(title(&a))))
            .child(faces(s, &a, server.as_deref(), p))
            .child(
                Button::new("activity-join")
                    .label(t("Join").into_owned())
                    .loading(busy)
                    .disabled(vs.phase != Phase::Connected)
                    .on_click(move |_, _, cx| super::join_running(&st, &at, &running, cx)),
            );
    }
    Some(row.into_any_element())
}

// ----------------------------------------------------------- the place

/// A small quiet button: the icon alone, its place lit under the pointer.
fn small(id: impl Into<gpui::ElementId>, glyph: &'static str, label: String, off: bool, on: impl Fn(&mut Window, &mut App) + 'static) -> AnyElement {
    div()
        .id(id)
        .flex_none()
        .size(px(36.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(10.))
        .when(off, |d| d.opacity(0.4))
        .when(!off, |d| d.cursor_pointer().hover(|d| d.bg(tok::nav_hover())).on_click(move |_, window, cx| on(window, cx)))
        .child(crate::ui::kit::icon(glyph, 20., tok::fg_primary()))
        .aria_label(label.clone())
        .tooltip(crate::ui::kit::tooltip::tooltip(label))
        .into_any_element()
}

/// In the call, instead of the large tiles: the activity you are in, with
/// the people small under it. `tiles`: the people, already small.
pub fn stage(state: &Entity<AppState>, vs: &VoiceState, tiles: impl FnOnce() -> Vec<AnyElement>, p: &Palette, window: &Window, cx: &App) -> Option<AnyElement> {
    let channel = vs.channel.as_deref()?;
    let s = state.read(cx);
    let me = s.store.me.clone().unwrap_or_default();
    let (activity, view) = ui(|u| {
        let session = u.session.as_ref().filter(|x| x.channel == channel)?;
        let a = u.rooms.get(channel).filter(|a| a.id == session.id)?;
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
                error: u.error.clone(),
                link: u.link.as_ref().map(|(i, ..)| i.clone()),
            },
        ))
    })?;
    let server = server_of(s, channel);
    let wide = ui(|u| u.width) >= WIDE;
    let st = state.clone();
    let head = hrow()
        .flex_none()
        .w_full()
        .min_h(px(36.))
        .gap(px(12.))
        // the pin of the call's own window lies there
        .when(crate::parity::popout::is_open(), |d| if crate::ui::is_rtl() { d.pl(px(40.)) } else { d.pr(px(40.)) })
        .child(sign(activity.kind, 20., p.fg_primary))
        .child(div().min_w_0().truncate().text_size(px(16.)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(p.fg_primary).child(says_line(title(&activity))))
        .child(faces(s, &activity, server.as_deref(), p))
        .child(div().flex_1())
        .child(small("activity-invite", "user-plus", t("Invite to the activity").into_owned(), false, {
            let (st, room, server) = (state.clone(), channel.to_owned(), server.clone());
            move |window, cx| super::open_invite(&st, server.as_deref(), &room, window, cx)
        }))
        .children(blamed(&activity, &me).map(|who| {
            let st = state.clone();
            small("activity-report", "flag", t("Report").into_owned(), false, move |window, cx| {
                let label = Some(people::name_in(&st.read(cx).store, &who, None));
                hooks::open(Dialog::ReportContent { kind: "User", id: who.clone(), message: None, label }, window, cx, &st)
            })
        }))
        .child(
            Button::new("activity-leave")
                .label(t("Leave the activity").into_owned())
                .variant(ButtonVariant::Tonal)
                .size(ButtonSize::Sm)
                .on_click(move |_, _, cx| leave(&st, cx)),
        );

    let nothing_on = activity.kind == Kind::Watch && activity.watch.as_ref().is_none_or(|w| w.current.is_none());
    let failed = view.failed.is_some();
    let words = if failed {
        Some(t("This video can't be played here. The others may still see it.").into_owned())
    } else if nothing_on {
        Some(if view.may { t("Nothing is on. Add a video.") } else { t("Nothing is on. The host adds a video.") }.into_owned())
    } else if !view.loaded {
        Some(t("Loading…").into_owned())
    } else {
        None
    };
    let place = div()
        .relative()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .overflow_hidden()
        .rounded(px(12.))
        .bg(tok::bg_raised())
        .flex()
        .items_center()
        .justify_center()
        // the page only where there is something to see
        .when(!failed && !nothing_on, |d| d.child(surface(false)))
        .children(words.map(|w| div().px(px(24.)).text_center().text_size(px(16.)).text_color(p.fg_secondary).child(says_line(&w))));

    let mut middle = div().flex().flex_1().min_h_0().w_full().gap(px(12.));
    middle = if wide { middle.when(crate::ui::is_rtl(), |d| d.flex_row_reverse()) } else { middle.flex_col() };
    middle = middle.child(place);
    if activity.kind == Kind::Watch && view.list {
        middle = middle.child(list(state, &activity, &view, wide, server.as_deref(), p, window, cx));
    }
    // a low window leaves the place to the activity; the faces are above
    let people = if f32::from(window.viewport_size().height) < LOW { vec![] } else { tiles() };
    Some(
        v_flex()
            .id("activity-stage")
            .flex_1()
            .min_h_0()
            .w_full()
            .gap(px(12.))
            .px(px(8.))
            .relative()
            .child(measure())
            .child(head)
            .child(middle)
            .when(activity.kind == Kind::Watch, |v| v.child(bar(state, &activity, &view, p)))
            .when(!people.is_empty(), |v| v.child(
                hrow()
                    .id("activity-people")
                    .flex_none()
                    .w_full()
                    .justify_center()
                    .gap(px(8.))
                    .p(px(4.))
                    .overflow_x_scroll()
                    .children(people.into_iter().map(|e| div().flex_none().child(e))),
            ))
            .into_any_element(),
    )
}

/// In the call's small card while you look at something else.
pub fn small_page(vs: &VoiceState) -> Option<AnyElement> {
    let channel = vs.channel.as_deref()?;
    ui(|u| {
        let s = u.session.as_ref().filter(|s| s.channel == channel && s.loaded && s.failed.is_none())?;
        let a = u.rooms.get(channel)?;
        (s.kind != Kind::Watch || a.watch.as_ref().is_some_and(|w| w.current.is_some())).then(|| surface(true).into_any_element())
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
            let turned = ui(|u| (std::mem::replace(&mut u.width, width) >= WIDE) != (width >= WIDE));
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
fn surface(still: bool) -> impl IntoElement {
    div().absolute().top_0().left_0().size_full().child(
        canvas(
            |bounds, window: &mut Window, _: &mut App| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
            move |bounds, hitbox, window: &mut Window, _: &mut App| {
                #[cfg(windows)]
                super::host::seen(bounds, hitbox, still, window);
                #[cfg(not(windows))]
                let _ = (bounds, hitbox, still, window);
            },
        )
        .size_full(),
    )
}

/// Under the video: play or pause for everybody, the moment, the sound here.
fn bar(state: &Entity<AppState>, activity: &RoomActivity, v: &Shown, p: &Palette) -> AnyElement {
    let w = activity.watch.clone().unwrap_or_default();
    let on = w.current.is_some();
    let length = v.length.as_ref().filter(|(id, _)| w.current.as_ref().is_some_and(|c| c.id == *id)).map(|(_, ms)| *ms).unwrap_or(0);
    let mut at = watch::moment(&w, server_now());
    if length > 0 {
        at = at.min(length);
    }
    let shown = v.seeking.unwrap_or(at);
    let open = v.list;
    let time = |ms: u64| div().flex_none().text_size(px(13.)).text_color(p.fg_secondary).child(watch::clock(ms));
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
            if playing { t("Pause for everyone") } else { t("Play for everyone") }.into_owned(),
            !on || !v.may,
            move |_, cx| steer(&st, json!({"do": if playing { "pause" } else { "play" }, "position_ms": at}), cx),
        ))
        .child(small("activity-skip", if crate::ui::is_rtl() { "caret-double-left" } else { "caret-double-right" }, t("Skip").into_owned(), !on || !v.may, move |_, cx| {
            steer(&st2, json!({"do": "next", "id": current}), cx)
        }))
        .child(time(if on { shown } else { 0 }))
        .child(
            div().flex_1().min_w_0().child(
                Slider::new("activity-moment", if length > 0 { shown as f32 / length as f32 * 1000. } else { 0. })
                    .range(0., 1000.)
                    .disabled(length == 0 || !v.may)
                    .on_change(move |x, _, cx| seek(&st3, (f64::from(x) / 1000. * length as f64) as u64, cx)),
            ),
        )
        .child(time(length))
        .child(small(
            "activity-sound",
            if quiet { "speaker-slash" } else { "speaker-high" },
            if quiet { t("Sound on") } else { t("Sound off") }.into_owned(),
            false,
            {
                let st = state.clone();
                move |_, cx| set_volume(&st, if quiet { 1. } else { 0. }, cx)
            },
        ))
        .child(
            div()
                .w(px(96.))
                .flex_none()
                .child(Slider::new("activity-volume", volume * 100.).range(0., 100.).on_change(move |x, _, cx| set_volume(&st4, x / 100., cx))),
        )
        .child(small("activity-list", "list-bullets", if v.list { t("Hide the list") } else { t("Show the list") }.into_owned(), false, move |_, cx| {
            ui(|u| u.session.iter_mut().for_each(|s: &mut Session| s.list = Some(!open)));
            super::refresh(cx);
        }))
        .into_any_element()
}

/// What is on and what comes next, and the field for a link.
#[allow(clippy::too_many_arguments)]
fn list(state: &Entity<AppState>, activity: &RoomActivity, v: &Shown, wide: bool, server: Option<&str>, p: &Palette, window: &Window, cx: &App) -> AnyElement {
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
                    .child(div().truncate().text_size(px(14.)).text_color(p.fg_primary).child(auto_one(watch::title(item))))
                    .child(div().truncate().text_size(px(12.)).text_color(p.fg_secondary).child(auto_one(people::name_in(&s.store, &item.added_by, server)))),
            )
            .when(!now && v.may, |r| {
                r.child(small(("activity-pick", i), "play", t("Play now").into_owned(), false, move |_, cx| steer(&st, json!({"do": "pick", "id": id}), cx)))
                    .child(small(("activity-remove", i), "trash", t("Remove").into_owned(), false, move |_, cx| steer(&st2, json!({"do": "remove", "id": id2}), cx)))
            })
            .into_any_element()
    };
    let rows: Vec<AnyElement> = w.current.iter().map(|c| (c, true)).chain(w.next.iter().map(|c| (c, false))).enumerate().map(|(i, (c, now))| row(i, c, now)).collect();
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
        .when(v.may, |d| d.children(v.link.as_ref().map(|i| frame::text_field_ltr(window, cx, None, i, None))))
        .children(v.error.clone().map(|e| div().w_full().text_size(px(13.)).text_color(tok::danger()).child(crate::ui::dir_text::says(&e))))
        .child(v_flex().id("activity-rows").flex_1().min_h_0().gap(px(4.)).overflow_y_scroll().children(rows))
        .when(host, |d| {
            let on = st.clone();
            d.child(
                hrow()
                    .flex_none()
                    .w_full()
                    .gap(px(8.))
                    .child(div().flex_1().min_w_0().text_size(px(14.)).text_color(p.fg_primary).child(says_line(t("Only the host controls what plays"))))
                    .child(crate::ui::settings::parts::toggle(p, "activity-host-only", only, move |x, _, cx| steer(&on, json!({"do": "host_only", "on": x}), cx))),
            )
        })
        .into_any_element()
}
