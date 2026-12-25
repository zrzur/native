//! The button beside the emoji one: everything the person may start here. A
//! panel like the media picker's: activities as cards (our own first), then
//! the bots of this server or chat with their commands. It asks the server
//! when it opens and keeps nothing once it is closed.

use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Window, deferred, div, px,
};
use gpui_component::Sizable as _;
use gpui_component::input::{Escape, Input, InputEvent, InputState, MoveDown, MoveLeft, MoveRight, MoveUp};
use gpui_component::v_flex;
use zrzur_core::models::{ApplicationCommand, Channel, CommandApplication};
use zrzur_core::room_activity::RoomActivityKind as Kind;
use zrzur_core::room_app::{RoomAppCard, RoomAppList};
use zrzur_i18n::{t, t_args};

use super::{SIGN, any_allowed, call, cover, link, people, picker, room_allows, test_mark};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::activity::{self, joined};
use crate::ui::chat::tokens;
use crate::ui::dir_text::{name_one, says, says_one};
use crate::ui::interactions::{self, picker as commands};
use crate::ui::kit::hrow;
use crate::ui::messages::media_picker::{HEIGHT, WIDTH, picker_state};
use crate::ui::{colors, is_rtl};

/// Between the panel's edge and what is in it
const IN: f32 = 8.;
const GAP: f32 = 8.;
const CARD: f32 = (WIDTH - 2. - 2. * IN - GAP) / 2.;

#[derive(Default)]
struct Shown {
    open: Option<(String, Entity<Launcher>)>,
    closed: Option<Instant>,
}
impl gpui::Global for Shown {}

/// Something could be started there. A person's chat has no apps, and a
/// server always may.
pub fn offers(s: &AppState, channel: &str) -> bool {
    interactions::commands_key(s, channel).is_some()
}

/// The words on the button
pub fn label(s: &AppState, channel: &str) -> String {
    if server_of(s, channel).is_some_and(|sv| !rooms(s, &sv).is_empty()) { t("Activities and apps") } else { t("Apps") }.into_owned()
}

pub fn is_open(channel: &str, cx: &App) -> bool {
    cx.try_global::<Shown>().and_then(|s| s.open.as_ref()).is_some_and(|(c, _)| c == channel)
}

/// `back`: the message box, which gets the keys again
pub fn toggle(state: &Entity<AppState>, channel: &str, back: FocusHandle, window: &mut Window, cx: &mut App) {
    if is_open(channel, cx) {
        return close(window, cx);
    }
    // the press outside that just closed it was on this button
    if cx.default_global::<Shown>().closed.is_some_and(|at| at.elapsed() < Duration::from_millis(250)) {
        return;
    }
    let (st, ch) = (state.clone(), channel.to_owned());
    let view = cx.new(|cx| Launcher::new(st, ch, back, window, cx));
    crate::ui::modals::dev_view(cx, &view, Launcher::dev);
    cx.global_mut::<Shown>().open = Some((channel.to_owned(), view));
    cx.refresh_windows();
}

/// Goes with all it held
fn close(window: &mut Window, cx: &mut App) {
    let shown = cx.default_global::<Shown>();
    if let Some((_, view)) = shown.open.take() {
        shown.closed = Some(Instant::now());
        // closed from inside one of its own events
        cx.defer(move |_| drop(view.clone()));
        let _ = window;
    }
    cx.refresh_windows();
}

/// The panel over the message box, at its end, when it is open for `channel`
pub fn overlay(channel: &str, cx: &App) -> Option<AnyElement> {
    let (open, view) = cx.try_global::<Shown>()?.open.as_ref()?;
    (open == channel).then(|| {
        deferred(div().absolute().bottom_full().mb_2().map(|d| if is_rtl() { d.left(px(12.)) } else { d.right(px(12.)) }).child(crate::ui::kit::presence::css_once(
            div().relative().child(view.clone()),
            ("launcher-pop", view.entity_id().as_u64() as usize),
            160,
            crate::ui::kit::presence::Curve::Standard,
            |d, t| d.opacity(t).top(px(7.6 * (1. - t))),
        )))
        .with_priority(1)
        .into_any_element()
    })
}

fn server_of(s: &AppState, channel: &str) -> Option<String> {
    match s.store.channels.get(channel)? {
        Channel::TextChannel { server, .. } => Some(server.clone()),
        _ => None,
    }
}

