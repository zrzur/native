//! The people of a private thread, and announcement channels: following one
//! from another server and publishing a message to those that follow.

use std::time::Duration;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::{
    WindowExt as _,
    input::{InputEvent, InputState},
    v_flex,
};
use zrzur_core::models as v0;
use zrzur_core::permissions::Permission as P;
use zrzur_i18n::t;

use super::event_parts;
use super::frame::{self, Action, Frame, Size};
use crate::state::AppState;
use crate::ui::avatar::{avatar, user_avatar};
use crate::ui::kit::select::SelectItem;
use crate::ui::menus::perm;
use crate::ui::settings::parts::{self, Variant, hrow};
use crate::ui::{arg, colors, tf};

/// The bit of `MessageFlags::Published` (not in the pinned models yet)
pub const PUBLISHED: u32 = 1 << 5;

/// The server is 27.1 or newer: it knows private threads, quiet times,
/// following, the status of a voice room and reactions in calls
pub fn known(s: &AppState) -> bool {
    s.config
        .as_ref()
        .is_some_and(|c| c.features.get("channel_follows").is_some())
}

/// A quiet time in words
pub fn quiet_label(minutes: u32) -> String {
    match minutes {
        60 => t("1 hour"),
        1440 => t("1 day"),
        10080 => t("1 week"),
        _ => t("3 days"),
    }
    .into_owned()
}

fn channel_label(name: &str) -> String {
    format!("\u{2068}#{name}\u{2069}")
}

// ------------------------------------------------- people of a thread

pub fn open_thread_people(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    thread: &str,
) {
    let view = cx.new(|cx| ThreadPeople::new(state.clone(), thread.to_owned(), window, cx));
    frame::open(window, cx, Size::Md, false, view.clone());
    super::dev_view(cx, &view, ThreadPeople::dev);
}

