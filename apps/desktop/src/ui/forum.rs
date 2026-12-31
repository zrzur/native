//! A forum channel, ported from the web client:
//!
//! - `src/interface/channels/forum/ForumChannel.tsx`: posts (threads with a
//!   title and tags), the most recently active first; New post; tags filter
//!   the list ([`ForumView`])
//! - `forum/posts.ts` and `forum/unreadRules.ts` ([`forum_posts`],
//!   [`post_unread`])
//! - `components/modal/modals/CreateThread.tsx` and `ForumTag.ts`: the
//!   dialog that starts a thread or a post ([`open_create_thread`])
//!
//! The chat agent draws the header (`ChannelHeader`); the forum's page
//! goes below it with `cx.new(|cx| ForumView::new(state, channel, window, cx))`.

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Task,
    WeakEntity, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    h_flex,
    input::{InputEvent, InputState},
    v_flex,
};
use serde_json::json;
use zrzur_core::models as v0;
use zrzur_i18n::{t, t_ctx};

use crate::state::{AppState, Route};
use crate::ui::modals::frame::{self, Action, ActionVariant, Frame};
use crate::ui::panels::threads::{Access, fetch_threads, message_count, start_access};
use crate::ui::panels::{self, icon, row, z};
use crate::ui::{colors, tf};

// ------------------------------------------------------------------- rules

/// Last activity of a post: its last message, or when it was made.
pub fn activity(id: &str, last: Option<&str>) -> String {
    last.unwrap_or(id).to_owned()
}

/// One post of a forum as the list needs it.
#[derive(Clone)]
pub struct Post {
    pub id: String,
    pub server: String,
    pub name: String,
    pub last: Option<String>,
    pub thread: v0::ThreadInformation,
}

/// The posts of a forum that match the filter, the most recently active
/// first (`forumPosts`).
pub fn forum_posts(s: &AppState, forum: &str, archived: bool, tag: Option<&str>) -> Vec<Post> {
    let mut list: Vec<Post> = s
        .store
        .channels
        .values()
        .filter_map(|c| match c {
            v0::Channel::TextChannel {
                id,
                server,
                name,
                parent: Some(p),
                thread: Some(th),
                last_message_id,
                ..
            } if p == forum
                && th.archived == archived
                && tag.is_none_or(|t| th.tags.iter().any(|x| x == t)) =>
            {
                Some(Post {
                    id: id.clone(),
                    server: server.clone(),
                    name: name.clone(),
                    last: last_message_id.clone(),
                    thread: th.clone(),
                })
            }
            _ => None,
        })
        .collect();
    // ULIDs sort by time
    list.sort_by(|a, b| {
        activity(&b.id, b.last.as_deref()).cmp(&activity(&a.id, a.last.as_deref()))
    });
    list
}

/// Whether a post has something new for the reader (`postUnread`).
/// `seen`: the forum's own read mark when the page opened.
pub fn post_unread(s: &AppState, post: &Post, seen: Option<&str>) -> bool {
    let unread = s.store.unreads.get(&post.id);
    let mentions = s.store.mention_count(&post.id);
    if mentions > 0 {
        return true;
    }
    let own = post
        .last
        .as_ref()
        .and_then(|l| s.store.messages.get(&post.id).and_then(|m| m.by_id.get(l)))
        .is_some_and(|m| s.store.me().is_some_and(|me| me.id == m.author));
    if post.thread.archived || own {
        return false;
    }
    let latest = activity(&post.id, post.last.as_deref());
    let mark = unread
        .and_then(|u| u.last_id.clone())
        .or(seen.map(str::to_owned))
        .unwrap_or_else(|| "0".into());
    mark < latest
}

/// A tag's emoji when it is a plain one (custom emoji ids are left out).
fn tag_emoji(e: &Option<String>) -> Option<String> {
    e.as_ref()
        .filter(|e| {
            !e.is_empty() && e.chars().count() <= 8 && !e.chars().all(|c| c.is_ascii_alphanumeric())
        })
        .cloned()
}

/// `Tag` of ForumTag.ts: a pill that switches on and off.
fn tag_button(
    id: impl Into<SharedString>,
    pressed: bool,
    content: impl IntoElement,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    row()
        .id(id.into())
        .items_center()
        .gap(px(6.))
        .min_h(px(32.))
        .px(px(12.))
        .py(px(4.))
        .rounded_full()
        .border_1()
        .border_color(if pressed {
            z::accent()
        } else {
            z::border_subtle()
        })
        .bg(if pressed {
            z::accent_muted()
        } else {
            z::bg_raised()
        })
        .text_color(z::fg_primary())
        .text_size(px(13.))
        .cursor_pointer()
        .when(!pressed, |d| d.hover(|s| s.bg(z::slate1())))
        .on_click(on_click)
        .child(content)
}

