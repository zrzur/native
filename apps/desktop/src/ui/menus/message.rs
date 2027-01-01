//! `MessageContextMenu.tsx`: the menu of a message, of a file or embed in
//! it, or of a link. The phone sheet's quick row and quick reactions
//! (`quick()`) are not shown on the desktop.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use gpui::{App, ClickEvent, Entity, IntoElement, Pixels, Point, SharedString, Window};
use serde_json::Value;
use zrzur_core::models as v0;
use zrzur_core::permissions::Permission as P;
use zrzur_i18n::t;

use super::hooks::{self, Dialog};
use super::shared::{apps_entries, select_messages_entry};
use super::{Build, Entry, Glyph, Item, Menu, copy, href, open_at, perm, prefs};
use crate::state::{AppState, Route};

/// What the chat view does for the menu: the composer and the picker are its.
pub type Action = Rc<dyn Fn(&mut Window, &mut App)>;

/// The file or embed the menu was opened on (`props.file`).
#[derive(Clone)]
pub enum MenuFile {
    /// An uploaded file (`File`): open, copy link, save, copy, report.
    Attachment(v0::File),
    /// An image, video or GIF embed: its url.
    Embed(String),
}

/// What the menu is for. `message` is `None` for a link or file alone.
#[derive(Clone, Default)]
pub struct MessageMenuTarget {
    pub channel: String,
    pub message: Option<String>,
    pub file: Option<MenuFile>,
    pub link: Option<String>,
    /// "React": opens the reaction picker on this message
    pub react: Option<Action>,
    /// "Reply": `state.draft.addReply`
    pub reply: Option<Action>,
    /// "Edit message": `state.draft.setEditingMessage`
    pub edit: Option<Action>,
}

/// Opens it at `at`.
pub fn open_message_menu(
    state: &Entity<AppState>,
    target: MessageMenuTarget,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    prefs::ensure(state, cx);
    let st = state.clone();
    // (lane select) text selected with the mouse: "Copy" it, first
    let selected = crate::ui::selection::selected_text(window, cx);
    let build: Build = Rc::new(move |_, cx| {
        let mut items = entries(&st, &target, cx);
        if let Some(text) = selected.clone() {
            items.insert(
                0,
                Item::new("copy-selection", t("Copy").into_owned())
                    .icon("content_copy")
                    .on(move |_, cx| copy(cx, text.clone()))
                    .into(),
            );
            items.insert(1, Entry::Divider);
        }
        Menu::new(items)
    });
    open_at(at, Some(state), build, window, cx);
}