/// The voice rooms of the server where something may be opened and that the
/// person may join, as the server orders them
fn rooms(s: &AppState, server: &str) -> Vec<String> {
    let Some(sv) = s.store.servers.get(server) else { return vec![] };
    let may = |c: &&String| {
        crate::ui::voice_channel::is_voice(s, c)
            && any_allowed(s, c)
            && !crate::ui::voice::stage::is_stage(s, c)
            && zrzur_core::permissions::can(&s.store, c, zrzur_core::permissions::Permission::Connect)
    };
    sv.channels.iter().filter(may).cloned().collect()
}

/// What is asked for in which room: the one of the call, else one where it
/// runs, else the only one; `None`: the person chooses
fn room_for(rooms: &[String], call: Option<&str>, runs: &[String]) -> Option<String> {
    let only = |l: &[String]| match l {
        [one] => Some(one.clone()),
        _ => None,
    };
    call.filter(|c| rooms.iter().any(|r| r == c)).map(str::to_owned).or_else(|| only(runs)).or_else(|| only(rooms))
}

/// Where the arrows go: `cards` stand in rows of two, `lines` below them
fn step(at: usize, cards: usize, lines: usize, key: &str, rtl: bool) -> usize {
    let last = (cards + lines).saturating_sub(1);
    let to = match key {
        "down" if at + 2 < cards => at + 2,
        "down" if at < cards && at / 2 < (cards - 1) / 2 => cards - 1,
        "down" if at < cards => cards,
        "down" => at + 1,
        "up" if at > cards => at - 1,
        "up" if at == cards && cards > 0 => (cards - 1) / 2 * 2,
        "up" if at >= 2 => at - 2,
        "left" | "right" if at < cards => {
            if (key == "right") != rtl { (at + 1).min(cards - 1) } else { at.saturating_sub(1) }
        }
        _ => at,
    };
    // nothing below the last row of cards
    if to > last { at } else { to }
}

#[derive(Clone, PartialEq, Eq)]
enum Page {
    All,
    /// commands of this bot
    Bot(String),
    /// the voice room for this activity
    Room(String),
}

/// Something that can be chosen
#[derive(Clone)]
enum Item {
    Own(Kind),
    App(Box<RoomAppCard>),
    Bot(CommandApplication, usize),
    Command(Box<ApplicationCommand>),
    /// a voice room, its name and how many play there now
    Room(String, String, Option<usize>),
}

impl Item {
    fn is_card(&self) -> bool {
        matches!(self, Item::Own(_) | Item::App(_))
    }
}

pub struct Launcher {
    state: Entity<AppState>,
    channel: String,
    back: FocusHandle,
    list: RoomAppList,
    own: Vec<Kind>,
    /// answers still on their way
    waits: usize,
    failed: bool,
    search: Entity<InputState>,
    page: Page,
    at: usize,
    scroll: ScrollHandle,
    /// a key moved: what is chosen comes into view
    follow: bool,
    _subs: Vec<Subscription>,
}

