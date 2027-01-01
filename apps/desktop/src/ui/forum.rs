//! A forum channel, ported from the web client:
//!
//! - `src/interface/channels/forum/ForumChannel.tsx`: posts (threads with a
//!   title and tags) with their first words and picture, pinned ones on top,
//!   by last activity or by date; search, tags, older ones page by page
//!   ([`ForumView`])
//! - `forum/posts.ts` and `forum/unreadRules.ts` ([`forum_posts`],
//!   [`post_unread`])
//! - `components/modal/modals/CreateThread.tsx` and `ForumTag.ts`: the
//!   dialog that starts a thread or a post ([`open_create_thread`])
//!
//! The chat agent draws the header (`ChannelHeader`); the forum's page
//! goes below it with `cx.new(|cx| ForumView::new(state, channel, window, cx))`.

use gpui::{
    AnyElement, App, AppContext, Context, Entity, ExternalPaths, Focusable, FontWeight,
    InteractiveElement, IntoElement, MouseButton, ParentElement, PathPromptOptions, Render,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, StyledImage, Subscription,
    Task, WeakEntity, Window, div, img, prelude::FluentBuilder, px,
};
use gpui_component::{
    Sizable, h_flex,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use serde_json::json;
use zrzur_core::models as v0;
use zrzur_i18n::{t, t_ctx};

use crate::state::{AppState, Route};
use crate::ui::composer_files::{self, ComposerFile};
use crate::ui::modals::frame::{self, Action, ActionVariant, Frame};
use crate::ui::panels::threads::{Access, fetch_threads, message_count, start_access};
use crate::ui::panels::{self, icon, row, z};
use crate::ui::{colors, tf};

// ------------------------------------------------------------------- rules

/// Posts a forum keeps at its top (the server's `PINNED`)
pub const MAX_PINNED: usize = 5;
/// Posts of one page
const PAGE: usize = 25;

/// Whether the server gives a forum's posts page by page with their first
/// messages (27.1); an older one gives the last hundred threads.
static PAGES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn pages_known() -> bool {
    PAGES.load(std::sync::atomic::Ordering::Relaxed)
}

/// Last activity of a post: its last message, or when it was made.
pub fn activity(id: &str, last: Option<&str>) -> String {
    last.unwrap_or(id).to_owned()
}

/// Order of the posts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    /// Written in last first
    #[default]
    Activity,
    /// The newest first
    Created,
}

/// What the page shows of a forum.
#[derive(Clone, Debug, Default)]
pub struct Filter {
    pub archived: bool,
    /// Posts with any of these; none: all
    pub tags: Vec<String>,
    /// Part of the title
    pub title: String,
    pub sort: Sort,
    /// Where the loaded pages end: what lies behind it waits for its page
    pub floor: Option<String>,
}

impl Filter {
    fn narrows(&self) -> bool {
        self.archived || !self.tags.is_empty() || !self.title.trim().is_empty()
    }
}

/// One post of a forum as the list needs it.
#[derive(Clone)]
pub struct Post {
    pub id: String,
    pub server: String,
    pub name: String,
    pub last: Option<String>,
    pub pinned: bool,
    pub thread: v0::ThreadInformation,
}

impl Post {
    /// Its place in the order asked for (ULIDs sort by time).
    fn place(&self, sort: Sort) -> &str {
        match sort {
            Sort::Activity => self.last.as_deref().unwrap_or(&self.id),
            Sort::Created => &self.id,
        }
    }
}

/// The posts of a forum that match the filter (`forumPosts`): pinned ones
/// first, then in the order asked for.
pub fn forum_posts(s: &AppState, forum: &str, filter: &Filter) -> Vec<Post> {
    let title = filter.title.trim().to_lowercase();
    let list = s.store.channels.values().filter_map(|c| match c {
        v0::Channel::TextChannel {
            id,
            server,
            name,
            parent: Some(p),
            thread: Some(th),
            last_message_id,
            ..
        } if p == forum
            && th.archived == filter.archived
            && (filter.tags.is_empty() || th.tags.iter().any(|t| filter.tags.contains(t)))
            && (title.is_empty() || name.to_lowercase().contains(&title)) =>
        {
            Some(Post {
                id: id.clone(),
                server: server.clone(),
                name: name.clone(),
                last: last_message_id.clone(),
                pinned: zrzur_core::thread_extra::of(id).pinned,
                thread: th.clone(),
            })
        }
        _ => None,
    });
    in_order(list.collect(), filter)
}

fn in_order(mut list: Vec<Post>, filter: &Filter) -> Vec<Post> {
    if let Some(floor) = &filter.floor {
        list.retain(|post| post.pinned || post.place(filter.sort) >= floor.as_str());
    }
    list.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then_with(|| b.place(filter.sort).cmp(a.place(filter.sort)))
    });
    list
}

/// How many posts of a forum are pinned
pub fn pinned_in(s: &AppState, forum: &str) -> usize {
    forum_posts(s, forum, &Filter::default())
        .iter()
        .take_while(|post| post.pinned)
        .count()
}

