//! Voice dialogs (`components/modal/modals/`):
//!
//! - `VoiceRoom.tsx` → [`open_voice_room`]: a voice room before joining
//!   (who is in it, the microphone on or off, Join).
//! - `RoomControls.tsx` → [`open_room_controls`]: the controls of a member's
//!   temporary room in a dialog; its body is `RoomControlsPanel.tsx`
//!   (`components/ui/components/features/voice/rooms/`) with `bare`, ported
//!   here with `roomAccess.ts`.
//! - `ScreenShareSettings.tsx` → [`open_screen_share_settings`]: quality, what
//!   is shared, sound, "don't ask again". Layout and the saved choice only;
//!   the capture itself belongs to the voice code, which passes a preview
//!   and the callbacks.

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyView, App, AppContext, Context, Entity, FontWeight, Hsla, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Task,
    Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon, WindowExt as _,
    input::{InputEvent, InputState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde::{Deserialize, Serialize};
use zrzur_core::models as v0;
use zrzur_core::permissions::{Permission, can};
use zrzur_core::store::Store;
use zrzur_i18n::t;

use super::frame::{self, Action, ActionVariant, Frame, Size};
use super::kit;
use crate::state::{AppState, Route};
use crate::ui::settings::parts::{self, Variant, hrow};
use crate::ui::{arg, colors, is_rtl, tf};

// ------------------------------------------------------------ roomAccess

const CONNECT: i64 = 1 << 30;
const SPEAK: i64 = 1 << 31;

/// A voice channel's parts the room dialogs read.
struct Room {
    server: String,
    name: String,
    max_users: Option<usize>,
    /// `voice.temporary`: the member the room belongs to
    owner: Option<String>,
    locked: bool,
    hidden: bool,
    /// someone's own override in the room: (user, allow, deny)
    overrides: Vec<(String, i64, i64)>,
}

fn room(store: &Store, id: &str) -> Option<Room> {
    match store.channels.get(id)? {
        v0::Channel::TextChannel {
            server,
            name,
            voice,
            member_permissions,
            ..
        } => {
            let mut overrides: Vec<(String, i64, i64)> = member_permissions
                .iter()
                .map(|(u, o)| (u.clone(), o.a, o.d))
                .collect();
            overrides.sort();
            Some(Room {
                server: server.clone(),
                name: name.clone(),
                max_users: voice.as_ref().and_then(|v| v.max_users),
                owner: voice.as_ref().and_then(|v| v.temporary.clone()),
                locked: voice.as_ref().is_some_and(|v| v.locked),
                hidden: voice.as_ref().is_some_and(|v| v.hidden),
                overrides,
            })
        }
        _ => None,
    }
}

impl Room {
    fn allow(&self, user: &str) -> i64 {
        self.overrides
            .iter()
            .find(|o| o.0 == user)
            .map_or(0, |o| o.1)
    }
    fn deny(&self, user: &str) -> i64 {
        self.overrides
            .iter()
            .find(|o| o.0 == user)
            .map_or(0, |o| o.2)
    }
    /// Let in: may see and join the room while it is locked or hidden
    fn is_let_in(&self, user: &str) -> bool {
        self.allow(user) & CONNECT != 0
    }
    /// Removed by the room's owner: kept out until let in again
    fn is_removed(&self, user: &str) -> bool {
        self.deny(user) & CONNECT != 0
    }
    /// Muted in this room only
    fn is_muted(&self, user: &str) -> bool {
        self.deny(user) & SPEAK != 0
    }
    /// Everyone the room was opened to, its owner aside
    fn guests(&self) -> Vec<String> {
        self.overrides
            .iter()
            .filter(|o| Some(&o.0) != self.owner.as_ref() && o.1 & CONNECT != 0)
            .map(|o| o.0.clone())
            .collect()
    }
    /// Everyone removed from the room
    fn removed(&self) -> Vec<String> {
        self.overrides
            .iter()
            .filter(|o| Some(&o.0) != self.owner.as_ref() && o.2 & CONNECT != 0)
            .map(|o| o.0.clone())
            .collect()
    }
}

/// People in a voice channel's call, in the order they came.
fn participants(store: &Store, channel: &str) -> Vec<String> {
    store
        .voice
        .get(channel)
        .map(|l| l.iter().map(|s| s.id.clone()).collect())
        .unwrap_or_default()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RoomRole {
    Owner,
    Moderator,
}

/// `roomRole`: the owner's say, a moderator's, or none.
fn room_role(store: &Store, channel: &str, me: Option<&str>) -> Option<RoomRole> {
    let r = room(store, channel)?;
    let owner = r.owner?;
    let me = me?;
    if owner == me {
        Some(RoomRole::Owner)
    } else if can(store, channel, Permission::ManagePermissions) {
        Some(RoomRole::Moderator)
    } else {
        None
    }
}

/// `canJoinVoice`
pub(crate) fn can_join(store: &Store, channel: &str, me: Option<&str>) -> bool {
    if !can(store, channel, Permission::Connect) {
        return false;
    }
    let Some(r) = room(store, channel) else {
        return true;
    };
    let (Some(owner), Some(me)) = (r.owner.as_deref(), me) else {
        return true;
    };
    if !(r.locked || r.hidden) || owner == me {
        return true;
    }
    if r.is_removed(me) {
        return false;
    }
    if r.is_let_in(me) {
        return true;
    }
    // the server's owner, administrators and moderators still get in
    zrzur_core::permissions::has(
        zrzur_core::permissions::server_permissions(store, &r.server),
        Permission::MoveMembers,
    )
}

enum Refusal {
    Permission,
    Locked,
}

/// `joinRefusal`
fn join_refusal(store: &Store, channel: &str, me: Option<&str>) -> Option<Refusal> {
    if !can(store, channel, Permission::Connect) {
        return Some(Refusal::Permission);
    }
    (!can_join(store, channel, me)).then_some(Refusal::Locked)
}

/// Why this person cannot join the room now, in words
pub(crate) fn refused_words(store: &Store, channel: &str, me: Option<&str>) -> Option<String> {
    match join_refusal(store, channel, me) {
        Some(Refusal::Permission) => {
            return Some(t("You don't have permission to join.").into_owned());
        }
        Some(Refusal::Locked) => {
            return Some(t("This room is locked. Its owner can let you in.").into_owned());
        }
        None => {}
    }
    let full = room(store, channel)
        .and_then(|r| r.max_users)
        .is_some_and(|m| participants(store, channel).len() >= m);
    full.then(|| t("This voice channel is full.").into_owned())
}

/// What a person found by the room's search is, seen from this room.
enum Found {
    Owner,
    Here,
    LetIn,
    Removed,
    Elsewhere(String),
    Free,
}

/// `foundState`: only rooms this user can see are named.
fn found_state(store: &Store, channel: &str, r: &Room, user: &str) -> Found {
    if r.owner.as_deref() == Some(user) {
        return Found::Owner;
    }
    if participants(store, channel).iter().any(|u| u == user) {
        return Found::Here;
    }
    if r.is_removed(user) {
        return Found::Removed;
    }
    let elsewhere = store.voice.iter().find_map(|(id, people)| {
        if id == channel || !people.iter().any(|p| p.id == user) {
            return None;
        }
        match store.channels.get(id) {
            Some(v0::Channel::TextChannel { server, name, .. })
                if *server == r.server && can(store, id, Permission::ViewChannel) =>
            {
                Some(name.clone())
            }
            _ => None,
        }
    });
    if let Some(name) = elsewhere {
        return Found::Elsewhere(name);
    }
    if r.is_let_in(user) {
        return Found::LetIn;
    }
    Found::Free
}

/// `--z-danger-muted` (dark): rgb(218 55 60 / 0.16)
#[allow(dead_code)]
fn danger_muted() -> Hsla {
    parts::rgba(218, 55, 60, 0.16)
}

// ------------------------------------------------------------- VoiceRoom

/// The voice room sheet before joining (`VoiceRoomModal`).
pub fn open_voice_room(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    channel: &str,
) -> Entity<VoiceRoom> {
    let voice = crate::voice::entity(cx);
    let view = cx.new(|cx| VoiceRoom::new(state.clone(), voice, channel.to_owned(), cx));
    frame::open(window, cx, Size::Sm, false, view.clone());
    super::dev_view(cx, &view, VoiceRoom::dev);
    view
}

pub struct VoiceRoom {
    state: Entity<AppState>,
    channel: String,
    _subs: Vec<Subscription>,
}

impl VoiceRoom {
    fn new(
        state: Entity<AppState>,
        voice: Entity<crate::voice::VoiceState>,
        channel: String,
        cx: &mut Context<Self>,
    ) -> Self {
        let subs = vec![
            cx.observe(&state, |_, _, cx| cx.notify()),
            cx.observe(&voice, |_, _, cx| cx.notify()),
        ];
        Self {
            state,
            channel,
            _subs: subs,
        }
    }

    /// Development commands: `mic` (toggle), `ok` (join).
    pub fn dev(&mut self, cmd: &str, _arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "mic" => crate::voice::toggle_mute(&self.state, cx),
            "ok" => {
                join_room(&self.state, &self.channel, cx);
                window.close_dialog(cx);
            }
            _ => {}
        }
        cx.notify();
    }
}

/// Opens the room's page and joins its call.
pub(crate) fn join_room(state: &Entity<AppState>, channel: &str, cx: &mut App) {
    let server = room(&state.read(cx).store, channel).map(|r| r.server);
    if let Some(server) = server {
        state.update(cx, |s, cx| {
            s.navigate(
                Route::Channel {
                    server,
                    channel: channel.to_owned(),
                },
                cx,
            )
        });
    }
    crate::voice::join(state, channel, cx);
}

impl Render for VoiceRoom {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let s = self.state.read(cx);
        let me = s.store.me.clone();
        let r = room(&s.store, &self.channel);
        let ids = participants(&s.store, &self.channel);
        let count = ids.len();
        let refused = refused_words(&s.store, &self.channel, me.as_deref());
        let description = refused.clone().unwrap_or_else(|| match count {
            0 => t("No one is here yet. Start the call and others can join.").into_owned(),
            1 => t("1 person is here").into_owned(),
            n => tf("{0} people are here", &[arg(n.to_string())]),
        });
        let server = r.as_ref().map(|r| r.server.clone());
        let people: Vec<(gpui::AnyElement, String)> = ids
            .iter()
            .take(8)
            .map(|id| {
                let url = crate::ui::avatar::user_avatar(s, id, server.as_deref());
                let face = crate::ui::profile::worn::around(
                    s,
                    id,
                    48.,
                    "voice-room",
                    crate::ui::avatar::avatar(url, 48., &p, None).into_any_element(),
                    cx,
                );
                let name = s
                    .store
                    .user(id)
                    .map(|u| u.username.clone())
                    .unwrap_or_default();
                (face, name)
            })
            .collect();
        let name = r.map(|r| r.name).unwrap_or_default();
        // the saved choice, not the call's own state
        let mic_on = crate::voice::get(cx).is_none_or(|v| {
            let v = v.read(cx);
            !v.muted() && !v.deafened()
        });

        let mut frame = Frame::new("voice-room")
            .title(name)
            .description(description);
        frame = if refused.is_some() {
            frame.action(Action::close())
        } else {
            let st = self.state.clone();
            let ch = self.channel.clone();
            frame.action(
                Action::new(t("Join call").into_owned()).on_click(move |window, cx| {
                    join_room(&st, &ch, cx);
                    window.close_dialog(cx);
                }),
            )
        };

        let st = self.state.clone();
        let fg = p.fg_primary;
        let body = v_flex()
            .gap(px(16.))
            .when(count > 0, |d| {
                d.child(
                    hrow()
                        .flex_wrap()
                        .gap(px(12.))
                        .children(people.into_iter().map(|(face, name)| {
                            v_flex()
                                .w(px(64.))
                                .items_center()
                                .gap(px(6.))
                                .text_size(px(12.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.fg_secondary)
                                .child(face)
                                .child(
                                    div()
                                        .max_w_full()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .child(name),
                                )
                        })),
                )
            })
            .when(refused.is_none(), |d| {
                // mute before joining: the choice is kept for the call
                d.child(
                    hrow()
                        .id("voice-room-mic")
                        .items_center()
                        .gap(px(14.))
                        .min_h(px(56.))
                        .py(px(6.))
                        .when(is_rtl(), |d| d.pl(px(14.)).pr(px(6.)))
                        .when(!is_rtl(), |d| d.pl(px(6.)).pr(px(14.)))
                        .rounded(px(14.))
                        .cursor_pointer()
                        .text_size(px(15.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(fg)
                        .bg(frame::box_bg())
                        .border_1()
                        .border_color(frame::box_border())
                        .active(move |d| d.bg(fg.opacity(0.10)))
                        .on_click(move |_, _, cx| crate::voice::toggle_mute(&st, cx))
                        .child(
                            div()
                                .flex_none()
                                .size(px(44.))
                                .flex()
                                .items_center()
                                .justify_center()
                                // bare mic, no tile (Maher 2026-12-15); red when muted
                                .text_color(if mic_on { fg } else { p.danger })
                                .child(
                                    Icon::new(if mic_on { L::Mic } else { L::MicOff })
                                        .size(px(22.)),
                                ),
                        )
                        .child(
                            div().child(
                                if mic_on {
                                    t("Join with microphone on")
                                } else {
                                    t("Join muted")
                                }
                                .into_owned(),
                            ),
                        ),
                )
            });
        frame.child(body)
    }
}

// ---------------------------------------------------------- RoomControls

/// People shown for one search
const RESULTS: usize = 6;
/// Typing pause before the search runs
const SEARCH_DELAY: Duration = Duration::from_millis(250);

/// Does this user control the room of this call? (the call's "Room
/// controls" button shows then)
pub fn controls_room(state: &AppState, channel: &str) -> bool {
    room_role(&state.store, channel, state.store.me.as_deref()).is_some()
}

/// The controls of the room you are in (the call's "Room controls" button).
pub fn open_call_room_controls(state: &Entity<AppState>, window: &mut Window, cx: &mut App) {
    let Some(channel) = crate::voice::current_channel(cx) else {
        return;
    };
    if controls_room(state.read(cx), &channel) {
        open_room_controls(window, cx, state, &channel);
    }
}

thread_local! {
    /// (AccountBar.tsx `roomControlsOpen`) the room's controls opened from
    /// the call card: a small panel right above that card, not a dialog
    static ROOM_PANEL: std::cell::RefCell<Option<Entity<RoomControls>>> = const { std::cell::RefCell::new(None) };
}

/// Redraw the call card the panel hangs on
fn refresh_call(cx: &mut App) {
    if let Some(v) = crate::voice::get(cx) {
        v.update(cx, |_, cx| cx.notify());
    }
    cx.refresh_windows();
}

/// Whether the room panel is open (the card's button looks pressed)
pub fn room_panel_open() -> bool {
    ROOM_PANEL.with(|p| p.borrow().is_some())
}

/// Close the room panel (another card opened, the call ended)
pub fn close_room_panel(cx: &mut App) {
    if ROOM_PANEL.with(|p| p.borrow_mut().take()).is_some() {
        refresh_call(cx);
    }
}

/// The call card's room button: open or close the panel above the card
pub fn toggle_room_panel(state: &Entity<AppState>, window: &mut Window, cx: &mut App) {
    if room_panel_open() {
        close_room_panel(cx);
        return;
    }
    let Some(channel) = crate::voice::current_channel(cx) else {
        return;
    };
    if !controls_room(state.read(cx), &channel) {
        return;
    }
    let view = cx.new(|cx| {
        let mut v = RoomControls::new(state.clone(), channel.clone(), window, cx);
        v.panel = true;
        v
    });
    super::dev_view(cx, &view, RoomControls::dev);
    ROOM_PANEL.with(|p| *p.borrow_mut() = Some(view));
    refresh_call(cx);
}

/// The open panel, right above the call card, as wide as it (the web's
/// `abovePanel()`: 8 px over the card, its reading-start edge lined up)
pub fn room_panel_dock(cx: &App) -> Option<gpui::AnyElement> {
    let view = ROOM_PANEL.with(|p| p.borrow().clone())?;
    // the call moved to another channel: the panel is not for this one
    if crate::voice::current_channel(cx).as_deref() != Some(view.read(cx).channel.as_str()) {
        return None;
    }
    let card = crate::ui::voice::connection::card_bounds()?;
    let rtl = is_rtl();
    let at = gpui::point(
        if rtl {
            card.origin.x + card.size.width
        } else {
            card.origin.x
        },
        card.origin.y - px(8.),
    );
    let anchor = if rtl {
        gpui::Anchor::BottomRight
    } else {
        gpui::Anchor::BottomLeft
    };
    Some(
        gpui::deferred(
            gpui::anchored()
                .position(at)
                .anchor(anchor)
                .position_mode(gpui::AnchoredPositionMode::Window)
                .child(div().w(card.size.width).occlude().child(view)),
        )
        .with_priority(3)
        .into_any_element(),
    )
}

/// The controls of a temporary room as a dialog (`RoomControlsModal`), for
/// its owner or a moderator; it closes when the room is handed over.
pub fn open_room_controls(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    channel: &str,
) -> Entity<RoomControls> {
    let view = cx.new(|cx| RoomControls::new(state.clone(), channel.to_owned(), window, cx));
    frame::open(window, cx, Size::Sm, false, view.clone());
    super::dev_view(cx, &view, RoomControls::dev);
    view
}

/// (fixV) One change to a temporary room, as the panel sends it (the web's
/// `channel.edit` / `editRoom` / `addRoomGuest`…): built in one place, so it
/// is logged and tested.
#[derive(Clone, Debug, PartialEq)]
enum RoomOp {
    /// `PATCH /channels/:id { name }`
    Rename(String),
    /// `PATCH /channels/:id { voice: { max_users } }`, 0 takes it away
    Limit(usize),
    /// `PATCH /channels/:id/room { locked | hidden | owner }`
    Edit(serde_json::Value),
    /// `PUT` (let in) / `DELETE` (take back) `/channels/:id/room/guests/:user`
    Guest(String, bool),
    /// `PUT /channels/:id/room/removed/:user`
    Remove(String),
    /// `PUT` / `DELETE /channels/:id/room/muted/:user`
    Mute(String, bool),
}

impl RoomOp {
    /// What it sends as JSON (the routes are `zrzur-core`'s `edit_channel`
    /// and `room_*`; screens hold no HTTP)
    fn body(&self) -> Option<serde_json::Value> {
        use serde_json::json;
        match self {
            Self::Rename(name) => Some(json!({ "name": name })),
            Self::Limit(n) => Some(json!({ "voice": { "max_users": n } })),
            Self::Edit(body) => Some(body.clone()),
            Self::Guest(..) | Self::Remove(_) | Self::Mute(..) => None,
        }
    }

    /// Sends it; the answer is the room as it is now.
    async fn send(
        self,
        api: zrzur_core::Api,
        channel: String,
    ) -> Result<v0::Channel, zrzur_core::ApiError> {
        match self {
            Self::Rename(_) | Self::Limit(_) => {
                let body = self.body().unwrap_or_default();
                let data: v0::DataEditChannel = serde_json::from_value(body)
                    .map_err(|e| zrzur_core::ApiError::Decode(e.to_string()))?;
                api.edit_channel(&channel, &data).await
            }
            Self::Edit(body) => api.room_edit(&channel, body).await,
            Self::Guest(user, add) => api.room_guest(&channel, &user, add).await,
            Self::Remove(user) => api.room_remove(&channel, &user).await,
            Self::Mute(user, mute) => api.room_mute(&channel, &user, mute).await,
        }
    }

    /// (development builds) What the server would answer for `c`, as its
    /// route does (`voice_rooms.rs`); for the made-up room of `modal room-fake`
    #[cfg(any(debug_assertions, test))]
    fn fake(&self, c: &v0::Channel) -> Option<v0::Channel> {
        const VIEW: i64 = 1 << 20;
        let mut v = serde_json::to_value(c).ok()?;
        let o = v.as_object_mut()?;
        let voice = o.entry("voice").or_insert_with(|| serde_json::json!({}));
        let over = |o: &mut serde_json::Map<String, serde_json::Value>,
                    user: &str,
                    f: &dyn Fn(i64, i64) -> (i64, i64)| {
            let map = o
                .entry("member_permissions")
                .or_insert_with(|| serde_json::json!({}));
            let cur = map
                .get(user)
                .cloned()
                .unwrap_or_else(|| serde_json::json!({ "a": 0, "d": 0 }));
            let (a, d) = f(
                cur["a"].as_i64().unwrap_or(0),
                cur["d"].as_i64().unwrap_or(0),
            );
            map[user] = serde_json::json!({ "a": a, "d": d });
        };
        match self {
            Self::Rename(name) => {
                o.insert("name".into(), name.clone().into());
            }
            Self::Limit(n) => {
                voice["max_users"] = (*n).into();
                if *n == 0 {
                    voice.as_object_mut()?.remove("max_users");
                }
            }
            Self::Edit(body) => {
                for k in ["locked", "hidden"] {
                    if let Some(b) = body.get(k) {
                        voice[k] = b.clone();
                    }
                }
                if let Some(owner) = body.get("owner") {
                    voice["temporary"] = owner.clone();
                }
            }
            Self::Guest(user, true) => over(o, user, &|a, d| (a | CONNECT | VIEW, d & !CONNECT)),
            Self::Guest(user, false) => over(o, user, &|a, d| (a & !(CONNECT | VIEW), d)),
            Self::Remove(user) => over(o, user, &|a, d| (a & !CONNECT, d | CONNECT)),
            Self::Mute(user, mute) => {
                let mute = *mute;
                over(o, user, &move |a, d| {
                    (a, if mute { d | SPEAK } else { d & !SPEAK })
                })
            }
        }
        serde_json::from_value(v).ok()
    }
}

#[cfg(debug_assertions)]
thread_local! {
    /// the made-up room of `modal room-fake`
    static FAKE_ROOM: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

#[cfg(debug_assertions)]
fn is_fake_room(channel: &str) -> bool {
    FAKE_ROOM.with(|f| f.borrow().as_deref() == Some(channel))
}

/// (fixV, development builds) `modal room-fake`: a made-up temporary room of
/// yours in the open server, a made-up call in it, and the room's panel open
/// above the call card. Nothing is joined, and what the panel changes is
/// logged and made up here, never sent.
#[cfg(debug_assertions)]
fn dev_fake_room(state: &Entity<AppState>, window: &mut Window, cx: &mut App) {
    const ID: &str = "01ZZZZZZZZZZZZZZZZFAKER00M";
    let (me, name, server) = {
        let s = state.read(cx);
        let me = s.store.me.clone().unwrap_or_default();
        let name = s
            .store
            .user(&me)
            .map(|u| u.username.clone())
            .unwrap_or_default();
        let server = s
            .current_server()
            .map(str::to_owned)
            .or_else(|| s.store.servers.keys().min().cloned());
        (me, name, server)
    };
    let Some(server) = server else {
        log::warn!("room-fake: no server");
        return;
    };
    let Ok(channel) = serde_json::from_value::<v0::Channel>(serde_json::json!({
        "channel_type": "TextChannel", "_id": ID, "server": server, "name": name,
        "voice": { "temporary": me },
    })) else {
        return;
    };
    FAKE_ROOM.with(|f| *f.borrow_mut() = Some(ID.to_owned()));
    state.update(cx, |s, cx| {
        s.apply_event(zrzur_core::types::EventV1::ChannelCreate(channel), cx)
    });
    let voice = crate::voice::entity(cx);
    voice.update(cx, |v, cx| {
        *v = crate::voice::VoiceState::dev_fake(ID, &me, &[], None);
        cx.notify();
    });
    close_room_panel(cx);
    toggle_room_panel(state, window, cx);
    log::info!(
        "room-fake: room {ID} in {server}, panel open {}",
        room_panel_open()
    );
}

pub struct RoomControls {
    state: Entity<AppState>,
    channel: String,
    name: Entity<InputState>,
    query: Entity<InputState>,
    /// the action running now, by key: one at a time
    pending: Option<String>,
    found: Vec<String>,
    searching: bool,
    searched: bool,
    notice: String,
    asked: u64,
    /// the name as the server has it, to follow renames by others
    known_name: String,
    had_role: bool,
    /// shown as the panel above the call card (not in a dialog)
    panel: bool,
    _search: Option<Task<()>>,
    _subs: Vec<Subscription>,
}

impl RoomControls {
    fn new(
        state: Entity<AppState>,
        channel: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (known_name, had_role) = {
            let s = state.read(cx);
            let me = s.store.me.clone();
            (
                room(&s.store, &channel).map(|r| r.name).unwrap_or_default(),
                room_role(&s.store, &channel, me.as_deref()).is_some(),
            )
        };
        let name = cx.new(|cx| InputState::new(window, cx).default_value(known_name.clone()));
        let query = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t("Find a member of this server").into_owned())
        });
        let subs = vec![
            cx.subscribe_in(
                &name,
                window,
                |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
                    InputEvent::PressEnter { .. } => this.rename(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &query,
                window,
                |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
                    InputEvent::PressEnter { .. } => {
                        let text = this.query_text(cx);
                        this.search(text, None, window, cx);
                    }
                    InputEvent::Change => {
                        let text = this.query_text(cx);
                        this.search(text, Some(SEARCH_DELAY), window, cx);
                    }
                    _ => {}
                },
            ),
            cx.observe_in(&state, window, |this: &mut Self, state, window, cx| {
                let (now, role) = {
                    let s = state.read(cx);
                    let me = s.store.me.clone();
                    (
                        room(&s.store, &this.channel).map(|r| r.name),
                        room_role(&s.store, &this.channel, me.as_deref()),
                    )
                };
                // someone else renamed it meanwhile: show what it is called now
                if let Some(now) = now
                    && now != this.known_name
                {
                    this.known_name = now.clone();
                    this.name.update(cx, |s, cx| s.set_value(now, window, cx));
                }
                // handed over, or the room is gone: the controls are no longer yours
                if this.had_role && role.is_none() {
                    this.had_role = false;
                    if this.panel {
                        cx.defer(close_room_panel);
                    } else {
                        window.close_dialog(cx);
                    }
                    return;
                }
                cx.notify();
            }),
        ];
        Self {
            state,
            channel,
            name,
            query,
            pending: None,
            found: Vec::new(),
            searching: false,
            searched: false,
            notice: String::new(),
            asked: 0,
            known_name,
            had_role,
            panel: false,
            _search: None,
            _subs: subs,
        }
    }

    /// Development commands: `type <name>`, `save`, `find <text>`, `lock`,
    /// `hide`, `more`, `less`; (lane core) `mute|unmute|remove|letin|takeback
    /// <username>`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => self
                .name
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "save" => self.rename(window, cx),
            "find" => {
                self.query
                    .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx));
                self.search(arg.trim().to_owned(), None, window, cx);
            }
            "lock" => self.toggle(true, window, cx),
            "hide" => self.toggle(false, window, cx),
            "more" => self.step(true, window, cx),
            "less" => self.step(false, window, cx),
            "mute" | "unmute" | "remove" | "letin" | "takeback" => {
                let user = {
                    let s = self.state.read(cx);
                    s.store
                        .users
                        .values()
                        .find(|u| u.username == arg.trim())
                        .map(|u| u.id.clone())
                };
                let Some(user) = user else { return };
                match cmd {
                    "letin" => self.let_in(user, window, cx),
                    "remove" => self.run(
                        format!("remove-{user}"),
                        None,
                        RoomOp::Remove(user),
                        window,
                        cx,
                    ),
                    "takeback" => self.run(
                        format!("out-{user}"),
                        None,
                        RoomOp::Guest(user, false),
                        window,
                        cx,
                    ),
                    _ => {
                        let mute = cmd == "mute";
                        self.run(
                            format!("mute-{user}"),
                            None,
                            RoomOp::Mute(user, mute),
                            window,
                            cx,
                        )
                    }
                }
            }
            _ => {}
        }
        cx.notify();
    }

    fn query_text(&self, cx: &App) -> String {
        self.query.read(cx).value().trim().to_owned()
    }

    fn name_of(&self, id: &str, cx: &App) -> String {
        let s = self.state.read(cx);
        let server = room(&s.store, &self.channel).map(|r| r.server);
        let n = crate::ui::people::name_in(&s.store, id, server.as_deref());
        if n.is_empty() {
            t("Someone").into_owned()
        } else {
            n
        }
    }

    fn busy(&self) -> bool {
        self.pending.is_some()
    }

    /// Sends one change; one at a time. (fixV) Every step is logged, and the
    /// server's answer (the room as it is now) goes into the store at once:
    /// the switches, the limit and the lists no longer wait for the socket's
    /// update, which never came when the socket was down or behind.
    fn run(
        &mut self,
        key: String,
        done: Option<String>,
        op: RoomOp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(running) = &self.pending {
            log::info!("room panel: {key} skipped, {running} still running");
            return;
        }
        log::info!(
            "room panel: {key} in {}: {op:?} {}",
            self.channel,
            op.body().map(|b| b.to_string()).unwrap_or_default()
        );
        #[cfg(debug_assertions)]
        if is_fake_room(&self.channel) {
            // the made-up room of `modal room-fake`: nothing is sent, the
            // server's answer is made up here
            let answer = self
                .state
                .read(cx)
                .store
                .channels
                .get(&self.channel)
                .and_then(|c| op.fake(c))
                .ok_or_else(|| "no room".to_owned());
            self.pending = Some(key.clone());
            self.notice.clear();
            cx.notify();
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(300))
                    .await;
                let _ = this.update(cx, |this, cx| this.finish(&key, done, answer, cx));
            })
            .detach();
            return;
        }
        if self.state.read(cx).api.is_none() {
            log::warn!("room panel: {key}: not signed in");
            return;
        }
        self.pending = Some(key.clone());
        self.notice.clear();
        cx.notify();
        let channel = self.channel.clone();
        super::call(
            &self.state,
            window,
            cx,
            move |api| op.send(api, channel),
            move |this: &mut Self, r: Result<v0::Channel, String>, _, cx| {
                this.finish(&key, done, r, cx)
            },
        );
    }

    fn finish(
        &mut self,
        key: &str,
        done: Option<String>,
        r: Result<v0::Channel, String>,
        cx: &mut Context<Self>,
    ) {
        self.pending = None;
        match r {
            Ok(channel) => {
                log::info!("room panel: {key} done");
                self.state.update(cx, |s, cx| {
                    s.apply_event(zrzur_core::types::EventV1::ChannelCreate(channel), cx)
                });
                if let Some(done) = done {
                    self.notice = done;
                }
            }
            Err(e) => {
                log::warn!("room panel: {key} failed: {e}");
                self.state.update(cx, |s, cx| s.show_error(e, cx));
            }
        }
        cx.notify();
    }

    fn rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = self
            .name
            .read(cx)
            .value()
            .trim()
            .chars()
            .take(32)
            .collect::<String>();
        if next.is_empty() || next == self.known_name {
            return;
        }
        self.run(
            "rename".into(),
            Some(t("Saved.").into_owned()),
            RoomOp::Rename(next),
            window,
            cx,
        );
    }

    fn limit(&self, cx: &App) -> usize {
        room(&self.state.read(cx).store, &self.channel)
            .and_then(|r| r.max_users)
            .unwrap_or(0)
    }

    /// 0 takes the limit away; the server caps the rest
    fn set_limit(&mut self, next: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.run(
            "limit".into(),
            None,
            RoomOp::Limit(next.min(99)),
            window,
            cx,
        );
    }

    fn step(&mut self, more: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let limit = self.limit(cx);
        if more && limit < 99 {
            self.set_limit(if limit == 0 { 2 } else { limit + 1 }, window, cx);
        } else if !more && limit > 0 {
            self.set_limit(limit - 1, window, cx);
        }
    }

    /// The lock (`true`) or hidden switch.
    fn toggle(&mut self, lock: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = room(&self.state.read(cx).store, &self.channel) else {
            return;
        };
        let (key, body) = if lock {
            ("room-lock", serde_json::json!({ "locked": !r.locked }))
        } else {
            ("room-hide", serde_json::json!({ "hidden": !r.hidden }))
        };
        self.run(key.into(), None, RoomOp::Edit(body), window, cx);
    }

    fn let_in(&mut self, user: String, window: &mut Window, cx: &mut Context<Self>) {
        let done = tf("{0} can join now.", &[arg(self.name_of(&user, cx))]);
        self.run(
            format!("in-{user}"),
            Some(done),
            RoomOp::Guest(user, true),
            window,
            cx,
        );
    }

    /// Live search: runs after a short pause, and only the latest answer counts.
    fn search(
        &mut self,
        text: String,
        delay: Option<Duration>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.asked += 1;
        let ask = self.asked;
        log::debug!(
            "room search #{ask} ({} chars, delay {:?})",
            text.chars().count(),
            delay
        );
        if text.is_empty() {
            self._search = None;
            self.found.clear();
            self.searched = false;
            self.searching = false;
            cx.notify();
            return;
        }
        let Some(server) = room(&self.state.read(cx).store, &self.channel).map(|r| r.server) else {
            return;
        };
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        self._search = Some(cx.spawn_in(window, async move |this, cx| {
            if let Some(d) = delay {
                cx.background_executor().timer(d).await;
            }
            let _ = this.update(cx, |this, cx| {
                this.searching = true;
                cx.notify();
            });
            let result =
                crate::runtime::run(async move { api.query_members(&server, &text).await }).await;
            let _ = this.update(cx, |this, cx| {
                log::debug!(
                    "room search #{ask} answered (latest #{}, ok {})",
                    this.asked,
                    matches!(result, Ok(Ok(_)))
                );
                if ask != this.asked {
                    return;
                }
                this.searching = false;
                match result {
                    Ok(Ok(found)) => {
                        let me = this.state.read(cx).store.me.clone();
                        let ids: Vec<String> =
                            found.members.iter().map(|m| m.id.user.clone()).collect();
                        this.state.update(cx, |s, cx| {
                            for u in found.users {
                                s.store.upsert_user(u);
                            }
                            for m in found.members {
                                s.store
                                    .members
                                    .insert((m.id.server.clone(), m.id.user.clone()), m);
                            }
                            cx.notify();
                        });
                        let store = &this.state.read(cx).store;
                        this.found = ids
                            .into_iter()
                            .filter(|id| {
                                Some(id) != me.as_ref()
                                    && store.user(id).is_none_or(|u| u.bot.is_none())
                            })
                            .take(RESULTS)
                            .collect();
                        this.searched = true;
                    }
                    Ok(Err(e)) => {
                        let msg = super::error_message(&e);
                        this.state.update(cx, |s, cx| s.show_error(msg, cx));
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        this.state.update(cx, |s, cx| s.show_error(msg, cx));
                    }
                }
                cx.notify();
            });
        }));
    }
}

