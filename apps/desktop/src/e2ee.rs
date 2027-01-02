//! (lane e2ee) End-to-end encryption in the desktop app (proposal 0023):
//! the web's `components/client/e2ee/index.ts` (`e2eeOf`) and the pieces the
//! views draw (`EncryptedPlaceholder`, `EncryptionBar`, the unlock dialog).
//!
//! The keys and every MLS step live in `zrzur_e2ee_client::E2ee` (no GPUI).
//! This module makes one per signed-in account at Ready, sets it as the
//! core's message codec, follows the socket for it, and writes what it
//! decrypts into the in-memory store (never to disk: the local cache keeps
//! no messages). Locking takes the texts out again.

use std::collections::HashSet;
use std::sync::Arc;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, Global, IntoElement, ParentElement, Styled, Task,
    div, px,
};
use zrzur_core::models as v0;
use zrzur_core::types::EventV1;
use zrzur_e2ee_client::{Chat, Codec, Decoded, E2ee, Event, Sealed, Status};
use zrzur_i18n::t;

use crate::state::{AppState, StateEvent};

pub use zrzur_e2ee_client::Status as E2eeStatus;

/// The account's encryption, for the views
pub struct Encryption {
    state: Entity<AppState>,
    e2ee: Option<E2ee>,
    account: Option<String>,
    status: Status,
    _pump: Option<Task<()>>,
}

struct EncryptionGlobal(Entity<Encryption>);
impl Global for EncryptionGlobal {}

/// Made once with the app state (`state::new_state`)
pub fn init(state: &Entity<AppState>, cx: &mut App) {
    if cx.try_global::<EncryptionGlobal>().is_some() {
        return;
    }
    let entity = cx.new(|_| Encryption {
        state: state.clone(),
        e2ee: None,
        account: None,
        status: Status::Unavailable,
        _pump: None,
    });
    cx.set_global(EncryptionGlobal(entity.clone()));
    let e = entity.clone();
    cx.subscribe(state, move |_, event: &StateEvent, cx| {
        e.update(cx, |this, cx| this.on_state(event, cx));
    })
    .detach();
    let e = entity;
    cx.observe(state, move |state, cx| {
        // signed out (or another account): lock and forget
        let signed_in = state.read(cx).api.is_some();
        e.update(cx, |this, cx| {
            if !signed_in && this.e2ee.is_some() {
                this.stop(cx);
            }
        });
    })
    .detach();
}

pub fn get(cx: &App) -> Option<Entity<Encryption>> {
    cx.try_global::<EncryptionGlobal>().map(|g| g.0.clone())
}

/// Where encryption stands on this device
/// (debug builds only) A status shown in place of the real one, to look at
/// every state of the screens (`e2ee-show <status>`, `e2ee-show real`)
#[cfg(debug_assertions)]
static SHOW: parking_lot::Mutex<Option<Status>> = parking_lot::Mutex::new(None);

pub fn status(cx: &App) -> Status {
    #[cfg(debug_assertions)]
    if let Some(shown) = *SHOW.lock() {
        return shown;
    }
    get(cx)
        .map(|e| e.read(cx).status)
        .unwrap_or(Status::Unavailable)
}

/// The account's encryption, while signed in
pub fn e2ee(cx: &App) -> Option<E2ee> {
    get(cx).and_then(|e| e.read(cx).e2ee.clone())
}

/// Whether a chat is known here to be encrypted
pub fn is_encrypted(channel: &str, cx: &App) -> bool {
    e2ee(cx).is_some_and(|e| e.is_encrypted(channel))
}

fn chat_of(channel: &v0::Channel) -> Option<Chat> {
    match channel {
        v0::Channel::DirectMessage { recipients, .. } | v0::Channel::Group { recipients, .. } => {
            Some(Chat {
                private: true,
                recipients: recipients.clone(),
            })
        }
        _ => None,
    }
}

