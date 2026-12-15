//! Channel dialogs: create (`CreateChannel`), edit name and description
//! (the overview of `ChannelSettings`), delete / leave group / close DM
//! (`DeleteChannel`), and a new group with friends (`CreateGroup`).

use std::collections::BTreeSet;

use gpui::{
    App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Disableable as _, Icon, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    h_flex,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::{call, error_line, footer, label, show};
use crate::state::{AppState, Route};
use crate::ui::avatar::{avatar, presence_of, user_avatar};
use crate::ui::{arg, colors, tf};

// ---------------------------------------------------------- create channel

/// "Create channel" in a server, optionally inside a category.
pub fn create_channel(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    server: &str,
    category: Option<String>,
) -> Entity<CreateChannel> {
    let view = cx.new(|cx| CreateChannel::new(state.clone(), server.to_owned(), category, window, cx));
    show(window, cx, Some(t("Create channel").into_owned()), 460., view.clone());
    view.read(cx).name.clone().update(cx, |s, cx| s.focus(window, cx));
    super::dev_view(cx, &view, CreateChannel::dev);
    view
}

pub struct CreateChannel {
    state: Entity<AppState>,
    server: String,
    category: Option<String>,
    voice: bool,
    name: Entity<InputState>,
    description: Entity<InputState>,
    busy: bool,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

impl CreateChannel {
    fn new(state: Entity<AppState>, server: String, category: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(t("Text channel").into_owned()));
        let description = cx.new(|cx| InputState::new(window, cx).placeholder(t("What this channel is for").into_owned()));
        let subs = vec![cx.subscribe_in(&name, window, |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::PressEnter { .. } => this.create(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        })];
        Self { state, server, category, voice: false, name, description, busy: false, error: None, _subs: subs }
    }

    /// Development commands: `type <name>`, `voice`, `ok`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => self.name.update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "voice" => self.set_voice(!self.voice, window, cx),
            "ok" => self.create(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn set_voice(&mut self, voice: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.voice = voice;
        let ph = if voice { t("Voice channel") } else { t("Text channel") }.into_owned();
        self.name.update(cx, |s, cx| s.set_placeholder(ph, window, cx));
        cx.notify();
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_owned();
        if name.is_empty() || self.busy {
            return;
        }
        let description = self.description.read(cx).value().trim().to_owned();
        let body: v0::DataCreateServerChannel = match serde_json::from_value(serde_json::json!({
            "type": if self.voice { "Voice" } else { "Text" },
            "name": name,
            "description": if description.is_empty() { None } else { Some(description) },
            "category": self.category,
        })) {
            Ok(b) => b,
            Err(_) => return,
        };
        self.busy = true;
        self.error = None;
        cx.notify();
        let server = self.server.clone();
        call(&self.state, window, cx, move |api| async move { api.create_channel(&server, &body).await }, |this: &mut Self, r, window, cx| {
            this.busy = false;
            match r {
                Ok(channel) => {
                    let id = channel.id().to_owned();
                    let text = matches!(&channel, v0::Channel::TextChannel { voice: None, .. });
                    let server = this.server.clone();
                    this.state.update(cx, |s, cx| {
                        s.apply_event(zrzur_core::types::EventV1::ChannelCreate(channel), cx);
                        if text {
                            s.navigate(Route::Channel { server, channel: id }, cx);
                        }
                    });
                    window.close_dialog(cx);
                }
                Err(e) => this.error = Some(e),
            }
            cx.notify();
        });
    }
}

impl Render for CreateChannel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let empty = self.name.read(cx).value().trim().is_empty();
        let kind = |id: &'static str, icon: L, title: String, hint: String, selected: bool, voice: bool, cx: &mut Context<Self>| {
            h_flex()
                .id(id)
                .gap_3()
                .px_3()
                .py_2()
                .rounded(px(8.))
                .cursor_pointer()
                .border_1()
                .border_color(if selected { p.accent } else { p.border_soft })
                .bg(if selected { p.selected } else { p.field })
                .hover(|d| d.bg(p.hover))
                .on_click(cx.listener(move |this, _, window, cx| this.set_voice(voice, window, cx)))
                .child(Icon::new(icon).size(px(20.)).text_color(p.fg_secondary))
                .child(
                    v_flex()
                        .flex_1()
                        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.header_primary).child(title))
                        .child(div().text_xs().text_color(p.fg_muted).child(hint)),
                )
                .child(
                    div()
                        .size(px(16.))
                        .rounded_full()
                        .border_2()
                        .border_color(if selected { p.accent } else { p.fg_muted })
                        .when(selected, |d| d.bg(p.accent)),
                )
        };
        v_flex()
            .gap_3()
            .child(div().text_sm().text_color(p.fg_secondary).child(t("Channels are where your community talks.").into_owned()))
            .child(
                v_flex()
                    .gap_2()
                    .child(label(cx, t("Type").into_owned()))
                    .child(kind("kind-text", L::Hash, t("Text").into_owned(), t("Messages, images, GIFs and links").into_owned(), !self.voice, false, cx))
                    .child(kind("kind-voice", L::Volume2, t("Voice").into_owned(), t("Talk, video and screen sharing").into_owned(), self.voice, true, cx)),
            )
            .child(v_flex().child(label(cx, t("Channel name").into_owned())).child(Input::new(&self.name).disabled(self.busy)))
            .child(v_flex().child(label(cx, t("Description (optional)").into_owned())).child(Input::new(&self.description).disabled(self.busy)))
            .child(error_line(cx, self.error.as_ref()))
            .child(
                footer()
                    .child(Button::new("cancel").ghost().label(t("Cancel").into_owned()).on_click(|_, window, cx| window.close_dialog(cx)))
                    .child(
                        Button::new("create")
                            .primary()
                            .label(t("Create channel").into_owned())
                            .loading(self.busy)
                            .disabled(empty || self.busy)
                            .on_click(cx.listener(|this, _, window, cx| this.create(window, cx))),
                    ),
            )
    }
}