/// `Small`: a 32-high quiet button, 13/600.
fn small_button(
    fg: Hsla,
    id: impl Into<gpui::ElementId>,
    disabled: bool,
    busy: bool,
) -> gpui::Stateful<gpui::Div> {
    hrow()
        .id(id)
        .flex_none()
        .h(px(32.))
        .px(px(12.))
        .gap(px(6.))
        .items_center()
        .rounded(px(8.))
        .bg(fg.opacity(0.07))
        .text_color(fg)
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .when(busy, |d| d.opacity(0.6))
        .when(disabled && !busy, |d| d.opacity(0.4))
        .when(!disabled && !busy, |d| {
            d.cursor_pointer().hover(move |d| d.bg(fg.opacity(0.12)))
        })
}

/// `IconButton`: 32 square, a 16px icon.
#[allow(clippy::too_many_arguments)]
fn icon_button(
    fg: Hsla,
    danger: Hsla,
    id: impl Into<gpui::ElementId>,
    icon: L,
    disabled: bool,
    busy: bool,
    pressed: bool,
    danger_hover: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .size(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .bg(fg.opacity(0.07))
        .text_color(if pressed { danger } else { fg })
        .when(busy, |d| d.opacity(0.6))
        .when(disabled && !busy, |d| d.opacity(0.4))
        .when(!disabled && !busy, |d| {
            d.cursor_pointer().hover(move |d| {
                let d = d.bg(fg.opacity(0.12));
                if danger_hover {
                    d.text_color(danger)
                } else {
                    d
                }
            })
        })
        .child(Icon::new(icon).size(px(16.)))
}

/// `Tag`: a small pill after a name; `on` in the accent.
fn tag(p: &crate::theme::Palette, label: String, on: bool) -> impl IntoElement {
    div()
        .flex_none()
        .when(is_rtl(), |d| d.mr(px(8.)))
        .when(!is_rtl(), |d| d.ml(px(8.)))
        .px(px(6.))
        .rounded_full()
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(if on { gpui::white() } else { p.fg_secondary })
        .bg(if on {
            p.accent
        } else {
            p.fg_primary.opacity(0.08)
        })
        .child(label)
}

/// `Person`: a row with a name and its buttons.
fn person(fg: Hsla, name: impl IntoElement) -> gpui::Div {
    hrow()
        .items_center()
        .gap(px(8.))
        .min_h(px(40.))
        .when(is_rtl(), |d| d.pr(px(12.)).pl(px(4.)))
        .when(!is_rtl(), |d| d.pl(px(12.)).pr(px(4.)))
        .rounded(px(8.))
        .bg(frame::box_bg())
        .border_1()
        .border_color(frame::box_border())
        .child(
            hrow()
                .flex_1()
                .min_w_0()
                .items_center()
                .overflow_hidden()
                .whitespace_nowrap()
                .child(name),
        )
}

fn group_title(p: &crate::theme::Palette, s: impl Into<SharedString>) -> impl IntoElement {
    frame::field_label(p, s)
}

fn empty_line(p: &crate::theme::Palette, s: impl Into<SharedString>) -> gpui::Div {
    let s: SharedString = s.into();
    div()
        .text_size(px(12.))
        .text_color(p.fg_secondary)
        .child(crate::ui::dir_text::says_wrap(s.as_ref()))
}

/// `SwitchText`: a bold title over a quiet line.
fn switch_text(p: &crate::theme::Palette, title: String, line: String) -> impl IntoElement {
    v_flex()
        .flex_1()
        .min_w_0()
        .gap(px(2.))
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(p.fg_secondary)
                // (fixV) in Arabic a wrapped line keeps its first words on
                // the first line (they came out in reverse line order)
                .child(crate::ui::dir_text::says_wrap(line)),
        )
}