// -------------------------------------------------------------------- page

enum Load {
    Loading,
    Ready,
    Failed,
}

/// `ForumChannel.tsx`: the forum's page under its header.
pub struct ForumView {
    state: Entity<AppState>,
    channel: String,
    archived: bool,
    tag: Option<String>,
    load: Load,
    /// The forum's read mark when the page opened (`seenBefore`)
    seen: Option<Option<String>>,
    _task: Option<Task<()>>,
    _subs: Vec<Subscription>,
}

impl ForumView {
    pub fn new(
        state: Entity<AppState>,
        channel: String,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let subs = vec![cx.observe(&state, |this: &mut Self, _, cx| {
            this.take_seen(cx);
            cx.notify();
        })];
        let mut this = Self {
            state,
            channel,
            archived: false,
            tag: None,
            load: Load::Loading,
            seen: None,
            _task: None,
            _subs: subs,
        };
        this.take_seen(cx);
        this.fetch(cx);
        this
    }

    pub fn channel(&self) -> &str {
        &self.channel
    }

    /// The forum's mark is read once: what was new when the forum opened
    /// stays marked during this visit; then the mark moves to the newest
    /// post, at once, as the web's effect does.
    fn take_seen(&mut self, cx: &mut Context<Self>) {
        if self.seen.is_some() {
            return;
        }
        let s = self.state.read(cx);
        if s.store.unreads.is_empty() {
            return;
        }
        let mark = s
            .store
            .unreads
            .get(&self.channel)
            .and_then(|u| u.last_id.clone());
        self.seen = Some(mark.clone());
        let newest = forum_posts(s, &self.channel, false, None)
            .iter()
            .map(|p| activity(&p.id, p.last.as_deref()))
            .max();
        if let Some(newest) = newest
            && mark.as_deref().is_none_or(|m| m < newest.as_str())
            && let Some(api) = panels::api(&self.state, cx)
        {
            let ch = self.channel.clone();
            self.state
                .update(cx, |s, _| s.store.mark_read(&ch, &newest));
            // at once: a reload right after must find the mark on the server
            cx.spawn(async move |_, _: &mut gpui::AsyncApp| {
                let _ = panels::call(async move { api.ack(&ch, &newest).await }).await;
            })
            .detach();
        }
    }

