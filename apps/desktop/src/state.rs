//! The app's state entity: the signed-in account, the core's store, where
//! the person is, and the work in flight. Screens read it and send it
//! commands; it runs network work on the core runtime and applies results.

use std::collections::HashMap;
use std::time::Duration;

use gpui::{AppContext, AsyncApp, Context, Entity, EventEmitter, WeakEntity};
use zrzur_core::gateway::{self, GatewayEvent, GatewayHandle, ReadyFields};
use zrzur_core::models as v0;
use zrzur_core::outbox::{self, Outcome, Pending, Status};
use zrzur_core::{Api, InstanceConfig, Store};

use crate::runtime::run;
use crate::session::{self, Account, Accounts};

/// Where the person is (the web app's routes inside `/`).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Route {
    /// `/friends`
    Friends,
    /// `/channel/:id` (DM, group, saved notes)
    Conversation(String),
    /// `/server/:server/channel/:channel`
    Channel { server: String, channel: String },
    /// `/server/:server` (no text channel to show)
    Server(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    /// Reading the saved session.
    Starting,
    /// No account: the sign-in screen.
    SignedOut,
    /// Signed in, waiting for Ready.
    Connecting,
    /// Ready arrived.
    Ready,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Connection {
    Online,
    Connecting(u32),
    Offline { retry_in: Duration },
}

/// Events the state sends to the screens that need more than a re-render.
#[derive(Clone, Debug)]
pub enum StateEvent {
    /// A development command for a view (debug builds; see devtools.rs).
    Dev(DevCommand),
    /// Messages of a channel changed (the list keeps its scroll).
    Messages(String),
    /// A page of older messages arrived.
    OlderLoaded(String),
}

pub struct AppState {
    pub api_base: String,
    pub accounts: Accounts,
    pub api: Option<Api>,
    pub config: Option<InstanceConfig>,
    pub store: Store,
    pub phase: Phase,
    pub connection: Connection,
    pub route: Route,
    /// Last place per server, like the web's Layout store.
    pub last_channel: HashMap<String, String>,
    pub outbox: Vec<Pending>,
    pub loading_older: Option<String>,
    pub error: Option<String>,
    socket: Option<GatewayHandle>,
    /// The local cache of the signed-in account (place, drafts, snapshot).
    cache: Option<zrzur_cache::Cache>,
}

impl EventEmitter<StateEvent> for AppState {}

impl AppState {
    pub fn new(api_base: String, cx: &mut Context<Self>) -> Self {
        let accounts = Accounts::load();
        let mut state = Self {
            api_base,
            accounts,
            api: None,
            config: None,
            store: Store::new(),
            phase: Phase::Starting,
            connection: Connection::Connecting(0),
            route: Route::Friends,
            last_channel: HashMap::new(),
            outbox: vec![],
            loading_older: None,
            error: None,
            socket: None,
            cache: None,
        };
        state.resume_session(cx);
        // typing notices expire on their own
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let alive = this.update(cx, |this, cx| {
                    if !this.store.expire_typing().is_empty() {
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        state
    }

    fn resume_session(&mut self, cx: &mut Context<Self>) {
        // Development builds only: start from an existing local session
        // (used by the local end-to-end checks; never in release builds).
        #[cfg(debug_assertions)]
        if let Ok(token) = std::env::var("ZRZUR_DEV_TOKEN") {
            self.start(token, cx);
            return;
        }
        let Some(account) = self.accounts.current().cloned() else {
            self.phase = Phase::SignedOut;
            return;
        };
        let Some(token) = session::load_token(&account.user_id) else {
            self.phase = Phase::SignedOut;
            return;
        };
        self.api_base = account.api.clone();
        self.start(token, cx);
    }

    // ----------------------------------------------------------- sign in

    /// Starts the client with a session token: config, socket, Ready.
    fn start(&mut self, token: String, cx: &mut Context<Self>) {
        let api = Api::new(&self.api_base).with_token(Some(&token));
        self.api = Some(api.clone());
        self.phase = Phase::Connecting;
        self.error = None;
        cx.notify();
        let base = Api::new(&self.api_base);
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let config = run(async move { base.config().await }).await;
            let config = match config {
                Ok(Ok(c)) => c,
                Ok(Err(e)) => {
                    let _ = this.update(cx, |this, cx| this.fail(crate::errors::error_text(&e), cx));
                    return;
                }
                Err(e) => {
                    let _ = this.update(cx, |this, cx| this.fail(e.to_string(), cx));
                    return;
                }
            };
            let ws = config.ws.clone();
            let _ = this.update(cx, |this, _| this.config = Some(config));
            // The socket lives on the core runtime; events come back here.
            let (handle, mut events) =
                crate::runtime::runtime().block_on(async { gateway::spawn(&ws, &token, ReadyFields::app()) });
            let _ = this.update(cx, |this, _| this.socket = Some(handle));
            while let Some(event) = events.recv().await {
                let keep = this.update(cx, |this, cx| this.on_gateway(event, cx));
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    fn fail(&mut self, message: String, cx: &mut Context<Self>) {
        self.error = Some(message);
        cx.notify();
    }

    /// Called by the sign-in screen after a successful login.
    pub fn signed_in(&mut self, session: v0::Session, cx: &mut Context<Self>) {
        if let Err(e) = session::store_token(&session.user_id, &session.token) {
            log::error!("could not store the session in the credential store: {e}");
        }
        self.accounts.upsert(Account {
            api: self.api_base.clone(),
            user_id: session.user_id.clone(),
            session_id: session.id.clone(),
            name: session.name.clone(),
        });
        self.accounts.save();
        self.store = Store::new();
        self.start(session.token, cx);
    }

    pub fn sign_out(&mut self, cx: &mut Context<Self>) {
        if let Some(api) = self.api.clone() {
            run(async move {
                let _ = api.logout().await;
            })
            .detach_into_runtime();
        }
        self.drop_session(cx);
    }

    fn drop_session(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = self.socket.take() {
            s.stop();
        }
        if let Some(a) = self.accounts.current().cloned() {
            self.accounts.remove(&a.user_id);
            self.accounts.save();
        }
        if let Some(cache) = self.cache.take() {
            let _ = cache.wipe();
        }
        self.api = None;
        self.store = Store::new();
        self.outbox.clear();
        self.route = Route::Friends;
        self.phase = Phase::SignedOut;
        cx.notify();
    }

    // ------------------------------------------------------------ events

    /// Applies one socket event. False stops the event loop.
    fn on_gateway(&mut self, event: GatewayEvent, cx: &mut Context<Self>) -> bool {
        match event {
            GatewayEvent::Connecting(n) => self.connection = Connection::Connecting(n),
            GatewayEvent::Disconnected { retry_in, .. } => self.connection = Connection::Offline { retry_in },
            GatewayEvent::Resumed => {
                self.connection = Connection::Online;
                self.flush_outbox(cx);
            }
            GatewayEvent::LoggedOut => {
                self.drop_session(cx);
                return false;
            }
            GatewayEvent::Event(e) => {
                let changes = self.store.apply(*e);
                if changes.all {
                    self.connection = Connection::Online;
                    if self.phase != Phase::Ready {
                        self.phase = Phase::Ready;
                        self.open_cache();
                        self.route_after_ready();
                    }
                    self.flush_outbox(cx);
                    if let Some(c) = self.current_channel() {
                        self.load_messages(c, cx);
                    }
                }
                for channel in &changes.messages {
                    cx.emit(StateEvent::Messages(channel.clone()));
                }
                if changes.logged_out {
                    self.drop_session(cx);
                    return false;
                }
            }
        }
        cx.notify();
        true
    }

    /// Opens this account's local cache and returns to the last place.
    fn open_cache(&mut self) {
        let Some(me) = self.store.me.clone() else { return };
        let dir = session::data_dir().join("cache");
        if let Err(e) = std::fs::create_dir_all(&dir) {
            log::warn!("cache folder: {e}");
            return;
        }
        match zrzur_cache::Cache::open(&dir, &me) {
            Ok(cache) => {
                if let Ok(Some(route)) = cache.get_value::<Route>("route") {
                    self.route = route;
                }
                if let Ok(Some(last)) = cache.get_value::<HashMap<String, String>>("last_channel") {
                    self.last_channel = last;
                }
                self.cache = Some(cache);
            }
            Err(e) => log::warn!("cache: {e}"),
        }
    }

    fn route_after_ready(&mut self) {
        // keep the place if it still exists
        let valid = match &self.route {
            Route::Friends => true,
            Route::Conversation(c) => self.store.channels.contains_key(c),
            Route::Channel { channel, .. } => self.store.channels.contains_key(channel),
            Route::Server(s) => self.store.servers.contains_key(s),
        };
        if !valid {
            self.route = Route::Friends;
        }
    }

    // ---------------------------------------------------------- navigate

    pub fn current_channel(&self) -> Option<String> {
        match &self.route {
            Route::Conversation(c) | Route::Channel { channel: c, .. } => Some(c.clone()),
            _ => None,
        }
    }

    pub fn current_server(&self) -> Option<&str> {
        match &self.route {
            Route::Channel { server, .. } | Route::Server(server) => Some(server),
            _ => None,
        }
    }

    pub fn navigate(&mut self, route: Route, cx: &mut Context<Self>) {
        if let Route::Channel { server, channel } = &route {
            self.last_channel.insert(server.clone(), channel.clone());
        }
        self.route = route;
        if let Some(cache) = &mut self.cache {
            let _ = cache.set_value("route", &self.route);
            let _ = cache.set_value("last_channel", &self.last_channel);
        }
        if let Some(c) = self.current_channel() {
            self.load_messages(c, cx);
        }
        cx.notify();
    }

    /// Opens a server at its last channel, else its first text channel.
    pub fn open_server(&mut self, server: &str, cx: &mut Context<Self>) {
        let channel = self
            .last_channel
            .get(server)
            .filter(|c| self.store.channels.contains_key(*c))
            .cloned()
            .or_else(|| self.first_text_channel(server));
        let route = match channel {
            Some(channel) => Route::Channel { server: server.into(), channel },
            None => Route::Server(server.into()),
        };
        self.navigate(route, cx);
        if let Some(s) = &self.socket {
            s.subscribe(server);
        }
    }

    pub fn first_text_channel(&self, server: &str) -> Option<String> {
        let s = self.store.servers.get(server)?;
        self.store.server_layout(s)
            .into_iter()
            .flat_map(|(_, list)| list)
            .find(|id| matches!(self.store.channels.get(id), Some(v0::Channel::TextChannel { .. })))
    }

    // ----------------------------------------------------------- messages

    pub const PAGE: usize = 50;

    /// Fetches the newest page when the channel is not live in the store.
    pub fn load_messages(&mut self, channel: String, cx: &mut Context<Self>) {
        if self.store.messages.get(&channel).is_some_and(|l| l.at_end) {
            self.ack_current(cx);
            return;
        }
        self.fetch_page(channel, None, cx);
    }

    /// Fetches older messages before the oldest we hold.
    pub fn load_older(&mut self, channel: String, cx: &mut Context<Self>) {
        let Some(list) = self.store.messages.get(&channel) else { return };
        if list.reached_start || self.loading_older.as_deref() == Some(channel.as_str()) {
            return;
        }
        let before = list.oldest().map(str::to_owned);
        self.loading_older = Some(channel.clone());
        self.fetch_page(channel, before, cx);
    }

    fn fetch_page(&mut self, channel: String, before: Option<String>, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        let newest = before.is_none();
        let ch = channel.clone();
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let opts: v0::OptionsQueryMessages = serde_json::from_value(serde_json::json!({
                "limit": Self::PAGE, "before": before, "include_users": true
            }))
            .expect("options");
            let result = run(async move { api.messages(&ch, &opts).await }).await;
            let _ = this.update(cx, |this, cx| {
                this.loading_older = None;
                match result {
                    Ok(Ok(page)) => {
                        let (messages, users, members) = match page {
                            v0::BulkMessageResponse::JustMessages(m) => (m, vec![], vec![]),
                            v0::BulkMessageResponse::MessagesAndUsers { messages, users, members } => {
                                (messages, users, members.unwrap_or_default())
                            }
                        };
                        this.store.apply_page(&channel, messages, users, members, Self::PAGE, newest);
                        cx.emit(if newest {
                            StateEvent::Messages(channel.clone())
                        } else {
                            StateEvent::OlderLoaded(channel.clone())
                        });
                        if newest {
                            this.ack_current(cx);
                        }
                    }
                    Ok(Err(e)) => this.error = Some(crate::errors::error_text(&e)),
                    Err(e) => this.error = Some(e.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Marks the open channel read up to its newest message.
    pub fn ack_current(&mut self, _cx: &mut Context<Self>) {
        let Some(channel) = self.current_channel() else { return };
        let Some(newest) = self.store.messages.get(&channel).and_then(|l| l.newest()).map(str::to_owned) else {
            return;
        };
        if !self.store.is_unread(&channel) && self.store.mention_count(&channel) == 0 {
            return;
        }
        self.store.mark_read(&channel, &newest);
        if let Some(api) = self.api.clone() {
            run(async move {
                let _ = api.ack(&channel, &newest).await;
            })
            .detach_into_runtime();
        }
    }

    // -------------------------------------------------------------- send

    /// Queues a message and sends it (the web's outbox).
    pub fn send_message(&mut self, channel: &str, content: &str, replies: Vec<(String, bool)>, cx: &mut Context<Self>) {
        let content = content.trim();
        if content.is_empty() {
            return;
        }
        let (silent, content) = match content.strip_prefix("@silent ") {
            Some(rest) => (true, rest.trim_start()),
            None => (false, content),
        };
        let mut pending = Pending::new(channel, content);
        pending.replies = replies;
        pending.silent = silent;
        self.outbox.push(pending);
        if let Some(s) = &self.socket {
            s.end_typing(channel);
        }
        self.flush_outbox(cx);
        cx.emit(StateEvent::Messages(channel.into()));
        cx.notify();
    }

    pub fn retry(&mut self, nonce: &str, cx: &mut Context<Self>) {
        if let Some(p) = self.outbox.iter_mut().find(|p| p.nonce == nonce) {
            p.status = Status::Unsent;
            p.failures = 0;
        }
        self.flush_outbox(cx);
    }

    pub fn discard(&mut self, nonce: &str, cx: &mut Context<Self>) {
        self.outbox.retain(|p| p.nonce != nonce);
        cx.notify();
    }

    fn flush_outbox(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        for p in self.outbox.iter_mut().filter(|p| p.status == Status::Unsent) {
            p.status = Status::Sending;
            let pending = p.clone();
            let api = api.clone();
            cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
                let delay = if pending.failures > 0 { Some(outbox::retry_delay(pending.failures)) } else { None };
                if let Some(d) = delay {
                    cx.background_executor().timer(d).await;
                }
                let body: v0::DataMessageSend = match serde_json::from_value(pending.body()) {
                    Ok(b) => b,
                    Err(e) => {
                        log::error!("bad message body: {e}");
                        return;
                    }
                };
                let nonce = pending.nonce.clone();
                let channel = pending.channel.clone();
                let result = run(async move { api.send_message(&channel, &body, None).await }).await;
                let outcome = match result {
                    Ok(Ok(message)) => {
                        let _ = this.update(cx, |this, cx| {
                            this.store.apply(zrzur_core::types::EventV1::Message(message));
                            cx.emit(StateEvent::Messages(pending.channel.clone()));
                        });
                        Outcome::Sent
                    }
                    Ok(Err(e)) => {
                        log::warn!("send failed: {e:?}");
                        outbox::outcome_of_error(&e)
                    }
                    Err(_) => Outcome::Wait,
                };
                let _ = this.update(cx, |this, cx| {
                    match outcome {
                        Outcome::Sent => this.outbox.retain(|p| p.nonce != pending.nonce),
                        Outcome::Wait => {
                            if let Some(p) = this.outbox.iter_mut().find(|p| p.nonce == pending.nonce) {
                                p.status = Status::Unsent;
                                p.failures += 1;
                            }
                            if this.connection == Connection::Online {
                                this.flush_outbox(cx);
                            }
                        }
                        Outcome::Failed(error) => {
                            log::warn!("message refused by the server: {error}");
                            if let Some(p) = this.outbox.iter_mut().find(|p| p.nonce == pending.nonce) {
                                p.status = Status::Failed { error };
                            }
                        }
                    }
                    cx.emit(StateEvent::Messages(pending.channel.clone()));
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// Pending messages of a channel, oldest first.
    pub fn pending_in(&self, channel: &str) -> impl Iterator<Item = &Pending> {
        self.outbox.iter().filter(move |p| p.channel == channel)
    }

    // ------------------------------------------------------------ typing

    pub fn typing(&mut self, channel: &str) {
        if let Some(s) = &self.socket {
            s.begin_typing(channel);
        }
    }

    // ------------------------------------------------------- reactions

    pub fn toggle_reaction(&mut self, channel: &str, message: &str, emoji: &str, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        let me = self.store.me.clone().unwrap_or_default();
        let reacted = self
            .store
            .messages
            .get(channel)
            .and_then(|l| l.by_id.get(message))
            .and_then(|m| m.reactions.get(emoji))
            .is_some_and(|set| set.contains(&me));
        let (c, m, e) = (channel.to_owned(), message.to_owned(), emoji.to_owned());
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let result = run(async move {
                if reacted { api.unreact(&c, &m, &e).await } else { api.react(&c, &m, &e).await }
            })
            .await;
            if let Ok(Err(e)) = result {
                let _ = this.update(cx, |this, cx| this.fail(crate::errors::error_text(&e), cx));
            }
        })
        .detach();
    }

    pub fn delete_message(&mut self, channel: &str, message: &str, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        let (c, m) = (channel.to_owned(), message.to_owned());
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            if let Ok(Err(e)) = run(async move { api.delete_message(&c, &m).await }).await {
                let _ = this.update(cx, |this, cx| this.fail(crate::errors::error_text(&e), cx));
            }
        })
        .detach();
    }

    pub fn edit_message(&mut self, channel: &str, message: &str, content: &str, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        let (c, m) = (channel.to_owned(), message.to_owned());
        let body: v0::DataEditMessage = match serde_json::from_value(serde_json::json!({ "content": content })) {
            Ok(b) => b,
            Err(_) => return,
        };
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            if let Ok(Err(e)) = run(async move { api.edit_message(&c, &m, &body).await }).await {
                let _ = this.update(cx, |this, cx| this.fail(crate::errors::error_text(&e), cx));
            }
        })
        .detach();
    }

    /// Friend and block actions (the web's user context menu).
    pub fn relation(&mut self, action: Relation, user: &str, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        let u = user.to_owned();
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let result = run(async move {
                match action {
                    Relation::Request => api.send_friend_request(&u).await,
                    Relation::Accept => api.accept_friend(&u).await,
                    Relation::Remove => api.remove_friend(&u).await,
                    Relation::Block => api.block(&u).await,
                    Relation::Unblock => api.unblock(&u).await,
                }
            })
            .await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(Ok(user)) => {
                    this.store.upsert_user(user);
                    cx.notify();
                }
                Ok(Err(e)) => this.fail(crate::errors::error_text(&e), cx),
                Err(e) => this.fail(e.to_string(), cx),
            });
        })
        .detach();
    }

    /// Opens (or creates) the direct message with someone and goes there.
    pub fn open_dm(&mut self, user: &str, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        let u = user.to_owned();
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let result = run(async move { api.open_dm(&u).await }).await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(Ok(channel)) => {
                    let id = channel.id().to_owned();
                    this.store.channels.insert(id.clone(), channel);
                    this.navigate(Route::Conversation(id), cx);
                }
                Ok(Err(e)) => this.fail(crate::errors::error_text(&e), cx),
                Err(e) => this.fail(e.to_string(), cx),
            });
        })
        .detach();
    }

    /// Hands a development command to the views (debug builds only).
    pub fn dev(&mut self, command: DevCommand, cx: &mut Context<Self>) {
        cx.emit(StateEvent::Dev(command));
        cx.notify();
    }

    pub fn clear_error(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        cx.notify();
    }
}

/// A development command passed on to the views (debug builds only).
#[derive(Clone, Debug)]
pub struct DevCommand {
    pub name: String,
    pub arg: String,
}

#[derive(Clone, Copy, Debug)]
pub enum Relation {
    Request,
    Accept,
    Remove,
    Block,
    Unblock,
}

/// Fire-and-forget for core futures that report nothing back.
pub trait DetachIntoRuntime {
    fn detach_into_runtime(self);
}

impl<F: std::future::Future + Send + 'static> DetachIntoRuntime for F
where
    F::Output: Send + 'static,
{
    fn detach_into_runtime(self) {
        crate::runtime::runtime().spawn(self);
    }
}

/// Makes `Entity<AppState>` available everywhere.
pub fn new_state(api_base: String, cx: &mut gpui::App) -> Entity<AppState> {
    cx.new(|cx| AppState::new(api_base, cx))
}