thread_local! {
    /// `isKnownSaved`: messages known to be in the saved list
    static SAVED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

/// (lane accounts) The saved list known belongs to the account left.
pub fn forget_saved() {
    SAVED.with(|s| s.borrow_mut().clear());
}

/// Marks messages as saved or not (the saved list fills this when it loads).
pub fn mark_saved(ids: impl IntoIterator<Item = String>, saved: bool) {
    SAVED.with(|s| {
        let mut s = s.borrow_mut();
        for id in ids {
            if saved {
                s.insert(id);
            } else {
                s.remove(&id);
            }
        }
    });
}

fn is_saved(id: &str) -> bool {
    SAVED.with(|s| s.borrow().contains(id))
}

fn find(s: &AppState, channel: &str, id: &str) -> Option<v0::Message> {
    s.store
        .messages
        .get(channel)
        .and_then(|m| m.by_id.get(id))
        .cloned()
}

fn notify(window: &mut Window, cx: &mut App, text: String) {
    // (lane motion) the app's one toast
    let _ = window;
    crate::ui::kit::snackbar::notify(text, cx);
}

/// Runs a request; an error goes to the app's error line, `done` runs after.
pub(crate) fn call<T: serde::de::DeserializeOwned + Send + 'static>(
    state: &Entity<AppState>,
    cx: &mut App,
    f: impl FnOnce(
        zrzur_core::Api,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<T, zrzur_core::ApiError>> + Send>,
    > + Send
    + 'static,
    done: impl FnOnce(&mut Window, &mut App) + 'static,
) {
    call_with(state, cx, f, move |_, window, cx| done(window, cx));
}

/// The same, with the answer
pub(crate) fn call_with<T: serde::de::DeserializeOwned + Send + 'static>(
    state: &Entity<AppState>,
    cx: &mut App,
    f: impl FnOnce(
        zrzur_core::Api,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<T, zrzur_core::ApiError>> + Send>,
    > + Send
    + 'static,
    done: impl FnOnce(T, &mut Window, &mut App) + 'static,
) {
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let st = state.downgrade();
    let window = cx.active_window();
    cx.spawn(async move |cx| {
        let result = crate::runtime::run(async move { f(api).await }).await;
        match result {
            Ok(Ok(answer)) => {
                if let Some(w) = window {
                    let _ = w.update(cx, |_, window, cx| done(answer, window, cx));
                }
            }
            Ok(Err(e)) => {
                let _ = st.update(cx, |s, cx| s.show_error(crate::errors::error_text(&e), cx));
            }
            Err(e) => {
                let _ = st.update(cx, |s, cx| s.show_error(e.to_string(), cx));
            }
        }
    })
    .detach();
}

/// The file's preview url (`getFileUrl`).
fn file_url(s: &AppState, file: &MenuFile) -> String {
    match file {
        MenuFile::Attachment(f) => crate::ui::avatar::file_url(s, f).unwrap_or_default(),
        MenuFile::Embed(url) => url.clone(),
    }
}

/// The file's original url (`originalUrl`: the download link).
fn original_url(s: &AppState, file: &v0::File) -> String {
    let base = crate::ui::avatar::file_url(s, file).unwrap_or_default();
    let base = base
        .split('?')
        .next()
        .unwrap_or("")
        .trim_end_matches('/')
        .to_owned();
    format!("{base}/{}", urlencoding_path(&file.filename))
}

fn urlencoding_path(name: &str) -> String {
    name.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// "Save file": as the desktop app's `<a download>`, straight into the
/// Downloads folder under the file's name, streamed to disk, a notice when
/// done (media lane, `crate::media::download`).
fn save_file(state: &Entity<AppState>, file: v0::File, window: &mut Window, cx: &mut App) {
    let url = original_url(state.read(cx), &file);
    crate::media::download::start(url, file.filename.clone(), window, cx);
}

/// "Copy file": an image goes on the clipboard as an image, anything else
/// as its link (the clipboard here holds text or images).
fn copy_file(state: &Entity<AppState>, file: v0::File, cx: &mut App) {
    let url = original_url(state.read(cx), &file);
    let image = file.content_type.starts_with("image/");
    let st = state.downgrade();
    let window = cx.active_window();
    cx.spawn(async move |cx| {
        let fetch = url.clone();
        let result = crate::runtime::run(async move {
            // (secfix) shared capped client (same-origin redirects, TLS)
            zrzur_core::net_policy::get_capped(&fetch, 100 * 1024 * 1024)
                .await
                .map_err(anyhow::Error::msg)
        })
        .await;
        match result {
            Ok(Ok(bytes)) => {
                let _ = cx.update(|cx| {
                    if image && let Some(format) = image_format(&bytes) {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_image(
                            &gpui::Image::from_bytes(format, bytes),
                        ));
                    } else {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(url));
                    }
                });
                if let Some(w) = window {
                    let _ = w.update(cx, |_, window, cx| {
                        notify(window, cx, t("Copied file to clipboard").into_owned())
                    });
                }
            }
            Ok(Err(e)) | Err(e) => {
                let _ = st.update(cx, |s, cx| s.show_error(e.to_string(), cx));
            }
        }
    })
    .detach();
}

fn image_format(bytes: &[u8]) -> Option<gpui::ImageFormat> {
    use gpui::ImageFormat as F;
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some(F::Png),
        [0xFF, 0xD8, ..] => Some(F::Jpeg),
        [b'G', b'I', b'F', ..] => Some(F::Gif),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some(F::Webp),
        _ => None,
    }
}

/// Opens a link in the browser, only http(s).
fn open_url(url: &str, cx: &mut App) {
    if url.starts_with("https://") || url.starts_with("http://") {
        cx.open_url(url);
    }
}

