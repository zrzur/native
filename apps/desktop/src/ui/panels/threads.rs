//! Threads, ported from the web client:
//!
//! - `src/interface/channels/text/ThreadsPanel.tsx`: a channel's threads,
//!   active or archived, and New thread ([`ThreadsPanel`])
//! - `src/interface/channels/text/ThreadBeside.tsx`: a thread beside its
//!   channel on desktop ([`ThreadBeside`])
//! - `components/app/interface/channels/text/ThreadChip.tsx`: the card under
//!   a message that started a thread ([`thread_chip`])
//! - `components/app/interface/channels/threadAccess.ts` ([`start_access`],
//!   [`write_access`])

use gpui::{
    AnyElement, AnyView, App, AppContext, Context, Entity, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Task, WeakEntity, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    input::{Input, InputEvent, InputState},
    v_flex,
};
use serde_json::Value;
use zrzur_core::models as v0;
use zrzur_core::permissions::{Permission, can};
use zrzur_i18n::t;

use super::{Docs, Failure, call, icon, notice_box, row, start_text, z};
use crate::state::{AppState, Route};
use crate::ui::{arg, colors, tf};

// ------------------------------------------------------------------ access

/// What someone can do with threads and forum posts here (threadAccess.ts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Allowed,
    SwitchedOff,
    NoPermission,
}

/// The parts of a server channel the thread rules look at.
pub struct ThreadInfo {
    pub server: Option<String>,
    pub parent: Option<String>,
    pub forum: bool,
    pub thread: Option<v0::ThreadInformation>,
}

pub fn info(s: &AppState, channel: &str) -> ThreadInfo {
    match s.store.channels.get(channel) {
        Some(v0::Channel::TextChannel {
            server,
            parent,
            forum,
            thread,
            ..
        }) => ThreadInfo {
            server: Some(server.clone()),
            parent: parent.clone(),
            forum: forum.is_some(),
            thread: thread.clone(),
        },
        _ => ThreadInfo {
            server: None,
            parent: None,
            forum: false,
            thread: None,
        },
    }
}

fn switched_off(s: &AppState, server: Option<&str>, forum: bool) -> bool {
    let Some(srv) = server.and_then(|id| s.store.servers.get(id)) else {
        return false;
    };
    if forum {
        srv.forums_disabled
    } else {
        srv.threads_disabled
    }
}

/// Starting a thread in a text channel, or a post in a forum.
pub fn start_access(s: &AppState, channel: &str) -> Access {
    let i = info(s, channel);
    if switched_off(s, i.server.as_deref(), i.forum) {
        return Access::SwitchedOff;
    }
    let extra = if i.forum {
        Permission::CreateForumPosts
    } else {
        Permission::CreateThreads
    };
    if can(&s.store, channel, Permission::SendMessage) && can(&s.store, channel, extra) {
        Access::Allowed
    } else {
        Access::NoPermission
    }
}

/// Writing in a thread or forum post; `channel` is the thread.
pub fn write_access(s: &AppState, channel: &str) -> Access {
    let i = info(s, channel);
    let parent_forum = i.parent.as_deref().is_some_and(|p| info(s, p).forum);
    if switched_off(s, i.server.as_deref(), parent_forum) {
        return Access::SwitchedOff;
    }
    if can(&s.store, channel, Permission::SendMessage)
        && can(&s.store, channel, Permission::SendMessageInThreads)
    {
        Access::Allowed
    } else {
        Access::NoPermission
    }
}