impl Encryption {
    fn on_state(&mut self, event: &StateEvent, cx: &mut Context<Self>) {
        #[cfg(debug_assertions)]
        if let StateEvent::Dev(crate::state::DevCommand { name, arg }) = event {
            self.dev(name, arg.trim(), cx);
            return;
        }
        match event {
            StateEvent::Gateway(e) => {
                let e: &EventV1 = e;
                match e {
                    EventV1::Ready { .. } => self.start(cx),
                    EventV1::ChannelCreate(channel) => {
                        if let (Some(e2ee), Some(chat)) = (&self.e2ee, chat_of(channel)) {
                            e2ee.set_chat(channel.id(), chat);
                        }
                    }
                    EventV1::MessageUpdate {
                        id, channel, data, ..
                    } if data.e2ee.is_some() => {
                        // an encrypted message was edited: read its new ciphertext
                        if let Some(e2ee) = &self.e2ee {
                            e2ee.forget(id);
                        }
                        let (id, channel) = (id.clone(), channel.clone());
                        self.state.update(cx, |s, _| {
                            if let Some(m) = s
                                .store
                                .messages
                                .get_mut(&channel)
                                .and_then(|l| l.by_id.get_mut(&id))
                            {
                                m.content = None;
                            }
                        });
                        self.scan(Some(&channel), cx);
                    }
                    _ => {}
                }
                if let Some(e2ee) = &self.e2ee {
                    e2ee.on_event(e);
                }
            }
            StateEvent::Messages(channel) | StateEvent::OlderLoaded(channel) => {
                self.scan(Some(channel), cx)
            }
            _ => {}
        }
    }

    /// Ready: make (or keep) the account's encryption and look whether it is on
    fn start(&mut self, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        let (Some(api), Some(me)) = (s.api.clone(), s.store.me.clone()) else {
            return;
        };
        let chats: Vec<(String, Chat)> = s
            .store
            .channels
            .iter()
            .filter_map(|(id, c)| chat_of(c).map(|chat| (id.clone(), chat)))
            .collect();
        if self.account.as_deref() != Some(me.as_str()) || self.e2ee.is_none() {
            self.stop(cx);
            let s = self.state.read(cx);
            let available = s.config.as_ref().is_some_and(|c| c.feature("e2ee"));
            let session = s
                .accounts
                .current()
                .map(|a| a.session_id.clone())
                .unwrap_or_default();
            let platform = s.core.platform().clone();
            // (security M2) staying-unlocked entries of accounts no longer
            // on this device, or past 12 hours, go before anything resumes
            let live: Vec<String> = s
                .accounts
                .ordered()
                .iter()
                .map(|a| a.key().to_owned())
                .collect();
            zrzur_e2ee_client::service::sweep_resume(platform.secure.as_ref(), &live);
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Event>();
            let e2ee = E2ee::new(
                api,
                &me,
                &session,
                available,
                move |event| {
                    let _ = tx.send(event);
                },
                Some(platform.secure.clone()),
                Some(platform.idle.clone()),
            );
            if available {
                s.core.set_codec(Some(Arc::new(Codec(e2ee.clone()))));
            }
            self.e2ee = Some(e2ee);
            self.account = Some(me);
            self.status = Status::Loading;
            self._pump = Some(cx.spawn(async move |this, cx| {
                while let Some(event) = rx.recv().await {
                    if this.update(cx, |this, cx| this.apply(event, cx)).is_err() {
                        return;
                    }
                }
            }));
        }
        let Some(e2ee) = self.e2ee.clone() else {
            return;
        };
        for (id, chat) in chats {
            e2ee.set_chat(&id, chat);
        }
        crate::runtime::runtime().spawn(async move { e2ee.refresh().await });
        cx.notify();
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        if let Some(e2ee) = self.e2ee.take() {
            e2ee.dispose();
        }
        self.state.read(cx).core.set_codec(None);
        self.account = None;
        self._pump = None;
        self.status = Status::Unavailable;
        cx.notify();
    }