    fn fetch(&mut self, cx: &mut Context<Self>) {
        self.load = Load::Loading;
        let Some(task) = fetch_threads(&self.state, &self.channel, self.archived, Some(100), cx)
        else {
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

impl Render for ForumView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.state.read(cx);
        let access = start_access(s, &self.channel);
        let tags: Vec<v0::ForumTag> = match s.store.channels.get(&self.channel) {
            Some(v0::Channel::TextChannel { forum: Some(f), .. }) => f.tags.clone(),
            _ => vec![],
        };
        let posts = forum_posts(s, &self.channel, self.archived, self.tag.as_deref());
        let seen = self.seen.clone();
        let weak = cx.weak_entity();

        // New post, then the filters
        let mut filters = row().flex_wrap().gap(px(8.));
        {
            let w = weak.clone();
            filters = filters.child(tag_button(
                "forum-tag-all",
                self.tag.is_none(),
                div().child(t("All").into_owned()),
                move |_, _, cx| {
                    w.update(cx, |this, cx| {
                        this.tag = None;
                        cx.notify();
                    })
                    .ok();
                },
            ));
        }
        for tag in &tags {
            let w = weak.clone();
            let id = tag.id.clone();
            let pressed = self.tag.as_deref() == Some(tag.id.as_str());
            filters = filters.child(tag_button(
                SharedString::from(format!("forum-tag-{}", tag.id)),
                pressed,
                row()
                    .gap(px(6.))
                    .children(tag_emoji(&tag.emoji))
                    .child(tag.name.clone()),
                move |_, _, cx| {
                    let id = id.clone();
                    w.update(cx, |this, cx| {
                        this.tag = if this.tag.as_deref() == Some(id.as_str()) {
                            None
                        } else {
                            Some(id)
                        };
                        cx.notify();
                    })
                    .ok();
                },
            ));
        }
        {
            let w = weak.clone();
            filters = filters.child(tag_button(
                "forum-archived",
                self.archived,
                row()
                    .items_center()
                    .gap(px(6.))
                    .child(icon("archive", 14., z::fg_primary()))
                    .child(t("Archived").into_owned()),
                move |_, _, cx| {
                    w.update(cx, |this, cx| {
                        this.archived = !this.archived;
                        this.fetch(cx);
                    })
                    .ok();
                },
            ));
        }
        let mut toolbar = row().flex_wrap().items_center().gap(px(12.));
        if access == Access::Allowed {
            let st = self.state.clone();
            let ch = self.channel.clone();
            toolbar = toolbar.child(panels::button(
                "forum-new-post",
                panels::Variant::Filled,
                panels::Size::Md,
                false,
                row()
                    .items_center()
                    .gap(px(8.))
                    .child(icon("plus", 16., gpui::white()))
                    .child(t("New post").into_owned()),
                move |_, window, cx| open_create_thread(&st, &ch, None, window, cx),
            ));
        }
        toolbar = toolbar.child(filters);

        let reason = |text: &str| {
            div()
                .px(px(16.))
                .py(px(12.))
                .rounded(px(z::BOX_RADIUS))
                .bg(z::box_bg())
                .border_1()
                .border_color(z::box_border())
                .text_size(px(14.))
                .text_color(z::fg_secondary())
                .child(panels::start_text(div()).child(t(text).into_owned()))
        };
        let empty = || {
            v_flex()
                .items_center()
                .gap(px(8.))
                .py(px(48.))
                .px(px(16.))
                .text_color(z::fg_secondary())
        };

        let mut page = v_flex()
            .id("forum-page")
            .size_full()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(16.))
            .p(px(16.))
            .bg(z::bg_chat())
            .child(toolbar);
        match access {
            Access::SwitchedOff => {
                page = page.child(reason(
                    "Forums are off in this server. You can still read the posts.",
                ))
            }
            Access::NoPermission => {
                page = page.child(reason("You can't start posts in this forum."))
            }
            Access::Allowed => {}
        }
        page = match (&self.load, posts.is_empty()) {
            (Load::Loading, true) => page.child(empty().child(t("Loading…").into_owned())),
            (Load::Failed, _) => {
                let w = weak.clone();
                page.child(
                    empty()
                        .child(t("Posts couldn't be loaded.").into_owned())
                        .child(panels::button(
                            "forum-retry",
                            panels::Variant::Text,
                            panels::Size::Md,
                            false,
                            t("Try again").into_owned(),
                            move |_, _, cx| {
                                w.update(cx, |this, cx| this.fetch(cx)).ok();
                            },
                        )),
                )
            }
            (_, true) => {
                let words = if self.archived || self.tag.is_some() {
                    t("Nothing matches this filter.")
                } else if access == Access::Allowed {
                    t("No posts yet. Start the first one.")
                } else {
                    t("No posts yet.")
                };
                page.child(
                    empty()
                        .child(icon("note-pencil", 32., z::fg_secondary()))
                        .child(div().text_center().child(words.into_owned())),
                )
            }
            (_, false) => {
                let s = self.state.read(cx);
                let rows: Vec<AnyElement> = posts
                    .iter()
                    .map(|post| {
                        let new = seen
                            .as_ref()
                            .is_some_and(|m| post_unread(s, post, m.as_deref()));
                        let mentions = if seen.is_some() {
                            s.store.mention_count(&post.id)
                        } else {
                            0
                        };
                        post_card(&self.state, post, &tags, new, mentions)
                    })
                    .collect();
                page.child(v_flex().gap(px(8.)).children(rows))
            }
        };
        page
    }
}

