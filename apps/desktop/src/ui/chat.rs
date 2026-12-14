//! The open conversation: header, the virtualised message list, the
//! composer and who is typing (the web's `interface/channels/text`,
//! `MessageContainer`, `Message`, `MessageComposition`, `TypingIndicator`).

use std::collections::HashMap;
use std::time::Duration;

use gpui::{
    AppContext, AnyElement, ClipboardItem, Context, Entity, FollowMode, FontWeight, InteractiveElement, IntoElement, ListAlignment,
    ListState, ObjectFit, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, StyledImage,
    Subscription, Task, Window, div, img, list, prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{InputEvent, Textarea, TextareaState},
    menu::{ContextMenuExt as _, PopupMenuItem},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use zrzur_core::models as v0;
use zrzur_core::outbox::Status;
use zrzur_core::permissions::{Permission, can};
use zrzur_i18n::t;

use super::{arg, tf};
use zrzur_markdown::Document;

use super::avatar::{avatar, file_url, user_avatar};
use super::markdown::{self, Ctx};
use super::{colors, time};
use crate::state::{AppState, StateEvent};
use crate::theme::{Palette, sizes};

/// Messages from the same person within this many minutes join one group.
const GROUP_MINUTES: i64 = 7;

#[derive(Clone, PartialEq)]
enum Row {
    Start,
    Day(String),
    Message { id: String, head: bool },
    Pending(String),
}

impl Row {
    fn key(&self) -> String {
        match self {
            Row::Start => "start".into(),
            Row::Day(id) => format!("day:{id}"),
            Row::Message { id, .. } => id.clone(),
            Row::Pending(n) => format!("pending:{n}"),
        }
    }
}

pub struct ChatView {
    state: Entity<AppState>,
    channel: Option<String>,
    rows: Vec<Row>,
    list: ListState,
    composer: Entity<TextareaState>,
    reply_to: Option<String>,
    editing: Option<String>,
    /// Parsed message text, keyed by id, with the text it was parsed from.
    parsed: HashMap<String, (String, Document)>,
    _subs: Vec<Subscription>,
    _typing_timer: Task<()>,
}

impl ChatView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let composer = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 12).submit_on_enter(true));
        let list = ListState::new(0, ListAlignment::Bottom, px(600.));
        list.set_follow_mode(FollowMode::Tail);
        let weak = cx.weak_entity();
        list.set_scroll_handler(move |ev, _window, cx| {
            if ev.visible_range.start < 5 {
                weak.update(cx, |this, cx| this.load_older(cx)).ok();
            }
        });

        let subs = vec![
            cx.subscribe_in(&composer, window, |this, input, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { shift: false, .. } => {
                    let text = input.read(cx).value().to_string();
                    this.submit(&text, cx);
                    input.update(cx, |s, cx| s.set_value("", window, cx));
                }
                InputEvent::Change => {
                    if let Some(c) = &this.channel
                        && !input.read(cx).value().is_empty()
                    {
                        this.state.update(cx, |s, _| s.typing(c));
                    }
                }
                _ => {}
            }),
            cx.subscribe(&state, |this, _, ev: &StateEvent, cx| match ev {
                StateEvent::Messages(c) | StateEvent::OlderLoaded(c) if this.channel.as_deref() == Some(c.as_str()) => {
                    this.rebuild(cx);
                }
                _ => {}
            }),
            cx.observe_in(&state, window, |this, _, window, cx| {
                let current = this.state.read(cx).current_channel();
                if current != this.channel {
                    this.channel = current;
                    this.update_placeholder(window, cx);
                    this.reply_to = None;
                    this.editing = None;
                    this.rows.clear();
                    this.list.reset(0);
                    this.rebuild(cx);
                }
                cx.notify();
            }),
        ];

        // Typing marks expire on their own; redraw once a second while any show.
        let typing_timer = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let alive = this
                    .update(cx, |this, cx| {
                        let expired = this.state.update(cx, |s, _| s.store.expire_typing());
                        if this.channel.as_ref().is_some_and(|c| expired.contains(c)) {
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        });

        let mut this = Self {
            state: state.clone(),
            channel: state.read(cx).current_channel(),
            rows: Vec::new(),
            list,
            composer,
            reply_to: None,
            editing: None,
            parsed: HashMap::new(),
            _subs: subs,
            _typing_timer: typing_timer,
        };
        this.rebuild(cx);
        this.update_placeholder(window, cx);
        this
    }

    fn update_placeholder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        let Some(channel) = &self.channel else { return };
        let text = if can(&s.store, channel, Permission::SendMessage) {
            tf("Message {0}", &[arg(channel_title(s, channel))])
        } else {
            t("You don't have permission to send messages in this channel.").into_owned()
        };
        self.composer.update(cx, |c, cx| c.set_placeholder(text, window, cx));
    }

    fn load_older(&mut self, cx: &mut Context<Self>) {
        if let Some(c) = self.channel.clone() {
            self.state.update(cx, |s, cx| s.load_older(c, cx));
        }
    }

    fn submit(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(channel) = self.channel.clone() else { return };
        if let Some(id) = self.editing.take() {
            let text = text.trim().to_owned();
            if !text.is_empty() {
                self.state.update(cx, |s, cx| s.edit_message(&channel, &id, &text, cx));
            }
            cx.notify();
            return;
        }
        let replies = self.reply_to.take().map(|id| vec![(id, true)]).unwrap_or_default();
        self.state.update(cx, |s, cx| s.send_message(&channel, text, replies, cx));
        self.list.scroll_to_end();
        cx.notify();
    }

    /// Rebuilds the row list and tells the list what changed, so it keeps
    /// the scroll place when older pages arrive at the top.
    fn rebuild(&mut self, cx: &mut Context<Self>) {
        let new_rows = self.build_rows(cx);
        let old_keys: Vec<String> = self.rows.iter().map(Row::key).collect();
        let new_keys: Vec<String> = new_rows.iter().map(Row::key).collect();
        let old_n = old_keys.len();

        if old_n > 0 && new_keys.len() >= old_n && new_keys[..old_n] == old_keys[..] {
            // appended at the end
            let added = new_keys.len() - old_n;
            self.rows = new_rows;
            if added > 0 {
                self.list.splice(old_n..old_n, added);
            }
            self.remeasure_changed(&old_keys, cx);
        } else if old_n > 0
            && let Some(first) = old_keys.iter().find(|k| !k.starts_with("start") && !k.starts_with("day:"))
            && let Some(pos) = new_keys.iter().position(|k| k == first)
            && let Some(old_pos) = old_keys.iter().position(|k| k == first)
            && pos > old_pos
            && new_keys[pos..].starts_with(&old_keys[old_pos..])
        {
            // older page prepended
            let added = pos - old_pos;
            self.rows = new_rows;
            self.list.splice(old_pos..old_pos, added);
            let tail = old_n - old_pos;
            let after = self.rows.len() - (pos + tail);
            if after > 0 {
                let end = pos + tail;
                self.list.splice(end..end, after);
            }
        } else {
            self.rows = new_rows;
            self.list.reset(self.rows.len());
        }
        cx.notify();
    }

    fn remeasure_changed(&mut self, _old: &[String], _cx: &mut Context<Self>) {
        // Edits and reactions change a row's height; measuring everything
        // again is cheap with a virtual list (only visible rows lay out).
        self.list.remeasure();
    }

    fn build_rows(&mut self, cx: &mut Context<Self>) -> Vec<Row> {
        let s = self.state.read(cx);
        let Some(channel) = &self.channel else { return vec![] };
        let mut rows = Vec::new();
        let Some(list) = s.store.messages.get(channel) else { return rows };
        if list.reached_start {
            rows.push(Row::Start);
        }
        let mut prev: Option<&v0::Message> = None;
        for m in list.by_id.values() {
            let new_day = prev.is_none_or(|p| !time::same_day(&p.id, &m.id));
            if new_day && (prev.is_some() || list.reached_start) {
                rows.push(Row::Day(m.id.clone()));
            }
            let head = match prev {
                None => true,
                Some(p) => {
                    new_day
                        || p.author != m.author
                        || p.system.is_some()
                        || m.system.is_some()
                        || m.replies.as_ref().is_some_and(|r| !r.is_empty())
                        || p.masquerade != m.masquerade
                        || (time::ulid_ms(&m.id) - time::ulid_ms(&p.id)) > GROUP_MINUTES * 60_000
                }
            };
            rows.push(Row::Message { id: m.id.clone(), head });
            prev = Some(m);
        }
        for p in s.pending_in(channel) {
            rows.push(Row::Pending(p.nonce.clone()));
        }
        // forget parses of messages that are gone
        let keep: std::collections::HashSet<&String> = list.by_id.keys().collect();
        self.parsed.retain(|k, _| keep.contains(k));
        rows
    }

    fn doc_for(&mut self, id: &str, content: &str) -> &Document {
        let stale = self.parsed.get(id).is_none_or(|(text, _)| text != content);
        if stale {
            self.parsed.insert(id.to_owned(), (content.to_owned(), zrzur_markdown::parse(content)));
        }
        &self.parsed[id].1
    }

    fn render_row(&mut self, ix: usize, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = colors(cx);
        let Some(row) = self.rows.get(ix).cloned() else { return div().into_any_element() };
        match row {
            Row::Start => self.render_start(&p, cx),
            Row::Day(id) => h_flex()
                .w_full()
                .px_4()
                .py_2()
                .gap_2()
                .child(div().flex_1().h(px(1.)).bg(p.float_divider))
                .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.fg_muted).child(time::day_label(&id)))
                .child(div().flex_1().h(px(1.)).bg(p.float_divider))
                .into_any_element(),
            Row::Message { id, head } => self.render_message(&id, head, &p, cx),
            Row::Pending(nonce) => self.render_pending(&nonce, &p, cx),
        }
    }

    fn render_start(&self, p: &Palette, cx: &Context<Self>) -> AnyElement {
        let s = self.state.read(cx);
        let name = self.channel.as_ref().map(|c| channel_title(s, c)).unwrap_or_default();
        v_flex()
            .px_4()
            .pt_8()
            .pb_4()
            .gap_1()
            .child(div().text_3xl().font_weight(FontWeight::BOLD).text_color(p.header_primary).child(name.clone()))
            .child(
                div()
                    .text_sm()
                    .text_color(p.fg_secondary)
                    .child(tf("This is the start of {0}.", &[arg(name)])),
            )
            .into_any_element()
    }

    fn render_message(&mut self, id: &str, head: bool, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let state = self.state.clone();
        let channel = self.channel.clone().unwrap_or_default();
        let content = {
            let s = state.read(cx);
            s.store.messages.get(&channel).and_then(|l| l.by_id.get(id)).map(|m| m.content.clone().unwrap_or_default())
        };
        let Some(content) = content else { return div().into_any_element() };
        // parse first (needs &mut self), then read the store
        self.doc_for(id, &content);
        let s = state.read(cx);
        let Some(m) = s.store.messages.get(&channel).and_then(|l| l.by_id.get(id)) else { return div().into_any_element() };
        let server = s.current_server().map(str::to_owned);
        let me = s.store.me.clone().unwrap_or_default();

        if let Some(system) = &m.system {
            return h_flex()
                .px_4()
                .py_1()
                .gap_3()
                .text_sm()
                .text_color(p.fg_muted)
                .child(div().w(px(sizes::AVATAR)).flex().justify_center().child(Icon::new(L::ArrowRight).size(px(16.))))
                .child(system_text(s, system, server.as_deref()))
                .child(div().text_xs().child(time::message_time(&m.id)))
                .into_any_element();
        }

        let name = match &m.masquerade {
            Some(v0::Masquerade { name: Some(n), .. }) => n.clone(),
            _ => s.store.display_name(&m.author, server.as_deref()),
        };
        let name_color = server
            .as_deref()
            .and_then(|sv| role_colour(s, sv, &m.author))
            .unwrap_or(p.header_primary);
        let picture = match &m.masquerade {
            Some(v0::Masquerade { avatar: Some(a), .. }) => Some(a.clone()),
            _ => user_avatar(s, &m.author, server.as_deref()),
        };
        let doc = &self.parsed[id].1;
        let ctx = Ctx { store: &s.store, server: server.as_deref(), p, key: id };
        let body = if content.is_empty() { None } else { Some(markdown::render(&ctx, doc)) };

        let mine = m.author == me;
        let can_manage = can(&s.store, &channel, Permission::ManageMessages);
        let can_react = can(&s.store, &channel, Permission::React);
        let edited = m.edited.is_some();

        // replied-to line
        let reply_line = m.replies.as_ref().and_then(|r| r.first()).map(|rid| {
            let replied = s.store.messages.get(&channel).and_then(|l| l.by_id.get(rid));
            let (who, text) = match replied {
                Some(r) => (
                    s.store.display_name(&r.author, server.as_deref()),
                    zrzur_markdown::parse(r.content.as_deref().unwrap_or_default()).plain_text(),
                ),
                None => (String::new(), t("Original message was deleted").into_owned()),
            };
            h_flex()
                .gap_1()
                .pl(px(sizes::AVATAR + 12.))
                .text_xs()
                .text_color(p.fg_muted)
                .child(Icon::new(L::Reply).size(px(12.)))
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(p.fg_secondary).child(who))
                .child(div().truncate().max_w(px(480.)).child(text.lines().next().unwrap_or_default().to_owned()))
        });

        let attachments = m.attachments.clone().unwrap_or_default();
        let files = v_flex().gap_1().children(attachments.iter().filter_map(|f| {
            let url = file_url(s, f)?;
            Some(if f.content_type.starts_with("image/") {
                let (w, h) = image_box(&f.metadata);
                img(SharedString::from(url)).w(px(w)).h(px(h)).rounded(px(8.)).object_fit(ObjectFit::Cover).into_any_element()
            } else {
                h_flex()
                    .gap_2()
                    .p_2()
                    .w(px(360.))
                    .rounded(px(8.))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border_soft)
                    .child(Icon::new(L::File).size(px(24.)).text_color(p.fg_secondary))
                    .child(div().flex_1().truncate().text_color(p.link).child(f.filename.clone()))
                    .child(div().text_xs().text_color(p.fg_muted).child(human_size(f.size)))
                    .into_any_element()
            })
        }));

        let reactions = h_flex().flex_wrap().gap_1().children(m.reactions.iter().map(|(emoji, users)| {
            let mine = users.contains(&me);
            let label = if emoji.len() == 26 && emoji.chars().all(|c| c.is_ascii_alphanumeric()) {
                format!(":{}:", s.store.emojis.get(emoji).map(|e| e.name.as_str()).unwrap_or("emoji"))
            } else {
                emoji.clone()
            };
            let st = state.clone();
            let (ch, mid, em) = (channel.clone(), id.to_owned(), emoji.clone());
            h_flex()
                .id(SharedString::from(format!("react:{id}:{emoji}")))
                .gap_1()
                .px_2()
                .h(px(26.))
                .rounded(px(8.))
                .border_1()
                .cursor_pointer()
                .when(mine, |d| d.bg(p.accent.opacity(0.15)).border_color(p.accent))
                .when(!mine, |d| d.bg(p.card).border_color(p.border_soft))
                .on_click(move |_, _, cx| st.update(cx, |s, cx| s.toggle_reaction(&ch, &mid, &em, cx)))
                .child(div().text_sm().child(label))
                .child(div().text_xs().text_color(p.fg_secondary).child(users.len().to_string()))
        }));
        let has_reactions = !m.reactions.is_empty();
        let has_files = !attachments.is_empty();
        let time_full = time::message_time(&m.id);
        let time_short = time::short_time(&m.id);
        let hover = p.hover.opacity(0.5);
        let author = m.author.clone();

        let content_col = v_flex()
            .flex_1()
            .min_w_0()
            .gap_1()
            .when(head, |d| {
                d.child(
                    h_flex()
                        .gap_2()
                        .items_baseline()
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(name_color).child(name))
                        .child(div().text_xs().text_color(p.fg_muted).child(time_full)),
                )
            })
            .when_some(body, |d, b| d.child(div().text_color(p.fg_primary).child(b)))
            .when(edited, |d| d.child(div().text_xs().text_color(p.fg_muted).child(t("(edited)").into_owned())))
            .when(has_files, |d| d.child(files))
            .when(has_reactions, |d| d.child(reactions));

        let gutter = if head {
            avatar(picture, sizes::AVATAR, p, None)
        } else {
            div()
                .w(px(sizes::AVATAR))
                .flex_none()
                .text_xs()
                .text_color(p.bg_chat)
                .group_hover("msg", |d| d.text_color(p.fg_muted))
                .child(time_short)
                .into_any_element()
        };

        let weak = cx.weak_entity();
        let (copy_text, copy_id, ch2, mid2) = (content.clone(), id.to_owned(), channel.clone(), id.to_owned());
        let st2 = state.clone();
        v_flex()
            .id(SharedString::from(format!("msg:{id}")))
            .group("msg")
            .w_full()
            .px_4()
            .when(head, |d| d.pt_3())
            .py_0p5()
            .hover(move |d| d.bg(hover))
            .when_some(reply_line, |d, r| d.child(r))
            .child(h_flex().items_start().gap_3().child(gutter).child(content_col))
            .context_menu(move |menu, _window, _cx| {
                let mut menu = menu;
                let w = weak.clone();
                let rid = mid2.clone();
                menu = menu.item(PopupMenuItem::new(t("Reply").into_owned()).icon(Icon::new(L::Reply)).on_click(move |_, window, cx| {
                    w.update(cx, |this, cx| {
                        this.reply_to = Some(rid.clone());
                        this.composer.update(cx, |s, cx| s.focus(window, cx));
                        cx.notify();
                    })
                    .ok();
                }));
                if can_react {
                    let (st, ch, mid) = (st2.clone(), ch2.clone(), mid2.clone());
                    menu = menu.item(PopupMenuItem::new("👍").on_click(move |_, _, cx| {
                        st.update(cx, |s, cx| s.toggle_reaction(&ch, &mid, "👍", cx));
                    }));
                }
                if mine {
                    let w = weak.clone();
                    let (eid, text) = (mid2.clone(), copy_text.clone());
                    menu = menu.item(PopupMenuItem::new(t("Edit").into_owned()).icon(Icon::new(L::Pencil)).on_click(move |_, window, cx| {
                        w.update(cx, |this, cx| {
                            this.editing = Some(eid.clone());
                            this.composer.update(cx, |s, cx| {
                                s.set_value(text.clone(), window, cx);
                                s.focus(window, cx);
                            });
                            cx.notify();
                        })
                        .ok();
                    }));
                }
                let text = copy_text.clone();
                menu = menu.item(PopupMenuItem::new(t("Copy text").into_owned()).icon(Icon::new(L::Copy)).on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                }));
                let cid = copy_id.clone();
                menu = menu.item(PopupMenuItem::new(t("Copy ID").into_owned()).on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(cid.clone()));
                }));
                if mine || can_manage {
                    let (st, ch, mid) = (st2.clone(), ch2.clone(), mid2.clone());
                    menu = menu.separator().item(PopupMenuItem::new(t("Delete").into_owned()).icon(Icon::new(L::Trash)).on_click(
                        move |_, _, cx| {
                            st.update(cx, |s, cx| s.delete_message(&ch, &mid, cx));
                        },
                    ));
                }
                let _ = &author;
                menu
            })
            .into_any_element()
    }

    fn render_pending(&mut self, nonce: &str, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let s = self.state.read(cx);
        let Some(pending) = s.outbox.iter().find(|x| x.nonce == nonce) else { return div().into_any_element() };
        let failed = matches!(pending.status, Status::Failed { .. });
        let error = match &pending.status {
            Status::Failed { error } => Some(crate::errors::error_kind_text(error)),
            _ => None,
        };
        let me = s.store.me.clone().unwrap_or_default();
        let picture = user_avatar(s, &me, s.current_server());
        let text = pending.content.clone();
        let (st1, st2, n1, n2) = (self.state.clone(), self.state.clone(), nonce.to_owned(), nonce.to_owned());
        h_flex()
            .px_4()
            .py_1()
            .gap_3()
            .items_start()
            .child(avatar(picture, sizes::AVATAR, p, None))
            .child(
                v_flex()
                    .flex_1()
                    .gap_1()
                    .child(div().text_color(if failed { p.error } else { p.fg_muted }).child(text))
                    .when_some(error, |d, e| {
                        d.child(
                            h_flex()
                                .gap_2()
                                .text_xs()
                                .text_color(p.error)
                                .child(e)
                                .child(
                                    Button::new(SharedString::from(format!("retry:{nonce}")))
                                        .xsmall()
                                        .ghost()
                                        .label(t("Retry").into_owned())
                                        .on_click(move |_, _, cx| st1.update(cx, |s, cx| s.retry(&n1, cx))),
                                )
                                .child(
                                    Button::new(SharedString::from(format!("discard:{nonce}")))
                                        .xsmall()
                                        .ghost()
                                        .label(t("Delete").into_owned())
                                        .on_click(move |_, _, cx| st2.update(cx, |s, cx| s.discard(&n2, cx))),
                                ),
                        )
                    }),
            )
            .into_any_element()
    }

    fn render_composer(&self, p: &Palette, cx: &Context<Self>) -> impl IntoElement {
        let s = self.state.read(cx);
        let channel = self.channel.clone().unwrap_or_default();
        let can_send = can(&s.store, &channel, Permission::SendMessage);
        let server = s.current_server();

        let banner = match (&self.editing, &self.reply_to) {
            (Some(_), _) => Some((t("Editing message").into_owned(), true)),
            (None, Some(rid)) => {
                let who = s
                    .store
                    .messages
                    .get(&channel)
                    .and_then(|l| l.by_id.get(rid))
                    .map(|m| s.store.display_name(&m.author, server))
                    .unwrap_or_default();
                Some((tf("Replying to {0}", &[arg(who)]), false))
            }
            _ => None,
        };
        let weak = cx.weak_entity();

        // who is typing
        let typing: Vec<String> = s
            .store
            .typing_in(&channel)
            .into_iter()
            .filter(|u| Some(*u) != s.store.me.as_deref())
            .map(|u| s.store.display_name(u, server))
            .collect();
        let typing_text = match typing.as_slice() {
            [] => None,
            [a] => Some(tf("{0} is typing…", &[arg(a.clone())])),
            [a, b] => Some(tf("{0} and {1} are typing…", &[arg(a.clone()), arg(b.clone())])),
            _ => Some(t("Several people are typing…").into_owned()),
        };

        v_flex()
            .flex_none()
            .px_4()
            .pb_1()
            .when_some(banner, |d, (text, editing)| {
                d.child(
                    h_flex()
                        .px_3()
                        .py_1()
                        .rounded_t(px(8.))
                        .bg(p.box_top)
                        .text_xs()
                        .text_color(p.fg_secondary)
                        .child(div().flex_1().child(text))
                        .child(
                            Button::new("cancel-banner")
                                .xsmall()
                                .ghost()
                                .icon(Icon::new(L::X))
                                .on_click(move |_, window, cx| {
                                    weak.update(cx, |this, cx| {
                                        this.reply_to = None;
                                        if editing {
                                            this.editing = None;
                                            this.composer.update(cx, |s, cx| s.set_value("", window, cx));
                                        }
                                        cx.notify();
                                    })
                                    .ok();
                                }),
                        ),
                )
            })
            .child(
                div()
                    .rounded(px(8.))
                    .bg(p.bg_input)
                    .px_1()
                    .when(!can_send, |d| d.opacity(0.6))
                    .child(Textarea::new(&self.composer).appearance(false).disabled(!can_send)),
            )
            .child(div().h(px(20.)).px_1().text_xs().text_color(p.fg_secondary).children(typing_text))
    }
}