/// Fetches a channel's threads (`fetchThreads`) into the store.
pub fn fetch_threads(
    state: &Entity<AppState>,
    channel: &str,
    archived: bool,
    limit: Option<u32>,
    cx: &mut App,
) -> Option<Task<Result<usize, Failure>>> {
    let api = super::api(state, cx)?;
    let channel = channel.to_owned();
    let st = state.clone();
    Some(cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let list = call(async move { api.threads_as::<Vec<Value>>(&channel, archived, limit).await }).await?;
        let channels: Vec<v0::Channel> = list
            .into_iter()
            .filter_map(|c| serde_json::from_value(c).ok())
            .collect();
        let n = channels.len();
        let _ = cx.update(|cx| {
            st.update(cx, |s, cx| {
                for c in channels {
                    s.store.channels.insert(c.id().to_owned(), c);
                }
                cx.notify();
            })
        });
        Ok(n)
    }))
}

/// The threads of `parent` known to this session, newest first.
pub fn threads_of(
    s: &AppState,
    parent: &str,
    archived: bool,
) -> Vec<(String, String, v0::ThreadInformation)> {
    let mut list: Vec<(String, String, v0::ThreadInformation)> = s
        .store
        .channels
        .values()
        .filter_map(|c| match c {
            v0::Channel::TextChannel {
                id,
                name,
                parent: Some(p),
                thread: Some(th),
                ..
            } if p == parent && th.archived == archived => {
                Some((id.clone(), name.clone(), th.clone()))
            }
            _ => None,
        })
        .collect();
    list.sort_by(|a, b| b.0.cmp(&a.0));
    list
}

/// "12 messages" (`plural(messageCount, …)`).
pub fn message_count(n: u32) -> String {
    tf(
        "{0, plural, one {# message} other {# messages}}",
        &[zrzur_i18n::Arg::from(n as i64)],
    )
}

/// Where a thread opens: beside its channel on desktop when that channel
/// is the one on screen, else as a page (`showThread`).
pub fn show_thread(state: &Entity<AppState>, thread: &str, window: &mut Window, cx: &mut App) {
    let s = state.read(cx);
    let i = info(s, thread);
    let open = s.current_channel();
    match (i.parent, i.server) {
        (Some(parent), _) if open.as_deref() == Some(parent.as_str()) => {
            super::open_thread(state, &parent, thread, window, cx);
        }
        (_, Some(server)) => {
            let route = Route::Channel {
                server,
                channel: thread.to_owned(),
            };
            state.update(cx, |s, cx| s.navigate(route, cx));
        }
        _ => {}
    }
}

// --------------------------------------------------------- threads panel

enum Load {
    Loading,
    Ready,
    Failed,
}

/// `ThreadsPanel.tsx`: the threads of a text channel (active or archived)
/// and the one action to start a new thread.
pub struct ThreadsPanel {
    state: Entity<AppState>,
    /// The channel the list is of (inside a thread: the channel it is in)
    channel: String,
    archived: bool,
    load: Load,
    _task: Option<Task<()>>,
    _subs: Vec<Subscription>,
}

impl ThreadsPanel {
    pub fn new(
        state: Entity<AppState>,
        channel: String,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let channel = info(state.read(cx), &channel).parent.unwrap_or(channel);
        let subs = vec![cx.observe(&state, |_, _, cx| cx.notify())];
        let mut this = Self {
            state,
            channel,
            archived: false,
            load: Load::Loading,
            _task: None,
            _subs: subs,
        };
        this.fetch(cx);
        this
    }

    fn fetch(&mut self, cx: &mut Context<Self>) {
        self.load = Load::Loading;
        let Some(task) = fetch_threads(&self.state, &self.channel, self.archived, None, cx) else {
            return;
        };
        self._task = Some(cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                let result = task.await;
                let _ = this.update(cx, |this, cx| {
                    this.load = if result.is_ok() {
                        Load::Ready
                    } else {
                        Load::Failed
                    };
                    cx.notify();
                });
            },
        ));
        cx.notify();
    }
}