fn post_card(
    state: &Entity<AppState>,
    post: &Post,
    tags: &[v0::ForumTag],
    new: bool,
    mentions: usize,
) -> AnyElement {
    let st = state.clone();
    let route = Route::Channel {
        server: post.server.clone(),
        channel: post.id.clone(),
    };
    let when = crate::ui::time::relative(
        crate::ui::time::ulid_ms(&activity(&post.id, post.last.as_deref())) / 1000,
    );
    let rtl = panels::rtl();
    let pill = |bg, fg, text: String| {
        div()
            .px(px(8.))
            .py(px(4.))
            .rounded_full()
            .bg(bg)
            .text_color(fg)
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(12.))
            .line_height(px(16.))
            .child(text)
    };
    v_flex()
        .id(SharedString::from(format!("forum-post-{}", post.id)))
        .when(rtl, |d| d.items_end())
        .when(!rtl, |d| d.items_start())
        .gap(px(6.))
        .px(px(16.))
        .py(px(12.))
        .rounded(px(z::BOX_RADIUS))
        .border_1()
        .border_color(z::box_border())
        .bg(z::box_bg())
        .text_color(z::fg_primary())
        .cursor_pointer()
        .hover(|s| s.bg(z::card_hover()))
        .on_click(move |_, _, cx| {
            let route = route.clone();
            st.update(cx, |s, cx| s.navigate(route, cx));
        })
        .child(
            row()
                .items_center()
                .gap(px(6.))
                .max_w_full()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(16.))
                .when(post.thread.locked, |d| {
                    d.child(icon("lock-simple", 14., z::fg_primary()))
                })
                .child(div().truncate().child(post.name.clone())),
        )
        .child(
            row()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .text_size(px(13.))
                .text_color(z::fg_secondary())
                .when(new, |d| {
                    d.child(pill(
                        z::unread(),
                        z::bg_app(),
                        t_ctx("forum post", "New").into_owned(),
                    ))
                })
                // "@2" reads the same way in Arabic
                .when(mentions > 0, |d| {
                    d.child(pill(
                        z::mention_badge(),
                        gpui::white(),
                        format!("\u{2066}@{mentions}\u{2069}"),
                    ))
                })
                .children(
                    post.thread
                        .tags
                        .iter()
                        .filter_map(|id| tags.iter().find(|t| &t.id == id))
                        .map(|tag| {
                            div()
                                .px(px(8.))
                                .py(px(2.))
                                .rounded_full()
                                .bg(z::accent_muted())
                                .text_color(z::fg_primary())
                                .child(match tag_emoji(&tag.emoji) {
                                    Some(e) => format!("{e} {}", tag.name),
                                    None => tag.name.clone(),
                                })
                        }),
                )
                .child(div().child(message_count(post.thread.message_count)))
                // its own piece: inside one string the dot goes by the
                // date's direction and lands behind it in Arabic
                .child(div().child("·"))
                .child(div().child(when)),
        )
        .into_any_element()
}

// ------------------------------------------------------------------ dialog

/// Opens "Start a thread" (a text channel) or "New post" (a forum) for
/// `channel`; `message` starts the thread from that message.
pub fn open_create_thread(
    state: &Entity<AppState>,
    channel: &str,
    message: Option<String>,
    window: &mut Window,
    cx: &mut App,
) {
    open_create_thread_named(state, channel, message, None, window, cx);
}

/// The same with a name filled in (the menus' `create_thread` passes the
/// start of the message).
pub fn open_create_thread_named(
    state: &Entity<AppState>,
    channel: &str,
    message: Option<String>,
    name: Option<String>,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx
        .new(|cx| CreateThread::new(state.clone(), channel.to_owned(), message, name, window, cx));
    frame::open(window, cx, frame::CARD, false, view.clone());
    crate::ui::modals::dev_view(cx, &view, CreateThread::dev);
}

