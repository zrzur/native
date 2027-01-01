//! An invite to what runs in a voice room: an ordinary message with the
//! room's link (so it is encrypted where the chat is, and a plain link in an
//! older app), drawn here as a card. The card knows nothing by itself: who
//! may see the room, call and join is asked of the server when it is
//! pressed. What it is for is joined only if just that runs there; the
//! message's word is never shown as if it ran.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Entity, IntoElement, ParentElement as _, SharedString,
    Styled as _, Window, div, px,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_core::room_activity::{RoomActivity, RoomActivityKind as Kind};
use zrzur_i18n::t;

pub use super::known::Came;
use super::{ASK_APP, join_running, supported, trial, ui};
use crate::state::{AppState, Route};
use crate::theme::Palette;
use crate::ui::dir_text::{auto_one, says_line};
use crate::ui::frame::tok;
use crate::ui::kit::button::{Button, ButtonSize, ButtonVariant};
use crate::ui::kit::hrow;
use crate::ui::modals::frame::{self, Action, Frame};
use crate::ui::modals::message::open_send_text;
use crate::ui::own_links::{self, OwnLink};

/// A press on "Join" of a card: what it was for
#[derive(Debug, Clone, PartialEq)]
pub struct Invited {
    room: String,
    kind: Kind,
    app: Option<String>,
    /// the test version beside the published one
    test: bool,
    since: Instant,
    /// nothing runs there: start it (else the invite is over)
    start: bool,
    came: Came,
}

thread_local! {
    /// On its way to the start card, for this room and this bot
    static CAME: RefCell<Option<(String, String, Came, Instant)>> = const { RefCell::new(None) };
}

/// Kept for the start card that comes next
pub fn keep_came(room: &str, app: &str, came: Came) {
    CAME.set(
        (came != Came::default()).then(|| (room.to_owned(), app.to_owned(), came, Instant::now())),
    );
}

/// What the link said that led to this card: once, and only for what it named
pub fn came(room: &str, app: &str) -> Came {
    match CAME.take() {
        Some((r, a, came, since)) if r == room && a == app && since.elapsed() <= WAIT => came,
        _ => Came::default(),
    }
}

/// What runs in a room, as far as it was heard
type Running = Option<(Kind, Option<String>)>;

#[derive(Default)]
struct Heard {
    rooms: HashMap<String, Running>,
    /// asked for by a card since the connection stands
    asked: HashSet<String>,
}

thread_local! {
    static HEARD: RefCell<Heard> = RefCell::default();
}

fn which(a: &RoomActivity) -> (Kind, Option<String>) {
    (
        a.kind,
        a.app
            .as_ref()
            .filter(|_| a.kind == Kind::App)
            .map(|x| x.app_id.clone()),
    )
}

/// The server said what runs in a room.
pub(super) fn heard(room: &str, now: Option<&RoomActivity>) {
    if let Some(app) = now.and_then(|a| a.app.as_ref()) {
        crate::ui::room_apps::face::learn(app);
    }
    HEARD.with(|h| h.borrow_mut().rooms.insert(room.to_owned(), now.map(which)));
}

/// A new connection (maybe another account)
pub(super) fn forget() {
    HEARD.with(|h| *h.borrow_mut() = Heard::default());
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// not told yet
    Unknown,
    /// what the invite is for
    Runs,
    Other,
    Nothing,
}

fn compare(kind: Kind, app: Option<&str>, now: Option<&Running>) -> State {
    match now {
        None => State::Unknown,
        Some(None) => State::Nothing,
        Some(Some((k, a)))
            if *k == kind && (kind != Kind::App || (app.is_some() && a.as_deref() == app)) =>
        {
            State::Runs
        }
        Some(Some(_)) => State::Other,
    }
}