/// Channel title for headers and the composer.
pub fn channel_title(s: &AppState, channel: &str) -> String {
    match s.store.channels.get(channel) {
        Some(v0::Channel::TextChannel { name, .. }) => format!("#{name}"),
        Some(v0::Channel::Group { name, .. }) => name.clone(),
        Some(v0::Channel::SavedMessages { .. }) => t("Saved Notes").into_owned(),
        Some(c @ v0::Channel::DirectMessage { .. }) => {
            s.store.dm_partner(c).map(|u| format!("@{}", s.store.display_name(&u.id, None))).unwrap_or_default()
        }
        None => String::new(),
    }
}

fn role_colour(s: &AppState, server: &str, user: &str) -> Option<gpui::Hsla> {
    let member = s.store.member(server, user)?;
    let srv = s.store.servers.get(server)?;
    member
        .roles
        .iter()
        .filter_map(|r| srv.roles.get(r))
        .filter(|r| r.colour.is_some())
        .min_by_key(|r| r.rank)
        .and_then(|r| parse_css_colour(r.colour.as_deref()?))
}

/// Role colours are CSS; plain `#rrggbb` is used, gradients take their
/// first colour.
fn parse_css_colour(css: &str) -> Option<gpui::Hsla> {
    let hash = css.find('#')?;
    let hex: String = css[hash + 1..].chars().take_while(|c| c.is_ascii_hexdigit()).collect();
    let v = match hex.len() {
        6 => u32::from_str_radix(&hex, 16).ok()?,
        3 => {
            let c: Vec<u32> = hex.chars().filter_map(|c| c.to_digit(16)).collect();
            (c[0] * 17) << 16 | (c[1] * 17) << 8 | (c[2] * 17)
        }
        _ => return None,
    };
    Some(gpui::rgb(v).into())
}