fn entries(state: &Entity<AppState>, target: &MessageMenuTarget, cx: &mut App) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    let s = state.read(cx);
    let channel_id = target.channel.clone();

    if let Some(file) = &target.file {
        let url = file_url(s, file);
        let u = url.clone();
        out.push(
            Item::new("open-file", t("Open file").into_owned())
                .icon("open_in_new")
                .on(move |_, cx| open_url(&u, cx))
                .into(),
        );
        let u = url.clone();
        out.push(
            Item::new("copy-file-link", t("Copy link to file").into_owned())
                .icon("link")
                .on(move |_, cx| copy(cx, u.clone()))
                .into(),
        );
        if let MenuFile::Attachment(f) = file {
            let (st, f1) = (state.clone(), f.clone());
            out.push(
                Item::new("save-file", t("Save file").into_owned())
                    .icon("download")
                    .on(move |window, cx| save_file(&st, f1.clone(), window, cx))
                    .into(),
            );
            let (st, f1) = (state.clone(), f.clone());
            out.push(
                Item::new("copy-file", t("Copy file").into_owned())
                    .icon("content_copy")
                    .on(move |_, cx| copy_file(&st, f1.clone(), cx))
                    .into(),
            );
        }
        if target.link.is_some() || target.message.is_some() {
            out.push(Entry::Divider);
        }
    }
    if let Some(link) = &target.link {
        let l = link.clone();
        out.push(
            Item::new("copy-link", t("Copy link").into_owned())
                .icon("link")
                .on(move |_, cx| copy(cx, l.clone()))
                .into(),
        );
        out.push(Entry::Divider);
    }

    let Some(message) = target
        .message
        .as_ref()
        .and_then(|m| find(s, &channel_id, m))
    else {
        return out;
    };
    let s = state.read(cx);
    let id = message.id.clone();
    let me = s.store.me.clone().unwrap_or_default();
    let author_self = message.author == me;
    let author = s
        .store
        .user(&message.author)
        .cloned()
        .or_else(|| message.user.clone());
    let official = author.as_ref().is_some_and(|u| u.official);
    let channel = s.store.channels.get(&channel_id).cloned();
    let server = channel
        .as_ref()
        .and_then(prefs::server_of)
        .map(str::to_owned);
    let server_model = server
        .as_ref()
        .and_then(|sv| s.store.servers.get(sv))
        .cloned();
    let is_thread = matches!(
        &channel,
        Some(v0::Channel::TextChannel {
            thread: Some(_),
            ..
        })
    );
    let thread_parent_forum = match &channel {
        Some(v0::Channel::TextChannel {
            parent: Some(p), ..
        }) => {
            matches!(
                s.store.channels.get(p),
                Some(v0::Channel::TextChannel { forum: Some(_), .. })
            )
        }
        _ => false,
    };
    let is_forum = matches!(
        &channel,
        Some(v0::Channel::TextChannel { forum: Some(_), .. })
    );
    let is_voice = matches!(
        &channel,
        Some(v0::Channel::TextChannel { voice: Some(_), .. })
    );
    let have = |p: P| perm::channel(s, &channel_id, p);
    let switched_off = |forum: bool| {
        server_model.as_ref().is_some_and(|sv| {
            if forum {
                sv.forums_disabled
            } else {
                sv.threads_disabled
            }
        })
    };
    // threadAccess.ts
    let write_access = if switched_off(thread_parent_forum) {
        "switched-off"
    } else if have(P::SendMessage) && have(P::SendMessageInThreads) {
        "allowed"
    } else {
        "no-permission"
    };
    let can_send_here = if is_thread {
        write_access == "allowed"
    } else {
        have(P::SendMessage)
    };
    let read_only_thread = is_thread && write_access == "switched-off";
    let start_access = !switched_off(is_forum)
        && have(P::SendMessage)
        && have(if is_forum {
            P::CreateForumPosts
        } else {
            P::CreateThreads
        });
    let features = s
        .config
        .as_ref()
        .map(|c| c.features.clone())
        .unwrap_or(Value::Null);
    let feature = |name: &str| features.get(name).and_then(|v| v.as_bool()) == Some(true);
    let system = message.system.is_some();
    let content = message.content.clone().unwrap_or_default();
    let is_dm = matches!(&channel, Some(v0::Channel::DirectMessage { .. }));
    let manage = have(P::ManageMessages);
    let poll_closed = message.poll.as_ref().is_some_and(|p| {
        p.ended || p.expires_at.to_unix_timestamp_ms() <= chrono::Utc::now().timestamp_millis()
    });

    let can_reply = !official && channel.is_some() && can_send_here;
    let can_react = !official && target.react.is_some() && have(P::React) && !read_only_thread;
    let can_thread = !official
        && matches!(&channel, Some(v0::Channel::TextChannel { .. }))
        && !is_voice
        && !is_thread
        && !is_forum
        && start_access;
    let existing_thread = s.store.channels.values().find_map(|c| match c {
        v0::Channel::TextChannel {
            id: tid,
            server,
            parent: Some(p),
            thread: Some(info),
            ..
        } if *p == channel_id && info.starter_message.as_deref() == Some(id.as_str()) => {
            Some((server.clone(), tid.clone()))
        }
        _ => None,
    });
    let can_forward = !official
        && feature("forwarding")
        && !system
        && (!content.trim().is_empty()
            || message.attachments.as_ref().is_some_and(|a| !a.is_empty())
            || message.embeds.as_ref().is_some_and(|e| !e.is_empty()));
    let editable = author_self && message.forwarded.is_none() && message.poll.is_none();
    let can_edit = editable && can_reply && target.edit.is_some();
    let can_end_poll = message.poll.is_some() && !poll_closed && (author_self || manage);
    let can_pin = !official && (is_dm || manage);
    let has_previews = message
        .embeds
        .as_ref()
        .is_some_and(|e| e.iter().any(|e| !matches!(e, v0::Embed::Text(_))));
    // to the channels that follow this announcement channel
    let published = message.flags & crate::ui::modals::thread_follow::PUBLISHED != 0;
    let can_publish = manage
        && !system
        && feature("channel_follows")
        && matches!(
            &channel,
            Some(v0::Channel::TextChannel {
                announcement: true,
                voice: None,
                forum: None,
                parent: None,
                ..
            })
        )
        && message.forwarded.is_none()
        && message.poll.is_none();
    let can_remove_previews = has_previews && !official && (author_self || manage);
    let can_manage_reactions = !message.reactions.is_empty() && manage;
    let can_delete = author_self || manage;
    let can_report = !author_self && !system && !official;
    let can_keep = !system && feature("saved_reminders");
    let pinned = message.pinned == Some(true);

    // 1 · interact
    if can_react && let Some(react) = target.react.clone() {
        out.push(
            Item::new("react", t("React").into_owned())
                .icon("emoji_emotions")
                .on(move |w, cx| react(w, cx))
                .into(),
        );
    }
    if can_reply && let Some(reply) = target.reply.clone() {
        out.push(
            Item::new("reply", t("Reply").into_owned())
                .icon("reply")
                .on(move |w, cx| reply(w, cx))
                .into(),
        );
    }
    if can_forward {
        let (st, m) = (state.clone(), id.clone());
        let c = channel_id.clone();
        out.push(
            Item::new("forward", t("Forward").into_owned())
                .icon("forward")
                .on(move |w, cx| {
                    hooks::open(
                        Dialog::ForwardMessage {
                            channel: c.clone(),
                            message: m.clone(),
                        },
                        w,
                        cx,
                        &st,
                    )
                })
                .into(),
        );
    }
    if let Some((tserver, tid)) = existing_thread {
        let st = state.clone();
        out.push(
            Item::new("open-thread", t("Open thread").into_owned())
                .glyph(Glyph::Icon("chat-circle"))
                .on(move |_, cx| {
                    st.update(cx, |s, cx| {
                        s.navigate(
                            Route::Channel {
                                server: tserver.clone(),
                                channel: tid.clone(),
                            },
                            cx,
                        )
                    })
                })
                .into(),
        );
    } else if can_thread {
        let words = content.split_whitespace().collect::<Vec<_>>().join(" ");
        let name = if words.chars().count() > 60 {
            format!("{}…", words.chars().take(60).collect::<String>())
        } else {
            words
        };
        let (st, c, m) = (state.clone(), channel_id.clone(), id.clone());
        out.push(
            Item::new("start-thread", t("Start thread").into_owned())
                .glyph(Glyph::Icon("chat-circle"))
                .on(move |w, cx| {
                    hooks::open(
                        Dialog::CreateThread {
                            channel: c.clone(),
                            message: m.clone(),
                            name: name.clone(),
                        },
                        w,
                        cx,
                        &st,
                    )
                })
                .into(),
        );
    }
    if !official
        && let Some(apps) = apps_entries(
            state,
            "Message",
            server.as_deref(),
            Some(&channel_id),
            &id,
            cx,
        )
    {
        out.push(apps);
    }
    if can_react || can_reply || can_forward {
        out.push(Entry::Divider);
    }

    // keep for later: the private saved list and reminders
    if can_keep {
        let saved = is_saved(&id);
        let (st, m) = (state.clone(), id.clone());
        out.push(
            Item::new(
                "save-message",
                if saved {
                    t("Remove from saved")
                } else {
                    t("Save message")
                }
                .into_owned(),
            )
            .glyph(Glyph::Icon("bookmark-simple"))
            .on(move |_, cx| {
                let (mid, target) = (m.clone(), m.clone());
                if saved {
                    call::<()>(
                        &st,
                        cx,
                        move |api| Box::pin(async move { api.home_unsave(&target).await }),
                        move |w, cx| {
                            mark_saved([mid], false);
                            notify(w, cx, t("Removed from saved messages.").into_owned());
                        },
                    );
                } else {
                    call::<Value>(
                        &st,
                        cx,
                        move |api| Box::pin(async move { api.home_save(&target).await }),
                        move |w, cx| {
                            mark_saved([mid], true);
                            notify(
                                w,
                                cx,
                                t("Saved. Only you see your saved messages.").into_owned(),
                            );
                        },
                    );
                }
            })
            .into(),
        );
        let (st, c, m) = (state.clone(), channel_id.clone(), id.clone());
        out.push(
            Item::new("remind-me", t("Remind me").into_owned())
                .glyph(Glyph::Icon("clock"))
                .on(move |w, cx| {
                    hooks::open(
                        Dialog::RemindMessage {
                            channel: c.clone(),
                            message: m.clone(),
                        },
                        w,
                        cx,
                        &st,
                    )
                })
                .into(),
        );
        out.push(Entry::Divider);
    }

    // 2 · read & copy
    {
        let (st, c, m) = (state.clone(), channel_id.clone(), id.clone());
        out.push(
            Item::new("mark-unread", t("Mark as unread").into_owned())
                .icon("mark_chat_unread")
                .on(move |_, cx| mark_unread(&st, &c, &m, cx))
                .into(),
        );
    }
    {
        let text = content.clone();
        out.push(
            Item::new("copy-text", t("Copy text").into_owned())
                .icon("content_copy")
                .on(move |_, cx| copy(cx, text.clone()))
                .into(),
        );
    }
    if !official {
        let link = match &server {
            Some(sv) => href(&format!("/server/{sv}/channel/{channel_id}/{id}")),
            None => href(&format!("/channel/{channel_id}/{id}")),
        };
        out.push(
            Item::new("copy-message-link", t("Copy message link").into_owned())
                .icon("link")
                .on(move |_, cx| copy(cx, link.clone()))
                .into(),
        );
    }
    if prefs::copy_id() {
        let m = id.clone();
        out.push(
            Item::new("copy-id", t("Copy message ID").into_owned())
                .icon("badge")
                .on(move |_, cx| copy(cx, m.clone()))
                .into(),
        );
    }
    // plugins' message actions: the desktop app has no plugins yet

    // 3 · manage
    if can_edit || can_pin || can_end_poll || can_remove_previews || can_publish {
        out.push(Entry::Divider);
    }
    if can_edit && let Some(edit) = target.edit.clone() {
        out.push(
            Item::new("edit", t("Edit message").into_owned())
                .icon("edit")
                .on(move |w, cx| edit(w, cx))
                .into(),
        );
    }
    if can_pin {
        let (st, c, m) = (state.clone(), channel_id.clone(), id.clone());
        out.push(
            Item::new(
                "pin",
                if pinned {
                    t("Unpin message")
                } else {
                    t("Pin message")
                }
                .into_owned(),
            )
            .icon("pin_invoke")
            .on_click(move |ev, w, cx| {
                if ev.modifiers().shift {
                    if pinned {
                        crate::ui::panels::pins::unpin(&st, &c, &m, cx);
                    } else {
                        crate::ui::panels::pins::pin(&st, &c, &m, cx);
                    }
                } else {
                    hooks::open(
                        Dialog::PinMessage {
                            channel: c.clone(),
                            message: m.clone(),
                        },
                        w,
                        cx,
                        &st,
                    );
                }
            })
            .into(),
        );
    }
    if can_publish {
        let (st, c, m) = (state.clone(), channel_id.clone(), id.clone());
        out.push(
            Item::new(
                "publish",
                if published {
                    t("Published")
                } else {
                    t("Publish")
                }
                .into_owned(),
            )
            .icon("campaign")
            .disabled(published)
            .on(move |w, cx| {
                hooks::open(
                    Dialog::PublishMessage {
                        channel: c.clone(),
                        message: m.clone(),
                    },
                    w,
                    cx,
                    &st,
                )
            })
            .into(),
        );
    }
    if can_remove_previews {
        let (st, c, m) = (state.clone(), channel_id.clone(), id.clone());
        out.push(
            Item::new("remove-previews", t("Remove link previews").into_owned())
                .glyph(Glyph::Icon("x"))
                .on_click(move |ev, w, cx| {
                    if ev.modifiers().shift {
                        let (ch, id) = (c.clone(), m.clone());
                        call::<Value>(
                            &st,
                            cx,
                            move |api| {
                                Box::pin(async move {
                                    api.remove_embeds(&ch, &id).await.map(|_| Value::Null)
                                })
                            },
                            |_, _| {},
                        );
                    } else {
                        hooks::open(
                            Dialog::RemoveLinkPreviews {
                                channel: c.clone(),
                                message: m.clone(),
                            },
                            w,
                            cx,
                            &st,
                        );
                    }
                })
                .into(),
        );
    }
    if can_end_poll {
        let (st, c, m) = (state.clone(), channel_id.clone(), id.clone());
        out.push(
            Item::new("end-poll", t("End poll").into_owned())
                .glyph(Glyph::Icon("stop"))
                .on(move |w, cx| {
                    hooks::open(
                        Dialog::EndPoll {
                            channel: c.clone(),
                            message: m.clone(),
                        },
                        w,
                        cx,
                        &st,
                    )
                })
                .into(),
        );
    }

    // 4 · destructive
    if can_manage_reactions || can_delete || can_report {
        out.push(Entry::Divider);
    }
    if let Some(select) = select_messages_entry(state, &channel_id, &id, cx) {
        out.push(select);
    }
    if can_manage_reactions {
        let (st, c, m) = (state.clone(), channel_id.clone(), id.clone());
        let row = Item::new("remove-reaction", t("Remove reaction").into_owned())
            .icon("delete_sweep")
            .destructive()
            .on(move |_, cx| {
                let (c, m) = (c.clone(), m.clone());
                call::<()>(
                    &st,
                    cx,
                    move |api| Box::pin(async move { api.clear_reactions(&c, &m).await }),
                    |_, _| {},
                );
            });
        let children = message
            .reactions
            .keys()
            .enumerate()
            .map(|(i, key)| {
                let (st, c, m, k) = (state.clone(), channel_id.clone(), id.clone(), key.clone());
                let shown = key.clone();
                let st2 = state.clone();
                Item::new(SharedString::from(format!("reaction-{i}")), String::new())
                    .glyph(Glyph::Any(Rc::new(move |_, _, cx| {
                        crate::ui::poll::emoji(st2.read(cx), &shown, 20.).into_any_element()
                    })))
                    .on(move |_, cx| {
                        let (c, m, k) = (c.clone(), m.clone(), k.clone());
                        call::<Value>(
                            &st,
                            cx,
                            move |api| {
                                Box::pin(async move { api.remove_reaction_all(&c, &m, &k).await })
                            },
                            |_, _| {},
                        );
                    })
                    .into()
            })
            .collect();
        out.push(Entry::Sub(row, children));
        let (st, c, m) = (state.clone(), channel_id.clone(), id.clone());
        out.push(
            Item::new(
                "remove-all-reactions",
                t("Remove all reactions").into_owned(),
            )
            .icon("sentiment_content")
            .destructive()
            .on(move |_, cx| {
                let (c, m) = (c.clone(), m.clone());
                call::<()>(
                    &st,
                    cx,
                    move |api| Box::pin(async move { api.clear_reactions(&c, &m).await }),
                    |_, _| {},
                );
            })
            .into(),
        );
    }
    if can_delete {
        let (st, c, m) = (state.clone(), channel_id.clone(), id.clone());
        out.push(
            Item::new("delete", t("Delete message").into_owned())
                .icon("delete")
                .destructive()
                .on_click(move |ev: &ClickEvent, w, cx| {
                    if ev.modifiers().shift {
                        st.update(cx, |s, cx| s.delete_message(&c, &m, cx));
                    } else {
                        hooks::open(
                            Dialog::DeleteMessage {
                                channel: c.clone(),
                                message: m.clone(),
                            },
                            w,
                            cx,
                            &st,
                        );
                    }
                })
                .into(),
        );
    }
    if can_report {
        let (st, m) = (state.clone(), id.clone());
        out.push(
            Item::new("report", t("Report message").into_owned())
                .icon("report")
                .destructive()
                .on(move |w, cx| {
                    hooks::open(
                        Dialog::ReportContent {
                            kind: "Message",
                            id: m.clone(),
                            message: None,
                            label: None,
                        },
                        w,
                        cx,
                        &st,
                    )
                })
                .into(),
        );
        if let Some(MenuFile::Attachment(f)) = &target.file {
            let (st, m, fid, name) = (state.clone(), id.clone(), f.id.clone(), f.filename.clone());
            out.push(
                Item::new("report-file", t("Report attachment").into_owned())
                    .icon("report")
                    .destructive()
                    .on(move |w, cx| {
                        hooks::open(
                            Dialog::ReportContent {
                                kind: "Attachment",
                                id: fid.clone(),
                                message: Some(m.clone()),
                                label: Some(name.clone()),
                            },
                            w,
                            cx,
                            &st,
                        )
                    })
                    .into(),
            );
        }
        if let Some(webhook) = &message.webhook {
            let (st, m, wid, name) = (
                state.clone(),
                id.clone(),
                message.author.clone(),
                webhook.name.clone(),
            );
            out.push(
                Item::new("report-webhook", t("Report webhook").into_owned())
                    .icon("report")
                    .destructive()
                    .on(move |w, cx| {
                        hooks::open(
                            Dialog::ReportContent {
                                kind: "Webhook",
                                id: wid.clone(),
                                message: Some(m.clone()),
                                label: Some(name.clone()),
                            },
                            w,
                            cx,
                            &st,
                        )
                    })
                    .into(),
            );
        }
    }
    out
}

/// `message.ack(true, false, true)`: what was read stops at this message,
/// so the ones after it are unread again.
fn mark_unread(state: &Entity<AppState>, channel: &str, message: &str, cx: &mut App) {
    state.update(cx, |s, cx| {
        let me = s.store.me.clone().unwrap_or_default();
        let entry = s
            .store
            .unreads
            .entry(channel.to_owned())
            .or_insert_with(|| {
                serde_json::from_value(
                    serde_json::json!({ "_id": { "channel": channel, "user": me } }),
                )
                .expect("unread")
            });
        entry.last_id = Some(message.to_owned());
        entry.mentions.clear();
        cx.notify();
    });
    let (c, m) = (channel.to_owned(), message.to_owned());
    call::<()>(
        state,
        cx,
        move |api| Box::pin(async move { api.ack(&c, &m).await }),
        |_, _| {},
    );
}