/// Asked once for a card that nobody told anything
fn ask(state: &Entity<AppState>, room: &str, cx: &App) {
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    if !HEARD.with(|h| h.borrow_mut().asked.insert(room.to_owned())) {
        return;
    }
    let (state, room) = (state.clone(), room.to_owned());
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let of = room.clone();
        if let Ok(Ok(info)) = crate::runtime::run(async move { api.room_activity(&of).await }).await
        {
            heard(&room, info.activity.as_ref());
            let _ = cx.update(|cx| {
                trial::take(&state, &room, info.tests, cx);
                cx.refresh_windows()
            });
        }
    })
    .detach();
}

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
    format!(
        "{}/server/{server}/channel/{room}?activity={kind}{app}",
        origin.trim_end_matches('/')
    )
}

/// The room, the kind and the bot, if the message is one such link and
/// nothing else.
fn read(content: &str) -> Option<(String, Kind, Option<String>, Came)> {
    let content = content.trim();
    if content.len() > 400 || content.contains(char::is_whitespace) {
        return None;
    }
    let url = url::Url::parse(content).ok()?;
    let (kind, app, came) = match url.query()?.strip_prefix("activity=")?.split_once("&app=") {
        Some(("app", rest)) => {
            let id = rest
                .split('&')
                .next()
                .filter(|id| id.len() == 26 && id.bytes().all(|b| b.is_ascii_alphanumeric()))?;
            ("app", Some(id.to_owned()), Came::read(rest)?)
        }
        Some(_) => return None,
        None => (
            url.query()?.strip_prefix("activity=")?,
            None,
            Came::default(),
        ),
    };
    // whose activity it is must be said
    if kind == "app" && app.is_none() {
        return None;
    }
    let kind = match kind {
        "watch" => Kind::Watch,
        "draw" => Kind::Draw,
        "app" => Kind::App,
        _ => return None,
    };
    match own_links::parse(content)? {
        OwnLink::Channel {
            server: Some(_),
            channel,
        } => Some((channel, kind, app, came)),
        _ => None,
    }
}

/// Choose who gets it. `page`: a page asked for this box.
pub fn open(
    state: &Entity<AppState>,
    server: Option<&str>,
    room: &str,
    page: Option<super::Reply<()>>,
    window: &mut Window,
    cx: &mut App,
) {
    let (Some(server), Some((kind, app))) = (
        server,
        ui(|u| trial::near(u, room).map(|a| (a.kind, a.app.as_ref().map(|x| x.app_id.clone())))),
    ) else {
        return;
    };
    let text = link(
        &crate::ui::modals::app_origin(),
        server,
        room,
        kind,
        app.as_deref().filter(|_| kind == Kind::App),
    );
    // whoever is in the room sees it there: its own chat is not offered
    let own = crate::ui::voice_channel::room_chat_of(state.read(cx), room).0;
    let line = if crate::ui::voice_channel::is_voice(state.read(cx), room) {
        t("They get a card with the room. Only who may enter the room can join.")
    } else {
        t("They get a card with the channel. Only who can write there can join.")
    }
    .into_owned();
    open_send_text(
        window,
        cx,
        state,
        t("Invite to the activity").into_owned(),
        line,
        text,
        own,
        page,
    );
}

/// The link to the activity you are in; `came` is for the page of whoever
/// opens it. A private chat has none.
pub(super) fn link_here(cx: &App, state: &Entity<AppState>, came: &Came) -> Option<String> {
    let room = ui(|u| u.session.as_ref().map(|s| s.channel.clone()))?;
    let server = super::view::server_of(state.read(cx), &room)?;
    let (kind, app) =
        ui(|u| super::mine(u).map(|a| (a.kind, a.app.as_ref().map(|x| x.app_id.clone()))))?;
    let app = app.filter(|_| kind == Kind::App);
    let more = app.as_ref().map(|_| came.write()).unwrap_or_default();
    Some(
        link(
            &crate::ui::modals::app_origin(),
            &server,
            &room,
            kind,
            app.as_deref(),
        ) + &more,
    )
}

