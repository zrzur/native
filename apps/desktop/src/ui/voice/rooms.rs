//! The controls of a member's temporary room (the web's
//! `rooms/RoomControlsPanel.tsx`, `rooms/roomAccess.ts`, and the dialog
//! `modals/RoomControls.tsx`): its name, the people limit, locked and
//! hidden, who is inside (mute here, remove, hand over), letting people in
//! and taking that back. Only for the room's owner or a moderator; the
//! server refuses everyone else. Opened from the call's "Room controls"
//! button.

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Task, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    WindowExt as _, h_flex,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use serde_json::{Value, json};
use zrzur_core::models as v0;
use zrzur_core::permissions::Permission as P;
use zrzur_core::routes_core::RoomAction;
use zrzur_i18n::t;

use super::{icon, tok};
use crate::state::AppState;
use crate::ui::menus::perm;
use crate::ui::{arg, tf};
use crate::voice;

/// Search answers shown at most
const RESULTS: usize = 6;
/// The pause after typing before the search runs (ms)
const SEARCH_DELAY: u64 = 250;
const CONNECT: i64 = 1 << 30;
const SPEAK: i64 = 1 << 31;

/// The owner's say, a moderator's, or none (`roomRole`)
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum RoomRole {
    Owner,
    Moderator,
}

fn voice_of(channel: Option<&v0::Channel>) -> Option<&v0::VoiceInformation> {
    match channel {
        Some(v0::Channel::TextChannel { voice: Some(v), .. }) => Some(v),
        _ => None,
    }
}

pub fn room_role(state: &AppState, channel: &str, me: &str) -> Option<RoomRole> {
    let owner = voice_of(state.store.channels.get(channel))?.temporary.clone()?;
    if owner == me {
        return Some(RoomRole::Owner);
    }
    perm::channel(state, channel, P::ManagePermissions).then_some(RoomRole::Moderator)
}

/// Does this user control the call's room? (the call's button shows then)
pub fn controls_room(state: &AppState, channel: &str) -> bool {
    let me = state.store.me.clone().unwrap_or_default();
    room_role(state, channel, &me).is_some()
}

fn overrides(channel: Option<&v0::Channel>, user: &str) -> (i64, i64) {
    match channel {
        Some(v0::Channel::TextChannel { member_permissions, .. }) => {
            member_permissions.get(user).map(|o| (o.a, o.d)).unwrap_or((0, 0))
        }
        _ => (0, 0),
    }
}

/// Let in: may see and join the room while it is locked or hidden
pub fn is_let_in(channel: Option<&v0::Channel>, user: &str) -> bool {
    overrides(channel, user).0 & CONNECT != 0
}
/// Removed by the room's owner: kept out until let in again
pub fn is_removed(channel: Option<&v0::Channel>, user: &str) -> bool {
    overrides(channel, user).1 & CONNECT != 0
}
/// Muted in this room only
pub fn is_room_muted(channel: Option<&v0::Channel>, user: &str) -> bool {
    overrides(channel, user).1 & SPEAK != 0
}

/// What someone found by the search is, seen from this room (`foundState`)
#[derive(Clone, PartialEq, Debug)]
enum Found {
    Owner,
    Here,
    LetIn,
    Removed,
    Elsewhere(String),
    Free,
}

/// Open the controls as a dialog
pub fn open(state: &Entity<AppState>, window: &mut Window, cx: &mut App) {
    let Some(channel) = voice::current_channel(cx) else { return };
    let me = state.read(cx).store.me.clone().unwrap_or_default();
    let Some(role) = room_role(state.read(cx), &channel, &me) else { return };
    let view = cx.new(|cx| Controls::new(state.clone(), channel, window, cx));
    let title = if role == RoomRole::Moderator { t("Moderate room") } else { t("Your room") }.into_owned();
    crate::ui::modals::show(window, cx, Some(title), 440., view);
}

pub struct Controls {
    state: Entity<AppState>,
    channel: String,
    name: Entity<InputState>,
    query: Entity<InputState>,
    pending: Option<String>,
    notice: String,
    found: Vec<String>,
    searching: bool,
    searched: bool,
    asked: u64,
    _search: Option<Task<()>>,
    _subs: Vec<Subscription>,
}