    fn apply(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Status(status) => {
                self.status = status;
                self.state.update(cx, |_, cx| cx.notify());
            }
            Event::Text {
                channel,
                message,
                text,
            } => {
                self.state.update(cx, |s, cx| {
                    if let Some(m) = s
                        .store
                        .messages
                        .get_mut(&channel)
                        .and_then(|l| l.by_id.get_mut(&message))
                        && m.e2ee.is_some()
                        && m.content != text
                        && text.is_some()
                    {
                        m.content = text;
                    }
                    cx.emit(StateEvent::Messages(channel));
                    cx.notify();
                });
            }
            Event::Encrypted(chat) => {
                // (security M1) remembered: no plain send or call there later
                zrzur_core::known_encrypted::mark(&chat);
                self.state.update(cx, |s, cx| {
                    s.save_known_encrypted();
                    cx.notify()
                })
            }
            Event::Rescan(channel) => self.scan(channel.as_deref(), cx),
            Event::Locked => {
                // the texts leave with the keys
                self.state.update(cx, |s, cx| {
                    let mut changed = Vec::new();
                    for (channel, list) in s.store.messages.iter_mut() {
                        for m in list.by_id.values_mut() {
                            if m.e2ee.is_some() && m.content.take().is_some() {
                                changed.push(channel.clone());
                            }
                        }
                    }
                    changed.dedup();
                    for channel in changed {
                        cx.emit(StateEvent::Messages(channel));
                    }
                    cx.notify();
                });
            }
            Event::CallKey {
                channel,
                epoch,
                key,
            } => crate::voice::e2ee_call_key(&channel, epoch, key, cx),
        }
        cx.notify();
    }

    /// Encrypted messages without text in `channel` (or every loaded chat): read them
    fn scan(&mut self, channel: Option<&str>, cx: &mut Context<Self>) {
        let Some(e2ee) = self.e2ee.clone() else {
            return;
        };
        let mut fill: Vec<(String, String, String)> = Vec::new();
        let mut sealed: Vec<Sealed> = Vec::new();
        {
            let s = self.state.read(cx);
            let lists: Vec<(&String, &zrzur_core::store::ChannelMessages)> = match channel {
                Some(c) => s.store.messages.get_key_value(c).into_iter().collect(),
                None => s.store.messages.iter().collect(),
            };
            for (ch, list) in lists {
                for m in list.by_id.values() {
                    let Some(x) = &m.e2ee else { continue };
                    match e2ee.decoded(&m.id) {
                        Some(Decoded::Text(text)) => {
                            if m.content.as_deref() != Some(text.as_str()) {
                                fill.push((ch.clone(), m.id.clone(), text));
                            }
                        }
                        Some(_) => {}
                        None => sealed.push(Sealed {
                            channel: ch.clone(),
                            id: m.id.clone(),
                            author: m.author.clone(),
                            epoch: x.epoch,
                            device: x.device.clone(),
                            data: x.data.clone(),
                        }),
                    }
                }
            }
        }
        if !fill.is_empty() {
            self.state.update(cx, |s, cx| {
                let mut chans = HashSet::new();
                for (ch, id, text) in fill {
                    if let Some(m) = s
                        .store
                        .messages
                        .get_mut(&ch)
                        .and_then(|l| l.by_id.get_mut(&id))
                    {
                        m.content = Some(text);
                        chans.insert(ch);
                    }
                }
                for ch in chans {
                    cx.emit(StateEvent::Messages(ch));
                }
                cx.notify();
            });
        }
        if !sealed.is_empty() {
            e2ee.decode(sealed);
        }
    }
}

// ------------------------------------------------------------- the views

/// A chat opened: locked, find out whether it is encrypted (its bar);
/// unlocked, join its group so what others write next can be read
pub fn check_chat(channel: &str, cx: &App) {
    if let Some(e2ee) = e2ee(cx) {
        e2ee.check_chat(channel);
    }
}

/// `EncryptedPlaceholder`: in place of an encrypted message's text while
/// this device cannot show it: being decrypted, locked, or unreadable here
pub fn placeholder(message: &str, cx: &App) -> AnyElement {
    let p = crate::ui::colors(cx);
    let status = status(cx);
    let failed = e2ee(cx).and_then(|e| e.decoded(message)) == Some(Decoded::Failed);
    let words = if status == Status::Unlocked && failed {
        t("This device cannot read this message.")
    } else if matches!(
        status,
        Status::Unlocked | Status::Unlocking | Status::Loading
    ) {
        t("Decrypting…")
    } else {
        t("Encrypted message. Unlock encryption to read it.")
    };
    crate::ui::kit::hrow()
        .items_start()
        .gap(px(4.))
        .text_color(p.fg_muted)
        .italic()
        .child(
            div()
                .flex_none()
                .h(px(22.))
                .flex()
                .items_center()
                .child(crate::ui::panels::icon("lock-simple", 14., p.fg_muted)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(16.))
                .line_height(px(22.))
                .child(words.into_owned()),
        )
        .into_any_element()
}

thread_local! {
    /// The chat last checked, with the status it was checked in
    static CHECKED: std::cell::RefCell<Option<(String, Status)>> = const { std::cell::RefCell::new(None) };
}