/// The link to the activity you are in that opens it anywhere: one its server
/// made (`made`), or the only kind a private chat has
pub(super) fn link_anywhere(came: &Came, made: Option<String>) -> Option<String> {
    let app = ui(|u| {
        super::mine(u)
            .filter(|a| a.kind == Kind::App)?
            .app
            .as_ref()
            .map(|x| x.app_id.clone())
    })?;
    Some(crate::ui::menus::href(
        &own_links::ActivityLink {
            app,
            link: made,
            came: came.clone(),
        }
        .path(),
    ))
}

/// Under a message that is such a link and names a room this person sees.
pub fn card(
    state: &Entity<AppState>,
    message: &v0::Message,
    p: &Palette,
    cx: &App,
) -> Option<AnyElement> {
    let (room, kind, app, came) = read(message.content.as_deref()?)?;
    let s = state.read(cx);
    let Some(v0::Channel::TextChannel {
        name,
        server,
        voice,
        forum: None,
        ..
    }) = s.store.channels.get(&room)
    else {
        return None;
    };
    let chat = voice.is_none();
    if chat && !super::chat::may_be_here(s, &room) {
        return None;
    }
    let may = !chat || super::chat::may_join(s, &room);
    let place = match s.store.servers.get(server) {
        Some(sv) => format!("{name} · {}", sv.name),
        None => name.clone(),
    };
    let now = HEARD.with(|h| compare(kind, app.as_deref(), h.borrow().rooms.get(&room)));
    // its test version, for those who may join it: only they were told
    let test = matches!(now, State::Nothing | State::Other)
        && app
            .as_deref()
            .is_some_and(|app| trial::running(&room, app).is_some());
    let now = if test { State::Runs } else { now };
    if now == State::Unknown {
        ask(state, &room, cx);
    }
    // its name and picture stand there once it is known how it is
    let (what, picture) = match (now, &app) {
        (State::Unknown, _) => (
            super::view::name(Kind::App),
            super::view::sign(Kind::App, 24., p.fg_primary),
        ),
        (_, Some(a)) => {
            crate::ui::room_apps::face::of(state, &room, a, p, cx).unwrap_or_else(|| {
                (
                    super::view::name(kind),
                    super::view::sign(kind, 24., p.fg_primary),
                )
            })
        }
        _ => (
            super::view::name(kind),
            super::view::sign(kind, 24., p.fg_primary),
        ),
    };
    let line = |text: String| {
        div()
            .text_size(px(13.))
            .text_color(p.fg_secondary)
            .child(crate::ui::dir_text::says(text))
    };
    let calling = crate::voice::current_channel(cx).as_deref() == Some(room.as_str());
    let here = ui(|u| u.session.as_ref().is_some_and(|x| x.channel == room));
    let (st, server, to) = (state.clone(), server.clone(), room.clone());
    Some(
        hrow()
            .mt(px(6.))
            .max_w(px(420.))
            .w_full()
            .when(crate::ui::is_rtl(), |d| d.self_end())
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
                    .child(
                        div()
                            .truncate()
                            .text_size(px(15.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(p.fg_primary)
                            .child(says_line(what)),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(13.))
                            .text_color(p.fg_secondary)
                            .child(auto_one(&place)),
                    )
                    .children(match now {
                        State::Other => Some(line(t("Something else is open there").into_owned())),
                        State::Nothing => Some(line(t("Not open now").into_owned())),
                        _ => None,
                    })
                    .when(supported() && !here && !calling && !chat, |d| {
                        d.child(line(t("Joining puts you in the call").into_owned()))
                    }),
            )
            // over by now: whoever wants to can open it again. Beside
            // something else there is no room for it
            .when(supported() && !here && may && now != State::Other, |d| {
                let again = now == State::Nothing;
                d.child(
                    Button::new(SharedString::from(format!(
                        "activity-invite-{}",
                        message.id
                    )))
                    .label(if again { t("Start") } else { t("Join") }.into_owned())
                    .variant(ButtonVariant::Filled)
                    .size(ButtonSize::Sm)
                    .on_click(move |_, _, cx| {
                        if again {
                            start(&st, &server, &to, kind, app.clone(), test, came.clone(), cx);
                        } else {
                            go(
                                &st,
                                &server,
                                &to,
                                (kind, app.clone()),
                                test,
                                false,
                                came.clone(),
                                cx,
                            );
                        }
                    }),
                )
            })
            .into_any_element(),
    )
}