/// Whether a post has something new for the reader (`postUnread`).
/// `seen`: the forum's own read mark when the page opened.
pub fn post_unread(s: &AppState, post: &Post, seen: Option<&str>) -> bool {
    s.store.post_unread(
        &post.id,
        post.last.as_deref().unwrap_or(&post.id),
        post.thread.archived,
        seen,
    )
}

/// A tag's emoji, a character or one of a server's own.
fn tag_emoji(s: &AppState, e: &Option<String>) -> Option<AnyElement> {
    let e = crate::ui::settings::server::channel::tags::valid_tag_emoji(e.as_deref())?;
    Some(crate::ui::poll::emoji(s, &e, 14.))
}

/// Who started the post `channel` is, and the tags it carries; `None` for
/// anything else than a post of a forum.
fn post_of<'a>(s: &'a AppState, channel: &str) -> Option<(&'a str, Vec<&'a v0::ForumTag>)> {
    let Some(v0::Channel::TextChannel {
        thread: Some(thread),
        parent: Some(parent),
        ..
    }) = s.store.channels.get(channel)
    else {
        return None;
    };
    let Some(v0::Channel::TextChannel {
        forum: Some(forum), ..
    }) = s.store.channels.get(parent)
    else {
        return None;
    };
    Some((
        &thread.owner,
        thread
            .tags
            .iter()
            .filter_map(|id| forum.tags.iter().find(|t| &t.id == id))
            .collect(),
    ))
}

/// Whether `user` started the post `channel` is.
pub fn is_author(s: &AppState, channel: &str, user: &str) -> bool {
    post_of(s, channel).is_some_and(|(owner, _)| owner == user)
}

/// The mark beside the name of who started a post.
pub fn author_label() -> impl IntoElement {
    row()
        .flex_none()
        .items_center()
        .h(px(16.))
        .px(px(5.))
        .rounded(px(4.))
        .bg(z::accent_muted())
        .text_color(z::fg_primary())
        .text_size(px(11.))
        .line_height(px(11.))
        .font_weight(FontWeight::BOLD)
        .child(t_ctx("forum post", "Author").into_owned())
}

/// The tags of a post, for the top of its page; `None` for other channels.
pub fn post_tags(s: &AppState, channel: &str) -> Option<AnyElement> {
    let (_, tags) = post_of(s, channel)?;
    Some(
        row()
            .flex_wrap()
            .gap(px(6.))
            .text_size(px(13.))
            .line_height(px(20.))
            .children(tags.into_iter().map(|tag| tag_label(s, tag)))
            .into_any_element(),
    )
}

/// A tag as it lies on a post.
fn tag_label(s: &AppState, tag: &v0::ForumTag) -> gpui::Div {
    row()
        .items_center()
        .gap(px(4.))
        .px(px(8.))
        .py(px(2.))
        .rounded_full()
        .border_1()
        .border_color(z::box_border())
        .bg(z::card_hover())
        .text_color(z::fg_secondary())
        .children(tag_emoji(s, &tag.emoji))
        .child(tag.name.clone())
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

/// What a request for posts is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ask {
    /// The first page of what is asked for now
    First,
    /// The next page
    Older,
    /// The first messages of posts that came in meanwhile
    New,
}

/// An answer of `GET /channels/:id/posts`.
#[derive(serde::Deserialize)]
struct Page {
    #[serde(default)]
    posts: Vec<serde_json::Value>,
    #[serde(default)]
    first_messages: Vec<serde_json::Value>,
    #[serde(default)]
    users: Vec<serde_json::Value>,
    #[serde(default)]
    members: Vec<serde_json::Value>,
    next: Option<String>,
}

/// What can be read of a list; a kind this build does not know is left out.
fn read<T: serde::de::DeserializeOwned>(list: Vec<serde_json::Value>) -> Vec<T> {
    list.into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect()
}

/// `ForumChannel.tsx`: the forum's page under its header.
pub struct ForumView {
    state: Entity<AppState>,
    channel: String,
    filter: Filter,
    search: Entity<InputState>,
    load: Load,
    /// The next page is on its way
    older: bool,
    /// The first message of each post, by post
    first: std::collections::HashMap<String, v0::Message>,
    /// Posts whose first message was asked for already (it may be deleted)
    asked: std::collections::HashSet<String>,
    /// The forum's read mark when the page opened (`seenBefore`)
    seen: Option<Option<String>>,
    scroll: ScrollHandle,
    _task: Option<Task<()>>,
    _new: Option<Task<()>>,
    _subs: Vec<Subscription>,
}