// ------------------------------------------------------------ edit channel

/// "Channel settings": name and description.
pub fn edit_channel(window: &mut Window, cx: &mut App, state: &Entity<AppState>, channel: &str) -> Option<Entity<EditChannel>> {
    let Some(v0::Channel::TextChannel { name, description, .. }) = state.read(cx).store.channels.get(channel).cloned() else {
        return None;
    };
    let channel = channel.to_owned();
    let view = cx.new(|cx| {
        let n = cx.new(|cx| InputState::new(window, cx).default_value(name.clone()));
        let d = cx.new(|cx| InputState::new(window, cx).default_value(description.clone().unwrap_or_default()));
        let subs = vec![cx.subscribe_in(&n, window, |this: &mut EditChannel, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::PressEnter { .. } => this.save(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        })];
        EditChannel { state: state.clone(), channel, name: n, description: d, busy: false, error: None, _subs: subs }
    });
    show(window, cx, Some(t("Channel settings").into_owned()), 460., view.clone());
    super::dev_view(cx, &view, EditChannel::dev);
    Some(view)
}

pub struct EditChannel {
    state: Entity<AppState>,
    channel: String,
    name: Entity<InputState>,
    description: Entity<InputState>,
    busy: bool,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

impl EditChannel {
    /// Development commands: `type <name>`, `desc <text>`, `ok`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => self.name.update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "desc" => self.description.update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "ok" => self.save(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_owned();
        if name.is_empty() || self.busy {
            return;
        }
        let description = self.description.read(cx).value().trim().to_owned();
        let json = if description.is_empty() {
            serde_json::json!({ "name": name, "remove": ["Description"] })
        } else {
            serde_json::json!({ "name": name, "description": description })
        };
        let Ok(body) = serde_json::from_value::<v0::DataEditChannel>(json) else { return };
        self.busy = true;
        self.error = None;
        cx.notify();
        let id = self.channel.clone();
        call(&self.state, window, cx, move |api| async move { api.edit_channel(&id, &body).await }, |this: &mut Self, r, window, cx| {
            this.busy = false;
            match r {
                Ok(channel) => {
                    this.state.update(cx, |s, cx| s.upsert_channel(channel, cx));
                    window.close_dialog(cx);
                }
                Err(e) => this.error = Some(e),
            }
            cx.notify();
        });
    }
}

impl Render for EditChannel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let empty = self.name.read(cx).value().trim().is_empty();
        v_flex()
            .gap_3()
            .child(v_flex().child(label(cx, t("Channel name").into_owned())).child(Input::new(&self.name).disabled(self.busy)))
            .child(v_flex().child(label(cx, t("Channel description").into_owned())).child(Input::new(&self.description).disabled(self.busy)))
            .child(error_line(cx, self.error.as_ref()))
            .child(
                footer()
                    .child(Button::new("cancel").ghost().label(t("Cancel").into_owned()).on_click(|_, window, cx| window.close_dialog(cx)))
                    .child(
                        Button::new("save")
                            .primary()
                            .label(t("Save").into_owned())
                            .loading(self.busy)
                            .disabled(empty || self.busy)
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            )
    }
}

