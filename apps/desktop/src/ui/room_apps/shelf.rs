//! The shelf: everything the person may start here (proposal 0072). One
//! content in two frames: a panel over the message box (from the button beside
//! the emoji one), and a box in the middle (from the voice panel and the
//! call). Whatever one presses shows its card in the same frame
//! ([`super::card`]). It asks the server when it opens and keeps nothing once
//! it is closed.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, deferred, div, px,
};
use gpui_component::Sizable as _;
use gpui_component::input::{
    Escape, Input, InputEvent, InputState, MoveDown, MoveLeft, MoveRight, MoveUp,
};
use gpui_component::v_flex;
use zrzur_core::models::{ApplicationCommand, Channel, CommandApplication};
use zrzur_core::room_activity::RoomActivityKind as Kind;
use zrzur_core::room_app::{
    DataStartRoomApp, RoomAppAdKind, RoomAppAdSeen, RoomAppCard, RoomAppLinkCard, RoomAppPlatform,
    RoomAppShelf,
};
use zrzur_i18n::{t, t_args};

use super::local::{self, Local};
use super::plan::{self, Entry, Looks, Title};
use super::{SIGN, any_allowed, call, cover, link, room_allows, start, test_mark, words};
use crate::state::{AppState, Route};
use crate::theme::Palette;
use crate::ui::activity::{self, Came, joined};
use crate::ui::chat::tokens;
use crate::ui::dir_text::{name_one, says, says_one};
use crate::ui::interactions::{self, picker as commands};
use crate::ui::kit::hrow;
use crate::ui::messages::media_picker::picker_state;
use crate::ui::modals::frame;
use crate::ui::own_links::ActivityLink;
use crate::ui::{colors, is_rtl};

pub(super) const WIDTH: f32 = 500.;
const HEIGHT: f32 = 680.;
/// Between the frame's edge and what is in it
pub(super) const IN: f32 = 16.;
const GAP: f32 = 12.;
const FACE: f32 = 36.;

#[derive(Default)]
struct Shown {
    open: Option<(String, Entity<Shelf>)>,
    closed: Option<Instant>,
}
impl gpui::Global for Shown {}

/// Something could be started there: commands of apps, or an activity in the
/// chat itself
pub fn offers(s: &AppState, channel: &str) -> bool {
    interactions::commands_key(s, channel).is_some() || activity::chat::may_start(s, channel)
}

/// The words on the button
pub fn label(s: &AppState, channel: &str) -> String {
    if interactions::commands_key(s, channel).is_none() {
        return t("Activities").into_owned();
    }
    if activity::chat::may_start(s, channel)
        || server_of(s, channel).is_some_and(|sv| !rooms(s, &sv).is_empty())
    {
        t("Activities and apps")
    } else {
        t("Apps")
    }
    .into_owned()
}

pub fn is_open(channel: &str, cx: &App) -> bool {
    cx.try_global::<Shown>()
        .and_then(|s| s.open.as_ref())
        .is_some_and(|(c, _)| c == channel)
}

/// `back`: the message box, which gets the keys again
pub fn toggle(
    state: &Entity<AppState>,
    channel: &str,
    back: FocusHandle,
    window: &mut Window,
    cx: &mut App,
) {
    if is_open(channel, cx) {
        return close(cx);
    }
    // the press outside that just closed it was on this button
    if cx
        .default_global::<Shown>()
        .closed
        .is_some_and(|at| at.elapsed() < Duration::from_millis(250))
    {
        return;
    }
    let st = state.clone();
    let at = Where::Panel {
        channel: channel.to_owned(),
        back,
    };
    let view = cx.new(|cx| Shelf::new(st, at, window, cx));
    crate::ui::modals::dev_view(cx, &view, Shelf::dev);
    cx.global_mut::<Shown>().open = Some((channel.to_owned(), view));
    cx.refresh_windows();
}

/// The box in the middle, for a voice room
pub fn open_box(state: &Entity<AppState>, room: &str, window: &mut Window, cx: &mut App) {
    show_box(state, room, window, cx);
}