impl ForumView {
    pub fn new(
        state: Entity<AppState>,
        channel: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("Search posts").into_owned()));
        let subs = vec![
            cx.observe(&state, |this: &mut Self, _, cx| {
                this.take_seen(cx);
                cx.notify();
            }),
            cx.subscribe(&search, |this: &mut Self, input, ev: &InputEvent, cx| {
                if let InputEvent::Change = ev {
                    let title: String = input.read(cx).value().chars().take(100).collect();
                    if title.trim() != this.filter.title.trim() {
                        this.filter.title = title;
                        this.ask(Ask::First, 250, cx);
                    }
                }
                cx.notify();
            }),
        ];
        let mut this = Self {
            state,
            channel,
            filter: Filter::default(),
            search,
            load: Load::Loading,
            older: false,
            first: Default::default(),
            asked: Default::default(),
            seen: None,
            scroll: ScrollHandle::new(),
            _task: None,
            _new: None,
            _subs: subs,
        };
        this.take_seen(cx);
        this.ask(Ask::First, 0, cx);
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
        let newest = forum_posts(s, &self.channel, &Filter::default())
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

    /// The query of the page wanted.
    fn query(&self, ask: Ask) -> Vec<(&'static str, String)> {
        let f = &self.filter;
        let mut q = vec![("limit", PAGE.to_string())];
        if f.archived {
            q.push(("archived", "true".into()));
        }
        if f.sort == Sort::Created {
            q.push(("sort", "Created".into()));
        }
        if !f.tags.is_empty() {
            q.push(("tags", f.tags.join(",")));
        }
        if !f.title.trim().is_empty() {
            q.push(("query", f.title.trim().to_owned()));
        }
        if ask == Ask::Older
            && let Some(before) = &f.floor
        {
            q.push(("before", before.clone()));
        }
        q
    }

    /// Asks the server after `wait` milliseconds (typing, a post being made).
    fn ask(&mut self, ask: Ask, wait: u64, cx: &mut Context<Self>) {
        match ask {
            Ask::First => {
                self.filter.floor = None;
                self.older = false;
                self.load = Load::Loading;
                self.scroll.set_offset(gpui::point(px(0.), px(0.)));
            }
            Ask::Older if self.older || self.filter.floor.is_none() => return,
            Ask::Older => self.older = true,
            Ask::New => {}
        }
        let Some(api) = panels::api(&self.state, cx) else {
            return;
        };
        let (st, channel, archived) = (
            self.state.clone(),
            self.channel.clone(),
            self.filter.archived,
        );
        let task = cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                if wait > 0 {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(wait))
                        .await;
                }
                let Ok(query) = this.update(cx, |this, _| this.query(ask)) else {
                    return;
                };
                let of = channel.clone();
                let answer =
                    panels::call(async move { api.forum_posts_as::<Page>(&of, &query).await })
                        .await;
                match answer {
                    Ok(page) => {
                        PAGES.store(true, std::sync::atomic::Ordering::Relaxed);
                        let _ = this.update(cx, |this, cx| this.take(ask, page, cx));
                    }
                    // a server before 27.1: the last hundred, without first messages
                    Err(e) if e.status == Some(404) && ask == Ask::First => {
                        PAGES.store(false, std::sync::atomic::Ordering::Relaxed);
                        let task =
                            cx.update(|cx| fetch_threads(&st, &channel, archived, Some(100), cx));
                        let ok = match task {
                            Some(task) => task.await.is_ok(),
                            None => false,
                        };
                        let _ = this.update(cx, |this, cx| {
                            this.load = if ok { Load::Ready } else { Load::Failed };
                            cx.notify();
                        });
                    }
                    Err(_) => {
                        let _ = this.update(cx, |this, cx| {
                            match ask {
                                Ask::First => this.load = Load::Failed,
                                Ask::Older => this.older = false,
                                Ask::New => {}
                            }
                            cx.notify();
                        });
                    }
                }
            },
        );
        if ask == Ask::New {
            self._new = Some(task);
        } else {
            self._task = Some(task);
            cx.notify();
        }
    }

    fn take(&mut self, ask: Ask, page: Page, cx: &mut Context<Self>) {
        let posts: Vec<v0::Channel> = read(page.posts);
        self.asked
            .extend(posts.iter().map(|post| post.id().to_owned()));
        for message in read::<v0::Message>(page.first_messages) {
            self.first.insert(message.channel.clone(), message);
        }
        if ask != Ask::New {
            self.filter.floor = page.next;
            self.older = false;
            self.load = Load::Ready;
        }
        panels::absorb(&self.state, read(page.users), read(page.members), cx);
        self.state.update(cx, |s, cx| {
            for post in posts {
                s.store.channels.insert(post.id().to_owned(), post);
            }
            cx.notify();
        });
        cx.notify();
    }

    /// The next page once the end of the list is near.
    fn near_end(&mut self, cx: &mut Context<Self>) {
        let left = self.scroll.max_offset().y + self.scroll.offset().y;
        if left < px(600.) && matches!(self.load, Load::Ready) {
            self.ask(Ask::Older, 0, cx);
        }
    }

    /// Never inside an update of the view: the menu reads it as it is built.
    fn sort_menu(
        weak: WeakEntity<Self>,
        at: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        use crate::ui::menus::{Entry, Item, Menu, open_at};
        let build: crate::ui::menus::Build = std::rc::Rc::new(move |_, cx: &mut App| {
            let Some(now) = weak.upgrade().map(|v| v.read(cx).filter.clone()) else {
                return Menu::new(vec![]);
            };
            let choose = |id: &'static str, words: String, sort: Sort| -> Entry {
                let w = weak.clone();
                Item::new(id, words)
                    .selected(now.sort == sort)
                    .on(move |_, cx| {
                        let _ = w.update(cx, |this, cx| {
                            if this.filter.sort != sort {
                                this.filter.sort = sort;
                                this.ask(Ask::First, 0, cx);
                            }
                        });
                    })
                    .into()
            };
            Menu::new(vec![
                choose(
                    "forum-sort-activity",
                    t("Recent activity").into_owned(),
                    Sort::Activity,
                ),
                choose(
                    "forum-sort-created",
                    t("Date posted").into_owned(),
                    Sort::Created,
                ),
            ])
        });
        open_at(at, None, build, window, cx);
    }
}

