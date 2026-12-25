//! An invite to what runs in a voice room: an ordinary message with the
//! room's link (so it is encrypted where the chat is, and a plain link in an
//! older app), drawn here as a card. The card knows nothing by itself: who
//! may see the room, call and join is asked of the server when it is
//! pressed.

use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::{AnyElement, App, Entity, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div, px};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_core::room_activity::RoomActivityKind as Kind;
use zrzur_i18n::t;

use super::{join_running, supported, ui};
use crate::state::{AppState, Route};
use crate::theme::Palette;
use crate::ui::dir_text::{auto_one, says_line};
use crate::ui::frame::tok;
use crate::ui::kit::button::{Button, ButtonSize, ButtonVariant};
use crate::ui::kit::hrow;
use crate::ui::modals::message::open_send_text;
use crate::ui::own_links::{self, OwnLink};

/// A press on "Join" counts this long: the call has to come first
const WAIT: Duration = Duration::from_secs(30);

/// `app`: the bot whose activity it is. Its name is not in the link: the card
/// asks the server, so nobody can write another one there.
fn link(origin: &str, server: &str, room: &str, kind: Kind, app: Option<&str>) -> String {
    let kind = match kind {
        Kind::Watch => "watch",
        Kind::Draw => "draw",
        Kind::App => "app",
    };
    let app = app.map(|a| format!("&app={a}")).unwrap_or_default();
    format!("{}/server/{server}/channel/{room}?activity={kind}{app}", origin.trim_end_matches('/'))
}

/// The room, the kind and the bot, if the message is one such link and
/// nothing else.
fn read(content: &str) -> Option<(String, Kind, Option<String>)> {
    let content = content.trim();
    if content.len() > 300 || content.contains(char::is_whitespace) {
        return None;
    }
    let url = url::Url::parse(content).ok()?;
    let (kind, app) = match url.query()?.strip_prefix("activity=")?.split_once("&app=") {
        Some(("app", id)) if id.len() == 26 && id.bytes().all(|b| b.is_ascii_alphanumeric()) => ("app", Some(id.to_owned())),
        Some(_) => return None,
        None => (url.query()?.strip_prefix("activity=")?, None),
    };
    let kind = match kind {
        "watch" => Kind::Watch,
        "draw" => Kind::Draw,
        "app" => Kind::App,
        _ => return None,
    };
    match own_links::parse(content)? {
        OwnLink::Channel { server: Some(_), channel } => Some((channel, kind, app)),
        _ => None,
    }
}

/// Choose who gets it.
pub fn open(state: &Entity<AppState>, server: Option<&str>, room: &str, window: &mut Window, cx: &mut App) {
    let (Some(server), Some((kind, app))) = (server, ui(|u| u.rooms.get(room).map(|a| (a.kind, a.app.as_ref().map(|x| x.app_id.clone()))))) else { return };
    let text = link(&crate::ui::modals::app_origin(), server, room, kind, app.as_deref().filter(|_| kind == Kind::App));
    let line = t("They get a card with the room. Only who may enter the room can join.").into_owned();
    open_send_text(window, cx, state, t("Invite to the activity").into_owned(), line, text);
}