/// `CreateThread.tsx`: a title, the first message and the tags.
pub struct CreateThread {
    state: Entity<AppState>,
    channel: String,
    message: Option<String>,
    name: Entity<InputState>,
    content: Entity<InputState>,
    tags: Vec<String>,
    private: bool,
    /// `None`: the channel's own
    quiet: Option<u32>,
    busy: bool,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

impl CreateThread {
    pub fn new(
        state: Entity<AppState>,
        channel: String,
        message: Option<String>,
        name: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).default_value(name.unwrap_or_default()));
        let content = cx.new(|cx| InputState::new(window, cx).spell_checker(crate::ui::spellcheck::checker()));
        let subs = vec![
            cx.subscribe_in(
                &name,
                window,
                |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
                    InputEvent::Change => cx.notify(),
                    InputEvent::PressEnter { .. } => this.submit(window, cx),
                    _ => {}
                },
            ),
            cx.subscribe(&content, |_, _, ev: &InputEvent, cx| {
                if let InputEvent::Change = ev {
                    cx.notify();
                }
            }),
        ];
        Self {
            state,
            channel,
            message,
            name,
            content,
            tags: vec![],
            private: false,
            quiet: None,
            busy: false,
            error: None,
            _subs: subs,
        }
    }

    fn forum(&self, cx: &App) -> Option<v0::ForumInformation> {
        match self.state.read(cx).store.channels.get(&self.channel) {
            Some(v0::Channel::TextChannel { forum, .. }) => forum.clone(),
            _ => None,
        }
    }

    fn can_submit(&self, cx: &App) -> bool {
        let forum = self.forum(cx);
        let name = self.name.read(cx).value().trim().chars().count();
        let content = self.content.read(cx).value().trim().chars().count();
        let tags_missing = forum.as_ref().is_some_and(|f| f.require_tag) && self.tags.is_empty();
        !self.busy
            && (1..=100).contains(&name)
            && content <= 2000
            && (forum.is_none() || content > 0)
            && !tags_missing
    }

    pub fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_submit(cx) {
            return;
        }
        let forum = self.forum(cx).is_some();
        let content = self.content.read(cx).value().trim().to_owned();
        let mut body = json!({
            "name": self.name.read(cx).value().trim(),
            "message": self.message,
            "content": if content.is_empty() { None } else { Some(content) },
            "tags": if forum { self.tags.clone() } else { vec![] },
        });
        let private = self.private;
        if private {
            body["private"] = true.into();
        }
        if let Some(minutes) = self.quiet {
            body["auto_archive_minutes"] = minutes.into();
        }
        let Some(api) = panels::api(&self.state, cx) else {
            return;
        };
        self.busy = true;
        self.error = None;
        cx.notify();
        let st = self.state.clone();
        let parent = self.channel.clone();
        let into = parent.clone();
        let handle = window.window_handle();
        cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                let result =
                    panels::call(async move { api.create_thread_as::<v0::Channel>(&into, &body).await }).await;
                let _ = this.update(cx, |this, cx| {
                    this.busy = false;
                    match result {
                        Ok(thread) => {
                            let id = thread.id().to_owned();
                            st.update(cx, |s, cx| s.upsert_channel(thread, cx));
                            let _ = handle.update(cx, |_, window, cx| {
                                frame::close(window, cx);
                                // a thread opens beside its channel on desktop; a forum post is a page
                                if forum {
                                    let server = match st.read(cx).store.channels.get(&parent) {
                                        Some(v0::Channel::TextChannel { server, .. }) => {
                                            server.clone()
                                        }
                                        _ => String::new(),
                                    };
                                    st.update(cx, |s, cx| {
                                        s.navigate(
                                            Route::Channel {
                                                server,
                                                channel: id,
                                            },
                                            cx,
                                        )
                                    });
                                } else {
                                    crate::ui::panels::threads::show_thread(&st, &id, window, cx);
                                    // nobody else sees it yet: whom to add
                                    if private {
                                        crate::ui::modals::thread_follow::open_thread_people(window, cx, &st, &id);
                                    }
                                }
                            });
                        }
                        Err(e) => this.error = Some(e.text),
                    }
                    cx.notify();
                });
            },
        )
        .detach();
    }

    /// Development commands: `name <text>`, `text <text>`, `tag <id>`, `ok`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "name" => self
                .name
                .update(cx, |i, cx| i.set_value(arg.to_owned(), window, cx)),
            "text" => self
                .content
                .update(cx, |i, cx| i.set_value(arg.to_owned(), window, cx)),
            "tag" => self.tags.push(arg.to_owned()),
            "private" => self.private = !self.private,
            "ok" => self.submit(window, cx),
            _ => {}
        }
        cx.notify();
    }
}