impl Render for ForumView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.state.read(cx);
        let access = start_access(s, &self.channel);
        let tags: Vec<v0::ForumTag> = match s.store.channels.get(&self.channel) {
            Some(v0::Channel::TextChannel { forum: Some(f), .. }) => f.tags.clone(),
            _ => vec![],
        };
        // a tag deleted meanwhile filters nothing any more
        self.filter
            .tags
            .retain(|id| tags.iter().any(|tag| &tag.id == id));
        let posts = forum_posts(s, &self.channel, &self.filter);
        // posts that came in while the page is open: their first messages
        if pages_known() && matches!(self.load, Load::Ready) {
            let new: Vec<String> = posts
                .iter()
                .map(|post| post.id.clone())
                .filter(|id| !self.asked.contains(id))
                .collect();
            if !new.is_empty() {
                self.asked.extend(new);
                self.ask(Ask::New, 900, cx);
            }
        }
        let seen = self.seen.clone();
        let weak = cx.weak_entity();

        // the tags; several show the posts of any of them
        let mut filters = row().flex_wrap().gap(px(8.));
        {
            let w = weak.clone();
            filters = filters.child(tag_button(
                "forum-tag-all",
                self.filter.tags.is_empty(),
                div().child(t("All").into_owned()),
                move |_, _, cx| {
                    w.update(cx, |this, cx| {
                        if !this.filter.tags.is_empty() {
                            this.filter.tags.clear();
                            this.ask(Ask::First, 0, cx);
                        }
                    })
                    .ok();
                },
            ));
        }
        for tag in &tags {
            let w = weak.clone();
            let id = tag.id.clone();
            filters = filters.child(tag_button(
                SharedString::from(format!("forum-tag-{}", tag.id)),
                self.filter.tags.contains(&tag.id),
                row()
                    .items_center()
                    .gap(px(6.))
                    .children(tag_emoji(self.state.read(cx), &tag.emoji))
                    .child(tag.name.clone()),
                move |_, _, cx| {
                    w.update(cx, |this, cx| {
                        match this.filter.tags.iter().position(|t| *t == id) {
                            Some(at) => drop(this.filter.tags.remove(at)),
                            None => this.filter.tags.push(id.clone()),
                        }
                        this.ask(Ask::First, 0, cx);
                    })
                    .ok();
                },
            ));
        }
        {
            let w = weak.clone();
            filters = filters.child(tag_button(
                "forum-archived",
                self.filter.archived,
                row()
                    .items_center()
                    .gap(px(6.))
                    .child(icon("archive", 14., z::fg_primary()))
                    .child(t("Archived").into_owned()),
                move |_, _, cx| {
                    w.update(cx, |this, cx| {
                        this.filter.archived = !this.filter.archived;
                        this.ask(Ask::First, 0, cx);
                    })
                    .ok();
                },
            ));
        }
        // New post, search and order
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
        {
            use crate::ui::kit::search_grow;
            let active = !self.filter.title.is_empty()
                || self.search.read(cx).focus_handle(cx).is_focused(window);
            let grow_t = search_grow::progress("forum-search-t", active, window, cx);
            let grow_w = search_grow::width("forum-search-w", active, window, cx);
            let w = weak.clone();
            let sort = match self.filter.sort {
                Sort::Activity => t("Recent activity"),
                Sort::Created => t("Date posted"),
            };
            toolbar = toolbar
                .child(
                    search_grow::field("forum-search", grow_t)
                        .w(px(grow_w))
                        .h(px(36.))
                        .child(
                            div().flex_1().min_w_0().child(
                                Input::new(&self.search)
                                    .appearance(false)
                                    .small()
                                    .cleanable(true),
                            ),
                        ),
                )
                .child(panels::button(
                    "forum-sort",
                    panels::Variant::Tonal,
                    panels::Size::Md,
                    false,
                    row()
                        .items_center()
                        .gap(px(6.))
                        .child(sort.into_owned())
                        .child(icon("caret-down", 14., z::fg_secondary())),
                    move |ev, window, cx| {
                        let at = ev.position();
                        Self::sort_menu(w.clone(), at, window, cx);
                    },
                ));
        }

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
            .track_scroll(&self.scroll)
            .on_scroll_wheel(cx.listener(|this, _, _, cx| this.near_end(cx)))
            .gap(px(16.))
            .p(px(16.))
            .bg(z::bg_chat())
            .child(toolbar)
            .child(filters);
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
        match (&self.load, posts.is_empty()) {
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
                                w.update(cx, |this, cx| this.ask(Ask::First, 0, cx)).ok();
                            },
                        )),
                )
            }
            (_, true) => {
                let words = if self.filter.narrows() {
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
                let p = colors(cx);
                let s = self.state.read(cx);
                let rows: Vec<AnyElement> = posts
                    .iter()
                    .map(|post| {
                        let first = self.first.get(&post.id).map(|first| {
                            // an open post knows its newer reactions and edits
                            s.store
                                .messages
                                .get(&post.id)
                                .and_then(|list| list.by_id.get(&first.id))
                                .unwrap_or(first)
                        });
                        let card = Card {
                            new: seen
                                .as_ref()
                                .is_some_and(|m| post_unread(s, post, m.as_deref())),
                            mentions: if seen.is_some() {
                                s.store.mention_count(&post.id)
                            } else {
                                0
                            },
                            first,
                        };
                        post_card(&self.state, s, &p, post, &tags, card)
                    })
                    .collect();
                let more = self.filter.floor.is_some().then(|| {
                    let w = weak.clone();
                    row().justify_center().child(panels::button(
                        "forum-older",
                        panels::Variant::Text,
                        panels::Size::Md,
                        self.older,
                        if self.older {
                            t("Loading…")
                        } else {
                            t("Load more")
                        }
                        .into_owned(),
                        move |_, _, cx| {
                            w.update(cx, |this, cx| this.ask(Ask::Older, 0, cx)).ok();
                        },
                    ))
                });
                page.child(v_flex().gap(px(8.)).children(rows))
                    .children(more)
            }
        }
    }
}