impl Render for ThreadsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _ = window;
        let s = self.state.read(cx);
        let access = start_access(s, &self.channel);
        let list = threads_of(s, &self.channel, self.archived);
        let weak = cx.weak_entity();

        // one row: which threads, and the one action
        let w = weak.clone();
        let header = row()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .border_b_1()
            .border_color(z::border_soft())
            .child(super::line_tabs(
                "threads-tabs",
                &self.archived,
                vec![
                    (false, t("Active").into_owned()),
                    (true, t("Archived").into_owned()),
                ],
                move |v, _, cx| {
                    w.update(cx, |this, cx| {
                        this.archived = v;
                        this.fetch(cx);
                    })
                    .ok();
                },
            ))
            .when(access == Access::Allowed, |d| {
                let st = self.state.clone();
                let ch = self.channel.clone();
                let label = t("New thread").into_owned();
                d.child(
                    div()
                        .id("threads-new")
                        .flex_none()
                        .size(px(30.))
                        .mb(px(3.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.))
                        .cursor_pointer()
                        .hover(|s| s.bg(z::bg_raised()))
                        .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
                        .on_click(move |_, window, cx| {
                            crate::ui::forum::open_create_thread(&st, &ch, None, window, cx)
                        })
                        .child(icon("plus", 18., z::fg_secondary())),
                )
            });

        let mut panel = v_flex().gap(px(12.)).p(px(16.)).child(header);
        if access == Access::SwitchedOff {
            panel = panel.child(notice_box(
                t("Threads are off in this server. You can still read the ones it has.")
                    .into_owned(),
            ));
        }
        let empty = |lines: Vec<AnyElement>| {
            v_flex()
                .items_center()
                .gap(px(8.))
                .py(px(24.))
                .px(px(8.))
                .text_size(px(14.))
                .text_color(z::fg_secondary())
                .children(lines)
        };
        panel = match (&self.load, list.is_empty()) {
            (Load::Loading, true) => panel.child(empty(vec![
                div().child(t("Loading…").into_owned()).into_any_element(),
            ])),
            (Load::Failed, _) => {
                let w = weak.clone();
                panel.child(empty(vec![
                    div()
                        .child(t("Threads couldn't be loaded.").into_owned())
                        .into_any_element(),
                    super::button(
                        "threads-retry",
                        super::Variant::Text,
                        super::Size::Sm,
                        false,
                        t("Try again").into_owned(),
                        move |_, _, cx| {
                            w.update(cx, |this, cx| this.fetch(cx)).ok();
                        },
                    )
                    .into_any_element(),
                ]))
            }
            (_, true) => panel.child(empty(vec![
                icon("chat-circle", 28., z::fg_secondary()).into_any_element(),
                div()
                    .text_center()
                    .child(
                        if self.archived {
                            t("No archived threads.")
                        } else {
                            t("No threads yet. Start one from a message or here.")
                        }
                        .into_owned(),
                    )
                    .into_any_element(),
            ])),
            (_, false) => panel.child(v_flex().gap(px(4.)).children(list.into_iter().map(
                |(id, name, th)| {
                    let st = self.state.clone();
                    let tid = id.clone();
                    v_flex()
                        .id(SharedString::from(format!("thread-row-{id}")))
                        .when(super::rtl(), |d| d.items_end())
                        .when(!super::rtl(), |d| d.items_start())
                        .gap(px(2.))
                        .min_h(px(44.))
                        .py(px(8.))
                        .px(px(12.))
                        .rounded(px(10.))
                        .text_color(z::fg_primary())
                        .cursor_pointer()
                        .hover(|s| s.bg(z::bg_raised()))
                        .on_click(move |_, window, cx| show_thread(&st, &tid, window, cx))
                        .child(
                            row()
                                .items_center()
                                .gap(px(6.))
                                .max_w_full()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(14.))
                                .when(th.locked, |d| {
                                    d.child(icon("lock-simple", 14., z::fg_primary()))
                                })
                                .child(div().truncate().child(name)),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(z::fg_secondary())
                                .child(message_count(th.message_count)),
                        )
                },
            ))),
        };
        panel
    }
}

// --------------------------------------------------------- thread beside