impl Render for CreateThread {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let forum = self.forum(cx);
        let is_forum = forum.is_some();
        let p = colors(cx);
        let _ = p;
        let weak = cx.weak_entity();
        let mut fields = v_flex().gap(px(16.)).child(
            crate::ui::modals::kit::field("thread-name", &self.name)
                .label(
                    if is_forum {
                        t("Title")
                    } else {
                        t("Thread name")
                    }
                    .into_owned(),
                )
                .card()
                .counter(100)
                .render(window, cx),
        );
        if self.message.is_none() {
            fields = fields.child(
                crate::ui::modals::kit::field("thread-content", &self.content)
                    .label(
                        if is_forum {
                            t("Post text")
                        } else {
                            t("First message (optional)")
                        }
                        .into_owned(),
                    )
                    .card()
                    .counter(2000)
                    .multiline()
                    .render(window, cx),
            );
        }
        if let Some(f) = forum.as_ref().filter(|f| !f.tags.is_empty()) {
            let legend = if f.require_tag {
                t("Tags (choose at least one)")
            } else {
                t("Tags")
            };
            fields = fields.child(
                v_flex()
                    .gap(px(8.))
                    .child(
                        crate::ui::modals::event_parts::label(&colors(cx), legend.into_owned(), false),
                    )
                    // a forum may have many tags: they scroll by themselves
                    .child(crate::ui::modals::event_parts::own_list(
                        "thread-tags",
                        crate::ui::modals::manage::TAGS_ROOM,
                        row()
                            .w_full()
                            .flex_wrap()
                            .gap(px(8.))
                            .children(f.tags.iter().map(|tag| {
                                let w = weak.clone();
                                let id = tag.id.clone();
                                tag_button(
                                    SharedString::from(format!("thread-tag-{}", tag.id)),
                                    self.tags.contains(&tag.id),
                                    row()
                                        .gap(px(6.))
                                        .children(tag_emoji(&tag.emoji))
                                        .child(tag.name.clone()),
                                    move |_, _, cx| {
                                        let id = id.clone();
                                        w.update(cx, |this, cx| {
                                            if let Some(i) = this.tags.iter().position(|x| *x == id)
                                            {
                                                this.tags.remove(i);
                                            } else {
                                                this.tags.push(id);
                                            }
                                            cx.notify();
                                        })
                                        .ok();
                                    },
                                )
                            })),
                    )),
            );
        }
        if crate::ui::modals::thread_follow::known(self.state.read(cx)) {
            use zrzur_core::thread_extra::{self, DEFAULT_QUIET, QUIET};
            let now = self.quiet.or(thread_extra::of(&self.channel).default_quiet).unwrap_or(DEFAULT_QUIET);
            let w = weak.clone();
            fields = fields.child(crate::ui::modals::frame::select_field(
                &colors(cx),
                "thread-quiet",
                Some(t("Archive when quiet for").into_owned().into()),
                crate::ui::modals::thread_follow::quiet_label(now),
                440.,
                move |mut menu, _, _| {
                    for minutes in QUIET {
                        let w = w.clone();
                        menu = menu.item(
                            crate::ui::kit::select::SelectItem::new(crate::ui::modals::thread_follow::quiet_label(minutes))
                                .checked(minutes == now)
                                .on_click(move |_, _, cx| {
                                    let _ = w.update(cx, |this, cx| {
                                        this.quiet = Some(minutes);
                                        cx.notify();
                                    });
                                }),
                        );
                    }
                    menu
                },
            ));
            // a thread of its own in a text channel
            if !is_forum && self.message.is_none() {
                let w = weak.clone();
                fields = fields.child(crate::ui::modals::event_parts::switch_box(
                    &colors(cx),
                    "thread-private",
                    None,
                    t("Private thread").into_owned(),
                    t("Only the people you add and moderators can see it.").into_owned(),
                    self.private,
                    move |on, _, cx| {
                        let _ = w.update(cx, |this, cx| {
                            this.private = on;
                            cx.notify();
                        });
                    },
                ));
            }
        }
        let w = weak.clone();
        let handle = window.window_handle();
        let _ = handle;
        Frame::new("create-thread")
            .title(
                if is_forum {
                    t("New post")
                } else {
                    t("Start a thread")
                }
                .into_owned(),
            )
            .description(
                if is_forum {
                    t("Everyone in the forum can read it and answer.")
                } else {
                    t("Its own conversation beside the channel.")
                }
                .into_owned(),
            )
            .creation()
            .disabled(self.busy)
            .error(self.error.clone())
            .action(Action::cancel())
            .action(
                Action::new(
                    if is_forum {
                        t("Post")
                    } else {
                        t("Start thread")
                    }
                    .into_owned(),
                )
                .variant(ActionVariant::Primary)
                .disabled(!self.can_submit(cx))
                .loading(self.busy)
                .on_click(move |window, cx| {
                    w.update(cx, |this, cx| this.submit(window, cx)).ok();
                }),
            )
            .child(fields)
    }
}

/// The forum page with a heading strip, for `panel-preview forum`.
pub fn dev_preview(
    state: Entity<AppState>,
    channel: String,
    window: &mut Window,
    cx: &mut App,
) -> Entity<ForumView> {
    let _ = tf;
    let view = cx.new(|cx| ForumView::new(state, channel, window, cx));
    let _ = h_flex(); // ltr-ok: keeps the import
    view
}