fn image_box(meta: &v0::Metadata) -> (f32, f32) {
    let (w, h) = match meta {
        v0::Metadata::Image { width, height, .. } => (*width as f32, *height as f32),
        v0::Metadata::Video { width, height, .. } => (*width as f32, *height as f32),
        _ => (400., 300.),
    };
    let scale = (400. / w.max(1.)).min(300. / h.max(1.)).min(1.);
    ((w * scale).max(40.), (h * scale).max(40.))
}

fn human_size(bytes: isize) -> String {
    let b = bytes.max(0) as f64;
    if b < 1024. {
        format!("{b} B")
    } else if b < 1024. * 1024. {
        format!("{:.1} KB", b / 1024.)
    } else {
        format!("{:.1} MB", b / 1024. / 1024.)
    }
}

fn system_text(s: &AppState, m: &v0::SystemMessage, server: Option<&str>) -> String {
    use v0::SystemMessage as S;
    let n = |id: &str| s.store.display_name(id, server);
    match m {
        S::Text { content } => content.clone(),
        S::UserAdded { id, by } => tf("{0} added {1}", &[arg(n(by)), arg(n(id))]),
        S::UserRemove { id, by } => tf("{0} removed {1}", &[arg(n(by)), arg(n(id))]),
        S::UserJoined { id } => tf("{0} joined", &[arg(n(id))]),
        S::UserLeft { id } => tf("{0} left", &[arg(n(id))]),
        S::UserKicked { id } => tf("{0} was kicked", &[arg(n(id))]),
        S::UserBanned { id } => tf("{0} was banned", &[arg(n(id))]),
        S::ChannelRenamed { name, by } => tf("{0} renamed the channel to {1}", &[arg(n(by)), arg(name.clone())]),
        S::ChannelDescriptionChanged { by } => tf("{0} changed the channel description", &[arg(n(by))]),
        S::ChannelIconChanged { by } => tf("{0} changed the channel icon", &[arg(n(by))]),
        _ => String::new(),
    }
}