impl Launcher {
    fn new(state: Entity<AppState>, channel: String, back: FocusHandle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let words = if server_of(state.read(cx), &channel).is_some_and(|sv| !rooms(state.read(cx), &sv).is_empty()) { t("Search activities and apps") } else { t("Search apps") };
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(words.into_owned()));
        let mut subs = vec![cx.subscribe_in(&search, window, |this: &mut Self, _, e: &InputEvent, window, cx| match e {
            InputEvent::Change => {
                this.at = 0;
                this.scroll.set_offset(gpui::point(px(0.), px(0.)));
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                let item = this.items(cx).into_iter().nth(this.at);
                if let Some(item) = item {
                    this.choose(item, window, cx);
                }
            }
            _ => {}
        })];
        // what runs in the room may change while it is open
        subs.extend(crate::voice::get(cx).map(|call| cx.observe(&call, |_, _, cx| cx.notify())));
        search.update(cx, |s, cx| s.focus(window, cx));
        let mut this = Self {
            state, channel, back, list: RoomAppList::default(), own: vec![], waits: 0, failed: false, search, page: Page::All, at: 0, scroll: ScrollHandle::new(), follow: false, _subs: subs,
        };
        this.load(window, cx);
        this
    }

    fn server(&self, cx: &App) -> Option<String> {
        server_of(self.state.read(cx), &self.channel)
    }

    fn rooms(&self, cx: &App) -> Vec<String> {
        self.server(cx).map(|sv| rooms(self.state.read(cx), &sv)).unwrap_or_default()
    }

    /// The call's room, if it is one of this server
    fn call(&self, rooms: &[String], cx: &App) -> Option<String> {
        crate::voice::current_channel(cx).filter(|c| rooms.contains(c))
    }

    /// What may be opened is the same in every room of a server but for the
    /// room's own age and people: one is asked, the call's before others
    fn load(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.failed = false;
        commands::apps_again(&self.state.clone(), &self.channel.clone(), cx);
        #[cfg(debug_assertions)]
        if let Some(l) = super::dev::list() {
            self.own = if l.apps.is_empty() { vec![] } else { vec![Kind::Watch, Kind::Draw] };
            self.list = l;
            return;
        }
        let rooms = self.rooms(cx);
        let Some(room) = self.call(&rooms, cx).or_else(|| rooms.first().cloned()) else { return };
        let (bots, own) = {
            let s = self.state.read(cx);
            (room_allows(s, &room), joined::may_run(s, &room))
        };
        let state = self.state.clone();
        self.waits = usize::from(bots) + usize::from(own);
        if own {
            let room = room.clone();
            call(&state, window, cx, move |api| async move { api.room_activity(&room).await }, |this: &mut Self, r, _, cx| {
                this.waits -= 1;
                match r {
                    Ok(info) => this.own = info.available.into_iter().filter(|k| *k != Kind::App).collect(),
                    Err(_) => this.failed = true,
                }
                cx.notify();
            });
        }
        if bots {
            call(&state, window, cx, move |api| async move { api.room_apps(&room).await }, |this: &mut Self, r, _, cx| {
                this.waits -= 1;
                match r {
                    Ok(l) => this.list = l,
                    Err(_) => this.failed = true,
                }
                cx.notify();
            });
        }
    }

    /// Rooms where this activity is open, as far as it was told
    fn runs(&self, id: &str, rooms: &[String]) -> Vec<(String, usize)> {
        rooms.iter().filter_map(|r| joined::running(r).filter(|a| a.0 == id).map(|a| (r.clone(), a.2))).collect()
    }

    fn words(&self, cx: &App) -> String {
        self.search.read(cx).value().trim().to_lowercase()
    }

    /// Everything on this page, in the order it is shown
    fn items(&self, cx: &mut Context<Self>) -> Vec<Item> {
        let words = self.words(cx);
        let has = |s: &str| words.is_empty() || s.to_lowercase().contains(&words);
        let mut bots = || commands::apps_here(&self.state.clone(), &self.channel.clone(), cx).and_then(Result::ok).unwrap_or_default();
        match &self.page {
            Page::All => {
                let mut out: Vec<Item> = link::own_of(&self.own).into_iter().filter(|o| has(&o.name) || has(&o.line)).map(|o| Item::Own(o.kind)).collect();
                out.extend(picker::found(&self.list, &words).into_iter().cloned().map(|a| Item::App(Box::new(a))));
                // a bot is found by its commands as well
                out.extend(bots().into_iter().filter(|(a, c)| has(&commands::app_name(a)) || c.iter().any(|c| has(&commands::words_of(c).0))).map(|(a, c)| Item::Bot(a, c.len())));
                out
            }
            Page::Bot(id) => bots()
                .into_iter()
                .find(|(a, _)| a.id == *id)
                .map(|(_, c)| c)
                .unwrap_or_default()
                .into_iter()
                .filter(|c| {
                    let (name, line) = commands::words_of(c);
                    has(name.as_str()) || has(line.as_str())
                })
                .map(|c| Item::Command(Box::new(c)))
                .collect(),
            Page::Room(what) => {
                let rooms = self.rooms(cx);
                let s = self.state.read(cx);
                let mut out: Vec<_> = rooms
                    .iter()
                    .filter_map(|r| match s.store.channels.get(r) {
                        Some(Channel::TextChannel { name, .. }) if has(name) => Some((r.clone(), name.clone(), joined::running(r).filter(|a| a.0 == *what).map(|a| a.2))),
                        _ => None,
                    })
                    .collect();
                out.sort_by_key(|r| r.2.is_none());
                out.into_iter().map(|(id, name, n)| Item::Room(id, name, n)).collect()
            }
        }
    }

    fn turn_to(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.page = page;
        self.at = 0;
        self.search.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
        self.scroll.set_offset(gpui::point(px(0.), px(0.)));
        cx.notify();
    }

    /// Escape: back to the whole list, then away
    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::All {
            return self.turn_to(Page::All, window, cx);
        }
        self.away(window, cx);
    }

    fn away(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.back, cx);
        close(window, cx);
    }

    fn choose(&mut self, item: Item, window: &mut Window, cx: &mut Context<Self>) {
        match item {
            Item::Own(k) => self.start(k.path().to_owned(), window, cx),
            Item::App(a) => self.start(a.app_id.clone(), window, cx),
            Item::Bot(a, _) => self.turn_to(Page::Bot(a.id), window, cx),
            Item::Command(c) => {
                // as a command pressed in a message: this chat's box takes it
                interactions::request_command(&c.id, &c.name);
                self.away(window, cx);
            }
            Item::Room(room, ..) => {
                if let Page::Room(what) = self.page.clone() {
                    self.go(&room, &what, window, cx);
                }
            }
        }
    }

    fn start(&mut self, what: String, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(debug_assertions)]
        if super::dev::on() {
            self.away(window, cx);
            return super::launch(&self.state, &what, cx);
        }
        let rooms = self.rooms(cx);
        let runs: Vec<_> = self.runs(&what, &rooms).into_iter().map(|r| r.0).collect();
        match room_for(&rooms, self.call(&rooms, cx).as_deref(), &runs) {
            Some(room) => self.go(&room, &what, window, cx),
            None => self.turn_to(Page::Room(what), window, cx),
        }
    }

    /// To that room, into its call, and the start card there
    fn go(&mut self, room: &str, what: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(server) = self.server(cx) else { return };
        let own = [Kind::Watch, Kind::Draw].into_iter().find(|k| k.path() == what);
        let app = own.is_none().then(|| what.to_owned());
        let (state, room) = (self.state.clone(), room.to_owned());
        self.away(window, cx);
        cx.defer(move |cx| activity::start(&state, &server, &room, own.unwrap_or(Kind::App), app, cx));
    }

    /// `search <words>`, `key <up|down|left|right|enter|escape>`, `choose <n>`
    fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match (cmd, arg) {
            ("search", words) => self.search.update(cx, |s, cx| s.set_value(words.to_owned(), window, cx)),
            ("key", "escape") => self.leave(window, cx),
            ("key", key) if key != "enter" => self.move_on(key, cx),
            _ => {
                let n = arg.parse().unwrap_or(self.at);
                if let Some(item) = self.items(cx).into_iter().nth(n) {
                    self.choose(item, window, cx);
                }
            }
        }
        cx.notify();
    }

    fn move_on(&mut self, key: &str, cx: &mut Context<Self>) {
        let items = self.items(cx);
        let cards = items.iter().filter(|i| i.is_card()).count();
        self.at = step(self.at, cards, items.len() - cards, key, is_rtl());
        self.follow = true;
        cx.notify();
    }
}

