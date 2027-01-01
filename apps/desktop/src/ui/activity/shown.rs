//! What the app shows of an activity outside its own page: the line above
//! "Voice connected", the name under a room in the channel list, the sign
//! beside those who play, and its name in the call's head.

use super::*;
use crate::state::Route;
use crate::theme::Palette;
use crate::ui::dir_text::{name_one, says_one};
use crate::ui::frame::tok;
use crate::ui::kit::hrow;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px,
};
use gpui_component::v_flex;

/// Its name alone: "Bird Draw", "Watch together"
pub fn name(a: &RoomActivity) -> String {
    a.app
        .as_ref()
        .filter(|_| a.kind == Kind::App)
        .map_or_else(|| view::name(a.kind), |app| app.name.clone())
}

/// A bot's icon, a rounded square; one of ours is a line icon
pub fn face(s: &AppState, a: &RoomActivity, size: f32) -> AnyElement {
    match a.app.as_ref().filter(|_| a.kind == Kind::App) {
        Some(app) => {
            let url = app
                .icon
                .as_ref()
                .and_then(|f| crate::ui::home_kit::file_url_of(s, f, "avatars"));
            let url = url.or_else(|| {
                s.store
                    .user(&app.app_id)
                    .and_then(|_| crate::ui::avatar::user_avatar(s, &app.app_id, None))
            });
            crate::ui::frame::server_icon(url, &app.name, size)
        }
        None => div()
            .flex_none()
            .size(px(size))
            .flex()
            .items_center()
            .justify_center()
            .child(view::sign(
                a.kind,
                (size * 0.72).max(14.),
                tok::fg_primary(),
            ))
            .into_any_element(),
    }
}

/// The activity you are in, for the box that streams it
pub fn mine(state: &Entity<AppState>, size: f32, cx: &App) -> Option<(AnyElement, String)> {
    let a = ui(|u| super::mine(u).cloned())?;
    Some((face(state.read(cx), &a, size), name(&a)))
}

/// On the tile of someone who streams what runs in this room: its name, and
/// whether it can be joined (a full one says so then)
pub fn on_tile(room: &str) -> Option<(String, bool)> {
    ui(|u| {
        let a = trial::near(u, room)?;
        let inside = u.session.as_ref().is_some_and(|s| s.id == a.id);
        Some((name(a), !inside && supported() && !full(a)))
    })
}

/// Nobody else has a place in it
pub fn full(a: &RoomActivity) -> bool {
    a.app.as_ref().is_some_and(|app| {
        a.kind == Kind::App && app.max_people > 0 && a.people.len() >= app.max_people as usize
    })
}

/// Somebody who shows it to the room
pub fn on_show(vs: &voice::VoiceState, a: &RoomActivity) -> Option<String> {
    a.people.iter().find(|id| vs.unwatched(id)).cloned()
}

/// "Join" beside "Watch" on that tile
pub fn join_shown(state: &Entity<AppState>, room: &str, cx: &mut App) {
    if let Some(a) = ui(|u| trial::near(u, room).cloned()) {
        join_running(state, room, &a, cx);
    }
}

/// The name of what runs in this room
pub fn runs_in(room: &str) -> Option<String> {
    ui(|u| trial::near(u, room).map(name))
}

/// This person plays in this room
pub fn plays(room: &str, user: &str) -> bool {
    ui(|u| trial::all(u, room).any(|a| a.people.iter().any(|p| p == user)))
}

/// In the call's head behind the room's name
pub fn in_head(state: &Entity<AppState>, room: &str, cx: &App) -> Option<AnyElement> {
    let a = ui(|u| trial::near(u, room).cloned())?;
    Some(
        hrow()
            .min_w_0()
            .gap(px(8.))
            .flex_1()
            .child(div().flex_none().text_color(tok::fg_muted()).child("·"))
            .child(called(state, &a, &crate::ui::colors(cx), cx))
            .into_any_element(),
    )
}

/// Its picture and name; the developer's name only where there is room for all
/// of it, and in any case when the pointer rests on it
pub fn called(state: &Entity<AppState>, a: &RoomActivity, p: &Palette, cx: &App) -> AnyElement {
    let app = a.app.as_ref().filter(|_| a.kind == Kind::App);
    let quiet = |s: String| {
        div()
            .flex_none()
            .text_size(px(13.))
            .font_weight(FontWeight::NORMAL)
            .text_color(p.fg_secondary)
            .child(name_one(s))
    };
    hrow()
        .id("activity-name")
        .flex_1()
        .min_w_0()
        .gap(px(8.))
        .font_weight(FontWeight::SEMIBOLD)
        .tooltip(crate::ui::kit::tooltip::tooltip(view::title(a)))
        .child(face(state.read(cx), a, 24.))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_color(p.fg_primary)
                .child(name_one(name(a))),
        )
        // that it is a test always stays: the name gives way
        .children(
            app.filter(|x| x.test)
                .map(|_| quiet(t("In testing").into_owned()).whitespace_nowrap()),
        )
        .children(app.filter(|x| !x.developer.is_empty()).map(|x| {
            // who makes it goes to the next line, which is not seen, when it
            // has no room
            let rtl = crate::ui::is_rtl();
            let part = |s: String| quiet(s).line_height(px(20.)).whitespace_nowrap();
            div()
                .flex()
                .when(rtl, |d| d.flex_row_reverse())
                .flex_wrap()
                .flex_1()
                .min_w_0()
                .h(px(20.))
                .overflow_hidden()
                .child(div().w(px(0.)).h(px(20.)))
                .child(part(crate::ui::room_apps::made_by(&x.developer)))
        }))
        .into_any_element()
}