fn show_box(
    state: &Entity<AppState>,
    room: &str,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Shelf> {
    let (st, at) = (
        state.clone(),
        Where::Box {
            room: room.to_owned(),
        },
    );
    let view = cx.new(|cx| Shelf::new(st, at, window, cx));
    frame::open(
        window,
        cx,
        frame::Size::Px(WIDTH as u32),
        false,
        view.clone(),
    );
    crate::ui::modals::dev_view(cx, &view, Shelf::dev);
    view
}

/// What a link leads to, and what its page hears: the link may carry a word of
/// its own. One that ran out still leads to the activity.
pub(super) async fn fetch(
    api: &zrzur_core::Api,
    link: ActivityLink,
) -> Result<(RoomAppLinkCard, Came), zrzur_core::ApiError> {
    let ActivityLink {
        app,
        link,
        mut came,
    } = link;
    if let Some(link) = &link
        && let Ok(made) = api.room_app_link(&app, link).await
    {
        came.custom = came
            .custom
            .or_else(|| made.link.custom_id.clone().filter(|c| Came::is_custom(c)));
        return Ok((made, came));
    }
    api.room_app_card(&app).await.map(|app| {
        (
            RoomAppLinkCard {
                app,
                link: Default::default(),
            },
            came,
        )
    })
}

/// A link to one of them: its card, for the server that is open or the call
pub fn open_link(state: &Entity<AppState>, link: &ActivityLink, window: &mut Window, cx: &mut App) {
    let here = match &state.read(cx).route {
        Route::Channel { channel, .. } | Route::Conversation(channel) => Some(channel.clone()),
        _ => None,
    };
    let room = here
        .or_else(|| crate::voice::get(cx).and_then(|v| v.read(cx).channel.clone()))
        .filter(|c| offers(state.read(cx), c));
    let (Some(room), Some(api)) = (room, state.read(cx).api.clone()) else {
        crate::ui::kit::snackbar::notify(
            t("There is no voice room here where you can start it.").into_owned(),
            cx,
        );
        return;
    };
    let (state, link, handle) = (state.clone(), link.clone(), window.window_handle());
    cx.spawn(async move |cx| {
        let card = crate::runtime::run(async move { fetch(&api, link).await }).await;
        let _ = handle.update(cx, |_, window, cx| match card {
            Ok(Ok((RoomAppLinkCard { app: card, .. }, came))) => {
                let view = show_box(&state, &room, window, cx);
                view.update(cx, |this, _| this.came = Some((card.app_id.clone(), came)));
                view.update(cx, |this, cx| {
                    this.turn_to(Page::Card(Entry::App(Box::new(card))), window, cx)
                });
            }
            _ => {
                crate::ui::kit::snackbar::notify(t("Something went wrong.").into_owned(), cx);
            }
        });
    })
    .detach();
}

/// The panel goes with all it held
fn close(cx: &mut App) {
    let shown = cx.default_global::<Shown>();
    if let Some((_, view)) = shown.open.take() {
        shown.closed = Some(Instant::now());
        // closed from inside one of its own events
        cx.defer(move |_| drop(view.clone()));
    }
    cx.refresh_windows();
}

/// The panel over the message box, at its end, when it is open for `channel`.
/// `dialog`: one is open; its dim lies under what is drawn last, so the panel
/// is drawn with the chat then.
pub fn overlay(channel: &str, dialog: bool, cx: &App) -> Option<AnyElement> {
    let (open, view) = cx.try_global::<Shown>()?.open.as_ref()?;
    (open == channel).then(|| {
        // as wide as the chat has room for
        let place = div()
            .absolute()
            .bottom_full()
            .mb_2()
            .left(px(12.))
            .right(px(12.))
            .flex()
            .map(|d| {
                if is_rtl() {
                    d.justify_start()
                } else {
                    d.justify_end()
                }
            });
        let place = place.child(crate::ui::kit::presence::css_once(
            div()
                .relative()
                .w(px(WIDTH))
                .max_w_full()
                .min_w_0()
                .child(view.clone()),
            ("shelf-pop", view.entity_id().as_u64() as usize),
            160,
            crate::ui::kit::presence::Curve::Standard,
            |d, t| d.opacity(t).top(px(7.6 * (1. - t))),
        ));
        if dialog {
            place.into_any_element()
        } else {
            deferred(place).with_priority(1).into_any_element()
        }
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
    let Some(sv) = s.store.servers.get(server) else {
        return vec![];
    };
    let may = |c: &&String| {
        crate::ui::voice_channel::is_voice(s, c)
            && any_allowed(s, c)
            && !crate::ui::voice::stage::is_stage(s, c)
            && zrzur_core::permissions::can(
                &s.store,
                c,
                zrzur_core::permissions::Permission::Connect,
            )
    };
    sv.channels.iter().filter(may).cloned().collect()
}

/// What the chat offers, and after it what only a voice room can open: the
/// ids of those
fn with_voice(mut chat: RoomAppShelf, voice: RoomAppShelf) -> (RoomAppShelf, Vec<String>) {
    let mut only = vec![];
    for own in voice.ours {
        if !chat.ours.contains(&own) {
            only.push(own.clone());
            chat.ours.push(own);
        }
    }
    let has = |chat: &RoomAppShelf, id: &str| {
        chat.apps
            .iter()
            .chain(&chat.testing)
            .any(|a| a.app_id == id)
    };
    for (list, test) in [(voice.apps, false), (voice.testing, true)] {
        for app in list {
            if !has(&chat, &app.app_id) {
                only.push(app.app_id.clone());
                if test {
                    &mut chat.testing
                } else {
                    &mut chat.apps
                }
                .push(app);
            }
        }
    }
    (chat, only)
}

/// What is asked for in which room: the one of the call, else one where it
/// runs, else the only one; `None`: the person chooses
fn room_for(rooms: &[String], call: Option<&str>, runs: &[String]) -> Option<String> {
    let only = |l: &[String]| match l {
        [one] => Some(one.clone()),
        _ => None,
    };
    call.filter(|c| rooms.iter().any(|r| r == c))
        .map(str::to_owned)
        .or_else(|| only(runs))
        .or_else(|| only(rooms))
}

/// An ad counts as seen after half of it stood there for a second.
/// `top`, `tall`: the ad; `from`, `to`: what of the list is in view
fn half_seen(top: f32, tall: f32, from: f32, to: f32) -> bool {
    tall > 0. && (top + tall).min(to) - top.max(from) >= tall / 2.
}

pub(super) enum Where {
    Panel { channel: String, back: FocusHandle },
    Box { room: String },
}

#[derive(Clone, PartialEq)]
pub(super) enum Page {
    All,
    /// the card of one of them
    Card(Entry),
    /// commands of this bot
    Bot(String),
    /// the voice room for this activity, or for its test version
    Room(String, bool),
}

/// Something that can be chosen
#[derive(Clone)]
enum Item {
    Entry(Entry),
    Bot(CommandApplication, usize),
    Command(Box<ApplicationCommand>),
    /// a voice room, its name and how many play there now
    Room(String, String, Option<usize>),
}

/// A heading and what stands under it
struct Block {
    title: Option<String>,
    looks: Looks,
    items: Vec<Item>,
    /// the kind there is more of
    more: Option<String>,
    ads: bool,
}

pub struct Shelf {
    pub(super) state: Entity<AppState>,
    pub(super) at_place: Where,
    pub(super) stock: RoomAppShelf,
    own: Vec<Kind>,
    /// opened from a chat: those that only a voice room can open
    voice_only: Vec<String>,
    pub(super) local: Local,
    /// kinds shown whole
    whole: Vec<String>,
    /// answers still on their way
    waits: usize,
    failed: bool,
    search: Entity<InputState>,
    pub(super) page: Page,
    at: usize,
    /// a key, the mouse or a word chose: before that nothing is marked, and
    /// Enter opens nothing by chance
    chose: bool,
    scroll: ScrollHandle,
    /// the card's own, so that the list stays where it was
    pub(super) card_scroll: ScrollHandle,
    /// a key moved: what is chosen comes into view
    follow: bool,
    /// the row of the ads in the list, and that they were counted
    ad_row: Option<usize>,
    ads_seen: bool,
    /// on the card: the whole text, why this ad
    pub(super) unfolded: bool,
    /// its description is longer than what is shown at first
    pub(super) folds: bool,
    pub(super) why: bool,
    pub(super) busy: bool,
    /// opened by a link to this one: what its page hears of it
    came: Option<(String, Came)>,
    pub(super) error: Option<String>,
    /// the preview that plays
    pub(super) playing: Option<String>,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

impl Shelf {
    fn new(
        state: Entity<AppState>,
        at_place: Where,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let words = match &at_place {
            Where::Box { .. } => t("Search activities"),
            Where::Panel { channel, .. }
                if interactions::commands_key(state.read(cx), channel).is_none() =>
            {
                t("Search activities")
            }
            Where::Panel { .. } => t("Search apps and commands"),
        };
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(words.into_owned()));
        let mut subs = vec![cx.subscribe_in(
            &search,
            window,
            |this: &mut Self, _, e: &InputEvent, window, cx| match e {
                InputEvent::Change => {
                    this.at = 0;
                    this.chose = !this.search.read(cx).value().trim().is_empty();
                    this.scroll.set_offset(gpui::point(px(0.), px(0.)));
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    let item = this
                        .items(cx)
                        .into_iter()
                        .nth(this.at)
                        .filter(|_| this.chose);
                    if let Some(item) = item {
                        this.choose(item, window, cx);
                    }
                }
                _ => {}
            },
        )];
        // what runs in the room may change while it is open
        subs.extend(crate::voice::get(cx).map(|call| cx.observe(&call, |_, _, cx| cx.notify())));
        search.update(cx, |s, cx| s.focus(window, cx));
        let mut this = Self {
            local: local::load(state.read(cx)),
            state,
            at_place,
            stock: RoomAppShelf::default(),
            own: vec![],
            voice_only: vec![],
            whole: vec![],
            waits: 0,
            failed: false,
            search,
            page: Page::All,
            at: 0,
            chose: false,
            scroll: ScrollHandle::new(),
            card_scroll: ScrollHandle::new(),
            follow: false,
            ad_row: None,
            ads_seen: false,
            unfolded: false,
            folds: false,
            why: false,
            busy: false,
            came: None,
            error: None,
            playing: None,
            focus: cx.focus_handle(),
            _subs: subs,
        };
        cx.on_release(|this, cx| this.stop_preview(cx)).detach();
        this.load(window, cx);
        this
    }

    fn channel(&self) -> &str {
        match &self.at_place {
            Where::Panel { channel, .. } => channel,
            Where::Box { room } => room,
        }
    }

    fn in_box(&self) -> bool {
        matches!(self.at_place, Where::Box { .. })
    }

    fn server(&self, cx: &App) -> Option<String> {
        server_of(self.state.read(cx), self.channel())
    }

    fn rooms(&self, cx: &App) -> Vec<String> {
        match &self.at_place {
            Where::Box { room }
                if crate::ui::voice_channel::is_voice(self.state.read(cx), room) =>
            {
                vec![room.clone()]
            }
            // the panel, and the box a link in a chat opened
            _ => self
                .server(cx)
                .map(|sv| rooms(self.state.read(cx), &sv))
                .unwrap_or_default(),
        }
    }

    /// It is started in the chat this was opened from
    fn in_chat(&self, cx: &App) -> bool {
        activity::chat::may_start(self.state.read(cx), self.channel())
    }

    /// Where this one can be started
    fn places(&self, id: &str, cx: &App) -> Vec<String> {
        if self.in_chat(cx) && !self.voice_only.iter().any(|v| v == id) {
            vec![self.channel().to_owned()]
        } else {
            self.rooms(cx)
        }
    }

    /// The call's room, if it is one of this server
    fn call(&self, rooms: &[String], cx: &App) -> Option<String> {
        crate::voice::current_channel(cx).filter(|c| rooms.contains(c))
    }

    /// What may be opened is the same in every room of a server but for the
    /// room's own age and people: one is asked, the call's before others
    fn load(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.failed = false;
        if !self.in_box() {
            commands::apps_again(&self.state.clone(), &self.channel().to_owned(), cx);
        }
        #[cfg(debug_assertions)]
        if let Some(l) = super::dev::shelf() {
            self.own = l.ours.iter().filter_map(|k| own_kind(k)).collect();
            self.stock = l;
            return self.watch_ads(window, cx);
        }
        let rooms = self.rooms(cx);
        let voice = self.call(&rooms, cx).or_else(|| rooms.first().cloned());
        let chat = self.in_chat(cx).then(|| self.channel().to_owned());
        // the chat before its server's voice rooms
        let (Some(room), other) = (if chat.is_some() {
            (chat, voice)
        } else {
            (voice, None)
        }) else {
            return;
        };
        let (bots, own) = {
            let s = self.state.read(cx);
            (room_allows(s, &room), joined::may_run(s, &room))
        };
        if !bots && !own {
            return;
        }
        self.waits = 1;
        let lang = zrzur_i18n::locale().code().to_owned();
        let state = self.state.clone();
        let asked = room.clone();
        let ask = move |api: zrzur_core::Api| async move {
            let shelf = match api.room_shelf(&room, &lang).await {
                // a server without the shelf: its two older answers
                Err(e) if e.status() == Some(404) => {
                    let mut shelf = if bots {
                        plan::from_list(api.room_apps(&room).await?)
                    } else {
                        RoomAppShelf::default()
                    };
                    if own {
                        let there = api.room_activity(&room).await?.available;
                        shelf.ours = there
                            .into_iter()
                            .filter(|k| *k != Kind::App)
                            .map(|k| k.path().to_owned())
                            .collect();
                    }
                    shelf
                }
                r => r?,
            };
            Ok(match other {
                // without its answer there is less to choose from, no more
                Some(voice) => with_voice(
                    shelf,
                    api.room_shelf(&voice, &lang).await.unwrap_or_default(),
                ),
                None => (shelf, vec![]),
            })
        };
        call(
            &state,
            window,
            cx,
            ask,
            move |this: &mut Self, r, window, cx| {
                this.waits = 0;
                match r {
                    Ok((mut l, voice_only)) => {
                        joined::learn_testing(
                            &this.state.clone(),
                            &asked,
                            std::mem::take(&mut l.tests),
                            cx,
                        );
                        this.voice_only = voice_only;
                        this.own = l.ours.iter().filter_map(|k| own_kind(k)).collect();
                        this.stock = l;
                        this.watch_ads(window, cx);
                    }
                    Err(_) => this.failed = true,
                }
                cx.notify();
            },
        );
    }

    /// Looks once a second until the ads were seen, or the shelf is gone
    fn watch_ads(&mut self, window: &Window, cx: &mut Context<Self>) {
        if plan::ads(&self.stock.ads, &self.local.hidden_ads).is_empty() {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            let mut before = false;
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let done = this.update(cx, |this, cx| {
                    let now = this.ads_in_view(cx);
                    if before && now {
                        this.ads_seen = true;
                        for ad in plan::ads(&this.stock.ads, &this.local.hidden_ads) {
                            this.count(&ad.id, RoomAppAdSeen::Shown, cx);
                        }
                    }
                    before = now;
                    this.ads_seen
                });
                if !matches!(done, Ok(false)) {
                    return;
                }
            }
        })
        .detach();
    }

    fn ads_in_view(&self, cx: &App) -> bool {
        let Some(b) = self
            .ad_row
            .and_then(|i| self.scroll.bounds_for_item(i))
            .filter(|_| self.page == Page::All && self.words(cx).is_empty())
        else {
            return false;
        };
        let list = self.scroll.bounds();
        let top = b.top() + self.scroll.offset().y;
        half_seen(
            top.into(),
            b.size.height.into(),
            list.top().into(),
            list.bottom().into(),
        )
    }

    /// Only that it happened: the server makes a number of the day of it
    pub(super) fn count(&self, ad: &str, what: RoomAppAdSeen, cx: &App) {
        #[cfg(debug_assertions)]
        if super::dev::on() {
            return log::info!("shelf: ad {ad} {what:?}");
        }
        if let Some(api) = self.state.read(cx).api.clone() {
            let ad = ad.to_owned();
            cx.spawn(async move |_| {
                drop(
                    crate::runtime::run(async move { api.room_app_ad_seen(&ad, what).await }).await,
                )
            })
            .detach();
        }
    }

    /// Rooms where this activity is open, as far as it was told
    fn runs(&self, id: &str, test: bool, rooms: &[String]) -> Vec<(String, usize)> {
        let there = |r: &String| {
            if test {
                joined::testing(r, id).map(|a| a.1)
            } else {
                joined::running(r).filter(|a| a.0 == id).map(|a| a.2)
            }
        };
        rooms
            .iter()
            .filter_map(|r| there(r).map(|n| (r.clone(), n)))
            .collect()
    }

    /// Somebody has its test version open where this shelf could take one
    pub(super) fn test_open(&self, id: &str, cx: &App) -> bool {
        !self.runs(id, true, &self.places(id, cx)).is_empty()
    }

    /// The server says no only for the call one is in: from elsewhere it
    /// cannot know yet
    pub(super) fn may_start(&self, id: &str, cx: &App) -> bool {
        if self.in_chat(cx) {
            // the answer was for the chat; for a voice room the server speaks up
            return self.stock.can_start || self.voice_only.iter().any(|v| v == id);
        }
        self.stock.can_start
            || !self
                .rooms(cx)
                .iter()
                .any(|r| crate::voice::current_channel(cx).as_deref() == Some(r))
    }

    /// The frame's own colour
    pub(super) fn radius(&self) -> f32 {
        if self.in_box() {
            frame::dialog_radius()
        } else {
            crate::ui::kit::shape::menu()
        }
    }

    pub(super) fn surface(&self) -> gpui::Hsla {
        if self.in_box() {
            frame::surface()
        } else {
            tokens::popover_bg()
        }
    }

    /// How many play it now, where this shelf could take one
    pub(super) fn players(&self, id: &str, cx: &App) -> usize {
        let told: usize = self
            .runs(id, false, &self.places(id, cx))
            .iter()
            .map(|r| r.1)
            .sum();
        // the answer itself, before anything else said it
        if told > 0 {
            told
        } else {
            plan::runs_in(self.stock.activity.as_ref())
                .filter(|r| r.0 == id)
                .map_or(0, |r| r.2)
        }
    }

    fn words(&self, cx: &App) -> String {
        self.search.read(cx).value().trim().to_lowercase()
    }

    /// Everything on this page, in the order it is shown
    fn blocks(&self, cx: &mut Context<Self>) -> Vec<Block> {
        let words = self.words(cx);
        let has = |s: &str| words.is_empty() || s.to_lowercase().contains(&words);
        let in_box = self.in_box();
        let mut bots = || {
            if in_box {
                vec![]
            } else {
                commands::apps_here(&self.state.clone(), &self.channel().to_owned(), cx)
                    .and_then(Result::ok)
                    .unwrap_or_default()
            }
        };
        let lines = |title: Option<String>, items: Vec<Item>| Block {
            title,
            looks: Looks::Lines,
            items,
            more: None,
            ads: false,
        };
        match &self.page {
            Page::Card(_) => vec![],
            Page::All => {
                let found = |e: &Entry| match e {
                    Entry::Own(k) => link::own_of(&[*k])
                        .iter()
                        .any(|o| has(&o.name) || has(&o.line)),
                    Entry::App(a) => {
                        has(&a.name)
                            || has(&a.developer)
                            || has(&a.description)
                            || a.kind
                                .iter()
                                .chain(&a.tags)
                                .filter_map(|w| words::tag(w))
                                .any(|w| has(&w))
                    }
                    Entry::Ad(_) => false,
                };
                let mut all = plan::sections(
                    &self.stock,
                    &self.own,
                    &self.local,
                    &self.whole,
                    !words.is_empty(),
                    found,
                );
                // the developers' row stands below the apps
                let last = all
                    .iter()
                    .position(|s| s.title == Title::Developers)
                    .map(|i| all.split_off(i))
                    .unwrap_or_default();
                let block = |s: plan::Section| Block {
                    title: Some(heading_of(&s.title)),
                    looks: s.looks,
                    more: match &s.title {
                        Title::Kind(k) if s.more => Some(k.clone()),
                        _ => None,
                    },
                    ads: s.title == Title::Ads,
                    items: s.entries.into_iter().map(Item::Entry).collect(),
                };
                let mut out: Vec<Block> = all.into_iter().map(block).collect();
                // a bot is found by its commands as well
                let apps: Vec<Item> = bots()
                    .into_iter()
                    .filter(|(a, c)| {
                        has(&commands::app_name(a))
                            || c.iter().any(|c| has(&commands::words_of(c).0))
                    })
                    .map(|(a, c)| Item::Bot(a, c.len()))
                    .collect();
                if !apps.is_empty() {
                    out.push(lines(Some(t("Apps").into_owned()), apps));
                }
                out.extend(last.into_iter().map(block));
                out
            }
            Page::Bot(id) => {
                let bot = bots().into_iter().find(|(a, _)| a.id == *id);
                let title = bot.as_ref().map(|(a, _)| commands::app_name(a));
                let of = bot
                    .map(|(_, c)| c)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|c| {
                        let (name, line) = commands::words_of(c);
                        has(name.as_str()) || has(line.as_str())
                    });
                vec![lines(
                    title,
                    of.map(|c| Item::Command(Box::new(c))).collect(),
                )]
            }
            Page::Room(what, test) => {
                let rooms = self.rooms(cx);
                let open: HashMap<String, usize> =
                    self.runs(what, *test, &rooms).into_iter().collect();
                let s = self.state.read(cx);
                let mut out: Vec<_> = rooms
                    .iter()
                    .filter_map(|r| match s.store.channels.get(r) {
                        Some(Channel::TextChannel { name, .. }) if has(name) => {
                            Some((r.clone(), name.clone(), open.get(r).copied()))
                        }
                        _ => None,
                    })
                    .collect();
                out.sort_by_key(|r| r.2.is_none());
                vec![lines(
                    Some(t("Choose a voice room").into_owned()),
                    out.into_iter()
                        .map(|(id, name, n)| Item::Room(id, name, n))
                        .collect(),
                )]
            }
        }
    }

    fn items(&self, cx: &mut Context<Self>) -> Vec<Item> {
        self.blocks(cx).into_iter().flat_map(|b| b.items).collect()
    }

    /// To another page. The list's place and what was typed stay for the way
    /// back from a card.
    pub(super) fn turn_to(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_preview(cx);
        (self.unfolded, self.why, self.error, self.busy) = (false, false, None, false);
        let was_card = matches!(self.page, Page::Card(_));
        let card = matches!(page, Page::Card(_));
        self.page = page;
        if card {
            self.card_scroll.set_offset(gpui::point(px(0.), px(0.)));
            window.focus(&self.focus, cx);
        } else {
            if !(was_card && self.page == Page::All) {
                (self.at, self.chose) = (0, false);
                self.scroll.set_offset(gpui::point(px(0.), px(0.)));
                self.search.update(cx, |s, cx| s.set_value("", window, cx));
            }
            self.search.update(cx, |s, cx| s.focus(window, cx));
        }
        cx.notify();
    }

    /// Escape: back to the whole list, then away
    pub(super) fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::All {
            return self.turn_to(Page::All, window, cx);
        }
        self.away(window, cx);
    }

    pub(super) fn away(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_preview(cx);
        match &self.at_place {
            Where::Panel { back, .. } => {
                window.focus(back, cx);
                close(cx);
            }
            Where::Box { .. } => frame::close(window, cx),
        }
    }

    fn choose(&mut self, item: Item, window: &mut Window, cx: &mut Context<Self>) {
        match item {
            Item::Entry(e) => {
                if let Entry::Ad(a) = &e {
                    self.count(&a.id, RoomAppAdSeen::Opened, cx);
                }
                self.turn_to(Page::Card(e), window, cx)
            }
            Item::Bot(a, _) => self.turn_to(Page::Bot(a.id), window, cx),
            Item::Command(c) => {
                // as a command pressed in a message: this chat's box takes it
                interactions::request_command(&c.id, &c.name);
                self.away(window, cx);
            }
            Item::Room(room, ..) => {
                if let Page::Room(what, test) = self.page.clone() {
                    self.go(&room, &what, test, window, cx);
                }
            }
        }
    }

    /// Start on a card; `test`: its test version
    pub(super) fn press(&mut self, test: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Page::Card(e) = self.page.clone() else {
            return;
        };
        if self.busy {
            return;
        }
        let what = match &e {
            Entry::Own(k) => k.path().to_owned(),
            Entry::App(a) => a.app_id.clone(),
            Entry::Ad(a) => match &a.what {
                RoomAppAdKind::Activity { app } => {
                    self.count(&a.id, RoomAppAdSeen::Pressed, cx);
                    app.app_id.clone()
                }
                RoomAppAdKind::Outside(_) => return,
            },
        };
        #[cfg(debug_assertions)]
        if super::dev::on() {
            self.away(window, cx);
            return super::launch(&self.state, &what, cx);
        }
        let rooms = self.places(&what, cx);
        let runs: Vec<_> = self
            .runs(&what, test, &rooms)
            .into_iter()
            .map(|r| r.0)
            .collect();
        match room_for(&rooms, self.call(&rooms, cx).as_deref(), &runs) {
            Some(room) => self.go(&room, &what, test, window, cx),
            None if rooms.is_empty() => {
                self.error =
                    Some(t("There is no voice room here where you can start it.").into_owned());
                cx.notify();
            }
            None => self.turn_to(Page::Room(what, test), window, cx),
        }
    }

    /// Everything about it stood on its card: in its call or chat it opens at once,
    /// or asks what its server still wants to know. Elsewhere: to that room,
    /// into its call, and on from there.
    fn go(
        &mut self,
        room: &str,
        what: &str,
        test: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let own = own_kind(what);
        let chat = self.in_chat(cx) && room == self.channel();
        let here = chat || crate::voice::current_channel(cx).as_deref() == Some(room);
        // another one runs here: said now, not after the box is gone
        let other = joined::running(room).filter(|r| !test && plan::in_the_way(r, what));
        if here && other.is_some() {
            self.error = Some(
                if chat {
                    t("Another activity is open here.")
                } else {
                    t("Another activity is open in your room.")
                }
                .into_owned(),
            );
            return cx.notify();
        }
        if here && let Some(kind) = own {
            let (state, room) = (self.state.clone(), room.to_owned());
            self.away(window, cx);
            return cx.defer(move |cx| activity::join(&state, &room, kind, cx));
        }
        if here && let Some(mut app) = self.card_of(what) {
            app.test |= test;
            self.busy = true;
            self.error = None;
            cx.notify();
            let join = if test {
                joined::testing(room, what).map(|r| r.0)
            } else {
                joined::running(room).filter(|r| r.0 == what).map(|r| r.1)
            };
            let came = self.came_by(what);
            let data = DataStartRoomApp {
                custom_id: came.custom,
                referrer_id: came.referrer,
                consents: None,
                join,
                platform: Some(RoomAppPlatform::Desktop),
                lang: Some(zrzur_i18n::locale().code().to_owned()),
                ..Default::default()
            };
            let panel = !self.in_box();
            return start::play_from(
                &self.state.clone(),
                room,
                &app,
                data,
                panel.then_some(Box::new(|cx: &mut App| close(cx)) as start::Closes),
                window,
                cx,
                |this, e, cx| {
                    this.busy = false;
                    this.error = Some(e);
                    cx.notify();
                },
            );
        }
        let Some(server) = self.server(cx) else {
            return;
        };
        let app = own.is_none().then(|| what.to_owned());
        let (state, room, came) = (self.state.clone(), room.to_owned(), self.came_by(what));
        self.away(window, cx);
        cx.defer(move |cx| {
            activity::start(
                &state,
                &server,
                &room,
                own.unwrap_or(Kind::App),
                app,
                test,
                came,
                cx,
            )
        });
    }

    /// Only the one the link was for hears of it
    fn came_by(&self, app: &str) -> Came {
        self.came
            .as_ref()
            .filter(|(id, _)| id == app)
            .map(|(_, came)| came.clone())
            .unwrap_or_default()
    }

    fn card_of(&self, id: &str) -> Option<RoomAppCard> {
        let of_ads = self.stock.ads.iter().filter_map(|a| match &a.what {
            RoomAppAdKind::Activity { app } => Some(&**app),
            RoomAppAdKind::Outside(_) => None,
        });
        self.stock
            .apps
            .iter()
            .chain(&self.stock.testing)
            .chain(of_ads)
            .find(|a| a.app_id == id)
            .cloned()
    }

    /// `search <words>`, `key <up|down|left|right|enter|escape>`, `choose
    /// <n>`, `press`, `why`, `more`, `scroll <px>`, `kind <word>`
    fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match (cmd, arg) {
            ("search", words) => self
                .search
                .update(cx, |s, cx| s.set_value(words.to_owned(), window, cx)),
            ("key", "escape") => self.leave(window, cx),
            ("key", key) if key != "enter" => self.move_on(key, cx),
            ("press", arg) => self.press(arg == "test", window, cx),
            ("why", _) => self.why = !self.why,
            ("more", _) => self.unfolded = !self.unfolded,
            ("kind", kind) => self.whole.push(kind.to_owned()),
            ("scroll", y) => {
                let to = gpui::point(px(0.), px(-y.parse().unwrap_or(0.)));
                if matches!(self.page, Page::Card(_)) {
                    &self.card_scroll
                } else {
                    &self.scroll
                }
                .set_offset(to)
            }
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
        let rows: Vec<usize> = self
            .blocks(cx)
            .iter()
            .flat_map(|b| match b.looks {
                Looks::Icons => vec![b.items.len()],
                Looks::Cards => b.items.chunks(2).map(<[Item]>::len).collect(),
                Looks::Lines => vec![1; b.items.len()],
            })
            .collect();
        // the first key marks the first one
        if std::mem::replace(&mut self.chose, true) {
            self.at = plan::step(self.at, &rows, key, is_rtl());
        }
        self.follow = true;
        cx.notify();
    }
}