/// `ThreadBeside.tsx`: a thread beside its channel (desktop); the channel
/// stays on screen, the thread reads and writes here.
///
/// The message list and composer are the chat view's: give it one for the
/// thread with [`ThreadBeside::set_body`]. Until then a plain list of the
/// thread's messages and a one-line composer stand in.
pub struct ThreadBeside {
    state: Entity<AppState>,
    thread: String,
    body: Option<AnyView>,
    docs: Docs,
    input: Entity<InputState>,
    _subs: Vec<Subscription>,
}

impl ThreadBeside {
    pub fn new(
        state: Entity<AppState>,
        thread: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            let placeholder = tf(
                "Message {0}",
                &[arg(crate::ui::chat::channel_name(state.read(cx), &thread))],
            );
            InputState::new(window, cx).placeholder(placeholder)
        });
        let subs = vec![
            cx.observe(&state, |_, _, cx| cx.notify()),
            cx.subscribe_in(
                &input,
                window,
                |this: &mut Self, input, ev: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { shift: false, .. } = ev {
                        let text = input.read(cx).value().trim().to_owned();
                        if text.is_empty() {
                            return;
                        }
                        let th = this.thread.clone();
                        this.state
                            .update(cx, |s, cx| s.send_message(&th, &text, vec![], cx));
                        input.update(cx, |i, cx| i.set_value("", window, cx));
                    }
                },
            ),
        ];
        // the thread's messages (and the thread itself, when it is not known)
        let st = state.clone();
        let th = thread.clone();
        state.update(cx, |s, cx| s.load_messages(th.clone(), cx));
        if !st.read(cx).store.channels.contains_key(&thread)
            && let Some(api) = super::api(&state, cx)
        {
            let id = thread.clone();
            cx.spawn(async move |_, cx: &mut gpui::AsyncApp| {
                if let Ok(c) = call(async move { api.channel(&id).await }).await {
                    let _ = cx.update(|cx| st.update(cx, |s, cx| s.upsert_channel(c, cx)));
                }
            })
            .detach();
        }
        Self {
            state,
            thread,
            body: None,
            docs: Docs::default(),
            input,
            _subs: subs,
        }
    }

    pub fn thread(&self) -> &str {
        &self.thread
    }

    /// The thread's own message list and composer (the chat view's).
    pub fn set_body(&mut self, body: AnyView, cx: &mut Context<Self>) {
        self.body = Some(body);
        cx.notify();
    }

    fn fallback_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let _ = window;
        let p = colors(cx);
        let messages: Vec<v0::Message> = self
            .state
            .read(cx)
            .store
            .messages
            .get(&self.thread)
            .map(|l| l.by_id.values().cloned().collect())
            .unwrap_or_default();
        let mut list = v_flex().py(px(8.));
        for m in &messages {
            list = list.child(super::message_link(&self.state, m, &mut self.docs, &p, cx));
        }
        v_flex()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .id("thread-beside-messages")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(list),
            )
            .into_any_element()
    }
}

impl Render for ThreadBeside {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.state.read(cx);
        let name = match s.store.channels.get(&self.thread) {
            Some(v0::Channel::TextChannel { name, .. }) => name.clone(),
            _ => String::new(),
        };
        let i = info(s, &self.thread);
        let archived = i.thread.as_ref().is_some_and(|t| t.archived);
        let locked_flag = i.thread.as_ref().is_some_and(|t| t.locked);
        let locked = locked_flag && !can(&s.store, &self.thread, Permission::ManageMessages);
        let access = write_access(s, &self.thread);
        let server = i.server.clone();
        let r = super::rtl();