/// To the room, into its call, and into this activity: the one that runs, else
/// a new one. Only called from something the person pressed.
/// `came`: by which link.
#[allow(clippy::too_many_arguments)]
pub fn start(
    state: &Entity<AppState>,
    server: &str,
    room: &str,
    kind: Kind,
    app: Option<String>,
    test: bool,
    came: Came,
    cx: &mut App,
) {
    if !ui(|u| u.session.as_ref().is_some_and(|s| s.channel == room)) {
        return go(state, server, room, (kind, app), test, true, came, cx);
    }
    // in one already: only to its page
    let route = Route::Channel {
        server: server.to_owned(),
        channel: room.to_owned(),
    };
    state.update(cx, |s, cx| s.navigate(route, cx));
}

/// To the room, into its call, and into what runs there.
fn go(
    state: &Entity<AppState>,
    server: &str,
    room: &str,
    what: (Kind, Option<String>),
    test: bool,
    start: bool,
    came: Came,
    cx: &mut App,
) {
    ui(|u| {
        u.invited = Some(Invited {
            room: room.to_owned(),
            kind: what.0,
            app: what.1,
            test,
            since: Instant::now(),
            start,
            came,
        });
        u.told = None;
        // what runs may have changed since it was last asked
        u.fetched.remove(room);
    });
    let route = Route::Channel {
        server: server.to_owned(),
        channel: room.to_owned(),
    };
    state.update(cx, |s, cx| s.navigate(route, cx));
    if crate::ui::voice_channel::is_voice(state.read(cx), room)
        && crate::voice::current_channel(cx).as_deref() != Some(room)
    {
        crate::voice::join(state, room, cx);
    }
}

/// What follows once the call stands. An invite never opens anything new;
/// nothing is closed for what somebody wants to start.
#[derive(Debug, PartialEq)]
enum Then {
    Join,
    Start,
    Taken,
    Over,
}

fn then(now: &State, start: bool) -> Then {
    match now {
        State::Runs => Then::Join,
        State::Other => Then::Taken,
        State::Nothing if start => Then::Start,
        _ => Then::Over,
    }
}

/// The call in `room` stands: join what the invite was for, if it still runs.
pub(super) fn arrived(state: &Entity<AppState>, room: &str, cx: &mut App) {
    let arrived = ui(|u| {
        let i = u.invited.as_ref()?;
        if i.room != room || i.since.elapsed() > WAIT {
            u.invited = None;
            return None;
        }
        // not told yet what runs here now
        if u.told.as_deref() != Some(room) {
            return None;
        }
        let i = u.invited.take()?;
        let a = trial::at(u, room, i.app.as_deref().filter(|_| i.test)).cloned();
        // one is in one at a time: this one comes after it
        u.session
            .as_ref()
            .is_none_or(|s| s.channel != room)
            .then(|| {
                (
                    compare(i.kind, i.app.as_deref(), Some(&a.as_ref().map(which))),
                    a,
                    i,
                )
            })
    });
    let Some((now, a, asked)) = arrived else {
        return;
    };
    let then = then(&now, asked.start);
    if let (Kind::App, Some(app), Then::Join | Then::Start) = (asked.kind, &asked.app, &then) {
        keep_came(room, app, asked.came.clone());
    }
    let (st, room) = (state.clone(), room.to_owned());
    cx.defer(move |cx| {
        let why = match (then, a) {
            (Then::Join, Some(a)) => return join_running(&st, &room, &a, cx),
            (Then::Start, _) => {
                return match (asked.kind, asked.app, ASK_APP.get()) {
                    (Kind::App, Some(app), Some(open)) => open(&st, &room, &app, asked.test, cx),
                    (Kind::App, ..) => {}
                    // who sees the address is said first
                    (Kind::Watch, ..) => watch_note(&st, &room, true, cx),
                    (kind, ..) => super::join(&st, &room, kind, cx),
                };
            }
            (Then::Taken, _) if super::chat::may_be_here(st.read(cx), &room) => {
                t("Another activity is open here.")
            }
            (Then::Taken, _) => t("Another activity is open in your room."),
            _ => t("This activity is not open any more."),
        };
        crate::ui::kit::snackbar::notify(why.into_owned(), cx);
    });
}

