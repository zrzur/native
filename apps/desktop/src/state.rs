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
    /// `/` and `/app`: Home (greeting, calendar, your servers; ui/home.rs)
    Home,
    /// `/discover`: servers, bots and teams to find (ui/discover.rs)
    Discover,
    /// `/teams`: your teams, invites and applications (ui/teams.rs)
    Teams,
    /// (lane pages) `/server/:server/events/:event?`: a server's events, or one event (ui/pages/events.rs)
    ServerEvents { server: String, event: Option<String> },
    /// (lane pages) `/events`: your events in every server (ui/pages/events.rs)
    MyEvents,
    /// (lane pages) `/badges`: the badge guide (ui/pages/badges.rs)
    Badges,
    /// (lane pages) `/server/:server/tournaments/:a?/:b?/:c?` (ui/pages/tournaments.rs)
    ServerTournaments { server: String, path: Vec<String> },
    /// (lane pages) `/leagues/:season?` (ui/pages/leagues.rs)
    Leagues { season: Option<String> },
    /// (lane pages) `/designs/*` (ui/pages/designs.rs)
    Designs { path: Vec<String> },
    /// (lane pages) `/server/:server/applications/:application?` (ui/pages/applications.rs)
    ServerApplications { server: String, application: Option<String> },
    /// (lane pages) `/server/:server/lobby` (ui/pages/lobby.rs)
    Lobby { server: String },
    /// (lane pages) `/developers/*`: bots and the docs (ui/pages/developers.rs)
    Developers { path: Vec<String> },
    /// (lane pages) `/browse/:page?` (ui/pages/browse.rs)
    Browse { page: Option<String> },
    /// (lane pages) `/video/:site?/:id?` (ui/pages/video.rs)
    Video { site: Option<String>, id: Option<String> },
    /// (lane pages) `/e/:path`: an event's share link (ui/pages/event_links.rs)
    EventLink { path: String },
    /// (lane pages) `/e/join/:code`: an invitation to an event (ui/pages/event_links.rs)
    EventInvitation { code: String },
    /// (lane pagesx) `/connections/:service/return`: a linked account
    /// finishing after the service's sign-in page (ui/pages/service_return.rs)
    ConnectionReturn { service: String },
}