/// `Knob` (RoomControlsPanel.tsx:804): 36×20, a 16px dot that moves 16
/// when on; `--z-accent-fill` / `--z-on-accent` when on. (lane kit, review
/// item 8/19) the dot and the colours ease over `.15s ease` as on the web.
fn knob(p: &crate::theme::Palette, id: &'static str, on: bool) -> impl IntoElement {
    use crate::ui::kit::presence::{Curve, lerp, lerp_color, tweened};
    let tk = crate::ui::frame::tok::current();
    let (off_bg, on_bg, off_dot, on_dot) = (
        p.fg_primary.opacity(0.18),
        tk.accent_fill,
        p.fg_secondary,
        tk.on_accent,
    );
    tweened(
        gpui::SharedString::from(format!("{id}-knob")),
        if on { 1. } else { 0. },
        150,
        Curve::Ease,
        move |v| {
            let start = lerp(2., 18., v);
            div()
                .flex_none()
                .relative()
                .w(px(36.))
                .h(px(20.))
                .rounded_full()
                .bg(lerp_color(off_bg, on_bg, v))
                .child(
                    div()
                        .absolute()
                        .top(px(2.))
                        .when(is_rtl(), |d| d.right(px(start)))
                        .when(!is_rtl(), |d| d.left(px(start)))
                        .size(px(16.))
                        .rounded_full()
                        .bg(lerp_color(off_dot, on_dot, v)),
                )
                .into_any_element()
        },
    )
}