impl Launcher {
    /// What a card or a line does when it is pressed or pointed at
    fn wire(&self, d: gpui::Stateful<gpui::Div>, i: usize, item: Item, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let me = cx.weak_entity();
        let over = me.clone();
        d.cursor_pointer()
            .on_mouse_move(move |_, _, cx| {
                let _ = over.update(cx, |this, cx| {
                    if this.at != i {
                        this.at = i;
                        cx.notify();
                    }
                });
            })
            .on_click(move |_, window, cx| {
                let _ = me.update(cx, |this, cx| this.choose(item.clone(), window, cx));
            })
    }

    fn card(&self, i: usize, item: &Item, rooms: &[String], p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let s = self.state.read(cx);
        let (w, h) = (CARD - 14., (CARD - 14.) * 9. / 16.);
        let (id, name, line, picture, test) = match item {
            Item::Own(k) => {
                let o = link::own_of(&[*k]).pop();
                let (name, line) = o.map(|o| (o.name, o.short)).unwrap_or_default();
                (k.path().to_owned(), name, line, super::own_cover(*k, w, h), false)
            }
            Item::App(a) => {
                let line = if a.description.is_empty() { people(a.max_people) } else { a.description.clone() };
                (a.app_id.clone(), a.name.clone(), line, cover(s, a.cover.as_ref(), &a.app_id, w, h), a.test)
            }
            _ => return div().into_any_element(),
        };
        let playing: usize = self.runs(&id, rooms).iter().map(|r| r.1).sum();
        // made-up answers say it themselves
        let playing = if playing == 0 { picker::running(&self.list).filter(|r| r.0 == id).map_or(0, |r| r.2) } else { playing };
        let on = self.at == i;
        let below = if playing > 0 {
            hrow()
                .w_full()
                .gap(px(6.))
                .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(p.link).child(says_one(t("Join"))))
                .child(div().min_w_0().truncate().child(says_one(t_args("{0} playing now", &[("0", (playing as i64).into())]))))
        } else {
            hrow().w_full().child(div().w_full().truncate().child(says_one(line)))
        };
        let card = v_flex()
            .id(SharedString::from(format!("launcher-{id}")))
            .role(gpui::Role::Button)
            .aria_label(name.clone())
            .w(px(CARD))
            .flex_none()
            .p(px(6.))
            .gap(px(6.))
            .rounded(px(crate::ui::kit::shape::card()))
            .border_1()
            .border_color(if on { p.accent } else { tokens::box_border() })
            .bg(tokens::box_bg())
            .child(picture)
            .child(
                v_flex()
                    .w_full()
                    .px(px(2.))
                    .child(
                        hrow()
                            .w_full()
                            .gap(px(6.))
                            .child(div().flex_1().min_w_0().truncate().text_size(px(14.)).line_height(px(20.)).font_weight(FontWeight::SEMIBOLD).text_color(p.fg_primary).child(name_one(name)))
                            .when(test, |d| d.child(test_mark(p))),
                    )
                    .child(div().w_full().text_size(px(12.)).line_height(px(17.)).text_color(p.fg_secondary).child(below)),
            );
        self.wire(card, i, item.clone(), cx).into_any_element()
    }

    fn row(&self, i: usize, item: &Item, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let on = self.at == i;
        let s = self.state.read(cx);
        let words = |name: AnyElement, line: String| {
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().w_full().truncate().text_size(px(14.)).line_height(px(20.)).font_weight(FontWeight::SEMIBOLD).text_color(p.fg_primary).child(name))
                .when(!line.is_empty(), |d| d.child(div().w_full().truncate().text_size(px(12.)).line_height(px(17.)).text_color(p.fg_secondary).child(says_one(line))))
        };
        let row = match item {
            Item::Bot(a, n) => commands::command_row(SharedString::from(format!("launcher-bot-{}", a.id)), on)
                .aria_label(commands::app_name(a))
                .child(commands::app_avatar(s, Some(a), 32., p))
                .child(words(name_one(commands::app_name(a)).into_any_element(), t_args("Commands: {0}", &[("0", (*n as i64).into())])))
                .child(crate::ui::kit::icon(if is_rtl() { "caret-left" } else { "caret-right" }, 16., p.fg_muted)),
            Item::Command(c) => {
                let (name, line) = commands::words_of(c);
                commands::command_row(SharedString::from(format!("launcher-command-{}", c.id)), on).aria_label(name.clone()).child(commands::command_text(format!("/{name}"), Some(line)))
            }
            Item::Room(id, name, n) => commands::command_row(SharedString::from(format!("launcher-room-{id}")), on)
                .aria_label(name.clone())
                .child(crate::ui::kit::icon("speaker-high", 20., p.fg_secondary))
                .child(words(name_one(name.clone()).into_any_element(), n.map(|n| t_args("{0} playing now", &[("0", (n as i64).into())])).unwrap_or_default()))
                .when(n.is_some(), |d| d.child(div().flex_none().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(p.link).child(says_one(t("Join"))))),
            _ => return div().into_any_element(),
        };
        self.wire(row.role(gpui::Role::Button), i, item.clone(), cx).into_any_element()
    }

    /// The name of the page over what is on it
    fn title(&self, cx: &mut Context<Self>) -> Option<String> {
        match &self.page {
            Page::All => None,
            Page::Room(_) => Some(t("Choose a voice room").into_owned()),
            Page::Bot(id) => {
                let bots = commands::apps_here(&self.state.clone(), &self.channel.clone(), cx).and_then(Result::ok).unwrap_or_default();
                bots.iter().find(|(a, _)| a.id == *id).map(|(a, _)| commands::app_name(a))
            }
        }
    }
}