/// Which settings are open, and on which page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsTarget {
    User(String),
    Server { server: String, page: String },
    /// A channel's (or a category's) settings (`ChannelSettings.tsx`).
    Channel { channel: String, page: String },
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
    /// The interface language changed (direction and texts).
    LanguageChanged,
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
    /// Interface text size in px (Appearance), kept on this device.
    pub text_size: f32,
    /// Open settings (user or server), drawn over the whole window.
    pub settings: Option<SettingsTarget>,
    /// The local cache of the signed-in account (place, drafts, snapshot).
    cache: Option<zrzur_cache::Cache>,
    /// Files being uploaded for a pending message, by its nonce.
    pub uploads: HashMap<String, UploadJob>,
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
            settings: None,
            uploads: HashMap::new(),
            text_size: session::load_text_size().unwrap_or(16.),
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
            // custom emoji pictures in message text (ui/markdown.rs)
            crate::ui::markdown::set_files_url(config.files_url());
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
        crate::voice::leave(cx);
        crate::ui::modals::switcher::forget_recent_places();
        if let Some(api) = self.api.clone() {
            run(async move {
                let _ = api.logout().await;
            })
            .detach_into_runtime();
        }
        self.drop_session(cx);
    }

    /// (lane dlgsrv, SwitchAccounts) Leaves the open account without
    /// signing it out: socket stopped, its cache kept, everything on screen
    /// cleared.
    fn leave_account(&mut self, cx: &mut Context<Self>) {
        crate::voice::leave(cx);
        if let Some(s) = self.socket.take() {
            s.stop();
        }
        self.cache = None;
        self.api = None;
        self.store = Store::new();
        self.outbox.clear();
        self.route = Route::Friends;
        self.settings = None;
    }

    /// (lane dlgsrv, SwitchAccounts) Opens another account signed in on
    /// this device (the web's `switchAccount`).
    pub fn switch_account(&mut self, user_id: &str, cx: &mut Context<Self>) {
        let Some(account) = self.accounts.list.iter().find(|a| a.user_id == user_id).cloned() else { return };
        let Some(token) = session::load_token(user_id) else { return };
        self.leave_account(cx);
        self.accounts.current = Some(account.user_id.clone());
        self.accounts.save();
        self.api_base = account.api;
        self.start(token, cx);
    }

    /// (lane dlgsrv, SwitchAccounts) The sign-in screen for one more
    /// account; the open one stays signed in (the web's `addAccount`).
    pub fn add_account(&mut self, cx: &mut Context<Self>) {
        self.leave_account(cx);
        self.phase = Phase::SignedOut;
        cx.notify();
    }

    /// (lane dlgsrv, SwitchAccounts) Logs out of an account that is signed
    /// in on this device but not open (the web's `logoutSavedAccount`).
    pub fn log_out_saved(&mut self, user_id: &str, cx: &mut Context<Self>) {
        let Some(account) = self.accounts.list.iter().find(|a| a.user_id == user_id).cloned() else { return };
        if let Some(token) = session::load_token(user_id) {
            let api = Api::new(&account.api).with_token(Some(&token));
            run(async move {
                let _ = api.logout().await;
            })
            .detach_into_runtime();
        }
        let current = self.accounts.current.clone();
        self.accounts.remove(user_id);
        // the open account stays the open one
        if current.as_deref() != Some(user_id) {
            self.accounts.current = current;
        }
        self.accounts.save();
        cx.notify();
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
                // (lane wiring) another account is signed in here: open it,
                // and say this session ended elsewhere (`SignedOutModal`)
                if let Some(next) = self.accounts.list.first().map(|a| a.user_id.clone()) {
                    self.switch_account(&next, cx);
                    crate::ui::SIGNED_OUT_NOTICE.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                return false;
            }
            GatewayEvent::Event(e) => {
                if let zrzur_core::types::EventV1::Message(m) = e.as_ref() {
                    // (lane motion) someone else's message rises in (Messages.tsx)
                    if self.store.me.as_deref() != Some(m.author.as_str()) {
                        crate::ui::kit::presence::mark_arrival(&m.id);
                    }
                    let focused = cx.active_window().is_some();
                    let open = self.current_channel();
                    if let Some((title, body)) = crate::logic::notifications::for_message(&self.store, m, open.as_deref(), focused, true, cx) {
                        // (lane overlay) also over the game for a few seconds
                        crate::overlay::note(title.clone(), body.clone(), m.author.clone(), m.channel.clone(), cx);
                        crate::notify::show(title, body);
                    }
                }
                // (lane overlay) what you play: Ready, privacy, refusals
                crate::overlay::activity::on_gateway(&e, cx);
                // DM and group calls ringing (voice.rs)
                crate::voice::on_gateway(&e, self.store.me.as_deref(), cx);
                // open profiles follow their person (lane pagesx, LiveProfiles)
                crate::ui::pages::live_profiles::on_gateway(&e);
                // Ask to Join notices (lane pagesx, GameJoinNotices), after this update
                if matches!(e.as_ref(), zrzur_core::types::EventV1::GameJoinRequest(_) | zrzur_core::types::EventV1::GameJoinAnswer { .. }) {
                    let (ev, me) = (e.clone(), cx.entity());
                    cx.defer(move |cx| crate::ui::pages::game_join_notices::on_gateway(&ev, &me, cx));
                }
                // soundboard sounds played in your call, and its list (ui/voice/soundboard.rs)
                crate::ui::voice::soundboard::on_gateway(&e, self.config.as_ref().and_then(|c| c.files_url()), cx);
                // bots' answers, forms and progress (ui/interactions, lane panels)
                crate::ui::interactions::on_gateway(&e, cx.entity(), cx);
                // settings changed on another device (SyncWorker, REMOTE->LOCAL)
                if let zrzur_core::types::EventV1::UserSettingsUpdate { update, .. } = e.as_ref() {
                    if let Ok(v) = serde_json::to_value(update) {
                        crate::logic::stores().lock().consume_event(&v);
                    }
                }
                let changes = self.store.apply(*e);
                if changes.all {
                    self.connection = Connection::Online;
                    if self.phase != Phase::Ready {
                        self.phase = Phase::Ready;
                        self.open_cache();
                        self.route_after_ready();
                        // (lane setx) the account notices and the voice choices
                        // (push to talk, keys in games, manual sensitivity)
                        let me = cx.entity();
                        cx.defer(move |cx| {
                            crate::ui::settings::account_notices::username_notice(&me, cx);
                            crate::ui::settings::account_notices::change_request_notice(&me, cx);
                            crate::ui::settings::voice_live::start(&me, cx);
                            crate::ui::settings::birth_month::set_gate_prompt(&me, cx);
                        });
                        // synced settings: fetch on connect, then send what waits
                        if let Some(api) = self.api.clone() {
                            // (lane wiring) one sender at a time: a newer session stops this one
                            static SYNC_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                            let generation = SYNC_GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                            cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
                                run(async move {
                                    crate::logic::initial_sync(&api).await;
                                    crate::logic::sync_out(&api).await;
                                })
                                .await;
                                // then what changes here goes up every few seconds
                                // (the web's SyncWorker; `take_sync_payload` is None
                                // while nothing waits)
                                loop {
                                    cx.background_executor().timer(std::time::Duration::from_secs(5)).await;
                                    if SYNC_GEN.load(std::sync::atomic::Ordering::Relaxed) != generation {
                                        break;
                                    }
                                    let Ok(Some(api)) = this.update(cx, |s, _| s.api.clone()) else { break };
                                    let _ = run(async move { crate::logic::sync_out(&api).await }).await;
                                }
                            })
                            .detach();
                        }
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
            Route::Home | Route::Discover | Route::Teams => true,
            Route::ServerEvents { server, .. } => self.store.servers.contains_key(server),
            Route::MyEvents | Route::Badges => true,
            Route::ServerTournaments { server, .. } | Route::ServerApplications { server, .. } | Route::Lobby { server } => {
                self.store.servers.contains_key(server)
            }
            Route::Leagues { .. } | Route::Designs { .. } | Route::Developers { .. } | Route::Browse { .. } | Route::Video { .. } => true,
            Route::EventLink { .. } | Route::EventInvitation { .. } => true,
            // nothing to finish after a restart
            Route::ConnectionReturn { .. } => false,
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
            Route::ServerEvents { server, .. } => Some(server),
            Route::ServerTournaments { server, .. } | Route::ServerApplications { server, .. } | Route::Lobby { server } => Some(server),
            _ => None,
        }
    }

    pub fn navigate(&mut self, route: Route, cx: &mut Context<Self>) {
        // (lane voicex) split view with the side focused: the side tab goes there
        if crate::ui::tabs::divert(&route) {
            cx.notify();
            return;
        }
        if let Route::Channel { server, channel } = &route {
            self.last_channel.insert(server.clone(), channel.clone());
        }
        self.route = route;
        // recent places for the quick switcher (Ctrl+K)
        crate::ui::modals::switcher::note_place(self.store.me.as_deref(), &self.route);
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

    /// (lane overlay) Sends one message on the socket, if connected
    /// (`SetActivity` from overlay/activity.rs).
    pub fn socket_send(&self, message: zrzur_core::types::ClientMessage) {
        if let Some(s) = &self.socket {
            s.send(message);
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
        // (lane routes) a jump opened the channel on the history around a
        // message (ui/jump.rs); opened otherwise, it goes back to the present
        if crate::ui::jump::take_skip(&channel, cx) {
            return;
        }
        if crate::ui::jump::drop_detached(&channel, cx) {
            self.store.messages.remove(&channel);
        }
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
        // NewMessages: the last read mark as the channel opened (messages/bars.rs)
        crate::ui::messages::bars::note_last_read(
            &channel,
            self.store.is_unread(&channel),
            self.store.unreads.get(&channel).and_then(|u| u.last_id.clone()),
            _cx,
        );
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
        // `@silent` (any case, then a space or nothing): web `takeSilentPrefix`
        let (content, silent) = zrzur_logic::text::silent::take_silent_prefix(Some(content));
        let content = content.as_str();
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
        if self.uploads.get(nonce).is_some_and(|j| j.error.is_some()) {
            if let Some(job) = self.uploads.get_mut(nonce) {
                job.error = None;
            }
            if let Some(p) = self.outbox.iter_mut().find(|p| p.nonce == nonce) {
                p.status = Status::Sending;
            }
            self.run_upload(nonce.to_owned(), cx);
            cx.notify();
            return;
        }
        if let Some(p) = self.outbox.iter_mut().find(|p| p.nonce == nonce) {
            p.status = Status::Unsent;
            p.failures = 0;
        }
        self.flush_outbox(cx);
    }

    pub fn discard(&mut self, nonce: &str, cx: &mut Context<Self>) {
        self.outbox.retain(|p| p.nonce != nonce);
        self.uploads.remove(nonce);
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
        match command.name.as_str() {
            "settings" => {
                let page = if command.arg.is_empty() { "account".to_owned() } else { command.arg.clone() };
                self.open_settings(SettingsTarget::User(page), cx);
            }
            "server-settings" => {
                let mut it = command.arg.split_whitespace();
                if let Some(server) = it.next() {
                    let page = it.next().unwrap_or("overview").to_owned();
                    self.open_settings(SettingsTarget::Server { server: server.to_owned(), page }, cx);
                }
            }
            "channel-settings" => {
                let mut it = command.arg.split_whitespace();
                if let Some(channel) = it.next() {
                    let page = it.next().unwrap_or("overview").to_owned();
                    self.open_settings(SettingsTarget::Channel { channel: channel.to_owned(), page }, cx);
                }
            }
            "close" => self.close_settings(cx),
            "lang" => {
                if let Some(l) = zrzur_i18n::Locale::from_tag(&command.arg) {
                    self.set_language(l, cx);
                }
            }
            _ => cx.emit(StateEvent::Dev(command)),
        }
        cx.notify();
    }

    pub fn set_text_size(&mut self, size: f32, cx: &mut Context<Self>) {
        self.text_size = size;
        let _ = session::save_text_size(size);
        gpui_component::Theme::global_mut(cx).font_size = gpui::px(size);
        gpui_component::Theme::sync_base(cx);
        cx.refresh_windows();
        cx.notify();
    }

    pub fn open_settings(&mut self, target: SettingsTarget, cx: &mut Context<Self>) {
        self.settings = Some(target);
        cx.notify();
    }

    pub fn close_settings(&mut self, cx: &mut Context<Self>) {
        self.settings = None;
        cx.notify();
    }

    /// Switches the interface language (and direction) and keeps it.
    pub fn set_language(&mut self, locale: zrzur_i18n::Locale, cx: &mut Context<Self>) {
        zrzur_i18n::set_locale(locale);
        if let Some(cache) = &mut self.cache {
            let _ = cache.set_value("locale", locale.code());
        }
        let _ = session::save_locale(locale.code());
        cx.emit(StateEvent::LanguageChanged);
        cx.notify();
    }

    pub fn clear_error(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        cx.notify();
    }

    /// Shows an error from a dialog or menu in the app's error line.
    pub fn show_error(&mut self, message: String, cx: &mut Context<Self>) {
        self.fail(message, cx);
    }

    // ------------------------------------------- servers, channels, menus

    /// Applies an API answer as if it came from the socket (a server we made
    /// or joined, a channel we made), so the screens show it at once.
    pub fn apply_event(&mut self, event: zrzur_core::types::EventV1, cx: &mut Context<Self>) {
        self.store.apply(event);
        cx.notify();
    }

    /// A server we created or joined: into the store, then open it.
    pub fn joined_server(&mut self, server: v0::Server, channels: Vec<v0::Channel>, cx: &mut Context<Self>) {
        let id = server.id.clone();
        self.store.apply(zrzur_core::types::EventV1::ServerCreate {
            id: id.clone(),
            server,
            channels,
            emojis: vec![],
            voice_states: vec![],
        });
        self.open_server(&id, cx);
        // our own membership (roles, permissions) and the member list
        let Some(api) = self.api.clone() else { return };
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let result = run(async move { api.members(&id, false).await }).await;
            if let Ok(Ok(page)) = result {
                let _ = this.update(cx, |this, cx| {
                    this.store.apply_members(page);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Marks one channel read up to its last message (menu "Mark as read").
    pub fn ack_channel(&mut self, channel: &str, cx: &mut Context<Self>) {
        let Some(last) = self.store.channels.get(channel).and_then(zrzur_core::store::last_message_id).map(str::to_owned)
        else {
            return;
        };
        self.store.mark_read(channel, &last);
        if let Some(api) = self.api.clone() {
            let c = channel.to_owned();
            run(async move {
                let _ = api.ack(&c, &last).await;
            })
            .detach_into_runtime();
        }
        cx.notify();
    }

    /// Marks every channel of a server read (`PUT /servers/:id/ack`).
    pub fn ack_server(&mut self, server: &str, cx: &mut Context<Self>) {
        let channels = self.store.servers.get(server).map(|s| s.channels.clone()).unwrap_or_default();
        for c in channels {
            if let Some(last) = self.store.channels.get(&c).and_then(zrzur_core::store::last_message_id).map(str::to_owned) {
                self.store.mark_read(&c, &last);
            }
        }
        if let Some(api) = self.api.clone() {
            let s = server.to_owned();
            run(async move {
                let _ = api.ack_server(&s).await;
            })
            .detach_into_runtime();
        }
        cx.notify();
    }

    /// We left (or lost) a server: out of the store, and away from it.
    pub fn forget_server(&mut self, server: &str, cx: &mut Context<Self>) {
        self.store.apply(zrzur_core::types::EventV1::ServerDelete { id: server.to_owned() });
        if self.current_server() == Some(server) {
            self.navigate(Route::Friends, cx);
        }
        cx.notify();
    }

    /// A channel was deleted, a group left or a DM closed.
    pub fn forget_channel(&mut self, channel: &str, cx: &mut Context<Self>) {
        let server = match self.store.channels.get_mut(channel) {
            Some(v0::Channel::DirectMessage { active, .. }) => {
                *active = false;
                None
            }
            Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
            _ => None,
        };
        if !matches!(self.store.channels.get(channel), Some(v0::Channel::DirectMessage { .. })) {
            self.store.apply(zrzur_core::types::EventV1::ChannelDelete { id: channel.to_owned() });
        }
        if self.current_channel().as_deref() == Some(channel) {
            match server {
                Some(s) => {
                    self.last_channel.remove(&s);
                    self.open_server(&s, cx);
                }
                None => self.navigate(Route::Friends, cx),
            }
        }
        cx.notify();
    }

    /// Replaces a channel with the server's answer (after an edit).
    pub fn upsert_channel(&mut self, channel: v0::Channel, cx: &mut Context<Self>) {
        self.store.channels.insert(channel.id().to_owned(), channel);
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

// ------------------------------------------------------------ attachments

/// Where the bytes of a file to send come from.
#[derive(Clone, Debug)]
pub enum FileSource {
    /// A file on disk, read only when it is uploaded.
    Path(std::path::PathBuf),
    /// Pasted data (an image from the clipboard).
    Bytes(std::sync::Arc<Vec<u8>>),
}

/// A file waiting in the composer or on its way with a message.
#[derive(Clone, Debug)]
pub struct OutgoingFile {
    pub name: String,
    pub size: u64,
    pub content_type: String,
    pub source: FileSource,
}

/// The uploads of one pending message: files, the ids of those done, and
/// the error (in the person's language) that stopped them.
#[derive(Clone, Debug)]
pub struct UploadJob {
    pub files: Vec<OutgoingFile>,
    pub ids: Vec<String>,
    pub error: Option<String>,
}

enum UploadError {
    Read,
    Api(zrzur_core::ApiError),
}

impl AppState {
    /// The biggest attachment and the most files per message, from the
    /// instance's limits (`features.limits.default`), like the web's
    /// `limits().file_upload_size_limits.attachments`.
    pub fn attachment_limits(&self) -> (u64, usize) {
        let limits = self.config.as_ref().and_then(|c| c.features.get("limits")).and_then(|l| l.get("default"));
        let size = limits
            .and_then(|l| l.get("file_upload_size_limits"))
            .and_then(|f| f.get("attachments"))
            .and_then(|v| v.as_u64())
            .unwrap_or(20_000_000);
        let count = limits.and_then(|l| l.get("message_attachments")).and_then(|v| v.as_u64()).unwrap_or(10) as usize;
        (size, count)
    }

    /// Queues a message with files: the files upload one after the other
    /// (`POST {files}/attachments`), then the message goes out through the
    /// outbox with their ids.
    pub fn send_with_files(
        &mut self,
        channel: &str,
        content: &str,
        replies: Vec<(String, bool)>,
        files: Vec<OutgoingFile>,
        cx: &mut Context<Self>,
    ) {
        if files.is_empty() {
            self.send_message(channel, content, replies, cx);
            return;
        }
        let content = content.trim();
        // `@silent` (any case, then a space or nothing): web `takeSilentPrefix`
        let (content, silent) = zrzur_logic::text::silent::take_silent_prefix(Some(content));
        let content = content.as_str();
        let mut pending = Pending::new(channel, content);
        pending.replies = replies;
        pending.silent = silent;
        pending.status = Status::Sending;
        let nonce = pending.nonce.clone();
        self.outbox.push(pending);
        self.uploads.insert(nonce.clone(), UploadJob { files, ids: vec![], error: None });
        if let Some(s) = &self.socket {
            s.end_typing(channel);
        }
        self.run_upload(nonce, cx);
        cx.emit(StateEvent::Messages(channel.into()));
        cx.notify();
    }

    /// Uploads the files of a pending message that are not up yet.
    fn run_upload(&mut self, nonce: String, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        let base = self.config.as_ref().and_then(|c| c.files_url());
        let Some(job) = self.uploads.get_mut(&nonce) else { return };
        let Some(base) = base else {
            job.error = Some(zrzur_i18n::t("The file could not be uploaded. It may be too large.").into_owned());
            return;
        };
        let todo: Vec<OutgoingFile> = job.files[job.ids.len()..].to_vec();
        let channel = self.outbox.iter().find(|p| p.nonce == nonce).map(|p| p.channel.clone()).unwrap_or_default();
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            for file in todo {
                // discarded while uploading: stop
                if !matches!(this.read_with(cx, |this, _| this.uploads.contains_key(&nonce)), Ok(true)) {
                    return;
                }
                let (api, base) = (api.clone(), base.clone());
                let result = run(async move {
                    let bytes = match &file.source {
                        FileSource::Path(p) => std::sync::Arc::new(std::fs::read(p).map_err(|_| UploadError::Read)?),
                        FileSource::Bytes(b) => b.clone(),
                    };
                    api.upload(&base, "attachments", &file.name, &bytes, &file.content_type).await.map_err(UploadError::Api)
                })
                .await;
                let error = match result {
                    Ok(Ok(id)) => {
                        let alive = this.update(cx, |this, cx| {
                            if let Some(job) = this.uploads.get_mut(&nonce) {
                                job.ids.push(id);
                            }
                            cx.emit(StateEvent::Messages(channel.clone()));
                            cx.notify();
                        });
                        if alive.is_err() {
                            return;
                        }
                        continue;
                    }
                    Ok(Err(UploadError::Read)) => zrzur_i18n::t("That file can't be read.").into_owned(),
                    Ok(Err(UploadError::Api(e))) => {
                        log::warn!("upload failed: {e:?}");
                        if e.kind().is_some() {
                            crate::errors::error_text(&e)
                        } else {
                            zrzur_i18n::t("The file could not be uploaded. It may be too large.").into_owned()
                        }
                    }
                    Err(e) => e.to_string(),
                };
                let _ = this.update(cx, |this, cx| {
                    if let Some(job) = this.uploads.get_mut(&nonce) {
                        job.error = Some(error);
                    }
                    cx.emit(StateEvent::Messages(channel.clone()));
                    cx.notify();
                });
                return;
            }
            // every file is up: the message goes out like any other
            let _ = this.update(cx, |this, cx| {
                // discarded meanwhile: nothing to send
                let Some(job) = this.uploads.remove(&nonce) else { return };
                if let Some(p) = this.outbox.iter_mut().find(|p| p.nonce == nonce) {
                    p.attachments = job.ids;
                    p.status = Status::Unsent;
                }
                this.flush_outbox(cx);
                cx.emit(StateEvent::Messages(channel.clone()));
                cx.notify();
            });
        })
        .detach();
    }
}