impl Render for RoomControls {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = {
            let s = self.state.read(cx);
            let me = s.store.me.clone();
            if room_role(&s.store, &self.channel, me.as_deref()) == Some(RoomRole::Moderator) {
                t("Moderate room")
            } else {
                t("Your room")
            }
            .into_owned()
        };
        let body = self.body(window, cx);
        if !self.panel {
            return body;
        }
        // RoomControlsPanel `Box`: the call card's own chrome, so the two read
        // as one piece; a title and a close button instead of a dialog's
        let close = div()
            .id("room-panel-close")
            .flex_none()
            .size(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .cursor_pointer()
            .text_color(crate::ui::frame::tok::fg_secondary())
            .hover(|d| {
                d.bg(crate::ui::frame::tok::nav_hover())
                    .text_color(crate::ui::frame::tok::fg_primary())
            })
            .tooltip(crate::ui::kit::tooltip::tooltip(t("Close").into_owned()))
            .on_click(|_, _, cx| close_room_panel(cx))
            .child(crate::ui::frame::icon("x", 18.));
        v_flex()
            .id("room-panel")
            .gap(px(12.))
            .p(px(12.))
            .max_h(px(560.))
            .overflow_y_scroll()
            .rounded(px(12.))
            .border_1()
            .border_color(crate::ui::frame::tok::dock_border())
            .bg(crate::ui::frame::tok::bg_dock())
            .shadow_lg()
            .child(
                hrow()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(14.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(crate::ui::frame::tok::fg_primary())
                            .child(crate::ui::dir_text::says(title)),
                    )
                    .child(close),
            )
            .child(body)
            .into_any_element()
    }
}