/// What a card shows beside the post itself.
struct Card<'a> {
    new: bool,
    mentions: usize,
    first: Option<&'a v0::Message>,
}

/// Who started a post and its first words.
fn first_line(
    s: &AppState,
    p: &crate::theme::Palette,
    post: &Post,
    first: Option<&v0::Message>,
) -> AnyElement {
    let server = Some(post.server.as_str());
    let author = first.map_or(&post.thread.owner, |m| &m.author);
    let blocked = s
        .store
        .users
        .get(author)
        .is_some_and(|u| u.relationship == v0::RelationshipStatus::Blocked);
    let line = row()
        .items_center()
        .gap(px(6.))
        .max_w_full()
        .min_w_0()
        .text_size(px(14.))
        .text_color(z::fg_secondary());
    if blocked {
        return line
            .child(t("Blocked user").into_owned())
            .into_any_element();
    }
    let (name, picture) = match first {
        Some(m) => (
            crate::ui::people::message_name(&s.store, m, server),
            crate::ui::avatar::message_avatar(s, m, server),
        ),
        None => (
            crate::ui::people::name(s, author, server),
            crate::ui::avatar::user_avatar(s, author, server),
        ),
    };
    let words = first.and_then(|m| {
        let text = m.content.as_deref().unwrap_or_default();
        if !text.trim().is_empty() {
            let key = format!("forum-first-{}", post.id);
            let ctx = crate::ui::markdown::Ctx {
                store: &s.store,
                server,
                p,
                key: &key,
            };
            return Some(crate::ui::markdown::simple_line(&ctx, text, 160, "…"));
        }
        let files = m.attachments.as_ref().map_or(0, Vec::len);
        (files > 0).then(|| {
            let words = if files > 1 {
                t("Sent multiple attachments")
            } else {
                t("Sent an attachment")
            };
            div().italic().child(words.into_owned()).into_any_element()
        })
    });
    line.child(crate::ui::avatar::avatar(picture, 18., p, None))
        .child(div().flex_none().max_w(px(200.)).child(
            crate::ui::profile::name_style::name_in_look(
                name,
                first.map_or_else(
                    || crate::ui::profile::name_style::member_look(s, server, author),
                    |m| crate::ui::profile::name_style::author_look(s, server, m),
                ),
                14.,
                20.,
                FontWeight::MEDIUM,
                panels::role_colour(s, &post.server, author).unwrap_or_else(z::fg_primary),
            ),
        ))
        .when_some(words, |d, words| {
            d.child(
                div()
                    .min_w_0()
                    .h(px(20.))
                    .line_height(px(20.))
                    .overflow_hidden()
                    .child(words),
            )
        })
        .into_any_element()
}