/// When this one began, from its id
fn began(id: &str) -> Option<i64> {
    Some(crate::ui::time::ulid_ms(id)).filter(|ms| *ms > 0)
}

/// So long it runs, by the server's clock; `None`: that is not known yet
fn so_far(id: &str) -> Option<u64> {
    ui(|u| u.clock)?;
    Some((server_now() as i64 - began(id)?).max(0) as u64)
}

/// Above "Voice connected": what you are in, since when, and out of it. Its
/// time ticks with the call's own (once a second, only while it is seen).
pub fn line(state: &Entity<AppState>, p: &Palette, cx: &App) -> Option<AnyElement> {
    let (room, a) = ui(|u| {
        let s = u.session.as_ref()?;
        Some((s.channel.clone(), super::mine(u)?.clone()))
    })?;
    let s = state.read(cx);
    let title = name(&a);
    let (st, st2) = (state.clone(), state.clone());
    let sign_out = t("Leave the activity").into_owned();
    Some(
        hrow()
            .id("activity-line")
            .w_full()
            .min_w_0()
            .gap(px(8.))
            .child(
                hrow()
                    .id("activity-line-open")
                    .role(gpui::Role::Button)
                    .aria_label(title.clone())
                    .flex_1()
                    .min_w_0()
                    .gap(px(8.))
                    .cursor_pointer()
                    .tooltip(crate::ui::kit::tooltip::tooltip(
                        t("Return to the activity").into_owned(),
                    ))
                    .on_click(move |_, _, cx| go_to(&st, &room, cx))
                    .child(face(s, &a, 32.))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .w_full()
                                    .truncate()
                                    .text_size(px(13.))
                                    .line_height(px(17.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.fg_primary)
                                    .child(name_one(title)),
                            )
                            .children(so_far(&a.id).map(crate::ui::voice::preview::timer_text)),
                    ),
            )
            .children(stream::button(state, "activity-line-stream", 32., cx))
            .child(
                div()
                    .id("activity-line-leave")
                    .role(gpui::Role::Button)
                    .aria_label(sign_out.clone())
                    .flex_none()
                    .size(px(32.))
                    .rounded(px(8.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|d| d.bg(tok::fg_primary().opacity(0.06)))
                    .child(crate::ui::kit::icon("sign-out", 20., tok::fg_secondary()))
                    .tooltip(crate::ui::kit::tooltip::tooltip(sign_out))
                    .on_click(move |_, _, cx| leave(&st2, cx)),
            )
            .into_any_element(),
    )
}

/// To the room or chat of an activity
pub fn go_to(state: &Entity<AppState>, room: &str, cx: &mut App) {
    let route: Route = chat::route_of(state.read(cx), room);
    state.update(cx, |s, cx| s.navigate(route, cx));
}

/// At the end of a chat's row in the lists while somebody plays there: the
/// line icon alone, its name when the pointer rests on it
pub fn in_row(chat: &str) -> Option<AnyElement> {
    let name = ui(|u| {
        trial::near(u, chat)
            .filter(|a| chat::is_chat(a) && !a.people.is_empty())
            .map(name)
    })?;
    Some(
        div()
            .id(gpui::SharedString::from(format!("activity-row:{chat}")))
            .flex_none()
            .child(crate::ui::kit::icon(
                crate::ui::room_apps::SIGN,
                16.,
                tok::fg_muted(),
            ))
            .aria_label(name.clone())
            .tooltip(crate::ui::kit::tooltip::tooltip(name))
            .into_any_element(),
    )
}

/// Under a room's row in the channel list
pub fn under_room(room: &str) -> Option<AnyElement> {
    let name = runs_in(room)?;
    let rtl = crate::ui::is_rtl();
    Some(
        div()
            .min_w_0()
            .mx(px(8.))
            // level with the room's name
            .when(!rtl, |d| d.pl(px(36.)))
            .when(rtl, |d| d.pr(px(36.)))
            .mt(px(-4.))
            .truncate()
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(tok::fg_muted())
            .child(says_one(name))
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_began_when_its_id_was_made() {
        // a ULID's first ten letters are its time
        assert_eq!(began("01ARZ3NDEKTSV4RRFFQ69G5FAV"), Some(1469922850259));
        assert_eq!(began(""), None);
    }
}