fn own_kind(path: &str) -> Option<Kind> {
    [Kind::Watch, Kind::Draw]
        .into_iter()
        .find(|k| k.path() == path)
}

fn heading_of(t_: &Title) -> String {
    match t_ {
        Title::Recent => t("Recently used").into_owned(),
        Title::Ads => t("Ads").into_owned(),
        Title::Activities => t("Activities").into_owned(),
        Title::Kind(k) => words::kind(k).unwrap_or_default(),
        Title::Developers => t("For developers").into_owned(),
    }
}

/// The word that must stand on every ad
pub(super) fn ad_mark() -> gpui::Div {
    div()
        .flex_none()
        .px(px(7.))
        .py(px(1.))
        .rounded(px(5.))
        .bg(gpui::hsla(0., 0., 0.06, 0.86))
        .text_color(gpui::white())
        .text_size(px(12.))
        .line_height(px(17.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(says_one(t("Ad")))
}

/// What there is to show of an entry, wherever it stands
pub(super) struct Shows {
    pub id: String,
    pub name: String,
    pub line: String,
}

pub(super) fn shows(e: &Entry) -> Shows {
    let of_app = |a: &RoomAppCard| {
        let people = words::people(a.min_people, a.max_people);
        Shows {
            id: a.app_id.clone(),
            name: a.name.clone(),
            line: if a.description.trim().is_empty() {
                people
            } else {
                a.description.clone()
            },
        }
    };
    match e {
        Entry::Own(k) => {
            let (name, line) = link::own_of(&[*k])
                .pop()
                .map(|o| (o.name, o.short))
                .unwrap_or_default();
            Shows {
                id: k.path().to_owned(),
                name,
                line,
            }
        }
        Entry::App(a) => of_app(a),
        Entry::Ad(ad) => match &ad.what {
            RoomAppAdKind::Activity { app } => Shows {
                id: format!("ad-{}", ad.id),
                ..of_app(app)
            },
            RoomAppAdKind::Outside(o) => Shows {
                id: format!("ad-{}", ad.id),
                name: o.name.clone(),
                line: o.line.clone(),
            },
        },
    }
}

/// The address of its icon
pub(super) fn icon_url(s: &AppState, e: &Entry) -> Option<String> {
    let of = |f: Option<&serde_json::Value>, bucket| {
        f.and_then(|f| crate::ui::home_kit::file_url_of(s, f, bucket))
    };
    let app = |a: &RoomAppCard| {
        of(a.icon.as_ref(), "avatars")
            .or_else(|| {
                s.store
                    .user(&a.app_id)
                    .and_then(|_| crate::ui::avatar::user_avatar(s, &a.app_id, None))
            })
            // the drawn faces are round: its letters stand there instead
            .filter(|u| u.contains("://"))
    };
    match e {
        Entry::Own(_) => None,
        Entry::App(a) => app(a),
        Entry::Ad(ad) => match &ad.what {
            RoomAppAdKind::Activity { app: a } => app(a),
            RoomAppAdKind::Outside(o) => of(o.icon.as_ref(), "icons"),
        },
    }
}

/// Its icon, a rounded square; one of ours is a plain line icon
pub(super) fn face(s: &AppState, e: &Entry, size: f32, p: &Palette) -> AnyElement {
    match e {
        Entry::Own(k) => {
            let sign = link::own_of(&[*k]).pop().map_or(SIGN, |o| o.sign);
            div()
                .flex_none()
                .size(px(size))
                .flex()
                .items_center()
                .justify_center()
                .child(crate::ui::kit::icon(sign, size * 0.7, p.fg_primary))
                .into_any_element()
        }
        _ => crate::ui::frame::server_icon_on(icon_url(s, e), &shows(e).name, size, p.field),
    }
}

/// The wide picture, 16:9; without one the icon stands there on the theme's
/// own surface
fn wide(s: &AppState, e: &Entry, p: &Palette) -> gpui::Div {
    let r = crate::ui::kit::shape::field();
    let none = || {
        div()
            .relative()
            .w_full()
            .aspect_ratio(16. / 9.)
            .rounded(px(r))
            .bg(p.field)
            .flex()
            .items_center()
            .justify_center()
            .child(face(s, e, 56., p))
    };
    let of = |f: Option<&serde_json::Value>, id: &str| match f {
        Some(f) => cover(s, Some(f), id, 0., 0.)
            .w_full()
            .h_auto()
            .aspect_ratio(16. / 9.),
        None => none(),
    };
    match e {
        Entry::Own(k) => super::own_cover(*k, 0., 0.)
            .w_full()
            .h_auto()
            .aspect_ratio(16. / 9.),
        Entry::App(a) => of(a.cover.as_ref(), &a.app_id),
        Entry::Ad(ad) => match &ad.what {
            RoomAppAdKind::Activity { app } => of(app.cover.as_ref(), &app.app_id),
            RoomAppAdKind::Outside(o) => of(o.cover.as_ref(), &ad.id),
        },
    }
}

impl Shelf {
    /// What a card or a line does when it is pressed or pointed at
    fn wire(
        &self,
        d: gpui::Stateful<gpui::Div>,
        i: usize,
        item: Item,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let me = cx.weak_entity();
        let over = me.clone();
        d.cursor_pointer()
            .on_mouse_move(move |_, _, cx| {
                let _ = over.update(cx, |this, cx| {
                    if this.at != i || !this.chose {
                        (this.at, this.chose) = (i, true);
                        cx.notify();
                    }
                });
            })
            .on_click(move |_, window, cx| {
                let _ = me.update(cx, |this, cx| this.choose(item.clone(), window, cx));
            })
    }

    /// In the row of the ones last used: the icon alone, its name on it
    fn small(&self, i: usize, e: &Entry, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let on = self.chose && self.at == i;
        let Shows { id, name, .. } = shows(e);
        let d = div()
            .id(SharedString::from(format!("shelf-recent-{id}")))
            .role(gpui::Role::Button)
            .aria_label(name.clone())
            .flex_none()
            .p(px(2.))
            .rounded(px(14.))
            .border_2()
            .border_color(if on {
                p.accent
            } else {
                gpui::transparent_black()
            })
            .tooltip(crate::ui::kit::tooltip::tooltip(name))
            .child(face(self.state.read(cx), e, 44., p));
        self.wire(d, i, Item::Entry(e.clone()), cx)
            .into_any_element()
    }

    fn card(&self, i: usize, e: &Entry, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let Shows { id, name, line } = shows(e);
        let players = self.players(&id, cx);
        let s = self.state.read(cx);
        let on = self.chose && self.at == i;
        let below = if players > 0 {
            hrow()
                .w_full()
                .gap(px(6.))
                .child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.link)
                        .child(says_one(t("Join"))),
                )
                .child(div().min_w_0().truncate().child(says_one(t_args(
                    "{0} playing now",
                    &[("0", (players as i64).into())],
                ))))
        } else {
            hrow()
                .w_full()
                .child(div().w_full().truncate().child(says_one(line)))
        };
        let (ad, test) = (
            matches!(e, Entry::Ad(_)),
            matches!(e, Entry::App(a) if a.test),
        );
        let card = v_flex()
            .id(SharedString::from(format!("shelf-{id}")))
            .role(gpui::Role::Button)
            .aria_label(if ad {
                format!("{}: {name}", t("Ad"))
            } else {
                name.clone()
            })
            .flex_1()
            .min_w_0()
            .p(px(6.))
            .gap(px(8.))
            .rounded(px(crate::ui::kit::shape::card()))
            .border_1()
            .border_color(if on {
                p.accent
            } else {
                tokens::border_subtle()
            })
            .bg(p.boxed)
            .child(wide(s, e, p).when(ad, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(6.))
                        .map(|d| {
                            if is_rtl() {
                                d.left(px(6.))
                            } else {
                                d.right(px(6.))
                            }
                        })
                        .child(ad_mark()),
                )
            }))
            .child(
                hrow()
                    .w_full()
                    .gap(px(8.))
                    .px(px(2.))
                    .pb(px(2.))
                    .child(face(s, e, FACE, p))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                hrow()
                                    .w_full()
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(14.))
                                            .line_height(px(20.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.fg_primary)
                                            .child(name_one(name)),
                                    )
                                    .when(test, |d| d.child(test_mark(p))),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .text_size(px(12.))
                                    .line_height(px(17.))
                                    .text_color(p.fg_secondary)
                                    .child(below),
                            ),
                    ),
            );
        self.wire(card, i, Item::Entry(e.clone()), cx)
            .into_any_element()
    }

    fn row(&self, i: usize, item: &Item, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let on = self.chose && self.at == i;
        let s = self.state.read(cx);
        let words = |name: AnyElement, line: String| {
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .w_full()
                        .truncate()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.fg_primary)
                        .child(name),
                )
                .when(!line.is_empty(), |d| {
                    d.child(
                        div()
                            .w_full()
                            .truncate()
                            .text_size(px(12.))
                            .line_height(px(17.))
                            .text_color(p.fg_secondary)
                            .child(says_one(line)),
                    )
                })
        };
        let playing = |n: usize| t_args("{0} playing now", &[("0", (n as i64).into())]);
        let join = || {
            div()
                .flex_none()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.link)
                .child(says_one(t("Join")))
        };
        let row = match item {
            Item::Entry(e) => {
                let Shows { id, name, line } = shows(e);
                let n = self.players(&id, cx);
                commands::command_row(SharedString::from(format!("shelf-line-{id}")), on)
                    .aria_label(name.clone())
                    .child(face(s, e, FACE, p))
                    .child(words(
                        name_one(name).into_any_element(),
                        if n > 0 { playing(n) } else { line },
                    ))
                    .when(n > 0, |d| d.child(join()))
            }
            Item::Bot(a, n) => {
                commands::command_row(SharedString::from(format!("shelf-bot-{}", a.id)), on)
                    .aria_label(commands::app_name(a))
                    .child(crate::ui::frame::server_icon_on(
                        crate::ui::avatar::user_avatar(s, &a.id, None),
                        &commands::app_name(a),
                        FACE,
                        p.boxed,
                    ))
                    .child(words(
                        name_one(commands::app_name(a)).into_any_element(),
                        t_args("Commands: {0}", &[("0", (*n as i64).into())]),
                    ))
                    .child(crate::ui::kit::icon(
                        if is_rtl() {
                            "caret-left"
                        } else {
                            "caret-right"
                        },
                        16.,
                        p.fg_muted,
                    ))
            }
            Item::Command(c) => {
                let (name, line) = commands::words_of(c);
                commands::command_row(SharedString::from(format!("shelf-command-{}", c.id)), on)
                    .aria_label(name.clone())
                    .child(commands::command_text(format!("/{name}"), Some(line)))
            }
            Item::Room(id, name, n) => {
                commands::command_row(SharedString::from(format!("shelf-room-{id}")), on)
                    .aria_label(name.clone())
                    .child(crate::ui::kit::icon("speaker-high", 20., p.fg_secondary))
                    .child(words(
                        name_one(name.clone()).into_any_element(),
                        n.map(playing).unwrap_or_default(),
                    ))
                    .when(n.is_some(), |d| d.child(join()))
            }
        };
        self.wire(row.role(gpui::Role::Button), i, item.clone(), cx)
            .into_any_element()
    }

    fn heading(
        &self,
        text: String,
        more: Option<&str>,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let more = more.map(str::to_owned);
        hrow()
            .w_full()
            .pt(px(14.))
            .pb(px(6.))
            .gap(px(8.))
            .text_size(px(14.))
            .line_height(px(20.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(p.fg_primary)
                    .child(says(text)),
            )
            .children(more.map(|kind| {
                let id = SharedString::from(format!("shelf-more-{kind}"));
                div()
                    .id(id)
                    .role(gpui::Role::Button)
                    .flex_none()
                    .cursor_pointer()
                    .text_color(p.link)
                    .hover(|d| d.underline())
                    .child(says_one(t("Show more")))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.whole.push(kind.clone());
                        cx.notify();
                    }))
            }))
            .into_any_element()
    }

    /// The server's switch for activities of bots, from the empty shelf
    fn switch_on(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(server) = self.server(cx) else { return };
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        self.error = None;
        cx.notify();
        call(
            &self.state.clone(),
            window,
            cx,
            move |api| async move { api.set_server_room_apps(&server, Some(true), None).await },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(_) => this.load(window, cx),
                    Err((e, _)) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// Nothing to start: who may change it finds the way
    fn nothing(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        // in the call's box only: a chat's panel has commands of apps as well
        if self.in_box() && super::may_switch_on(self.state.read(cx), self.channel()) {
            let on = big_button("shelf-turn-on", t("Turn on").into_owned(), true)
                .on_click(cx.listener(|this, _, window, cx| this.switch_on(window, cx)))
                .into_any_element();
            let text = t("Activities are turned off on this server").into_owned();
            return picker_state(SIGN, text, self.error.clone(), Some(on), p);
        }
        let text = if self.in_box() {
            t("No activities on this server yet")
        } else {
            t("Nothing to start here yet")
        };
        let may_add = self.server(cx).is_some_and(|sv| {
            crate::ui::settings::server::layout::have(
                self.state.read(cx),
                &sv,
                crate::ui::settings::server::layout::bits::MANAGE_SERVER,
            )
        });
        let find = may_add.then(|| {
            big_button("shelf-find", t("Find activities").into_owned(), true)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.away(window, cx);
                    crate::ui::discover::open_on(cx, crate::ui::discover::Tab::Bots);
                    this.state
                        .update(cx, |s, cx| s.navigate(Route::Discover, cx));
                }))
                .into_any_element()
        });
        picker_state(SIGN, text.into_owned(), None, find, p)
    }

    fn list(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let blocks = self.blocks(cx);
        let count: usize = blocks.iter().map(|b| b.items.len()).sum();
        self.at = self.at.min(count.saturating_sub(1));
        let all = self.page == Page::All;
        let searching = !self.words(cx).is_empty();
        let apps = if self.in_box() {
            Some(Ok(vec![]))
        } else {
            commands::apps_here(&self.state.clone(), &self.channel().to_owned(), cx)
        };
        let waits = self.waits > 0 || apps.is_none();

        // each a child of the scroll, so that it finds the chosen one
        let mut body: Vec<AnyElement> = vec![];
        let (mut chosen, mut i) = (0, 0);
        self.ad_row = None;
        // as large as what comes, so that nothing jumps
        if all && self.waits > 0 && !searching {
            let cell = |i: usize| {
                crate::ui::kit::skeleton::pulse_with(
                    div()
                        .flex_1()
                        .h(px(184.))
                        .rounded(px(crate::ui::kit::shape::card()))
                        .bg(p.boxed),
                    SharedString::from(format!("shelf-wait-{i}")),
                    2400,
                    0.35,
                )
            };
            body.push(self.heading(t("Activities").into_owned(), None, p, cx));
            for r in 0..2 {
                body.push(
                    hrow()
                        .w_full()
                        .gap(px(GAP))
                        .pb(px(GAP))
                        .child(cell(r * 2))
                        .child(cell(r * 2 + 1))
                        .into_any_element(),
                );
            }
        }
        for b in &blocks {
            if let Some(title) = &b.title {
                body.push(self.heading(title.clone(), b.more.as_deref(), p, cx));
            }
            if b.ads {
                self.ad_row = Some(body.len());
            }
            let entry = |item: &Item| match item {
                Item::Entry(e) => Some(e.clone()),
                _ => None,
            };
            let rows: Vec<&[Item]> = match b.looks {
                Looks::Icons => vec![&b.items[..]],
                Looks::Cards => b.items.chunks(2).collect(),
                Looks::Lines => b.items.chunks(1).collect(),
            };
            for row in rows {
                if (i..i + row.len()).contains(&self.at) {
                    chosen = body.len();
                }
                let from = i;
                i += row.len();
                let cells = row
                    .iter()
                    .enumerate()
                    .map(|(n, item)| match (b.looks, entry(item)) {
                        (Looks::Icons, Some(e)) => self.small(from + n, &e, p, cx),
                        (Looks::Cards, Some(e)) => self.card(from + n, &e, p, cx),
                        _ => self.row(from + n, item, p, cx),
                    });
                let cells: Vec<AnyElement> = cells.collect();
                body.push(match b.looks {
                    Looks::Icons => hrow()
                        .w_full()
                        .flex_wrap()
                        .gap(px(8.))
                        .children(cells)
                        .into_any_element(),
                    Looks::Cards => hrow()
                        .w_full()
                        .gap(px(GAP))
                        .pb(px(GAP))
                        .items_start()
                        .children(cells)
                        .when(row.len() == 1, |d| {
                            d.child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .p(px(6.))
                                    .border_1()
                                    .border_color(gpui::transparent_black()),
                            )
                        })
                        .into_any_element(),
                    Looks::Lines => v_flex()
                        .w_full()
                        .flex_none()
                        .children(cells)
                        .into_any_element(),
                });
            }
        }
        if all && apps.is_none() && !searching {
            let cell = |i: usize| {
                crate::ui::kit::skeleton::pulse_with(
                    div()
                        .w_full()
                        .h(px(40.))
                        .mb(px(6.))
                        .rounded(px(6.))
                        .bg(p.boxed),
                    SharedString::from(format!("shelf-wait-bot-{i}")),
                    2400,
                    0.35,
                )
            };
            body.push(
                v_flex()
                    .w_full()
                    .pt(px(4.))
                    .child(cell(0))
                    .child(cell(1))
                    .into_any_element(),
            );
        }
        let failed = self.failed || matches!(apps, Some(Err(())));
        if all && failed && !waits {
            let again = big_button("shelf-again", t("Try again").into_owned(), true).on_click(
                cx.listener(|this, _, window, cx| {
                    this.load(window, cx);
                    cx.notify();
                }),
            );
            body.push(picker_state(
                SIGN,
                t("Something went wrong.").into_owned(),
                None,
                Some(again.into_any_element()),
                p,
            ));
        } else if count == 0 && !waits {
            body.push(if searching {
                picker_state(SIGN, t("Nothing found").into_owned(), None, None, p)
            } else {
                self.nothing(p, cx)
            });
        }
        if std::mem::take(&mut self.follow) {
            // the first row shows its heading as well
            self.scroll
                .scroll_to_item(if chosen <= 1 { 0 } else { chosen });
        }
        div()
            .id("shelf-list")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(px(IN))
            .pb(px(IN))
            .children(body)
            .into_any_element()
    }

    fn search_field(&self, p: &Palette, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let all = self.page == Page::All;
        let focused = self.search.read(cx).focus_handle(cx).is_focused(window);
        let start: AnyElement = if all {
            crate::ui::menus::icons::icon("magnifying-glass", 18., p.fg_muted).into_any_element()
        } else {
            div()
                .id("shelf-back")
                .size(px(28.))
                .flex_none()
                .rounded(px(5.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|d| d.bg(p.boxed))
                .child(crate::ui::menus::icons::icon(
                    if is_rtl() {
                        "arrow-right"
                    } else {
                        "arrow-left"
                    },
                    18.,
                    p.fg_muted,
                ))
                .tooltip(crate::ui::kit::tooltip::tooltip(t("Back").into_owned()))
                .on_click(cx.listener(|this, _, window, cx| this.leave(window, cx)))
                .into_any_element()
        };
        let near = if all { 12. } else { 6. };
        hrow()
            .flex_none()
            .mt(px(IN))
            .mb(px(4.))
            .mx(px(IN))
            .h(px(40.))
            .map(|d| {
                if is_rtl() {
                    d.pr(px(near)).pl(px(8.))
                } else {
                    d.pl(px(near)).pr(px(8.))
                }
            })
            .gap(px(8.))
            .rounded(px(crate::ui::kit::shape::field()))
            .border_1()
            .border_color(if focused {
                p.accent
            } else {
                tokens::border_subtle()
            })
            .bg(p.bg_input)
            .child(start)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.search).appearance(false).small()),
            )
            .into_any_element()
    }
}