        // header: (thread) Name [Archived] (page) (x)
        let badge = archived.then(|| {
            div()
                .flex_none()
                .px(px(8.))
                .line_height(px(20.))
                .rounded_full()
                .text_size(px(12.))
                .text_color(z::fg_secondary())
                .bg(z::box_bg())
                .border_1()
                .border_color(z::box_border())
                .child(t("Archived").into_owned())
                .into_any_element()
        });
        let st = self.state.clone();
        let th = self.thread.clone();
        let page = super::top_button(
            "thread-beside-page",
            "arrow-square-out",
            t("Open the thread as a page").into_owned(),
            move |_, _, cx| {
                super::close(cx);
                if let Some(server) = server.clone() {
                    let route = Route::Channel {
                        server,
                        channel: th.clone(),
                    };
                    st.update(cx, |s, cx| s.navigate(route, cx));
                }
            },
        )
        .into_any_element();
        let actions = crate::ui::kit::hrow()
            .gap(px(10.))
            .children(badge)
            .child(page)
            .into_any_element();

        let body: AnyElement = match &self.body {
            Some(v) => v.clone().into_any_element(),
            None => self.fallback_body(window, cx),
        };
        let notice = |text: &str| {
            div()
                .flex_none()
                .mx(px(16.))
                .mb(px(16.))
                .child(notice_box(t(text).into_owned()))
        };
        let mut main = v_flex().flex_1().min_h_0().child(body);
        if self.body.is_none() {
            if archived && !locked_flag && access == Access::Allowed {
                main = main.child(div().mx(px(16.)).mb(px(12.)).child(notice_box(
                    t("This thread is archived. A new message reopens it.").into_owned(),
                )));
            }
            main = if locked {
                main.child(notice("This thread is locked. Only moderators can write."))
            } else if access == Access::SwitchedOff {
                main.child(notice(
                    "Threads are off in this server. This thread can only be read.",
                ))
            } else if access == Access::NoPermission {
                main.child(notice("You can't write in this thread."))
            } else {
                main.child(
                    div().flex_none().px(px(16.)).pb(px(16.)).child(
                        div()
                            .rounded(px(10.))
                            .border_1()
                            .border_color(crate::ui::chat::tokens::dock_border())
                            .bg(crate::ui::chat::tokens::dock_bg())
                            .px(px(12.))
                            .py(px(6.))
                            .child(Input::new(&self.input).appearance(false)),
                    ),
                )
            };
        }

        // the frame is SidePanel's, wider: clamp(380px, 30vw, 560px)
        let vw = f32::from(window.viewport_size().width);
        let width = px((vw * 0.30).clamp(380., 560.));
        let _ = r;
        super::frame(
            width,
            "thread-beside",
            "chat-circle",
            name,
            None,
            Some(actions),
            t("Close thread").into_owned(),
            |_, _, cx| super::close(cx),
            main.into_any_element(),
        )
    }
}

// ----------------------------------------------------------- thread chip

/// The thread a message started, from the store (`findThread`).
pub fn thread_for_message(
    s: &AppState,
    channel: &str,
    message: &str,
) -> Option<(String, String, v0::ThreadInformation, Option<String>)> {
    s.store.channels.values().find_map(|c| match c {
        v0::Channel::TextChannel {
            id,
            name,
            parent: Some(p),
            thread: Some(th),
            last_message_id,
            ..
        } if p == channel && th.starter_message.as_deref() == Some(message) => Some((
            id.clone(),
            name.clone(),
            th.clone(),
            last_message_id.clone(),
        )),
        _ => None,
    })
}

thread_local! {
    /// The newest message of threads not opened yet, asked for once each
    /// (`None`: asked, no answer yet or none to give).
    static NEWEST: std::cell::RefCell<std::collections::HashMap<String, Option<v0::Message>>> = Default::default();
}

/// `fetchMessage(lastMessageId)` for a thread chip whose thread was not
/// opened: asked once per run, kept beside the store (the thread's own
/// message list is not touched, so opening it still loads it in full).
fn fetched_newest(state: &Entity<AppState>, thread: &str, message: &str, cx: &App) -> Option<v0::Message> {
    let key = format!("{thread}/{message}");
    if let Some(known) = NEWEST.with(|n| n.borrow().get(&key).cloned()) {
        return known;
    }
    let api = super::api(state, cx)?;
    NEWEST.with(|n| n.borrow_mut().insert(key.clone(), None));
    let (c, m, st) = (thread.to_owned(), message.to_owned(), state.clone());
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        if let Ok(found) = call(async move { api.message(&c, &m).await }).await {
            NEWEST.with(|n| n.borrow_mut().insert(key, Some(found)));
            let _ = cx.update(|cx| st.update(cx, |_, cx| cx.notify()));
        }
    })
    .detach();
    None
}