impl Render for ChatView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let s = self.state.read(cx);
        let Some(channel) = self.channel.clone() else {
            return v_flex().size_full().bg(p.bg_chat).into_any_element();
        };
        let title = channel_title(s, &channel);
        let description = match s.store.channels.get(&channel) {
            Some(v0::Channel::TextChannel { description, .. }) | Some(v0::Channel::Group { description, .. }) => {
                description.clone()
            }
            _ => None,
        };
        let loading = s.store.messages.get(&channel).is_none();

        v_flex()
            .size_full()
            .bg(p.bg_chat)
            .child(
                h_flex()
                    .h(px(sizes::HEADER))
                    .flex_none()
                    .px_4()
                    .gap_3()
                    .border_b_1()
                    .border_color(p.border_soft)
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(p.header_primary).child(title))
                    .when_some(description, |d, text| {
                        d.child(div().h(px(20.)).w(px(1.)).bg(p.float_divider)).child(
                            div().flex_1().min_w_0().truncate().text_sm().text_color(p.fg_muted).child(text.lines().next().unwrap_or_default().to_owned()),
                        )
                    }),
            )
            .child(if loading {
                div().flex_1().flex().items_center().justify_center().text_color(p.fg_muted).child(t("Loading…").into_owned()).into_any_element()
            } else {
                list(self.list.clone(), cx.processor(Self::render_row)).flex_1().w_full().into_any_element()
            })
            .child(self.render_composer(&p, cx))
            .into_any_element()
    }
}