impl Controls {
    fn new(state: Entity<AppState>, channel: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let now = match state.read(cx).store.channels.get(&channel) {
            Some(v0::Channel::TextChannel { name, .. }) => name.clone(),
            _ => String::new(),
        };
        let name = cx.new(|cx| InputState::new(window, cx).default_value(now));
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(t("Find a member of this server").into_owned()));
        let subs = vec![
            cx.subscribe(&name, |this, _, ev: &InputEvent, cx| match ev {
                InputEvent::PressEnter { .. } => this.rename(cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
            cx.subscribe(&query, |this, input, ev: &InputEvent, cx| match ev {
                InputEvent::Change => {
                    let text = input.read(cx).value().trim().to_string();
                    this.typed(text, false, cx);
                }
                InputEvent::PressEnter { .. } => {
                    let text = input.read(cx).value().trim().to_string();
                    this.typed(text, true, cx);
                }
                _ => {}
            }),
            // (lane core) checks on the local stack: `rooms-act
            // mute|unmute|remove|letin|takeback|lock|unlock <username>`
            cx.subscribe(&state, |this, state, ev: &crate::state::StateEvent, cx| {
                let crate::state::StateEvent::Dev(cmd) = ev else { return };
                if cmd.name != "rooms-act" {
                    return;
                }
                let mut it = cmd.arg.split_whitespace();
                let what = it.next().unwrap_or_default().to_owned();
                let who = it.next().unwrap_or_default();
                let user = state.read(cx).store.users.values().find(|u| u.username == who).map(|u| u.id.clone()).unwrap_or_default();
                let action = match what.as_str() {
                    "mute" => RoomAction::Mute { user, muted: true },
                    "unmute" => RoomAction::Mute { user, muted: false },
                    "remove" => RoomAction::Remove(user),
                    "letin" => RoomAction::LetIn(user),
                    "takeback" => RoomAction::TakeBack(user),
                    "lock" => RoomAction::Settings(json!({ "locked": true })),
                    "unlock" => RoomAction::Settings(json!({ "locked": false })),
                    _ => return,
                };
                this.run(format!("dev-{what}"), action, Some(what), cx);
            }),
            // the room changed elsewhere (renamed, handed over, removed): draw again
            cx.observe(&state, |this, state, cx| {
                let me = state.read(cx).store.me.clone().unwrap_or_default();
                if room_role(state.read(cx), &this.channel, &me).is_none() {
                    this.pending = None;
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
            notice: String::new(),
            found: Vec::new(),
            searching: false,
            searched: false,
            asked: 0,
            _search: None,
            _subs: subs,
        }
    }

    /// One action at a time; a refusal shows as the notice
    fn run(&mut self, key: String, action: RoomAction, done: Option<String>, cx: &mut Context<Self>) {
        if self.pending.is_some() {
            return;
        }
        let Some(api) = self.state.read(cx).api.clone() else { return };
        let channel = self.channel.clone();
        self.pending = Some(key);
        self.notice.clear();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let r = crate::runtime::run(async move { api.room_action(&channel, &action).await }).await;
            let _ = this.update(cx, |this, cx| {
                this.pending = None;
                this.notice = match r {
                    Ok(Ok(())) => done.unwrap_or_default(),
                    Ok(Err(e)) => e.to_string(),
                    Err(e) => e.to_string(),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn rename(&mut self, cx: &mut Context<Self>) {
        let next = self.name.read(cx).value().trim().to_string();
        if next.is_empty() || Some(next.as_str()) == self.channel_name(cx).as_deref() {
            return;
        }
        self.run("rename".into(), RoomAction::EditChannel(json!({ "name": next })), Some(t("Saved.").into_owned()), cx);
    }

    fn channel_name(&self, cx: &App) -> Option<String> {
        match self.state.read(cx).store.channels.get(&self.channel) {
            Some(v0::Channel::TextChannel { name, .. }) => Some(name.clone()),
            _ => None,
        }
    }

    /// 0 takes the limit away; the server caps the rest
    fn set_limit(&mut self, next: usize, cx: &mut Context<Self>) {
        self.run("limit".into(), RoomAction::EditChannel(json!({ "voice": { "max_users": next.min(99) } })), None, cx);
    }

    /// Live search: runs after a short pause, only the latest answer counts
    fn typed(&mut self, text: String, now: bool, cx: &mut Context<Self>) {
        self.asked += 1;
        let ask = self.asked;
        if text.is_empty() {
            self.found.clear();
            self.searched = false;
            self.searching = false;
            self._search = None;
            cx.notify();
            return;
        }
        let Some(api) = self.state.read(cx).api.clone() else { return };
        let Some(server) = self.server(cx) else { return };
        let me = self.state.read(cx).store.me.clone().unwrap_or_default();
        self._search = Some(cx.spawn(async move |this, cx| {
            if !now {
                cx.background_executor().timer(std::time::Duration::from_millis(SEARCH_DELAY)).await;
            }
            let _ = this.update(cx, |this, cx| {
                this.searching = true;
                cx.notify();
            });
            let r = crate::runtime::run(async move { api.query_members_as::<Value>(&server, &text).await }).await;
            let _ = this.update(cx, |this, cx| {
                if ask != this.asked {
                    return;
                }
                this.searching = false;
                match r {
                    Ok(Ok(v)) => {
                        let bots: Vec<String> = v["users"]
                            .as_array()
                            .map(|u| u.iter().filter(|u| u.get("bot").is_some_and(|b| !b.is_null())).filter_map(|u| u["_id"].as_str().map(str::to_owned)).collect())
                            .unwrap_or_default();
                        this.found = v["members"]
                            .as_array()
                            .map(|m| m.iter().filter_map(|m| m["_id"]["user"].as_str().map(str::to_owned)).collect::<Vec<_>>())
                            .unwrap_or_default()
                            .into_iter()
                            .filter(|id| *id != me && !bots.contains(id))
                            .take(RESULTS)
                            .collect();
                        this.searched = true;
                    }
                    Ok(Err(e)) => this.notice = e.to_string(),
                    Err(e) => this.notice = e.to_string(),
                }
                cx.notify();
            });
        }));
    }

    fn server(&self, cx: &App) -> Option<String> {
        match self.state.read(cx).store.channels.get(&self.channel) {
            Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
            _ => None,
        }
    }

    fn found_state(&self, s: &AppState, user: &str) -> Found {
        let ch = s.store.channels.get(&self.channel);
        let inside = |c: &str| s.store.voice.get(c).is_some_and(|l| l.iter().any(|v| v.id == user));
        if voice_of(ch).and_then(|v| v.temporary.as_deref()) == Some(user) {
            return Found::Owner;
        }
        if inside(&self.channel) {
            return Found::Here;
        }
        if is_removed(ch, user) {
            return Found::Removed;
        }
        // only rooms this user can see are named
        let server = self.server_in(s);
        let elsewhere = s.store.channels.iter().find_map(|(id, c)| match c {
            v0::Channel::TextChannel { server: sv, name, voice: Some(_), .. }
                if *id != self.channel && Some(sv.as_str()) == server.as_deref() && inside(id) =>
            {
                Some(name.clone())
            }
            _ => None,
        });
        if let Some(room) = elsewhere {
            return Found::Elsewhere(room);
        }
        if is_let_in(ch, user) {
            return Found::LetIn;
        }
        Found::Free
    }

    fn server_in(&self, s: &AppState) -> Option<String> {
        match s.store.channels.get(&self.channel) {
            Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
            _ => None,
        }
    }
}

#[cfg(test)]
fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// A small button (`Small`)
fn small(id: SharedString, label: String, glyph: Option<&'static str>, busy: bool) -> gpui::Stateful<gpui::Div> {
    let mut bg = tok::fg_primary();
    bg.a = 0.07;
    let mut hover = tok::fg_primary();
    hover.a = 0.12;
    h_flex()
        .id(id)
        .flex_none()
        .h(px(32.))
        .px(px(12.))
        .gap(px(6.))
        .rounded(px(8.))
        .bg(bg)
        .hover(move |d| d.bg(hover))
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .when(busy, |d| d.opacity(0.5))
        .when_some(glyph, |d, g| d.child(icon(g, 14., tok::fg_primary())))
        .child(label)
}

/// A square icon button (`IconButton`, `Step`)
fn square(id: SharedString, glyph: &'static str, label: String, danger: bool, busy: bool) -> gpui::Stateful<gpui::Div> {
    let mut bg = tok::fg_primary();
    bg.a = 0.07;
    let mut hover = tok::fg_primary();
    hover.a = 0.12;
    div()
        .id(id)
        .size(px(32.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .bg(bg)
        .hover(move |d| d.bg(hover))
        .cursor_pointer()
        .when(busy, |d| d.opacity(0.5))
        .child(icon(glyph, 16., if danger { tok::danger() } else { tok::fg_primary() }))
        .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
}

fn tag(text: String) -> AnyElement {
    let mut bg = tok::fg_primary();
    bg.a = 0.08;
    div().ml(px(8.)).px(px(6.)).rounded_full().text_size(px(11.)).text_color(tok::fg_secondary()).bg(bg).child(text).into_any_element()
}

fn group_title(text: String) -> AnyElement {
    div().text_size(px(12.)).font_weight(FontWeight::BOLD).text_color(tok::fg_secondary()).child(text).into_any_element()
}

fn person(id: SharedString) -> gpui::Stateful<gpui::Div> {
    let mut bg = tok::fg_primary();
    bg.a = 0.05;
    h_flex().id(id).min_h(px(40.)).pl(px(12.)).pr(px(4.)).gap(px(8.)).rounded(px(8.)).bg(bg)
}

impl Render for Controls {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.state.read(cx);
        let me = s.store.me.clone().unwrap_or_default();
        let role = room_role(s, &self.channel, &me);
        let ch = s.store.channels.get(&self.channel);
        let info = voice_of(ch).cloned();
        let owner = info.as_ref().and_then(|v| v.temporary.clone()).unwrap_or_default();
        let server = self.server_in(s);
        let name_of = |id: &str| s.store.display_name(id, server.as_deref());
        let limit = info.as_ref().and_then(|v| v.max_users).unwrap_or(0);
        let locked = info.as_ref().is_some_and(|v| v.locked);
        let hidden = info.as_ref().is_some_and(|v| v.hidden);
        let is_bot = |id: &str| s.store.user(id).is_some_and(|u| u.bot.is_some());
        let inside: Vec<String> = s.store.voice.get(&self.channel).map(|l| l.iter().map(|v| v.id.clone()).filter(|id| *id != me && !is_bot(id)).collect()).unwrap_or_default();
        let in_call = |id: &str| s.store.voice.get(&self.channel).is_some_and(|l| l.iter().any(|v| v.id == id));
        let (guests, removed): (Vec<String>, Vec<String>) = match ch {
            Some(v0::Channel::TextChannel { member_permissions, .. }) => (
                member_permissions.keys().filter(|id| **id != owner && is_let_in(ch, id) && !in_call(id)).cloned().collect(),
                member_permissions.keys().filter(|id| is_removed(ch, id)).cloned().collect(),
            ),
            _ => (Vec::new(), Vec::new()),
        };
        let busy = self.pending.is_some();
        let pending = self.pending.clone();
        let is = |k: &str| pending.as_deref() == Some(k);
        let typed_name = self.name.read(cx).value().trim().to_string();
        let can_save = !busy && !typed_name.is_empty() && Some(typed_name.as_str()) != self.channel_name(cx).as_deref();
        let entity = cx.entity();

        let mut col = v_flex().w_full().gap(px(12.)).text_size(px(14.)).text_color(tok::fg_primary());
        if role.is_none() {
            return col.into_any_element();
        }
        if role == Some(RoomRole::Moderator) {
            col = col.child(div().text_size(px(12.)).text_color(tok::fg_secondary()).child(crate::ui::dir_text::says_line(tf("You are moderating {0}'s room.", &[arg(name_of(&owner))]))));
        } else {
            col = col.child(div().text_size(px(12.)).text_color(tok::fg_secondary()).child(crate::ui::dir_text::says(t("This room is yours while you are in it. It is removed when everyone has left."))));
        }

        // name
        let e = entity.clone();
        col = col.child(
            h_flex()
                .gap(px(8.))
                .child(div().flex_1().child(Input::new(&self.name)))
                .child(small("room-rename".into(), t("Save").into_owned(), None, !can_save).on_click(move |_, _, cx| {
                    e.update(cx, |this, cx| this.rename(cx));
                })),
        );

        // settings in one box
        let row = || h_flex().gap(px(12.)).min_h(px(52.)).px(px(12.)).py(px(8.));
        let texts = |title: String, line: String| {
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(title))
                .child(div().text_size(px(12.)).text_color(tok::fg_secondary()).child(line))
        };
        let (e1, e2) = (entity.clone(), entity.clone());
        let limit_row = row()
            .child(icon("users-three", 20., tok::fg_secondary()))
            .child(texts(t("People at most").into_owned(), if limit == 0 { t("No limit").into_owned() } else { limit.to_string() }))
            .child(
                h_flex()
                    .gap(px(4.))
                    .child(square("room-limit-less".into(), "minus", t("Fewer people").into_owned(), false, busy || limit == 0).on_click(move |_, _, cx| {
                        e1.update(cx, |this, cx| {
                            if this.pending.is_none() && limit > 0 {
                                this.set_limit(limit - 1, cx)
                            }
                        })
                    }))
                    .child(square("room-limit-more".into(), "plus", t("More people").into_owned(), false, busy || limit >= 99).on_click(move |_, _, cx| {
                        e2.update(cx, |this, cx| {
                            if this.pending.is_none() && limit < 99 {
                                this.set_limit(if limit == 0 { 2 } else { limit + 1 }, cx)
                            }
                        })
                    })),
            );
        let switch = |id: &'static str, glyph: &'static str, title: String, line: String, on: bool, body: Value| {
            let e = entity.clone();
            let mut knob_bg = tok::fg_primary();
            knob_bg.a = 0.18;
            row()
                .id(id)
                .w_full()
                .cursor_pointer()
                .hover(|d| d.bg(tok::nav_hover()))
                .child(icon(glyph, 20., tok::fg_secondary()))
                .child(texts(title, line))
                .child(
                    div()
                        .relative()
                        .w(px(36.))
                        .h(px(20.))
                        .flex_none()
                        .rounded_full()
                        .bg(if on { tok::accent() } else { knob_bg })
                        .child(div().absolute().top(px(2.)).left(px(if on { 18. } else { 2. })).size(px(16.)).rounded_full().bg(gpui::white())),
                )
                .on_click(move |_, _, cx| {
                    let b = body.clone();
                    e.update(cx, |this, cx| this.run(id.into(), RoomAction::Settings(b), None, cx))
                })
        };
        let lock_row = switch(
            "room-lock",
            if locked { "lock-simple" } else { "lock-simple-open" },
            t("Locked").into_owned(),
            if locked {
                t("Only you and the people you let in can join. People already inside stay.")
            } else {
                t("Anyone in the server who can see the room can join.")
            }
            .into_owned(),
            locked,
            json!({ "locked": !locked }),
        );
        let hide_row = switch(
            "room-hide",
            "eye-slash",
            t("Hidden").into_owned(),
            if hidden { t("Only you and the people you let in can see the room.") } else { t("The room shows in the channel list.") }.into_owned(),
            hidden,
            json!({ "hidden": !hidden }),
        );
        col = col.child(
            v_flex()
                .rounded(px(10.))
                .border_1()
                .border_color(tok::border_subtle())
                .bg(tok::box_bg())
                .overflow_hidden()
                .child(limit_row)
                .child(div().h(px(1.)).bg(tok::border_subtle()))
                .child(lock_row)
                .child(div().h(px(1.)).bg(tok::border_subtle()))
                .child(hide_row),
        );

        // who is inside
        if !inside.is_empty() {
            let mut list = v_flex().gap(px(6.));
            for id in &inside {
                let muted = is_room_muted(ch, id);
                let mut p = person(format!("room-person-{id}").into())
                    .child(h_flex().flex_1().min_w_0().child(div().truncate().child(name_of(id))).when(*id == owner, |d| d.child(tag(t("Owner").into_owned()))).when(muted, |d| d.child(tag(t("Muted here").into_owned()))));
                if *id != owner {
                    let (e1, e2, e3) = (entity.clone(), entity.clone(), entity.clone());
                    let (u1, u2, u3) = (id.clone(), id.clone(), id.clone());
                    let gone = tf("{0} was removed and can't come back until you let them in.", &[arg(name_of(id))]);
                    p = p
                        .child(
                            square(format!("room-mute-{id}").into(), if muted { "microphone-slash" } else { "microphone" }, if muted { t("Unmute in this room") } else { t("Mute in this room") }.into_owned(), false, busy).on_click(
                                move |_, _, cx| {
                                    let action = RoomAction::Mute { user: u1.clone(), muted: !muted };
                                    e1.update(cx, |this, cx| this.run(format!("mute-{u1}"), action, None, cx))
                                },
                            ),
                        )
                        .child(square(format!("room-remove-{id}").into(), "user-minus", t("Remove from the room").into_owned(), true, busy).on_click(move |_, _, cx| {
                            let done = gone.clone();
                            e2.update(cx, |this, cx| this.run(format!("remove-{u2}"), RoomAction::Remove(u2.clone()), Some(done), cx))
                        }))
                        .child(small(format!("room-give-{id}").into(), t("Hand over").into_owned(), Some("crown"), busy || is(&format!("give-{id}"))).on_click(move |_, _, cx| {
                            let u = u3.clone();
                            e3.update(cx, |this, cx| this.run(format!("give-{u}"), RoomAction::Settings(json!({ "owner": u })), None, cx))
                        }));
                }
                list = list.child(p);
            }
            col = col.child(v_flex().gap(px(8.)).child(group_title(t("In the room").into_owned())).child(list));
        }

        // let someone in
        let mut found_list = v_flex().gap(px(6.));
        for id in &self.found {
            let state_of = self.found_state(s, id);
            let note = match &state_of {
                Found::Owner => Some(t("Owner").into_owned()),
                Found::Here => Some(t("In the room").into_owned()),
                Found::LetIn => Some(t("Can join").into_owned()),
                Found::Removed => Some(t("Removed").into_owned()),
                Found::Elsewhere(room) => Some(tf("In {0}", &[arg(room.clone())])),
                Found::Free => None,
            };
            let mut p = person(format!("room-found-{id}").into()).child(h_flex().flex_1().min_w_0().child(div().truncate().child(name_of(id))).children(note.map(tag)));
            if matches!(state_of, Found::Free | Found::Elsewhere(_) | Found::Removed) {
                let e = entity.clone();
                let u = id.clone();
                let done = tf("{0} can join now.", &[arg(name_of(id))]);
                let label = if state_of == Found::Removed { t("Let in again") } else { t("Let in") }.into_owned();
                p = p.child(small(format!("room-let-in-{id}").into(), label, None, busy).on_click(move |_, _, cx| {
                    let d = done.clone();
                    e.update(cx, |this, cx| this.run(format!("in-{u}"), RoomAction::LetIn(u.clone()), Some(d), cx))
                }));
            }
            found_list = found_list.child(p);
        }
        let mut search_bg = tok::fg_primary();
        search_bg.a = 0.07;
        col = col.child(
            v_flex()
                .gap(px(8.))
                .child(group_title(t("Let someone in").into_owned()))
                .child(h_flex().gap(px(8.)).px(px(10.)).rounded(px(8.)).bg(search_bg).child(icon("magnifying-glass", 16., tok::fg_secondary())).child(div().flex_1().child(Input::new(&self.query).appearance(false))))
                .child(div().text_size(px(12.)).text_color(tok::fg_secondary()).child(crate::ui::dir_text::says(t("The people you let in can join and see the room while it is locked or hidden."))))
                .child(found_list)
                .when(self.searching && self.found.is_empty(), |d| d.child(div().text_size(px(12.)).text_color(tok::fg_secondary()).child(t("Searching…").into_owned())))
                .when(self.searched && !self.searching && self.found.is_empty(), |d| {
                    d.child(div().text_size(px(12.)).text_color(tok::fg_secondary()).child(t("Nobody in this server by that name.").into_owned()))
                }),
        );

        let people_group = |title: String, ids: &[String], prefix: &'static str, label: String, action: fn(String) -> RoomAction| {
            let mut list = v_flex().gap(px(6.));
            for id in ids {
                let e = entity.clone();
                let u = id.clone();
                list = list.child(person(format!("room-{prefix}-{id}").into()).child(div().flex_1().min_w_0().truncate().child(name_of(id))).child(
                    small(format!("room-{prefix}-btn-{id}").into(), label.clone(), None, busy).on_click(move |_, _, cx| {
                        let k = format!("{prefix}-{u}");
                        e.update(cx, |this, cx| this.run(k, action(u.clone()), None, cx))
                    }),
                ));
            }
            v_flex().gap(px(8.)).child(group_title(title)).child(list)
        };
        if !guests.is_empty() {
            col = col.child(people_group(t("People you let in").into_owned(), &guests, "out", t("Take back").into_owned(), RoomAction::TakeBack));
        }
        if !removed.is_empty() {
            col = col.child(people_group(t("Removed from the room").into_owned(), &removed, "in", t("Let in again").into_owned(), RoomAction::LetIn));
        }
        if !self.notice.is_empty() {
            col = col.child(div().text_size(px(13.)).text_color(tok::fg_secondary()).child(self.notice.clone()));
        }
        div().id("room-controls").max_h(px(560.)).overflow_y_scroll().child(col).into_any_element()
    }
}

/// Close the dialog the controls are in (handed over, or the room is gone)
#[allow(dead_code)]
pub fn close(window: &mut Window, cx: &mut App) {
    window.close_dialog(cx);
}

#[cfg(test)]
mod tests {
    #[test]
    fn search_text_is_escaped() {
        assert_eq!(super::url_encode("a b&c"), "a%20b%26c");
    }
}