/// `ThreadChip.tsx`: under a message that started a thread, the thread's
/// name, how many messages it has and its newest one. Opens the thread
/// beside the channel on desktop. `None` when the message started none.
///
/// The newest message is read from the store; when it is not there yet
/// the chip says so as the web does while loading ("…").
pub fn thread_chip(
    state: &Entity<AppState>,
    channel: &str,
    message: &str,
    cx: &App,
) -> Option<AnyElement> {
    let s = state.read(cx);
    let (id, name, th, last) = thread_for_message(s, channel, message)?;
    let p = colors(cx);
    let newest = last.as_ref().and_then(|l| {
        s.store
            .messages
            .get(&id)
            .and_then(|list| list.by_id.get(l))
            .cloned()
            // ThreadChip.tsx `newest`: `lastMessage ?? fetchMessage(id)`
            .or_else(|| fetched_newest(state, &id, l, cx))
    });
    let server = info(s, &id).server;
    let st = state.clone();
    let tid = id.clone();
    let label = tf("Open thread {0}", &[arg(name.clone())]);
    let muted = |text: String| {
        div()
            .flex_none()
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(z::fg_secondary())
            .child(text)
    };
    let second: AnyElement = if th.message_count == 0 || last.is_none() {
        muted(t("There are no recent messages in this thread.").into_owned()).into_any_element()
    } else if let Some(m) = newest {
        // `Message.username`: a webhook's message is named after the webhook
        let author = crate::ui::people::message_name(&s.store, &m, server.as_deref());
        let colour = server
            .as_deref()
            .and_then(|sv| super::role_colour(s, sv, &m.author))
            .unwrap_or(z::fg_primary());
        // `preview`: at most 160 characters on one line, as simple markdown
        // in the bidi layout (Arabic with Latin words, `dir="auto"`)
        let text: AnyElement = match &m.content {
            Some(c) if !c.trim().is_empty() => {
                let key = format!("thread-card:{id}>{}", m.id);
                let ctx = crate::ui::markdown::Ctx { store: &s.store, server: server.as_deref(), p: &p, key: &key };
                div()
                    .min_w_0()
                    .h(px(18.))
                    .overflow_hidden()
                    .child(crate::ui::markdown::simple_line(&ctx, c, 160, "…"))
                    .into_any_element()
            }
            _ => start_text(div()).min_w_0().truncate().child(t("Sent an attachment").into_owned()).into_any_element(),
        };
        row()
            .items_center()
            .gap(px(6.))
            .min_w_0()
            .text_size(px(13.))
            .line_height(px(18.))
            .child(crate::ui::avatar::avatar(
                crate::ui::avatar::message_avatar(s, &m, server.as_deref()),
                16.,
                &p,
                None,
            ))
            .child(
                div()
                    .flex_none()
                    .max_w(px(160.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colour)
                    .truncate()
                    .child(author),
            )
            .child(div().min_w_0().text_color(z::fg_secondary()).child(text))
            .into_any_element()
    } else {
        muted("…".into()).into_any_element()
    };
    // `width: fit-content` at the start edge: a row keeps the card at its
    // own width on the start side (right in Arabic), as the web's button
    let card = v_flex()
            .id(SharedString::from(format!("thread-card-{id}")))
            .min_w_0()
            .gap(px(1.))
            .max_w(px(480.))
            .min_h(px(CARD_MIN_H))
            .justify_center()
            .mt(px(6.))
            .py(px(6.))
            .px(px(10.))
            .rounded(px(8.))
            .border_1()
            .border_color(z::border_subtle())
            .bg(z::box_bg())
            .text_color(z::fg_primary())
            .cursor_pointer()
            .hover(|s| {
                s.bg(crate::ui::frame::tok::current().nav_hover)
                    .border_color(z::border_strong())
            })
            .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
            .on_click(move |_, window, cx| show_thread(&st, &tid, window, cx))
            .child(
                row()
                    .items_center()
                    .gap(px(6.))
                    .min_w_0()
                    .line_height(px(20.))
                    .child(
                        div()
                            .min_w_0()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(14.))
                            .truncate()
                            .child(name),
                    )
                    .child(
                        row()
                            .flex_none()
                            .items_center()
                            .gap(px(2.))
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(z::link())
                            .child(message_count(th.message_count))
                            .child(super::icon(
                                if super::rtl() {
                                    "caret-left"
                                } else {
                                    "caret-right"
                                },
                                12.,
                                z::link(),
                            )),
                    )
                    .when(th.archived, |d| {
                        d.child(muted(format!("· {}", t("archived"))))
                    }),
            )
            .child(second);
    Some(row().w_full().child(card).into_any_element())
}