/// `EncryptionBar`: the bar above the message box of a private chat, or `None`
pub fn bar(state: &Entity<AppState>, channel: &str, cx: &App) -> Option<AnyElement> {
    let private = state
        .read(cx)
        .store
        .channels
        .get(channel)
        .is_some_and(|c| chat_of(c).is_some());
    let status = status(cx);
    // `checkChat` when the chat opens, and again when the device locks or unlocks
    if private && matches!(status, Status::Locked | Status::Unlocked) {
        let again = CHECKED.with(|c| {
            let mut c = c.borrow_mut();
            let fresh = c
                .as_ref()
                .is_none_or(|(ch, st)| ch != channel || *st != status);
            if fresh {
                *c = Some((channel.to_owned(), status));
            }
            fresh
        });
        if again {
            check_chat(channel, cx);
        }
    }
    if !private
        || !is_encrypted(channel, cx)
        || !matches!(status, Status::Locked | Status::Unlocking)
    {
        return None;
    }
    let st = state.clone();
    Some(crate::ui::message_extras::encryption_bar(
        crate::ui::message_extras::E2eeBar::Locked {
            unlocking: status == Status::Unlocking,
        },
        move |window, cx| {
            crate::ui::modals::account::open_e2ee_unlock(window, cx, &st);
        },
    ))
}

/// Unlock with the 12 recovery words; `done(true)` when unlocked
pub fn unlock_with_words<V: 'static>(
    words: String,
    cx: &mut Context<V>,
    done: impl FnOnce(&mut V, Result<bool, ()>, &mut Context<V>) + 'static,
) {
    let Some(e2ee) = e2ee(cx) else {
        return;
    };
    let words = zrzur_cache::Zeroizing::new(
        words
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase(),
    );
    let fut = crate::runtime::run(async move { e2ee.unlock_with_words(&words).await });
    cx.spawn(async move |this, cx| {
        let result = match fut.await {
            Ok(Ok(true)) => Ok(true),
            Ok(Ok(false)) => Ok(false),
            _ => Err(()),
        };
        let _ = this.update(cx, |v, cx| done(v, result, cx));
    })
    .detach();
}

/// The unlock window, from anywhere (a call refused while locked)
pub fn ask_unlock(state: &Entity<AppState>, cx: &mut App) {
    let st = state.clone();
    cx.defer(move |cx| {
        // no window of ours is in front when the call comes from the taskbar,
        // a controller or another program: the main one then
        let window = cx.active_window().or_else(|| cx.windows().first().copied());
        if let Some(window) = window {
            let _ = window.update(cx, |_, window, cx| {
                crate::ui::modals::account::open_e2ee_unlock(window, cx, &st);
            });
        }
    });
}

/// Lock now
pub fn lock(cx: &App) {
    if let Some(e2ee) = e2ee(cx) {
        e2ee.lock();
    }
}

#[cfg(debug_assertions)]
impl Encryption {
    /// (lane e2ee, debug builds only) Test commands for the end-to-end proof.
    /// The words come from a file, so they are never written to the command
    /// file or a log.
    ///   e2ee-words <file>   unlock with the 12 words in that file
    ///   e2ee-lock           lock now
    ///   e2ee-status         log the status
    ///   e2ee-renew <chat>   new epoch for a chat (as when a call starts)
    fn dev(&mut self, name: &str, arg: &str, cx: &mut Context<Self>) {
        let Some(e2ee) = self.e2ee.clone() else {
            return;
        };
        match name {
            "e2ee-words" => {
                let Ok(words) = std::fs::read_to_string(arg) else {
                    log::warn!("e2ee dev: no words file");
                    return;
                };
                let words = zrzur_cache::Zeroizing::new(
                    words
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .to_lowercase(),
                );
                let fut = crate::runtime::run(async move {
                    e2ee.unlock_with_words(&words).await.map_err(|e| e.kind())
                });
                cx.spawn(async move |_, _| {
                    let r = fut.await;
                    log::warn!("e2ee dev: unlock {:?}", r.map(|r| r.map(|_| ())));
                })
                .detach();
            }
            "e2ee-lock" => {
                e2ee.lock();
            }
            "e2ee-status" => log::warn!("e2ee dev: status {:?}", e2ee.status()),
            "e2ee-show" => {
                *SHOW.lock() = match arg {
                    "unavailable" => Some(Status::Unavailable),
                    "loading" => Some(Status::Loading),
                    "off" => Some(Status::Off),
                    "locked" => Some(Status::Locked),
                    "unlocking" => Some(Status::Unlocking),
                    "unlocked" => Some(Status::Unlocked),
                    _ => None,
                };
                cx.notify();
            }
            "e2ee-renew" => {
                let ch = arg.to_owned();
                crate::runtime::runtime().spawn(async move {
                    let r = e2ee.renew_for_call(&ch).await.map_err(|e| e.kind());
                    log::warn!("e2ee dev: renew {:?}", r);
                });
            }
            _ => {}
        }
    }
}