/// The first picture of a post's first message (never one that is covered).
fn picture(s: &AppState, first: Option<&v0::Message>) -> Option<String> {
    let first = first?;
    if s.store
        .users
        .get(&first.author)
        .is_some_and(|u| u.relationship == v0::RelationshipStatus::Blocked)
    {
        return None;
    }
    let file = first.attachments.as_ref()?.iter().find(|f| {
        matches!(f.metadata, v0::Metadata::Image { .. }) && !f.filename.starts_with("SPOILER_")
    })?;
    Some(crate::ui::avatar::at_display_size(
        &crate::ui::avatar::file_url(s, file)?,
        72.,
    ))
}

fn post_card(
    state: &Entity<AppState>,
    s: &AppState,
    p: &crate::theme::Palette,
    post: &Post,
    tags: &[v0::ForumTag],
    card: Card,
) -> AnyElement {
    let (st, menu) = (state.clone(), state.clone());
    let menu_for = post.id.clone();
    let route = Route::Channel {
        server: post.server.clone(),
        channel: post.id.clone(),
    };
    let when = crate::ui::time::from_now(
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
    // the reaction most people chose
    let reaction = card
        .first
        .and_then(|m| {
            m.reactions
                .iter()
                .filter(|(_, by)| !by.is_empty())
                .max_by_key(|(_, by)| by.len())
        })
        .map(|(emoji, by)| {
            row()
                .items_center()
                .gap(px(4.))
                .child(crate::ui::poll::emoji(s, emoji, 14.))
                .child(div().child(by.len().to_string()))
        });
    let text = v_flex()
        .flex_1()
        .min_w_0()
        .when(rtl, |d| d.items_end())
        .when(!rtl, |d| d.items_start())
        .gap(px(6.))
        .child(
            row()
                .items_center()
                .gap(px(6.))
                .max_w_full()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(16.))
                .when(post.pinned, |d| {
                    d.child(icon("push-pin", 14., z::fg_secondary()))
                })
                .when(post.thread.locked, |d| {
                    d.child(icon("lock-simple", 14., z::fg_primary()))
                })
                .child(div().min_w_0().truncate().child(post.name.clone())),
        )
        .child(first_line(s, p, post, card.first))
        .child(
            row()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .text_size(px(13.))
                .text_color(z::fg_secondary())
                .when(card.new, |d| {
                    d.child(pill(
                        z::unread(),
                        z::bg_app(),
                        t_ctx("forum post", "New").into_owned(),
                    ))
                })
                // "@2" reads the same way in Arabic
                .when(card.mentions > 0, |d| {
                    d.child(pill(
                        z::mention_badge(),
                        gpui::white(),
                        format!("\u{2066}@{}\u{2069}", card.mentions),
                    ))
                })
                .children(
                    post.thread
                        .tags
                        .iter()
                        .filter_map(|id| tags.iter().find(|t| &t.id == id))
                        .map(|tag| tag_label(s, tag)),
                )
                .children(reaction)
                .child(div().child(message_count(post.thread.message_count)))
                // its own piece: inside one string the dot goes by the
                // date's direction and lands behind it in Arabic
                .child(div().child("·"))
                .child(div().child(when)),
        );
    row()
        .id(SharedString::from(format!("forum-post-{}", post.id)))
        .w_full()
        .items_center()
        .gap(px(16.))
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
        .on_mouse_down(MouseButton::Right, move |ev, window, cx| {
            cx.stop_propagation();
            crate::ui::menus::channel::open_channel_menu(&menu, &menu_for, ev.position, window, cx);
        })
        .child(text)
        .when_some(picture(s, card.first), |d, url| {
            d.child(
                img(SharedString::from(url))
                    .flex_none()
                    .size(px(72.))
                    .rounded(px(8.))
                    .object_fit(gpui::ObjectFit::Cover),
            )
        })
        .into_any_element()
}

#[cfg(test)]
mod list_tests {
    use super::*;

    fn post(id: &str, last: &str, pinned: bool) -> Post {
        Post {
            id: id.into(),
            server: "S".into(),
            name: id.into(),
            last: Some(last.into()),
            pinned,
            thread: serde_json::from_value(json!({ "owner": "U", "message_count": 1 })).unwrap(),
        }
    }

    fn ids(filter: &Filter) -> String {
        let list = vec![
            post("A", "9", false),
            post("B", "3", false),
            post("C", "5", false),
            post("D", "1", true),
        ];
        in_order(list, filter).into_iter().map(|p| p.id).collect()
    }

    #[test]
    fn pinned_first_then_the_order_asked_for() {
        assert_eq!(ids(&Filter::default()), "DACB");
        assert_eq!(
            ids(&Filter {
                sort: Sort::Created,
                ..Default::default()
            }),
            "DCBA"
        );
    }