/// A button of the shelf: the filled one, or the quiet one beside it
pub(super) fn big_button(
    id: &'static str,
    text: String,
    filled: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .role(gpui::Role::Button)
        .aria_label(text.clone())
        .h(px(40.))
        .px(px(16.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(crate::ui::kit::shape::field()))
        .text_size(px(15.))
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .map(|d| {
            if filled {
                d.bg(tokens::accent_fill()).text_color(gpui::white())
            } else {
                d.border_1().border_color(tokens::border_subtle())
            }
        })
        .child(says_one(text))
}

impl Render for Shelf {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let card = match self.page.clone() {
            Page::Card(e) => Some(self.card_page(&e, &p, window, cx)),
            _ => None,
        };
        let on_card = card.is_some();
        let sideways = !on_card && self.search.read(cx).value().is_empty();
        // above the message box there is the head of the chat and of the app
        let most =
            f32::from(window.viewport_size().height) - if self.in_box() { 48. } else { 132. };
        let content = match card {
            Some(c) => c,
            None => {
                let search = self.search_field(&p, window, cx);
                v_flex()
                    .size_full()
                    .child(search)
                    .child(self.list(&p, cx))
                    .into_any_element()
            }
        };
        let in_box = self.in_box();
        let radius = self.radius();
        v_flex()
            .id("shelf")
            .track_focus(&self.focus)
            .w_full()
            .h(px(HEIGHT.min(most.max(240.))))
            .overflow_hidden()
            .rounded(px(radius))
            .text_color(p.fg_primary)
            .text_size(px(14.))
            .when(is_rtl(), |d| d.text_right())
            .when(!in_box, |d| {
                d.border_1()
                    .border_color(tokens::popover_border())
                    .bg(tokens::popover_bg())
                    .shadow_lg()
                    .occlude()
            })
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                cx.stop_propagation();
                this.leave(window, cx)
            }))
            // on a card no field has the keys
            .when(on_card, |d| {
                d.on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, window, cx| {
                    match e.keystroke.key.as_str() {
                        "escape" => {
                            cx.stop_propagation();
                            this.leave(window, cx)
                        }
                        "enter" => {
                            cx.stop_propagation();
                            // still down from the search: this card was not answered
                            if !e.is_held {
                                this.press(false, window, cx)
                            }
                        }
                        _ => {}
                    }
                }))
            })
            .when(!on_card, |d| {
                d.capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                    cx.stop_propagation();
                    this.move_on("down", cx)
                }))
                .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                    cx.stop_propagation();
                    this.move_on("up", cx)
                }))
            })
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
            .when(!in_box, |d| {
                d.on_mouse_down_out(cx.listener(|this, _, window, cx| {
                    // its own menu lies outside of it
                    if !crate::ui::menus::is_open(cx)
                        && !gpui_component::WindowExt::has_active_dialog(window, cx)
                    {
                        this.away(window, cx)
                    }
                }))
            })
            .child(content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_call_decides_the_room() {
        let r = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let all = r(&["a", "b", "c"]);
        assert_eq!(
            room_for(&all, Some("b"), &r(&["c"])).as_deref(),
            Some("b"),
            "the call comes first"
        );
        assert_eq!(
            room_for(&all, Some("elsewhere"), &r(&["c"])).as_deref(),
            Some("c"),
            "it is open there"
        );
        assert_eq!(
            room_for(&all, None, &r(&["a", "c"])),
            None,
            "the person says which"
        );
        assert_eq!(room_for(&all, None, &[]), None);
        assert_eq!(room_for(&r(&["a"]), None, &[]).as_deref(), Some("a"));
        assert_eq!(room_for(&[], Some("a"), &[]), None);
    }

    /// A chat shows what a voice room alone can open as well, after its own
    #[test]
    fn a_chat_offers_what_needs_a_voice_room_apart() {
        let app = |id: &str| {
            serde_json::from_value::<RoomAppCard>(serde_json::json!({"app_id": id, "name": id}))
                .unwrap()
        };
        let chat = RoomAppShelf {
            can_start: false,
            ours: vec!["draw".into()],
            apps: vec![app("A")],
            testing: vec![app("T")],
            ..Default::default()
        };
        let voice = RoomAppShelf {
            can_start: true,
            ours: vec!["watch".into(), "draw".into()],
            apps: vec![app("A"), app("B")],
            testing: vec![app("T"), app("U")],
            ..Default::default()
        };
        let (all, only) = with_voice(chat.clone(), voice);
        assert_eq!(
            (all.ours, only),
            (
                vec!["draw".to_owned(), "watch".into()],
                vec!["watch".to_owned(), "B".into(), "U".into()]
            )
        );
        assert_eq!(
            all.apps
                .iter()
                .chain(&all.testing)
                .map(|a| a.app_id.as_str())
                .collect::<Vec<_>>(),
            ["A", "B", "T", "U"]
        );
        assert!(
            !all.can_start,
            "the right to start in the chat is the chat's"
        );
        assert_eq!(
            with_voice(chat.clone(), RoomAppShelf::default()),
            (chat, vec![])
        );
    }

    #[test]
    fn half_an_ad_counts_and_less_does_not() {
        assert!(
            half_seen(100., 200., 0., 600.)
                && half_seen(100., 200., 200., 600.)
                && half_seen(500., 200., 0., 600.)
        );
        assert!(
            !half_seen(100., 200., 201., 600.)
                && !half_seen(501., 200., 0., 600.)
                && !half_seen(700., 200., 0., 600.)
                && !half_seen(0., 0., 0., 600.)
        );
    }
}