// ---------------------------------------------------------- delete channel

/// "Delete …?" for a server channel, "Leave …?" for a group and "Close
/// conversation with …?" for a DM (one endpoint for all three).
pub fn delete_channel(window: &mut Window, cx: &mut App, state: &Entity<AppState>, channel: &str) -> Option<Entity<DeleteChannel>> {
    let s = state.read(cx);
    let (kind, title, text, button) = match s.store.channels.get(channel) {
        Some(v0::Channel::TextChannel { name, .. }) => {
            (Kind::Delete, tf("Delete {0}?", &[arg(name.clone())]), t("Once it's deleted, there's no going back."), t("Delete"))
        }
        Some(v0::Channel::Group { name, .. }) => (
            Kind::Leave,
            tf("Leave {0}?", &[arg(name.clone())]),
            t("You won't be able to rejoin unless you are re-invited."),
            t("Leave"),
        ),
        Some(c @ v0::Channel::DirectMessage { .. }) => {
            let partner = s.store.dm_partner(c).map(|u| s.store.display_name(&u.id, None)).unwrap_or_default();
            (
                Kind::Close,
                tf("Close conversation with {0}?", &[arg(partner)]),
                t("You can re-open it later, but it will disappear on both sides."),
                t("Close"),
            )
        }
        _ => return None,
    };
    let (text, button) = (text.into_owned(), button.into_owned());
    let view = cx.new(|_| DeleteChannel { state: state.clone(), channel: channel.to_owned(), kind, text, button, busy: false, error: None });
    show(window, cx, Some(title), 420., view.clone());
    super::dev_view(cx, &view, DeleteChannel::dev);
    Some(view)
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Delete,
    Leave,
    Close,
}

pub struct DeleteChannel {
    state: Entity<AppState>,
    channel: String,
    kind: Kind,
    text: String,
    button: String,
    busy: bool,
    error: Option<String>,
}

impl DeleteChannel {
    /// Development commands: `ok`.
    pub fn dev(&mut self, cmd: &str, _arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        if cmd == "ok" {
            self.confirm(window, cx);
        }
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let id = self.channel.clone();
        call(&self.state, window, cx, move |api| async move { api.delete_channel(&id, false).await }, |this: &mut Self, r, window, cx| {
            this.busy = false;
            match r {
                Ok(()) => {
                    let id = this.channel.clone();
                    this.state.update(cx, |s, cx| s.forget_channel(&id, cx));
                    window.close_dialog(cx);
                }
                Err(e) => this.error = Some(e),
            }
            cx.notify();
        });
    }
}

impl Render for DeleteChannel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let icon = match self.kind {
            Kind::Delete => L::Trash,
            Kind::Leave => L::LogOut,
            Kind::Close => L::CircleX,
        };
        v_flex()
            .gap_3()
            .child(div().text_sm().text_color(p.fg_secondary).child(self.text.clone()))
            .child(error_line(cx, self.error.as_ref()))
            .child(
                footer()
                    .child(Button::new("cancel").ghost().label(t("Cancel").into_owned()).on_click(|_, window, cx| window.close_dialog(cx)))
                    .child(
                        Button::new("confirm")
                            .danger()
                            .icon(Icon::new(icon))
                            .label(self.button.clone())
                            .loading(self.busy)
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx))),
                    ),
            )
    }
}

// ------------------------------------------------------------ create group

/// "Create a new group" with friends.
pub fn create_group(window: &mut Window, cx: &mut App, state: &Entity<AppState>) -> Entity<CreateGroup> {
    let view = cx.new(|cx| {
        let name = cx.new(|cx| InputState::new(window, cx));
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("Search for users...").into_owned()));
        let subs = vec![cx.subscribe_in(&search, window, |_: &mut CreateGroup, _, ev: &InputEvent, _, cx| {
            if let InputEvent::Change = ev {
                cx.notify();
            }
        })];
        CreateGroup { state: state.clone(), name, search, picked: BTreeSet::new(), busy: false, error: None, _subs: subs }
    });
    show(window, cx, Some(t("Create a new group").into_owned()), 440., view.clone());
    super::dev_view(cx, &view, CreateGroup::dev);
    view
}