impl RoomControls {
    /// The controls; in a dialog `Frame`, or bare for the panel
    fn body(&mut self, window: &Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let p = colors(cx);
        let fg = p.fg_primary;
        let (r, role, inside) = {
            let s = self.state.read(cx);
            let me = s.store.me.clone();
            let inside: Vec<String> = participants(&s.store, &self.channel)
                .into_iter()
                .filter(|id| {
                    Some(id) != me.as_ref() && s.store.user(id).is_none_or(|u| u.bot.is_none())
                })
                .collect();
            (
                room(&s.store, &self.channel),
                room_role(&s.store, &self.channel, me.as_deref()),
                inside,
            )
        };
        let moderating = role == Some(RoomRole::Moderator);
        let frame = Frame::new("room-controls")
            .title(if moderating { t("Moderate room") } else { t("Your room") }.into_owned())
            .description(
                if moderating {
                    t("You can change this room because you moderate the server.")
                } else {
                    t("This room is yours while you are in it. It is removed when everyone has left.")
                }
                .into_owned(),
            )
            .action(Action::new(t("Done").into_owned()).variant(ActionVariant::Text));
        let Some(r) = r else {
            return if self.panel {
                div().into_any_element()
            } else {
                frame.into_any_element()
            };
        };

        let busy = self.busy();
        let pending = self.pending.clone();
        let is = |k: &str| pending.as_deref() == Some(k);
        let typed = self.name.read(cx).value().trim().to_owned();
        let save_off = busy || typed.is_empty() || typed == self.known_name;
        let limit = r.max_users.unwrap_or(0);
        let owner = r.owner.clone();
        let present: Vec<String> = participants(&self.state.read(cx).store, &self.channel);
        let guests: Vec<String> = r
            .guests()
            .into_iter()
            .filter(|id| !present.contains(id))
            .collect();
        let removed = r.removed();
        let border = parts::card_border();

        let switch_row = |id: &'static str,
                          icon: L,
                          title: String,
                          line: String,
                          on: bool,
                          lock: bool,
                          cx: &mut Context<Self>| {
            hrow()
                .id(id)
                .items_center()
                .gap(px(12.))
                .min_h(px(52.))
                .px(px(12.))
                .py(px(8.))
                .border_t_1()
                .border_color(border)
                .text_color(fg)
                .when(busy, |d| d.opacity(0.6))
                .when(!busy, |d| {
                    d.cursor_pointer().hover(move |d| d.bg(fg.opacity(0.04)))
                })
                .on_click(cx.listener(move |this, _, window, cx| this.toggle(lock, window, cx)))
                .child(Icon::new(icon).size(px(20.)).text_color(p.fg_secondary))
                .child(switch_text(&p, title, line))
                .child(knob(&p, id, on))
        };

        let step = |id: &'static str, icon: L, off: bool, more: bool, cx: &mut Context<Self>| {
            div()
                .id(id)
                .size(px(32.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .bg(fg.opacity(0.07))
                .text_color(fg)
                .when(off, |d| d.opacity(0.4))
                .when(!off, |d| {
                    d.cursor_pointer().hover(move |d| d.bg(fg.opacity(0.12)))
                })
                .on_click(cx.listener(move |this, _, window, cx| this.step(more, window, cx)))
                .child(Icon::new(icon).size(px(16.)))
        };

        let settings = v_flex()
            .rounded(px(10.))
            .border_1()
            .border_color(border)
            .bg(frame::box_bg())
            .overflow_hidden()
            .child(
                hrow()
                    .items_center()
                    .gap(px(12.))
                    .min_h(px(52.))
                    .px(px(12.))
                    .py(px(8.))
                    .child(Icon::new(L::Users).size(px(20.)).text_color(p.fg_secondary))
                    .child(switch_text(
                        &p,
                        t("People at most").into_owned(),
                        if limit == 0 {
                            t("No limit").into_owned()
                        } else {
                            limit.to_string()
                        },
                    ))
                    .child(
                        hrow()
                            .items_center()
                            .gap(px(4.))
                            .child(step(
                                "room-limit-less",
                                L::Minus,
                                busy || limit == 0,
                                false,
                                cx,
                            ))
                            .child(step(
                                "room-limit-more",
                                L::Plus,
                                busy || limit >= 99,
                                true,
                                cx,
                            )),
                    ),
            )
            .child(switch_row(
                "room-lock",
                L::Lock,
                t("Locked").into_owned(),
                if r.locked {
                    t("Only you and the people you let in can join. People already inside stay.")
                } else {
                    t("Anyone in the server who can see the room can join.")
                }
                .into_owned(),
                r.locked,
                true,
                cx,
            ))
            .child(switch_row(
                "room-hide",
                L::EyeOff,
                t("Hidden").into_owned(),
                if r.hidden {
                    t("Only you and the people you let in can see the room.")
                } else {
                    t("The room shows in the channel list.")
                }
                .into_owned(),
                r.hidden,
                false,
                cx,
            ));

        let name_row = hrow()
            .items_center()
            .gap(px(8.))
            // (lane inputs) the app's one field look
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(crate::ui::kit::text_field::input_field(
                        "room-name",
                        &self.name,
                        crate::ui::kit::text_field::FieldLook::default(),
                        false,
                        window,
                        cx,
                    )),
            )
            .child(
                small_button(fg, "room-rename", save_off, is("rename"))
                    .on_click(cx.listener(|this, _, window, cx| this.rename(window, cx)))
                    .child(t("Save").into_owned()),
            );

        let mut body = v_flex()
            .gap(px(12.))
            .text_size(px(14.))
            .text_color(fg)
            .child(name_row)
            .child(settings);

        if !inside.is_empty() {
            let mut list = v_flex().gap(px(6.));
            for id in inside {
                let name = self.name_of(&id, cx);
                let muted = r.is_muted(&id);
                let is_owner = owner.as_deref() == Some(id.as_str());
                let mut name_el = hrow()
                    .items_center()
                    .child(div().overflow_hidden().text_ellipsis().child(name));
                if is_owner {
                    name_el = name_el.child(tag(&p, t("Owner").into_owned(), false));
                }
                if muted {
                    name_el = name_el.child(tag(&p, t("Muted here").into_owned(), false));
                }
                let mut row = person(fg, name_el);
                if !is_owner {
                    let (a, b, c) = (id.clone(), id.clone(), id.clone());
                    row = row
                        .child(
                            icon_button(
                                fg,
                                p.danger,
                                SharedString::from(format!("room-mute-{id}")),
                                if muted { L::MicOff } else { L::Mic },
                                busy,
                                is(&format!("mute-{id}")),
                                muted,
                                false,
                            )
                            .tooltip({
                                let tip = if muted {
                                    t("Unmute in this room")
                                } else {
                                    t("Mute in this room")
                                }
                                .into_owned();
                                move |window, cx| {
                                    crate::ui::kit::tooltip::tooltip(tip.clone())(window, cx)
                                }
                            })
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    let user = a.clone();
                                    this.run(
                                        format!("mute-{user}"),
                                        None,
                                        RoomOp::Mute(user, !muted),
                                        window,
                                        cx,
                                    );
                                },
                            )),
                        )
                        .child(
                            icon_button(
                                fg,
                                p.danger,
                                SharedString::from(format!("room-remove-{id}")),
                                L::UserMinus,
                                busy,
                                is(&format!("remove-{id}")),
                                false,
                                true,
                            )
                            .tooltip({
                                let tip = t("Remove from the room").into_owned();
                                move |window, cx| {
                                    crate::ui::kit::tooltip::tooltip(tip.clone())(window, cx)
                                }
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let user = b.clone();
                                let done = tf(
                                    "{0} was removed and can't come back until you let them in.",
                                    &[arg(this.name_of(&user, cx))],
                                );
                                this.run(
                                    format!("remove-{user}"),
                                    Some(done),
                                    RoomOp::Remove(user),
                                    window,
                                    cx,
                                );
                            })),
                        )
                        .child(
                            small_button(
                                fg,
                                SharedString::from(format!("room-give-{id}")),
                                busy,
                                is(&format!("give-{id}")),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let user = c.clone();
                                let op = RoomOp::Edit(serde_json::json!({ "owner": user }));
                                this.run(format!("give-{user}"), None, op, window, cx);
                            }))
                            .child(Icon::new(L::Crown).size(px(14.)))
                            .child(t("Hand over").into_owned()),
                        );
                }
                list = list.child(row);
            }
            body = body.child(
                v_flex()
                    .gap(px(8.))
                    .child(group_title(&p, t("In the room").into_owned()))
                    .child(list),
            );
        }

        // let someone in
        let mut found_list = v_flex().gap(px(6.));
        {
            let states: Vec<(String, String, Found)> = {
                let store = &self.state.read(cx).store;
                self.found
                    .iter()
                    .map(|id| {
                        (
                            id.clone(),
                            crate::ui::people::name_in(&store, id, Some(&r.server)),
                            found_state(store, &self.channel, &r, id),
                        )
                    })
                    .collect()
            };
            for (id, name, state) in states {
                let name = if name.is_empty() {
                    t("Someone").into_owned()
                } else {
                    name
                };
                let note = match &state {
                    Found::Owner => {
                        Some(tag(&p, t("Owner").into_owned(), false).into_any_element())
                    }
                    Found::Here => {
                        Some(tag(&p, t("In the room").into_owned(), false).into_any_element())
                    }
                    Found::LetIn => {
                        Some(tag(&p, t("Can join").into_owned(), true).into_any_element())
                    }
                    Found::Removed => {
                        Some(tag(&p, t("Removed").into_owned(), false).into_any_element())
                    }
                    Found::Elsewhere(room) if !room.is_empty() => {
                        Some(tag(&p, tf("In {0}", &[arg(room.clone())]), false).into_any_element())
                    }
                    _ => None,
                };
                let name_el = hrow()
                    .items_center()
                    .child(div().overflow_hidden().text_ellipsis().child(name))
                    .when_some(note, |d, n| d.child(n));
                let mut row = person(fg, name_el);
                if matches!(state, Found::Free | Found::Elsewhere(_) | Found::Removed) {
                    let user = id.clone();
                    row = row.child(
                        small_button(
                            fg,
                            SharedString::from(format!("room-let-in-{id}")),
                            busy,
                            is(&format!("in-{id}")),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.let_in(user.clone(), window, cx)
                        }))
                        .child(
                            if matches!(state, Found::Removed) {
                                t("Let in again")
                            } else {
                                t("Let in")
                            }
                            .into_owned(),
                        ),
                    );
                }
                found_list = found_list.child(row);
            }
        }
        body = body.child(
            v_flex()
                .gap(px(8.))
                .child(group_title(&p, t("Let someone in").into_owned()))
                .child(crate::ui::kit::text_field::input_field(
                    "room-let-in",
                    &self.query,
                    crate::ui::kit::text_field::FieldLook::default().icon("magnifying-glass"),
                    false,
                    window,
                    cx,
                ))
                .child(empty_line(
                    &p,
                    t("The people you let in can join and see the room while it is locked or hidden.").into_owned(),
                ))
                .child(found_list)
                .when(self.searching && self.found.is_empty(), |d| {
                    d.child(empty_line(&p, t("Searching…").into_owned()))
                })
                .when(self.searched && !self.searching && self.found.is_empty(), |d| {
                    d.child(empty_line(&p, t("Nobody in this server by that name.").into_owned()))
                }),
        );

        if !guests.is_empty() {
            let mut list = v_flex().gap(px(6.));
            for id in guests {
                let user = id.clone();
                list = list.child(
                    person(
                        fg,
                        div()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(self.name_of(&id, cx)),
                    )
                    .child(
                        small_button(
                            fg,
                            SharedString::from(format!("room-out-{id}")),
                            busy,
                            is(&format!("out-{id}")),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let user = user.clone();
                            this.run(
                                format!("out-{user}"),
                                None,
                                RoomOp::Guest(user, false),
                                window,
                                cx,
                            );
                        }))
                        .child(t("Take back").into_owned()),
                    ),
                );
            }
            body = body.child(
                v_flex()
                    .gap(px(8.))
                    .child(group_title(&p, t("People you let in").into_owned()))
                    .child(list),
            );
        }

        if !removed.is_empty() {
            let mut list = v_flex().gap(px(6.));
            for id in removed {
                let user = id.clone();
                list = list.child(
                    person(
                        fg,
                        div()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(self.name_of(&id, cx)),
                    )
                    .child(
                        small_button(
                            fg,
                            SharedString::from(format!("room-again-{id}")),
                            busy,
                            is(&format!("in-{id}")),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.let_in(user.clone(), window, cx)
                        }))
                        .child(t("Let in again").into_owned()),
                    ),
                );
            }
            body = body.child(
                v_flex()
                    .gap(px(8.))
                    .child(group_title(&p, t("Removed from the room").into_owned()))
                    .child(list),
            );
        }

        if !self.notice.is_empty() {
            body = body.child(empty_line(&p, self.notice.clone()));
        }
        if self.panel {
            body.into_any_element()
        } else {
            frame.child(body).into_any_element()
        }
    }
}