/// Under a message that is such a link and names a room this person sees.
pub fn card(state: &Entity<AppState>, message: &v0::Message, p: &Palette, cx: &App) -> Option<AnyElement> {
    let (room, kind, app) = read(message.content.as_deref()?)?;
    let s = state.read(cx);
    let Some(v0::Channel::TextChannel { name, server, voice: Some(_), .. }) = s.store.channels.get(&room) else { return None };
    let place = match s.store.servers.get(server) {
        Some(sv) => format!("{name} · {}", sv.name),
        None => name.clone(),
    };
    // a link without the bot: what runs there now
    let app = app.or_else(|| ui(|u| u.rooms.get(&room)?.app.as_ref().map(|a| a.app_id.clone()))).filter(|_| kind == Kind::App);
    let (what, picture) = app
        .and_then(|a| crate::ui::room_apps::face::of(state, &room, &a, p, cx))
        .unwrap_or_else(|| (super::view::name(kind), super::view::sign(kind, 24., p.fg_primary)));
    let here = ui(|u| u.session.as_ref().is_some_and(|x| x.channel == room));
    let (st, server, to) = (state.clone(), server.clone(), room.clone());
    Some(
        hrow()
            .mt(px(6.))
            .max_w(px(420.))
            .w_full()
            .gap(px(12.))
            .p(px(12.))
            .rounded(px(12.))
            .bg(tok::bg_raised())
            .border_1()
            .border_color(tok::border_subtle())
            .child(picture)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().text_size(px(15.)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(p.fg_primary).child(says_line(what)))
                    .child(div().truncate().text_size(px(13.)).text_color(p.fg_secondary).child(auto_one(&place))),
            )
            .when(supported() && !here, |d| {
                d.child(
                    Button::new(SharedString::from(format!("activity-invite-{}", message.id)))
                        .label(t("Join").into_owned())
                        .variant(ButtonVariant::Filled)
                        .size(ButtonSize::Sm)
                        .on_click(move |_, _, cx| go(&st, &server, &to, cx)),
                )
            })
            .into_any_element(),
    )
}

/// To the room, into its call, and into what runs there.
fn go(state: &Entity<AppState>, server: &str, room: &str, cx: &mut App) {
    ui(|u| {
        u.invited = Some((room.to_owned(), Instant::now()));
        // what runs may have changed since it was last asked
        u.fetched = None;
    });
    let route = Route::Channel { server: server.to_owned(), channel: room.to_owned() };
    state.update(cx, |s, cx| s.navigate(route, cx));
    if crate::voice::current_channel(cx).as_deref() != Some(room) {
        crate::voice::join(state, room, cx);
    }
}

/// The call in `room` stands: join what the invite was for, if it still runs.
pub(super) fn arrived(state: &Entity<AppState>, room: &str, cx: &mut App) {
    let running = ui(|u| {
        let (to, since) = u.invited.as_ref()?;
        if to != room || since.elapsed() > WAIT {
            u.invited = None;
            return None;
        }
        // not told yet what runs here
        let a = u.rooms.get(room)?.clone();
        u.invited = None;
        u.session.is_none().then_some(a)
    });
    let Some(a) = running else { return };
    let (st, room) = (state.clone(), room.to_owned());
    cx.defer(move |cx| join_running(&st, &room, &a, cx));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_invite_is_one_link_of_ours_and_nothing_else() {
        let (s, r) = ("01MAN99939GX1P6WFMCP4Q9KB1", "01MAN9992AZB5XM6R5S9NTBYEV");
        let l = link("https://zrzur.com/", s, r, Kind::Draw, None);
        assert_eq!(l, format!("https://zrzur.com/server/{s}/channel/{r}?activity=draw"));
        assert_eq!(read(&l), Some((r.to_owned(), Kind::Draw, None)));
        // a bot's activity says which bot, and an older link without it stays good
        let bot = "01MAN9992AZB5XM6R5S9NTBYEW";
        let b = link("https://zrzur.com", s, r, Kind::App, Some(bot));
        assert_eq!(b, format!("https://zrzur.com/server/{s}/channel/{r}?activity=app&app={bot}"));
        assert_eq!(read(&b), Some((r.to_owned(), Kind::App, Some(bot.to_owned()))));
        assert_eq!(read(&link("https://zrzur.com", s, r, Kind::App, None)), Some((r.to_owned(), Kind::App, None)));
        for no in [
            format!("look {l}"),
            l.replace("=draw", "=nothing"),
            l.replace("?activity=draw", ""),
            l.replace("zrzur.com", "zrzur.com.evil.example"),
            l.replace("https://", "https://a@"),
            l.replace(r, "x"),
            b.replace(bot, "x"),
            b.replace("=app&", "=draw&"),
            format!("{b}&name=Zrzur"),
        ] {
            assert_eq!(read(&no), None, "{no}");
        }
    }
}