pub struct CreateGroup {
    state: Entity<AppState>,
    name: Entity<InputState>,
    search: Entity<InputState>,
    picked: BTreeSet<String>,
    busy: bool,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

impl CreateGroup {
    /// Development commands: `type <name>`, `pick <user>`, `ok`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => self.name.update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "pick" => {
                self.picked.insert(arg.to_owned());
            }
            "ok" => self.create(window, cx),
            _ => {}
        }
        cx.notify();
    }

    pub fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let mut name = self.name.read(cx).value().trim().to_owned();
        if name.is_empty() {
            // the web names an unnamed group after its people
            let s = self.state.read(cx);
            let mut names: Vec<String> = s.store.me.iter().chain(self.picked.iter()).map(|u| s.store.display_name(u, None)).collect();
            names.truncate(4);
            name = names.join(", ").chars().take(32).collect();
        }
        let Ok(body) = serde_json::from_value::<v0::DataCreateGroup>(serde_json::json!({
            "name": name,
            "users": self.picked.iter().collect::<Vec<_>>(),
        })) else {
            return;
        };
        self.busy = true;
        self.error = None;
        cx.notify();
        call(&self.state, window, cx, move |api| async move { api.create_group(&body).await }, |this: &mut Self, r, window, cx| {
            this.busy = false;
            match r {
                Ok(channel) => {
                    let id = channel.id().to_owned();
                    this.state.update(cx, |s, cx| {
                        s.upsert_channel(channel, cx);
                        s.navigate(Route::Conversation(id), cx);
                    });
                    window.close_dialog(cx);
                }
                Err(e) => this.error = Some(e),
            }
            cx.notify();
        });
    }
}

impl Render for CreateGroup {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let s = self.state.read(cx);
        let query = self.search.read(cx).value().trim().to_lowercase();
        let mut friends: Vec<&v0::User> = s.store.friends();
        friends.sort_by_cached_key(|u| s.store.display_name(&u.id, None).to_lowercase());
        let mut list = v_flex().id("group-friends").max_h(px(260.)).overflow_y_scroll().gap_0p5();
        let mut shown = 0;
        for u in friends {
            let name = s.store.display_name(&u.id, None);
            if !query.is_empty() && !name.to_lowercase().contains(&query) && !u.username.to_lowercase().contains(&query) {
                continue;
            }
            shown += 1;
            let id = u.id.clone();
            let picked = self.picked.contains(&id);
            list = list.child(
                h_flex()
                    .id(SharedString::from(format!("pick:{id}")))
                    .h(px(40.))
                    .px_2()
                    .gap_3()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|d| d.bg(p.hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.picked.remove(&id) {
                            this.picked.insert(id.clone());
                        }
                        cx.notify();
                    }))
                    .child(avatar(user_avatar(s, &u.id, None), 28., &p, Some(presence_of(&p, Some(u)))))
                    .child(div().flex_1().min_w_0().truncate().text_sm().text_color(p.fg_primary).child(name))
                    .child(Checkbox::new(SharedString::from(format!("check:{}", u.id))).checked(picked)),
            );
        }
        if shown == 0 {
            list = list.child(div().py_2().text_sm().text_color(p.fg_muted).child(t("No friends match your search.").into_owned()));
        }
        v_flex()
            .gap_3()
            .child(v_flex().child(label(cx, t("Group name").into_owned())).child(Input::new(&self.name).disabled(self.busy)))
            .child(label(cx, t("Select members to add").into_owned()))
            .child(Input::new(&self.search).small())
            .child(list)
            .child(error_line(cx, self.error.as_ref()))
            .child(
                footer()
                    .child(Button::new("cancel").ghost().label(t("Cancel").into_owned()).on_click(|_, window, cx| window.close_dialog(cx)))
                    .child(
                        Button::new("create")
                            .primary()
                            .label(t("Create").into_owned())
                            .loading(self.busy)
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, window, cx| this.create(window, cx))),
                    ),
            )
    }
}

/// Development command `modal <name> [args]` for the dialogs in this file;
/// false when the name is not one of them.
pub fn dev_open(
    name: &str,
    args: &[&str],
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> bool {
    let _ = (name, args, window, cx, state);
    false
}