// ---------------------------------------------------- ScreenShareSettings

/// What is shared: text and slides stay sharp, video and games stay smooth.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScreenShareContent {
    Detail,
    #[default]
    Motion,
}

/// How much of the connection a share takes
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShareData {
    /// For a slow upload
    Less,
    #[default]
    Automatic,
    /// Sharper in fast games, for a fast upload
    More,
}

impl ShareData {
    /// Of the usual rate
    pub fn percent(self) -> u32 {
        match self {
            ShareData::Less => 50,
            ShareData::Automatic => 100,
            ShareData::More => 160,
        }
    }
}

/// The saved screen share choice (the web's `state.voice.screenShare*`):
/// `data_dir/screen_share.json`. The voice code reads it to skip the dialog
/// when `ask` is off.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreenShareSaved {
    pub quality: String,
    pub content: ScreenShareContent,
    pub ask: bool,
    pub audio: bool,
    pub data: ShareData,
}

impl Default for ScreenShareSaved {
    fn default() -> Self {
        Self {
            quality: "720p30".into(),
            content: ScreenShareContent::Motion,
            ask: true,
            // the computer's sound: off until chosen for a share (K35)
            audio: false,
            data: ShareData::Automatic,
        }
    }
}

fn saved_file() -> std::path::PathBuf {
    crate::session::data_dir().join("screen_share.json")
}