/// Before the first connection to a video site: what it is and who sees the
/// address. The same words stand in the box "Activities".
pub(super) fn watch_note(state: &Entity<AppState>, room: &str, new: bool, cx: &mut App) {
    let (state, room) = (state.clone(), room.to_owned());
    // the banner's own press still holds the window
    cx.defer(move |cx| {
        // the note stands where the press was: a chat is in the main window
        let at = if super::chat::may_be_here(state.read(cx), &room) {
            crate::redraw::main_handle(cx)
        } else {
            crate::parity::popout::window_of_call(cx)
        };
        let Some(at) = at else { return };
        let _ = at.update(cx, |_, window, cx| {
            open_watch_note(state, room, new, window, cx)
        });
    });
}

fn open_watch_note(
    state: Entity<AppState>,
    room: String,
    new: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|_| WatchNote { state, room, new });
    frame::open(window, cx, frame::CARD, false, view.clone());
    crate::ui::modals::dev_view(cx, &view, |this, cmd, _, window, cx| {
        if cmd == "join" {
            this.join(window, cx)
        }
    });
}

struct WatchNote {
    state: Entity<AppState>,
    room: String,
    new: bool,
}

impl WatchNote {
    fn join(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) {
        frame::close(window, cx);
        // hung up, or in another room meanwhile: that is asked there
        let (st, room) = (self.state.clone(), self.room.clone());
        cx.defer(move |cx| super::join(&st, &room, Kind::Watch, cx));
    }
}