impl Render for Launcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let me = cx.weak_entity();
        let items = self.items(cx);
        self.at = self.at.min(items.len().saturating_sub(1));
        let cards = items.iter().filter(|i| i.is_card()).count();
        let rooms = self.rooms(cx);
        let apps = commands::apps_here(&self.state.clone(), &self.channel.clone(), cx);
        let all = self.page == Page::All;
        let searching = !self.words(cx).is_empty();
        let heading = |text: String| div().w_full().px(px(4.)).pt(px(8.)).pb(px(4.)).text_size(px(13.)).line_height(px(18.)).font_weight(FontWeight::SEMIBOLD).text_color(p.fg_secondary).child(says(text)).into_any_element();

        // each a child of the scroll, so that it finds the chosen one
        let mut body: Vec<AnyElement> = vec![];
        let mut chosen = 0;
        if let Some(name) = self.title(cx) {
            body.push(heading(name));
        }
        if all && cards > 0 {
            body.push(heading(t("Activities").into_owned()));
        }
        for row in 0..cards.div_ceil(2) {
            let mut two = hrow().w_full().gap(px(GAP)).pb(px(GAP)).items_start();
            for i in row * 2..(row * 2 + 2).min(cards) {
                if i == self.at {
                    chosen = body.len();
                }
                two = two.child(self.card(i, &items[i], &rooms, &p, cx));
            }
            body.push(two.into_any_element());
        }
        if all && self.waits > 0 && !searching {
            let cell = |i: usize| crate::ui::kit::skeleton::pulse_with(div().w(px(CARD)).h(px(136.)).rounded(px(crate::ui::kit::shape::card())).bg(p.boxed), SharedString::from(format!("launcher-wait-{i}")), 2400, 0.35);
            body.push(hrow().w_full().gap(px(GAP)).pt(px(4.)).pb(px(GAP)).child(cell(0)).child(cell(1)).into_any_element());
        }
        if all && items.len() > cards {
            body.push(heading(t("Apps").into_owned()));
        }
        for (i, item) in items.iter().enumerate().skip(cards) {
            if i == self.at {
                chosen = body.len();
            }
            body.push(self.row(i, item, &p, cx));
        }
        let waits = self.waits > 0 || apps.is_none();
        if all && apps.is_none() && !searching {
            let cell = |i: usize| crate::ui::kit::skeleton::pulse_with(div().w_full().h(px(40.)).mb(px(6.)).rounded(px(6.)).bg(p.boxed), SharedString::from(format!("launcher-wait-bot-{i}")), 2400, 0.35);
            body.push(v_flex().w_full().pt(px(4.)).child(cell(0)).child(cell(1)).into_any_element());
        }
        let failed = self.failed || matches!(apps, Some(Err(())));
        if all && failed && !waits {
            let me = me.clone();
            let again = div()
                .id("launcher-again")
                .px(px(14.))
                .py(px(8.))
                .rounded(px(crate::ui::kit::shape::field()))
                .bg(tokens::accent_fill())
                .text_color(gpui::white())
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .child(says_one(t("Try again")))
                .on_click(move |_, window, cx| {
                    let _ = me.update(cx, |this, cx| {
                        this.load(window, cx);
                        cx.notify();
                    });
                });
            body.push(picker_state(SIGN, t("Something went wrong.").into_owned(), None, Some(again.into_any_element()), &p));
        } else if items.is_empty() && !waits {
            let text = if searching { t("Nothing found") } else { t("Nothing to start here yet") };
            body.push(picker_state(SIGN, text.into_owned(), None, None, &p));
        }
        if std::mem::take(&mut self.follow) {
            // the first row shows its heading as well
            self.scroll.scroll_to_item(if chosen <= 1 { 0 } else { chosen });
        }

        let focused = self.search.read(cx).focus_handle(cx).is_focused(window);
        let start: AnyElement = if all {
            crate::ui::menus::icons::icon("magnifying-glass", 18., p.fg_muted).into_any_element()
        } else {
            let me = me.clone();
            div()
                .id("launcher-back")
                .size(px(28.))
                .flex_none()
                .rounded(px(5.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|d| d.bg(p.boxed))
                .child(crate::ui::menus::icons::icon(if is_rtl() { "arrow-right" } else { "arrow-left" }, 18., p.fg_muted))
                .tooltip(crate::ui::kit::tooltip::tooltip(t("Back").into_owned()))
                .on_click(move |_, window, cx| {
                    let _ = me.update(cx, |this, cx| this.leave(window, cx));
                })
                .into_any_element()
        };
        let search = hrow()
            .flex_none()
            .mt(px(12.))
            .mb(px(8.))
            .mx(px(12.))
            .h(px(40.))
            .when(is_rtl(), |d| d.pr(px(if all { 12. } else { 6. })).pl(px(8.)))
            .when(!is_rtl(), |d| d.pl(px(if all { 12. } else { 6. })).pr(px(8.)))
            .gap(px(8.))
            .rounded(px(crate::ui::kit::shape::field()))
            .border_1()
            .border_color(if focused { p.accent } else { tokens::border_subtle() })
            .bg(p.bg_input)
            .child(start)
            .child(div().flex_1().min_w_0().child(Input::new(&self.search).appearance(false).small()));

        let empty = self.search.read(cx).value().is_empty();
        let sideways = empty && self.at < cards;
        v_flex()
            .id("launcher")
            .w(px(WIDTH))
            .h(px(HEIGHT))
            .overflow_hidden()
            .rounded(px(crate::ui::kit::shape::menu()))
            .border_1()
            .border_color(tokens::popover_border())
            .bg(tokens::popover_bg())
            .text_color(p.fg_primary)
            .text_size(px(14.))
            .shadow_lg()
            .occlude()
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                cx.stop_propagation();
                this.leave(window, cx)
            }))
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                cx.stop_propagation();
                this.move_on("down", cx)
            }))
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                cx.stop_propagation();
                this.move_on("up", cx)
            }))
            // sideways the arrows are for the cards while nothing is typed
            .when(sideways, |d| {
                d.capture_action(cx.listener(|this, _: &MoveLeft, _, cx| {
                    cx.stop_propagation();
                    this.move_on("left", cx)
                }))
                .capture_action(cx.listener(|this, _: &MoveRight, _, cx| {
                    cx.stop_propagation();
                    this.move_on("right", cx)
                }))
            })
            .on_mouse_down_out(cx.listener(|this, _, window, cx| this.away(window, cx)))
            .child(search)
            .child(div().id("launcher-list").flex_1().min_h_0().flex().flex_col().overflow_y_scroll().track_scroll(&self.scroll).px(px(IN)).pb(px(IN)).pt(px(4.)).children(body))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrows_know_the_cards_and_the_lines() {
        // 5 cards in rows of two, 3 lines
        let go = |at, key| step(at, 5, 3, key, false);
        assert_eq!([go(0, "down"), go(1, "down"), go(2, "down"), go(3, "down"), go(4, "down")], [2, 3, 4, 4, 5]);
        assert_eq!([go(5, "down"), go(7, "down")], [6, 7]);
        assert_eq!([go(7, "up"), go(5, "up"), go(4, "up"), go(1, "up")], [6, 4, 2, 1]);
        assert_eq!([go(0, "right"), go(4, "right"), go(1, "left"), go(0, "left"), go(6, "right")], [1, 4, 0, 0, 6]);
        assert_eq!([step(0, 5, 3, "left", true), step(1, 5, 3, "right", true)], [1, 0], "from the right to the left");
        // only cards, only lines, nothing
        assert_eq!([step(2, 3, 0, "down", false), step(0, 0, 2, "up", false), step(0, 0, 2, "down", false), step(0, 0, 0, "down", false)], [2, 0, 1, 0]);
    }

    #[test]
    fn the_call_decides_the_room() {
        let r = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let all = r(&["a", "b", "c"]);
        assert_eq!(room_for(&all, Some("b"), &r(&["c"])).as_deref(), Some("b"), "the call comes first");
        assert_eq!(room_for(&all, Some("elsewhere"), &r(&["c"])).as_deref(), Some("c"), "it is open there");
        assert_eq!(room_for(&all, None, &r(&["a", "c"])), None, "the person says which");
        assert_eq!(room_for(&all, None, &[]), None);
        assert_eq!(room_for(&r(&["a"]), None, &[]).as_deref(), Some("a"));
        assert_eq!(room_for(&[], Some("a"), &[]), None);
    }
}