/// `ThreadChip.tsx` `minHeight`: the spine meets the card in its middle.
const CARD_MIN_H: f32 = 52.;

/// Where the thread spine sits in a message row (Container.tsx `Info`
/// `spine`), in pixels from the row's start edge and its top and bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpineBox {
    /// `insetInlineStart: 29px`: the avatar's middle in the 60 px column
    pub start: f32,
    /// from there across the 8 px gap to the text column, where the card starts
    pub width: f32,
    /// `top: 48px`: under the 36 px avatar
    pub top: f32,
    /// `bottom: 26px`: half the card, which ends the message
    pub bottom: f32,
    /// `2px solid var(--z-border-subtle)`
    pub stroke: f32,
    /// `borderEndStartRadius: 10px`
    pub radius: f32,
}

/// The message row's avatar column and the gap after it (chat.rs).
const INFO_W: f32 = 60.;
const INFO_GAP: f32 = 8.;

pub fn spine_box() -> SpineBox {
    let start = 29.;
    SpineBox { start, width: INFO_W + INFO_GAP - start, top: 48., bottom: CARD_MIN_H / 2., stroke: 2., radius: 10. }
}

/// Container.tsx `threadSpine`: a thin line from under the avatar down to
/// the thread's card, bending into it with a rounded corner. Mirrored in
/// Arabic: from the right avatar column, bending left. Absolute inside the
/// message's (relative) avatar-and-body row.
pub fn thread_spine(rtl: bool) -> gpui::Div {
    let b = spine_box();
    div()
        .absolute()
        .top(px(b.top))
        .bottom(px(b.bottom))
        .w(px(b.width))
        .border_b(px(b.stroke))
        .border_color(z::border_subtle())
        .when(!rtl, |d| d.left(px(b.start)).border_l(px(b.stroke)).rounded_bl(px(b.radius)))
        .when(rtl, |d| d.right(px(b.start)).border_r(px(b.stroke)).rounded_br(px(b.radius)))
}

#[cfg(test)]
mod spine_tests {
    use super::*;

    #[test]
    fn spine_runs_from_the_avatar_middle_to_the_card() {
        let b = spine_box();
        // the 2 px line is centred on the 36 px avatar in the 60 px column
        assert_eq!(b.start + b.stroke / 2., INFO_W / 2.);
        // it ends where the text column (and the card) starts
        assert_eq!(b.start + b.width, INFO_W + INFO_GAP);
        // under the avatar (2 px padding + 36 px) and into the card's middle
        assert!(b.top > 2. + 36.);
        assert_eq!(b.bottom, CARD_MIN_H / 2.);
        // never a square corner on the bend
        assert!(b.radius > 0.);
    }
}