/// The saved screen share choice.
pub fn screen_share_saved() -> ScreenShareSaved {
    std::fs::read_to_string(saved_file())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Saves the screen share choice (Settings › Voice changes it too).
pub fn save_screen_share(saved: &ScreenShareSaved) {
    if let Ok(text) = serde_json::to_string_pretty(saved) {
        let _ = std::fs::write(saved_file(), text);
    }
}

/// `offeredQuality`: the saved one if offered, else the first.
fn offered_quality(qualities: &[(String, String)], stored: &str) -> String {
    if qualities.iter().any(|q| q.0 == stored) {
        stored.to_owned()
    } else {
        qualities.first().map(|q| q.0.clone()).unwrap_or_default()
    }
}

/// Chosen: (quality name, share audio, content).
pub type ScreenShareCallback = Rc<dyn Fn(String, bool, ScreenShareContent, &mut Window, &mut App)>;

/// What the voice code passes to [`open_screen_share_settings`].
pub struct ScreenShareRequest {
    /// (name, full name), e.g. ("1080p60", "1080p · 60 FPS")
    pub qualities: Vec<(String, String)>,
    /// the shared source has sound that can be shared
    pub audio: bool,
    /// the local screen track, drawn above the choices
    pub preview: Option<AnyView>,
    pub callback: ScreenShareCallback,
    /// the dialog was closed without starting
    pub on_cancel: Rc<dyn Fn(&mut App)>,
}

/// "Screen share settings" before a share starts (`ScreenShareSettingsModal`).
pub fn open_screen_share_settings(
    window: &mut Window,
    cx: &mut App,
    _state: &Entity<AppState>,
    request: ScreenShareRequest,
) -> Entity<ScreenShareSettings> {
    let view = cx.new(|cx| ScreenShareSettings::new(request, cx));
    frame::open(window, cx, Size::Md, false, view.clone());
    super::dev_view(cx, &view, ScreenShareSettings::dev);
    view
}

pub struct ScreenShareSettings {
    qualities: Vec<(String, String)>,
    has_audio: bool,
    preview: Option<AnyView>,
    callback: ScreenShareCallback,
    quality: String,
    content: ScreenShareContent,
    audio: bool,
    dont_ask: bool,
    started: bool,
}

impl ScreenShareSettings {
    fn new(request: ScreenShareRequest, cx: &mut Context<Self>) -> Self {
        let saved = screen_share_saved();
        let on_cancel = request.on_cancel.clone();
        // closed by Cancel, the X, Escape or a click outside: not started
        cx.on_release(move |this: &mut Self, cx| {
            if !this.started {
                on_cancel(cx);
            }
        })
        .detach();
        Self {
            quality: offered_quality(&request.qualities, &saved.quality),
            content: saved.content,
            audio: request.audio && saved.audio,
            has_audio: request.audio,
            qualities: request.qualities,
            preview: request.preview,
            callback: request.callback,
            dont_ask: false,
            started: false,
        }
    }

    /// Development commands: `quality <name>`, `content detail|motion`,
    /// `audio`, `dontask`, `ok`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "quality" => self.quality = arg.to_owned(),
            "content" => {
                self.content = if arg == "detail" {
                    ScreenShareContent::Detail
                } else {
                    ScreenShareContent::Motion
                }
            }
            "audio" => self.audio = self.has_audio && !self.audio,
            "dontask" => self.dont_ask = !self.dont_ask,
            "ok" => self.submit(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dont_ask {
            save_screen_share(&ScreenShareSaved {
                quality: self.quality.clone(),
                content: self.content,
                ask: false,
                audio: self.audio,
                data: screen_share_saved().data,
            });
        }
        self.started = true;
        let f = self.callback.clone();
        f(
            self.quality.clone(),
            self.audio && self.has_audio,
            self.content,
            window,
            cx,
        );
        window.close_dialog(cx);
    }
}

/// A few choices side by side, the chosen one filled. One shape for all, so
/// a long language may wrap them.
fn button_group<T: Clone + PartialEq + 'static>(
    p: &crate::theme::Palette,
    id: &str,
    value: &T,
    options: Vec<(T, String)>,
    cx: &mut Context<ScreenShareSettings>,
    set: fn(&mut ScreenShareSettings, T),
) -> impl IntoElement {
    let mut row = hrow().flex_wrap().gap(px(8.));
    for (i, (v, label)) in options.into_iter().enumerate() {
        let active = &v == value;
        let b = parts::button(
            p,
            SharedString::from(format!("{id}-{i}")),
            label,
            if active {
                Variant::Filled
            } else {
                Variant::Tonal
            },
        )
        .rounded(px(10.))
        .on_click(cx.listener(move |this, _, _, cx| {
            set(this, v.clone());
            cx.notify();
        }));
        row = row.child(b);
    }
    row
}