    #[test]
    fn what_lies_behind_the_loaded_pages_waits() {
        assert_eq!(
            ids(&Filter {
                floor: Some("5".into()),
                ..Default::default()
            }),
            "DAC"
        );
    }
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
    /// Files of the first message
    files: Vec<ComposerFile>,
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
        let content = cx
            .new(|cx| InputState::new(window, cx).spell_checker(crate::ui::spellcheck::checker()));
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
            files: vec![],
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
            && (forum.is_none() || content > 0 || !self.files.is_empty())
            && !tags_missing
    }

    /// Whether the first message can carry files here
    fn takes_files(&self, cx: &App) -> bool {
        self.message.is_none()
            && pages_known()
            && self.forum(cx).is_some()
            && crate::ui::menus::perm::channel(
                self.state.read(cx),
                &self.channel,
                zrzur_core::permissions::Permission::UploadFiles,
            )
    }

    fn add_files(&mut self, files: Vec<ComposerFile>, cx: &mut Context<Self>) {
        if files.is_empty() || self.busy || !self.takes_files(cx) {
            return;
        }
        let (max_size, max_files) = self.state.read(cx).attachment_limits();
        let (ok, refused) = composer_files::check_sizes(files, max_size);
        self.error = refused.map(|(_, words)| words);
        self.files.extend(ok);
        self.files.truncate(max_files);
        cx.notify();
    }

    fn pick_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(t("Upload file").into_owned().into()),
        });
        cx.spawn_in(window, async move |this: WeakEntity<Self>, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update(cx, |this, cx| {
                    this.add_files(composer_files::from_paths(&paths), cx)
                });
            }
        })
        .detach();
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
        let files: Vec<_> = self.files.iter().map(|f| f.file.clone()).collect();
        let base = self
            .state
            .read(cx)
            .config
            .as_ref()
            .and_then(|c| c.files_url());
        cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                if !files.is_empty() {
                    match upload(api.clone(), base, files).await {
                        Ok(ids) => body["attachments"] = ids.into(),
                        Err(words) => {
                            let _ = this.update(cx, |this, cx| {
                                this.busy = false;
                                this.error = Some(words);
                                cx.notify();
                            });
                            return;
                        }
                    }
                }
                let result =
                    panels::call(
                        async move { api.create_thread_as::<v0::Channel>(&into, &body).await },
                    )
                    .await;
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
                                        crate::ui::modals::thread_follow::open_thread_people(
                                            window, cx, &st, &id,
                                        );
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
        let weak = cx.weak_entity();
        // files dropped on the dialog, and a picture pasted into its text
        let (dropped, pasted) = (weak.clone(), weak.clone());
        let mut fields = v_flex()
            .id("create-thread-fields")
            .on_drop(move |paths: &ExternalPaths, _, cx| {
                let _ = dropped.update(cx, |this, cx| {
                    this.add_files(composer_files::from_paths(paths.paths()), cx)
                });
            })
            .capture_action(move |_: &gpui_component::input::Paste, _, cx| {
                let files = cx
                    .read_from_clipboard()
                    .map(|item| composer_files::from_clipboard(&item))
                    .unwrap_or_default();
                let took = !files.is_empty()
                    && pasted
                        .update(cx, |this, cx| {
                            let took = this.takes_files(cx);
                            this.add_files(files, cx);
                            took
                        })
                        .unwrap_or(false);
                if took {
                    cx.stop_propagation();
                }
            })
            .gap(px(16.))
            .child(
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
                    .child(crate::ui::modals::event_parts::label(
                        &colors(cx),
                        legend.into_owned(),
                        false,
                    ))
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
                                        .children(tag_emoji(self.state.read(cx), &tag.emoji))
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
        if self.takes_files(cx) {
            if !self.files.is_empty() {
                let tiles = self
                    .files
                    .iter()
                    .enumerate()
                    .map(|(ix, file)| {
                        let w = weak.clone();
                        composer_files::tile(ix, file, &p, move |_, cx| {
                            let _ = w.update(cx, |this, cx| {
                                if ix < this.files.len() {
                                    this.files.remove(ix);
                                }
                                cx.notify();
                            });
                        })
                    })
                    .collect();
                fields = fields.child(composer_files::carousel(tiles, &p));
            }
            let w = weak.clone();
            fields = fields.child(
                row().child(panels::button(
                    "post-add-file",
                    panels::Variant::Tonal,
                    panels::Size::Sm,
                    self.busy || self.files.len() >= self.state.read(cx).attachment_limits().1,
                    row()
                        .items_center()
                        .gap(px(8.))
                        .child(icon("plus", 14., z::fg_primary()))
                        .child(t("Upload file").into_owned()),
                    move |_, window, cx| {
                        let _ = w.update(cx, |this, cx| this.pick_files(window, cx));
                    },
                )),
            );
        }
        if crate::ui::modals::thread_follow::known(self.state.read(cx)) {
            use zrzur_core::thread_extra::{self, DEFAULT_QUIET, QUIET};
            let now = self
                .quiet
                .or(thread_extra::of(&self.channel).default_quiet)
                .unwrap_or(DEFAULT_QUIET);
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
                            crate::ui::kit::select::SelectItem::new(
                                crate::ui::modals::thread_follow::quiet_label(minutes),
                            )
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

/// Uploads the files of a first message one after the other: their ids, or
/// why it stopped in the person's words.
async fn upload(
    api: zrzur_core::Api,
    base: Option<String>,
    files: Vec<crate::state::OutgoingFile>,
) -> Result<Vec<String>, String> {
    use crate::state::FileSource;
    let too_large = || t("The file could not be uploaded. It may be too large.").into_owned();
    let Some(base) = base else {
        return Err(too_large());
    };
    let mut ids = vec![];
    for file in files {
        let (api, base) = (api.clone(), base.clone());
        let done = crate::runtime::run(async move {
            let bytes = match &file.source {
                FileSource::Path(path) => {
                    std::sync::Arc::new(tokio::fs::read(path).await.map_err(|_| None)?)
                }
                FileSource::Bytes(bytes) => bytes.clone(),
            };
            api.upload(&base, "attachments", &file.name, &bytes, &file.content_type)
                .await
                .map_err(Some)
        })
        .await;
        match done {
            Ok(Ok(id)) => ids.push(id),
            Ok(Err(None)) => return Err(t("That file can't be read.").into_owned()),
            Ok(Err(Some(e))) if e.kind().is_some() => return Err(crate::errors::error_text(&e)),
            _ => return Err(too_large()),
        }
    }
    Ok(ids)
}

/// Opens "Rename" for a thread or a post.
pub fn open_rename(state: &Entity<AppState>, thread: &str, window: &mut Window, cx: &mut App) {
    let s = state.read(cx);
    let Some(v0::Channel::TextChannel { name, parent, .. }) = s.store.channels.get(thread) else {
        return;
    };
    let post = parent.as_ref().is_some_and(|p| {
        matches!(
            s.store.channels.get(p),
            Some(v0::Channel::TextChannel { forum: Some(_), .. })
        )
    });
    let (name, state, thread) = (name.clone(), state.clone(), thread.to_owned());
    let view = cx.new(|cx| Rename::new(state, thread, name, post, window, cx));
    frame::open(window, cx, frame::CARD, false, view);
}

/// A new name for a thread or a post.
pub struct Rename {
    state: Entity<AppState>,
    thread: String,
    was: String,
    post: bool,
    name: Entity<InputState>,
    busy: bool,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

impl Rename {
    fn new(
        state: Entity<AppState>,
        thread: String,
        was: String,
        post: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).default_value(was.clone()));
        name.update(cx, |i, cx| i.focus(window, cx));
        let subs = vec![cx.subscribe_in(
            &name,
            window,
            |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => this.save(window, cx),
                _ => {}
            },
        )];
        Self {
            state,
            thread,
            was,
            post,
            name,
            busy: false,
            error: None,
            _subs: subs,
        }
    }

    fn new_name(&self, cx: &App) -> Option<String> {
        let name = self.name.read(cx).value().trim().to_owned();
        ((1..=100).contains(&name.chars().count()) && name != self.was).then_some(name)
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(name), false) = (self.new_name(cx), self.busy) else {
            return;
        };
        let Some(api) = panels::api(&self.state, cx) else {
            return;
        };
        self.busy = true;
        self.error = None;
        cx.notify();
        let (st, thread, handle) = (
            self.state.clone(),
            self.thread.clone(),
            window.window_handle(),
        );
        cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                let body = json!({ "name": name });
                let result =
                    panels::call(
                        async move { api.edit_thread_as::<v0::Channel>(&thread, &body).await },
                    )
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.busy = false;
                    match result {
                        Ok(channel) => {
                            st.update(cx, |s, cx| s.upsert_channel(channel, cx));
                            let _ = handle.update(cx, |_, window, cx| frame::close(window, cx));
                        }
                        Err(e) => this.error = Some(e.text),
                    }
                    cx.notify();
                });
            },
        )
        .detach();
    }
}

impl Render for Rename {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let w = cx.weak_entity();
        Frame::new("rename-thread")
            .title(
                if self.post {
                    t("Rename post")
                } else {
                    t("Rename thread")
                }
                .into_owned(),
            )
            .disabled(self.busy)
            .error(self.error.clone())
            .action(Action::cancel())
            .action(
                Action::new(t("Save").into_owned())
                    .variant(ActionVariant::Primary)
                    .disabled(self.busy || self.new_name(cx).is_none())
                    .loading(self.busy)
                    .on_click(move |window, cx| {
                        w.update(cx, |this, cx| this.save(window, cx)).ok();
                    }),
            )
            .child(
                crate::ui::modals::kit::field("rename-thread-name", &self.name)
                    .label(
                        if self.post {
                            t("Title")
                        } else {
                            t("Thread name")
                        }
                        .into_owned(),
                    )
                    .card()
                    .counter(100)
                    .render(window, cx),
            )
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