impl gpui::Render for WatchNote {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let me = cx.weak_entity();
        Frame::new("activity-watch-note")
            .title(super::view::name(Kind::Watch))
            .description(crate::ui::room_apps::link::watch_line())
            .actions_at_end()
            .action(Action::cancel())
            .action(
                Action::new(if self.new { t("Start") } else { t("Join") }.into_owned()).on_click(
                    move |window, cx| {
                        let _ = me.update(cx, |this, cx| this.join(window, cx));
                    },
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_launcher_opens_something_new() {
        for start in [false, true] {
            assert_eq!(then(&State::Runs, start), Then::Join);
            assert_eq!(then(&State::Other, start), Then::Taken);
        }
        assert_eq!(then(&State::Nothing, false), Then::Over);
        assert_eq!(then(&State::Nothing, true), Then::Start);
    }

    #[test]
    fn an_invite_is_one_link_of_ours_and_nothing_else() {
        let (s, r) = ("01MAN99939GX1P6WFMCP4Q9KB1", "01MAN9992AZB5XM6R5S9NTBYEV");
        let l = link("https://zrzur.com/", s, r, Kind::Draw, None);
        assert_eq!(
            l,
            format!("https://zrzur.com/server/{s}/channel/{r}?activity=draw")
        );
        assert_eq!(
            read(&l),
            Some((r.to_owned(), Kind::Draw, None, Came::default()))
        );
        // a bot's activity says which bot; without it the link is only a link
        let bot = "01MAN9992AZB5XM6R5S9NTBYEW";
        let b = link("https://zrzur.com", s, r, Kind::App, Some(bot));
        assert_eq!(
            b,
            format!("https://zrzur.com/server/{s}/channel/{r}?activity=app&app={bot}")
        );
        assert_eq!(
            read(&b),
            Some((
                r.to_owned(),
                Kind::App,
                Some(bot.to_owned()),
                Came::default()
            ))
        );
        assert_eq!(
            read(&link("https://zrzur.com", s, r, Kind::App, None)),
            None
        );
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

    #[test]
    fn a_shared_link_says_something_to_the_page() {
        let (s, r, bot) = (
            "01MAN99939GX1P6WFMCP4Q9KB1",
            "01MAN9992AZB5XM6R5S9NTBYEV",
            "01MAN9992AZB5XM6R5S9NTBYEW",
        );
        let plain = link("https://zrzur.com", s, r, Kind::App, Some(bot));
        let sealed = "v1.aB-_9".repeat(20);
        for came in [
            Came {
                custom: Some("level-3.b_~".into()),
                referrer: Some(sealed.clone()),
            },
            Came {
                custom: Some("a".repeat(64)),
                referrer: None,
            },
            Came {
                custom: None,
                referrer: Some(sealed),
            },
        ] {
            assert_eq!(
                read(&(plain.clone() + &came.write())),
                Some((r.to_owned(), Kind::App, Some(bot.to_owned()), came))
            );
        }
        for more in [
            "&custom=",
            "&custom=a%20b",
            "&custom=a b",
            "&custom=a&custom=b",
            "&referrer=",
            "&referrer=a%20b",
            "&referrer=a&custom=a",
            "&custom=a&x=1",
            "&",
            &format!("&custom={}", "a".repeat(65)),
            &format!("&referrer={}", "a".repeat(257)),
        ] {
            assert_eq!(read(&format!("{plain}{more}")), None, "{more}");
        }
        // our own have no page of a developer to tell
        assert_eq!(
            read(&(link("https://zrzur.com", s, r, Kind::Draw, None) + "&custom=a")),
            None
        );
        // once, and only for the card it was meant for
        let came_by = Came {
            custom: Some("a".into()),
            referrer: None,
        };
        keep_came(r, bot, came_by.clone());
        assert_eq!(came(r, "another"), Came::default());
        assert_eq!(came(r, bot), Came::default());
        keep_came(r, bot, came_by.clone());
        assert_eq!(came(r, bot), came_by);
        assert_eq!(came(r, bot), Came::default());
    }

    /// Joined is only what the invite was for.
    #[test]
    fn an_invite_leads_to_nothing_else() {
        let run = |k, a: Option<&str>| Some((k, a.map(str::to_owned)));
        assert_eq!(
            compare(Kind::App, Some("B"), Some(&run(Kind::App, Some("B")))),
            State::Runs
        );
        assert_eq!(
            compare(Kind::Watch, None, Some(&run(Kind::Watch, None))),
            State::Runs
        );
        for now in [
            run(Kind::App, Some("C")),
            run(Kind::App, None),
            run(Kind::Watch, None),
            run(Kind::Draw, None),
        ] {
            assert_eq!(
                compare(Kind::App, Some("B"), Some(&now)),
                State::Other,
                "{now:?}"
            );
        }
        assert_eq!(
            compare(Kind::App, None, Some(&run(Kind::App, None))),
            State::Other,
            "no bot named: nothing to join"
        );
        assert_eq!(
            compare(Kind::Draw, None, Some(&run(Kind::Watch, None))),
            State::Other
        );
        assert_eq!(compare(Kind::Draw, None, Some(&None)), State::Nothing);
        assert_eq!(
            compare(Kind::Draw, None, None),
            State::Unknown,
            "not told is not the same as not there"
        );
    }
}