impl Render for ScreenShareSettings {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let mut column = v_flex().gap(px(16.)).text_color(p.fg_primary);
        if self.qualities.len() > 1 {
            let options = self
                .qualities
                .iter()
                .map(|q| (q.0.clone(), q.1.clone()))
                .collect();
            let value = self.quality.clone();
            column = column.child(
                v_flex()
                    .gap(px(8.))
                    .child(frame::field_label(&p, t("Quality").into_owned()))
                    .child(button_group(
                        &p,
                        "share-quality",
                        &value,
                        options,
                        cx,
                        |this, v| this.quality = v,
                    )),
            );
        } else {
            // one quality on offer: say it, instead of a bar with one button
            let full = self
                .qualities
                .first()
                .map(|q| q.1.clone())
                .unwrap_or_default();
            column = column.child(div().child(format!("{}: {full}", t("Quality"))));
        }
        let content = self.content;
        column = column.child(
            v_flex()
                .gap(px(8.))
                .child(frame::field_label(
                    &p,
                    t("What you usually share").into_owned(),
                ))
                .child(button_group(
                    &p,
                    "share-content",
                    &content,
                    vec![
                        (
                            ScreenShareContent::Detail,
                            t("Text and slides").into_owned(),
                        ),
                        (
                            ScreenShareContent::Motion,
                            t("Video and games").into_owned(),
                        ),
                    ],
                    cx,
                    |this, v| this.content = v,
                ))
                .child(frame::helper(
                    &p,
                    t("Sharper text, or smoother movement.").into_owned(),
                )),
        );
        if self.has_audio {
            let view = cx.entity();
            column = column.child(kit::checkbox(
                "share-audio",
                self.audio,
                false,
                t("Share audio").into_owned(),
                cx,
                move |v, _, cx| {
                    view.update(cx, |this, cx| {
                        this.audio = v;
                        cx.notify();
                    })
                },
            ));
        }
        let view = cx.entity();
        column = column.child(kit::checkbox(
            "share-dont-ask",
            self.dont_ask,
            false,
            t("Don't ask me again").into_owned(),
            cx,
            move |v, _, cx| {
                view.update(cx, |this, cx| {
                    this.dont_ask = v;
                    cx.notify();
                })
            },
        ));
        if !self.has_audio {
            column = column.child(div().text_size(px(13.)).child(crate::ui::dir_text::says(t(
                "This browser cannot share sound from here.",
            ))));
        }
        let view = cx.entity();
        Frame::new("screen-share-settings")
            .title(t("Screen share settings").into_owned())
            .action(Action::cancel())
            .action(
                Action::new(t("Start sharing").into_owned()).on_click(move |window, cx| {
                    view.update(cx, |this, cx| this.submit(window, cx));
                }),
            )
            .when_some(self.preview.clone(), |f, preview| {
                f.child(
                    div()
                        .w_full()
                        .max_h(px(400.))
                        .p(px(8.))
                        .rounded(px(12.))
                        .overflow_hidden()
                        .flex()
                        .justify_center()
                        .child(preview),
                )
            })
            .child(column)
    }
}

// ---------------------------------------------------------- dev commands

/// Development command `modal <name> [args]` for the dialogs in this file;
/// false when the name is not one of them. `.` = the channel on screen.
pub fn dev_open(
    name: &str,
    args: &[&str],
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> bool {
    let channel = |cx: &App| match args.first().copied() {
        None | Some(".") => state.read(cx).current_channel(),
        Some(id) => Some(id.to_owned()),
    };
    match name {
        "voice-room" => {
            if let Some(ch) = channel(cx) {
                open_voice_room(window, cx, state, &ch);
            }
            true
        }
        "room-controls" => {
            if let Some(ch) = channel(cx) {
                open_room_controls(window, cx, state, &ch);
            }
            true
        }
        #[cfg(debug_assertions)]
        "room-fake" => {
            dev_fake_room(state, window, cx);
            true
        }
        "screen-share-settings" => {
            let qualities = vec![
                ("720p30".to_owned(), "720p · 30 FPS".to_owned()),
                ("1080p30".to_owned(), "1080p · 30 FPS".to_owned()),
                ("1080p60".to_owned(), "1080p · 60 FPS".to_owned()),
            ];
            let audio = args.first().copied() != Some("noaudio");
            open_screen_share_settings(
                window,
                cx,
                state,
                ScreenShareRequest {
                    qualities,
                    audio,
                    preview: None,
                    callback: Rc::new(|q, a, c, _, _| {
                        log::info!("screen share: {q} audio={a} {c:?}")
                    }),
                    on_cancel: Rc::new(|_| log::info!("screen share: cancelled")),
                },
            );
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod room_tests {
    use super::{RoomOp, room};
    use serde_json::json;
    use zrzur_core::models as v0;
    use zrzur_core::store::Store;

    /// (fixV) each control sends a body the backend's routes read
    /// (`crates/delta/src/routes/channels/voice_rooms.rs`, `channel_edit.rs`);
    /// the routes themselves: `zrzur-core` `routes::tests::room_routes`
    #[test]
    fn the_room_panel_sends_bodies_the_server_reads() {
        assert_eq!(
            RoomOp::Rename("Hi".into()).body(),
            Some(json!({ "name": "Hi" }))
        );
        assert_eq!(
            RoomOp::Limit(3).body(),
            Some(json!({ "voice": { "max_users": 3 } }))
        );
        assert_eq!(
            RoomOp::Limit(0).body(),
            Some(json!({ "voice": { "max_users": 0 } }))
        );
        assert_eq!(
            RoomOp::Edit(json!({ "locked": true })).body(),
            Some(json!({ "locked": true }))
        );
        assert_eq!(RoomOp::Guest("U".into(), true).body(), None);
        for op in [
            RoomOp::Rename("Hi".into()),
            RoomOp::Limit(0),
            RoomOp::Limit(99),
        ] {
            let data: v0::DataEditChannel = serde_json::from_value(op.body().unwrap()).unwrap();
            assert!(data.name.is_some() || data.voice.is_some_and(|v| v.max_users.is_some()));
        }
        for body in [
            json!({ "locked": true }),
            json!({ "hidden": true }),
            json!({ "owner": "U" }),
        ] {
            assert!(serde_json::from_value::<v0::DataEditRoom>(body).is_ok());
        }
    }

    /// (fixV) the answer reaches the store and the panel reads it: lock,
    /// hide, limit, let in, remove, mute
    #[test]
    fn the_answer_shows_in_the_panel() {
        let mut s = Store::default();
        let c: v0::Channel = serde_json::from_value(json!({
            "channel_type": "TextChannel", "_id": "C", "server": "S", "name": "Maher",
            "voice": { "temporary": "ME" }
        }))
        .unwrap();
        s.channels.insert("C".into(), c);
        let mut apply = |s: &mut Store, op: RoomOp| {
            let next = op.fake(s.channels.get("C").unwrap()).unwrap();
            s.apply(zrzur_core::types::EventV1::ChannelCreate(next));
        };
        apply(&mut s, RoomOp::Edit(json!({ "locked": true })));
        assert!(room(&s, "C").unwrap().locked);
        apply(&mut s, RoomOp::Edit(json!({ "hidden": true })));
        assert!(room(&s, "C").unwrap().hidden);
        apply(&mut s, RoomOp::Edit(json!({ "locked": false })));
        assert!(!room(&s, "C").unwrap().locked);
        apply(&mut s, RoomOp::Limit(2));
        assert_eq!(room(&s, "C").unwrap().max_users, Some(2));
        apply(&mut s, RoomOp::Limit(0));
        assert_eq!(room(&s, "C").unwrap().max_users, None);
        apply(&mut s, RoomOp::Rename("Mine".into()));
        assert_eq!(room(&s, "C").unwrap().name, "Mine");
        apply(&mut s, RoomOp::Guest("U".into(), true));
        assert_eq!(room(&s, "C").unwrap().guests(), vec!["U".to_owned()]);
        apply(&mut s, RoomOp::Remove("U".into()));
        assert_eq!(room(&s, "C").unwrap().removed(), vec!["U".to_owned()]);
        assert!(room(&s, "C").unwrap().guests().is_empty());
        apply(&mut s, RoomOp::Mute("V".into(), true));
        assert!(room(&s, "C").unwrap().is_muted("V"));
        apply(&mut s, RoomOp::Mute("V".into(), false));
        assert!(!room(&s, "C").unwrap().is_muted("V"));
    }
}