/// Who sees a private thread. Whoever started it and moderators add people
/// and take them out.
pub struct ThreadPeople {
    state: Entity<AppState>,
    thread: String,
    server: String,
    owner: Option<String>,
    may: bool,
    people: Vec<v0::User>,
    search: Entity<InputState>,
    found: Vec<v0::User>,
    asked: usize,
    loading: bool,
    busy: bool,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

impl ThreadPeople {
    fn new(
        state: Entity<AppState>,
        thread: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let s = state.read(cx);
        let (server, owner) = match s.store.channels.get(&thread) {
            Some(v0::Channel::TextChannel {
                server,
                thread: Some(info),
                ..
            }) => (server.clone(), Some(info.owner.clone())),
            _ => (String::new(), None),
        };
        let may = (owner.is_some() && owner == s.store.me)
            || perm::channel(s, &thread, P::ManageMessages);
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t("Search for users...").into_owned())
        });
        let subs = vec![cx.subscribe_in(
            &search,
            window,
            |this: &mut Self, _, ev: &InputEvent, window, cx| {
                if let InputEvent::Change = ev {
                    this.look(window, cx);
                }
            },
        )];
        let mut this = Self {
            state,
            thread,
            server,
            owner,
            may,
            people: vec![],
            search,
            found: vec![],
            asked: 0,
            loading: true,
            busy: false,
            error: None,
            _subs: subs,
        };
        this.load(window, cx);
        this
    }

    /// Development commands: `search <text>`, `add <user>`, `remove <user>`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "search" => self
                .search
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "add" => self.change(arg.to_owned(), true, window, cx),
            "remove" => self.change(arg.to_owned(), false, window, cx),
            _ => {}
        }
    }

    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let thread = self.thread.clone();
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.group_members(&thread).await },
            |this: &mut Self, r, _, cx| {
                this.loading = false;
                match r {
                    Ok(mut people) => {
                        this.state.update(cx, |s, _| {
                            for u in &people {
                                s.store
                                    .users
                                    .entry(u.id.clone())
                                    .or_insert_with(|| u.clone());
                            }
                        });
                        people.sort_by_cached_key(|u| {
                            (
                                Some(&u.id) != this.owner.as_ref(),
                                u.username.to_lowercase(),
                            )
                        });
                        this.people = people;
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// Members of the server by the name typed, a moment after typing stops
    fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.asked += 1;
        let mine = self.asked;
        let text = self.search.read(cx).value().trim().to_owned();
        if !text.chars().any(char::is_alphanumeric) {
            self.found.clear();
            cx.notify();
            return;
        }
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        let server = self.server.clone();
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            if this
                .read_with(cx, |this, _| this.asked != mine)
                .unwrap_or(true)
            {
                return;
            }
            let answer =
                crate::runtime::run(async move { api.query_members(&server, &text).await }).await;
            let _ = this.update(cx, |this, cx| {
                if this.asked != mine {
                    return;
                }
                if let Ok(Ok(found)) = answer {
                    this.state.update(cx, |s, _| {
                        for u in &found.users {
                            s.store
                                .users
                                .entry(u.id.clone())
                                .or_insert_with(|| u.clone());
                        }
                    });
                    this.found = found.users;
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn change(&mut self, user: String, add: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let thread = self.thread.clone();
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move {
                if add {
                    api.add_thread_member(&thread, &user).await
                } else {
                    api.remove_thread_member(&thread, &user).await
                }
            },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(()) => this.load(window, cx),
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn person(&self, user: &v0::User, add: bool, cx: &mut Context<Self>) -> AnyElement {
        let p = colors(cx);
        let s = self.state.read(cx);
        let name = crate::ui::people::name_in(&s.store, &user.id, Some(&self.server));
        let owner = self.owner.as_ref() == Some(&user.id);
        let id = user.id.clone();
        hrow()
            .w_full()
            .h(px(48.))
            .gap(px(12.))
            .items_center()
            .child(avatar(
                user_avatar(s, &user.id, Some(&self.server)),
                32.,
                &p,
                None,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(16.))
                    .text_color(p.fg_primary)
                    .child(crate::ui::dir_text::auto_line(name)),
            )
            .when(owner, |d| {
                d.child(
                    div()
                        .flex_none()
                        .text_size(px(13.))
                        .text_color(p.fg_muted)
                        .child(t("Started it").into_owned()),
                )
            })
            .when(self.may && !owner, |d| {
                let label = if add { t("Add") } else { t("Remove") }.into_owned();
                d.child(
                    parts::button(
                        &p,
                        SharedString::from(format!("thread-person-{id}")),
                        label,
                        Variant::Text,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.change(id.clone(), add, window, cx)
                    })),
                )
            })
            .into_any_element()
    }
}

impl Render for ThreadPeople {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let found: Vec<v0::User> = self
            .found
            .iter()
            .filter(|u| !self.people.iter().any(|has| has.id == u.id))
            .take(8)
            .cloned()
            .collect();
        let looking = !self.search.read(cx).value().trim().is_empty();
        let rows: Vec<AnyElement> = if looking {
            found.iter().map(|u| self.person(u, true, cx)).collect()
        } else {
            self.people
                .clone()
                .iter()
                .map(|u| self.person(u, false, cx))
                .collect()
        };
        let empty = rows.is_empty();
        Frame::new("thread-people")
            .title(t("People in this thread").into_owned())
            .description(t("Only they and moderators can see it.").into_owned())
            .error(self.error.clone())
            .action(Action::new(t("Done").into_owned()).on_click(frame::close))
            .child(
                v_flex()
                    .w_full()
                    .gap(px(12.))
                    .when(self.may, |d| {
                        d.child(frame::text_field(window, cx, None, &self.search, None))
                    })
                    .child(event_parts::own_list(
                        "thread-people-list",
                        320.,
                        v_flex().w_full().children(rows).when(empty, |d| {
                            d.child(event_parts::hint(
                                &p,
                                if self.loading {
                                    t("Loading…")
                                } else {
                                    t("Nobody found.")
                                }
                                .into_owned(),
                            ))
                        }),
                    )),
            )
    }
}

// ------------------------------------------- follow an announcement channel

pub fn open_follow_channel(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    origin: &str,
) {
    let view = cx.new(|_| FollowChannel {
        state: state.clone(),
        origin: origin.to_owned(),
        server: None,
        channel: None,
        busy: false,
        error: None,
    });
    frame::open(window, cx, Size::Md, false, view.clone());
    super::dev_view(cx, &view, FollowChannel::dev);
}

pub struct FollowChannel {
    state: Entity<AppState>,
    origin: String,
    server: Option<String>,
    channel: Option<String>,
    busy: bool,
    error: Option<String>,
}

/// Where what is published in `origin` can arrive: text channels of other
/// servers in which this person manages webhooks, by server. From a mature
/// channel only into mature ones.
fn places(s: &AppState, origin: &str) -> Vec<(String, String, Vec<(String, String)>)> {
    let Some(v0::Channel::TextChannel {
        server: from, nsfw, ..
    }) = s.store.channels.get(origin)
    else {
        return vec![];
    };
    let mature = *nsfw || s.store.servers.get(from).is_some_and(|sv| sv.nsfw);
    let mut out: Vec<(String, String, Vec<(String, String)>)> = s
        .store
        .servers
        .values()
        .filter(|sv| sv.id != *from)
        .filter_map(|sv| {
            let list: Vec<(String, String)> = s
                .store
                .server_layout(sv)
                .into_iter()
                .flat_map(|(_, list)| list)
                .filter_map(|id| match s.store.channels.get(&id) {
                    Some(v0::Channel::TextChannel {
                        name,
                        voice: None,
                        forum: None,
                        parent: None,
                        nsfw,
                        ..
                    }) if (!mature || *nsfw || sv.nsfw)
                        && perm::channel(s, &id, P::ManageWebhooks) =>
                    {
                        Some((id.clone(), name.clone()))
                    }
                    _ => None,
                })
                .collect();
            (!list.is_empty()).then(|| (sv.id.clone(), sv.name.clone(), list))
        })
        .collect();
    out.sort_by_cached_key(|(_, name, _)| name.to_lowercase());
    out
}

/// Whether the menu offers it: the server can do it and there is a place.
pub fn can_follow(s: &AppState, channel: &str) -> bool {
    s.config
        .as_ref()
        .is_some_and(|c| c.feature("channel_follows"))
        && matches!(
            s.store.channels.get(channel),
            Some(v0::Channel::TextChannel {
                announcement: true,
                voice: None,
                forum: None,
                parent: None,
                ..
            })
        )
        && !places(s, channel).is_empty()
}

impl FollowChannel {
    /// Development commands: `server <id>`, `channel <id>`, `ok`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "server" => self.server = Some(arg.to_owned()),
            "channel" => self.channel = Some(arg.to_owned()),
            "ok" => self.submit(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (false, Some(channel)) = (self.busy, self.channel.clone()) else {
            return;
        };
        self.busy = true;
        self.error = None;
        cx.notify();
        let origin = self.origin.clone();
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.follow_channel(&origin, &channel).await },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(_) => {
                        window.close_dialog(cx);
                        crate::ui::kit::snackbar::notify(
                            t("Followed. What is published there now arrives in your channel.")
                                .into_owned(),
                            cx,
                        );
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for FollowChannel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let s = self.state.read(cx);
        let places = places(s, &self.origin);
        let name = match s.store.channels.get(&self.origin) {
            Some(v0::Channel::TextChannel { name, .. }) => name.clone(),
            _ => String::new(),
        };
        // the only server is chosen by itself
        if self.server.is_none() && places.len() == 1 {
            self.server = Some(places[0].0.clone());
        }
        let here = places
            .iter()
            .find(|(id, ..)| Some(id) == self.server.as_ref())
            .cloned();
        let rooms = here
            .as_ref()
            .map(|(_, _, list)| list.clone())
            .unwrap_or_default();
        let room = rooms
            .iter()
            .find(|(id, _)| Some(id) == self.channel.as_ref())
            .cloned();
        let (server_name, room_name) = (
            here.map(|(_, name, _)| name)
                .unwrap_or_else(|| t("Choose a server").into_owned()),
            room.as_ref()
                .map(|(_, name)| channel_label(name))
                .unwrap_or_else(|| t("Choose a channel").into_owned()),
        );
        let (w1, w2, w3) = (cx.weak_entity(), cx.weak_entity(), cx.weak_entity());
        let servers: Vec<(String, String)> =
            places.into_iter().map(|(id, name, _)| (id, name)).collect();
        let (server, channel) = (self.server.clone(), self.channel.clone());
        let chosen = room.is_some();
        Frame::new("follow-channel")
            .title(t("Follow channel").into_owned())
            .description(tf(
                "What is published in {0} arrives in a channel of your server.",
                &[arg(channel_label(&name))],
            ))
            .disabled(self.busy)
            .error(self.error.clone())
            .action(Action::cancel())
            .action(
                Action::new(t("Follow").into_owned())
                    .disabled(!chosen)
                    .loading(self.busy)
                    .on_click(move |window, cx| {
                        let _ = w3.update(cx, |this, cx| this.submit(window, cx));
                    }),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.))
                    .child(frame::select_field(
                        &p,
                        "follow-server",
                        Some(t("Server").into_owned().into()),
                        crate::ui::dir_text::auto_line(server_name),
                        440.,
                        move |mut menu, _, _| {
                            for (id, name) in servers.iter().cloned() {
                                let w = w1.clone();
                                menu = menu.item(
                                    SelectItem::new(crate::ui::dir_text::auto_line(name))
                                        .checked(Some(&id) == server.as_ref())
                                        .on_click(move |_, _, cx| {
                                            let _ = w.update(cx, |this, cx| {
                                                if this.server.as_ref() != Some(&id) {
                                                    this.channel = None;
                                                }
                                                this.server = Some(id.clone());
                                                cx.notify();
                                            });
                                        }),
                                );
                            }
                            menu
                        },
                    ))
                    .when(!rooms.is_empty(), |d| {
                        d.child(frame::select_field(
                            &p,
                            "follow-room",
                            Some(t("Channel").into_owned().into()),
                            crate::ui::dir_text::auto_line(room_name),
                            440.,
                            move |mut menu, _, _| {
                                for (id, name) in rooms.iter().cloned() {
                                    let w = w2.clone();
                                    menu =
                                        menu.item(
                                            SelectItem::new(crate::ui::dir_text::auto_line(
                                                channel_label(&name),
                                            ))
                                            .checked(Some(&id) == channel.as_ref())
                                            .on_click(move |_, _, cx| {
                                                let _ = w.update(cx, |this, cx| {
                                                    this.channel = Some(id.clone());
                                                    cx.notify();
                                                });
                                            }),
                                        );
                                }
                                menu
                            },
                        ))
                    }),
            )
    }
}

// ------------------------------------------------------ publish a message

pub fn open_publish_message(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    channel: &str,
    message: &str,
) {
    let view = cx.new(|_| PublishMessage {
        state: state.clone(),
        channel: channel.to_owned(),
        message: message.to_owned(),
        busy: false,
        error: None,
    });
    frame::open(window, cx, Size::Md, false, view.clone());
    super::dev_view(cx, &view, PublishMessage::dev);
}

pub struct PublishMessage {
    state: Entity<AppState>,
    channel: String,
    message: String,
    busy: bool,
    error: Option<String>,
}

impl PublishMessage {
    /// `ok`
    pub fn dev(&mut self, cmd: &str, _arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        if cmd == "ok" {
            self.publish(window, cx);
        }
    }

    fn publish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let (channel, message) = (self.channel.clone(), self.message.clone());
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.publish_message(&channel, &message).await },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(()) => window.close_dialog(cx),
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for PublishMessage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.weak_entity();
        Frame::new("publish-message")
            .title(t("Publish message").into_owned())
            .description(
                t("It is sent to every channel that follows this one. If you edit or delete it later, it changes there too.")
                    .into_owned(),
            )
            .disabled(self.busy)
            .error(self.error.clone())
            .action(Action::cancel())
            .action(Action::new(t("Publish").into_owned()).loading(self.busy).on_click(move |window, cx| {
                let _ = weak.update(cx, |this, cx| this.publish(window, cx));
            }))
    }
}
