//! The app's state entity: the signed-in account, the core's store, where
//! the person is, and the work in flight. Screens read it and send it
//! commands; it runs network work on the core runtime and applies results.

use std::collections::HashMap;
use std::time::Duration;

use gpui::{AppContext, AsyncApp, Context, Entity, EventEmitter, WeakEntity};
use zrzur_core::gateway::GatewayEvent;
use zrzur_core::models as v0;
use zrzur_core::outbox::Pending;
use zrzur_core::session::{AppCore, CoreEvent, Failure};
use zrzur_core::{Api, InstanceConfig, Store};

use crate::session::{self, Accounts};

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
    ServerEvents {
        server: String,
        event: Option<String>,
    },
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
    ServerApplications {
        server: String,
        application: Option<String>,
    },
    /// (lane pages) `/server/:server/lobby` (ui/pages/lobby.rs)
    Lobby { server: String },
    /// (lane pages) `/developers/*`: bots and the docs (ui/pages/developers.rs)
    Developers { path: Vec<String> },
    /// (lane pages) `/browse/:page?` (ui/pages/browse.rs)
    Browse { page: Option<String> },
    /// (lane pages) `/video/:site?/:id?` (ui/pages/video.rs)
    Video {
        site: Option<String>,
        id: Option<String>,
    },
    /// (lane pages) `/e/:path`: an event's share link (ui/pages/event_links.rs)
    EventLink { path: String },
    /// (lane pages) `/e/join/:code`: an invitation to an event (ui/pages/event_links.rs)
    EventInvitation { code: String },
    /// (lane pagesx) `/connections/:service/return`: a linked account
    /// finishing after the service's sign-in page (ui/pages/service_return.rs)
    ConnectionReturn { service: String },
    /// (lane pagesx) `/t/:id`: a public tournament, read-only, for someone
    /// outside its server (ui/pages/tournaments/public.rs)
    PublicTournament { id: String },
    /// (lane dmove) `/discord-move`: "Move your server from Discord"
    /// (ui/discord_move/flow.rs)
    DiscordMove,
}

/// Which settings are open, and on which page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsTarget {
    User(String),
    Server {
        server: String,
        page: String,
    },
    /// A channel's (or a category's) settings (`ChannelSettings.tsx`).
    Channel {
        channel: String,
        page: String,
    },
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
    /// (lane core) A server event, after the store applied it: the views
    /// and modules that follow the socket subscribe to this
    /// (`crate::subscribers`).
    Gateway(std::sync::Arc<zrzur_core::types::EventV1>),
}

/// The GPUI side of the session: what the screens read every frame (the
/// store, where the person is) and thin wrappers over [`AppCore`], the
/// GPUI-free core in `zrzur_core::session` that owns the API client, the
/// socket, the outbox, the uploads and the accounts. Its events come back
/// through one task ([`AppState::on_core`]).
pub struct AppState {
    pub api_base: String,
    /// The server a new account signs in to: the one chosen on the sign-in
    /// page (or given at the start). An open account may be elsewhere.
    pub sign_in_api: String,
    /// The accounts on this computer (a copy of the core's).
    pub accounts: Accounts,
    /// The session's API client (a copy of the core's).
    pub api: Option<Api>,
    pub config: Option<InstanceConfig>,
    pub store: Store,
    pub phase: Phase,
    pub connection: Connection,
    pub route: Route,
    /// Last place per server, like the web's Layout store.
    pub last_channel: HashMap<String, String>,
    /// Messages on their way (a copy of the core's outbox).
    pub outbox: Vec<Pending>,
    pub loading_older: Option<String>,
    pub error: Option<String>,
    /// The session core (network, socket, outbox, uploads, accounts).
    pub core: AppCore,
    /// Interface text size in px (Appearance), kept on this device.
    pub text_size: f32,
    /// (G-194, G-195) the steps after signing in (username, age), shown on
    /// the sign-in page while one is open (`signin.rs`)
    pub signin: crate::signin::SignIn,
    /// Open settings (user or server), drawn over the whole window.
    pub settings: Option<SettingsTarget>,
    /// The local cache of the signed-in account (place, drafts, snapshot).
    cache: Option<zrzur_cache::Cache>,
    /// Files being uploaded for a pending message, by its nonce (a copy of
    /// the core's, errors in the person's language).
    pub uploads: HashMap<String, UploadJob>,
}

impl EventEmitter<StateEvent> for AppState {}

impl AppState {
    pub fn new(api_base: String, cx: &mut Context<Self>) -> Self {
        let (core, mut events) = AppCore::new(crate::platform::services::desktop());
        // the core's events, applied here in order (one task for the app's life)
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            while let Some(event) = events.recv().await {
                if this.update(cx, |this, cx| this.on_core(event, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        // (lane people) the one queue that asks for unknown people
        crate::ui::people::start(cx);
        let mut state = Self {
            sign_in_api: api_base.clone(),
            api_base,
            accounts: core.accounts(),
            core,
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
            cache: None,
            settings: None,
            uploads: HashMap::new(),
            text_size: session::load_text_size().unwrap_or(16.),
            signin: Default::default(),
        };
        state.resume_session(cx);
        // typing notices expire on their own: every 2 s while any shows,
        // asleep otherwise (a new notice wakes it)
        let mut woken = crate::wake::typing_or_wait();
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            use futures::StreamExt as _;
            loop {
                let busy = this
                    .read_with(cx, |this, _| {
                        this.store.typing.values().any(|u| !u.is_empty())
                    })
                    .unwrap_or(false);
                if busy {
                    cx.background_executor().timer(Duration::from_secs(2)).await;
                } else if woken.next().await.is_none() {
                    break;
                }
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
        let Some(token) = self.core.token_for(account.key()) else {
            self.phase = Phase::SignedOut;
            return;
        };
        // (secfix) a saved server address must be https (or this computer)
        if !zrzur_core::net_policy::api_url_allowed(&account.api) {
            log::warn!("accounts: a saved account's server address is not https; not opened");
            self.phase = Phase::SignedOut;
            return;
        }
        self.api_base = account.api.clone();
        // (lane accounts) its own settings and drafts, if it was left for
        // another account last time (an "Add an account" before a restart)
        if let Some(kept) = crate::accounts::take_kept(account.key()) {
            crate::logic::stores().lock().put_account(&kept);
        }
        self.start(token, cx);
    }

    // ----------------------------------------------------------- sign in

    /// Starts the client with a session token: config, socket, Ready (the
    /// core runs it; [`Self::on_core`] applies what comes back).
    fn start(&mut self, token: String, cx: &mut Context<Self>) {
        crate::startup::mark("session found, starting");
        // a kept session connects directly (the web's `LoginCached`)
        self.signin.reset();
        self.core.start(&self.api_base, &token);
        self.api = self.core.api();
        self.phase = Phase::Connecting;
        self.error = None;
        cx.notify();
    }

    /// One event of the core.
    fn on_core(&mut self, event: CoreEvent, cx: &mut Context<Self>) {
        match event {
            CoreEvent::Config(config) => {
                crate::startup::mark("config known");
                // custom emoji pictures in message text (ui/markdown.rs)
                crate::ui::markdown::set_files_url(config.files_url());
                self.config = Some(*config);
            }
            CoreEvent::StartFailed(f) => self.fail(failure_text(&f), cx),
            CoreEvent::Gateway(event) => {
                self.on_gateway(event, cx);
            }
            CoreEvent::Outbox { channel } => {
                self.sync_outbox();
                cx.emit(StateEvent::Messages(channel));
            }
            CoreEvent::Sent(message) => {
                let channel = message.channel.clone();
                self.store
                    .apply(zrzur_core::types::EventV1::Message(*message));
                cx.emit(StateEvent::Messages(channel));
            }
            CoreEvent::Page {
                channel,
                page,
                newest,
                before,
            } => {
                self.loading_older = None;
                // pruned while the page was on its way: it would leave a hole.
                // Scrolling up asks again from where the history starts now
                if !self.store.joins(&channel, before.as_deref()) {
                    log::debug!("an older page no longer joins its history: dropped");
                    cx.emit(StateEvent::OlderLoaded(channel));
                    return;
                }
                crate::ui::messages::load_failure::clear(&channel);
                let (messages, users, members) = match page {
                    v0::BulkMessageResponse::JustMessages(m) => (m, vec![], vec![]),
                    v0::BulkMessageResponse::MessagesAndUsers {
                        messages,
                        users,
                        members,
                    } => (messages, users, members.unwrap_or_default()),
                };
                self.store
                    .apply_page(&channel, messages, users, members, Self::PAGE, newest);
                cx.emit(if newest {
                    StateEvent::Messages(channel)
                } else {
                    StateEvent::OlderLoaded(channel)
                });
                if newest {
                    self.ack_current(cx);
                }
            }
            CoreEvent::PageFailed { channel, error } => {
                let older = self.loading_older.as_deref() == Some(channel.as_str())
                    && self.store.messages.contains_key(&channel);
                self.loading_older = None;
                // (lane people) a channel that is gone (404: a remembered
                // last channel, a deleted DM) is forgotten and left quietly,
                // as the web does; one we may not read (403) shows its own
                // empty state. Neither leaves a lasting "not found" line.
                match &error {
                    Failure::Api(e) if e.status() == Some(404) => {
                        log::warn!("messages of a channel that is gone: forgotten");
                        self.forget_channel(&channel, cx);
                    }
                    Failure::Api(e) if e.status() == Some(403) => {}
                    // (G-043) Messages.tsx: "Couldn't load messages." with
                    // "Try again" where the page is missing (was a passing
                    // error line, and the list stayed grey placeholders)
                    _ => {
                        log::warn!("a page of messages failed: {}", failure_text(&error));
                        use crate::ui::messages::load_failure::{Side, set};
                        set(&channel, if older { Side::Older } else { Side::Initial });
                        cx.notify();
                    }
                }
            }
            CoreEvent::User(user) => self.store.upsert_user(*user),
            CoreEvent::DmOpened(channel) => {
                let id = channel.id().to_owned();
                self.store.channels.insert(id.clone(), *channel);
                self.navigate(Route::Conversation(id), cx);
            }
            CoreEvent::Members(page) => self.store.apply_members(page),
            CoreEvent::MembersSynced { server, full, ok } => {
                self.store.end_member_sync(&server, full, ok)
            }
            CoreEvent::Error(f) => self.fail(failure_text(&f), cx),
        }
        cx.notify();
    }

    /// The core's outbox and uploads, copied for the screens.
    fn sync_outbox(&mut self) {
        let outbox = self.core.outbox();
        self.outbox = outbox.pending;
        self.uploads = outbox
            .uploads
            .into_iter()
            .map(|(nonce, job)| {
                let error = job.error.as_ref().map(upload_error_text);
                (
                    nonce,
                    UploadJob {
                        files: job.files,
                        ids: job.ids,
                        error,
                    },
                )
            })
            .collect();
    }

    fn fail(&mut self, message: String, cx: &mut Context<Self>) {
        self.error = Some(message.clone());
        cx.notify();
        // (lane people) the error line goes by itself after a while, like a
        // toast (a newer error keeps its own time)
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(8))
                .await;
            let _ = this.update(cx, |s, cx| {
                if s.error.as_deref() == Some(message.as_str()) {
                    s.error = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// (secfix) The name the open account is kept under on this device
    /// (`Account::key`: credential store, cache file, cache key). The
    /// current saved account when it is the open user, else computed from
    /// the server address and the user id.
    pub fn open_account_key(&self) -> Option<String> {
        let me = self.store.me.as_deref()?;
        match self.accounts.current() {
            Some(a)
                if a.user_id == me
                    && zrzur_core::accounts::origin_of(&a.api)
                        == zrzur_core::accounts::origin_of(&self.api_base) =>
            {
                Some(a.key().to_owned())
            }
            _ => Some(zrzur_core::accounts::account_key(&self.api_base, me)),
        }
    }

    /// Called by the sign-in screen after a successful login.
    pub fn signed_in(&mut self, session: v0::Session, cx: &mut Context<Self>) {
        // accounts dropped past the limit: their local cache (with what they
        // kept) and its key go too
        for old in self.core.remember(&self.api_base, &session) {
            session::wipe_local_account(old.key());
        }
        self.accounts = self.core.accounts();
        self.store = Store::new();
        // (lane accounts) an account signed in again gets back what it kept
        let key = zrzur_core::accounts::account_key(&self.api_base, &session.user_id);
        if let Some(kept) = crate::accounts::take_kept(&key) {
            crate::logic::stores().lock().put_account(&kept);
        }
        // (G-194) a new sign-in (`LoginUncached`) first asks whether the
        // account is set up: no socket before `/onboard/hello` answered
        // (a new account has no user yet, the socket would refuse it)
        self.core.set_session(&self.api_base, &session.token);
        let effect = self.signin.begin();
        self.signin_effect(effect, cx);
        cx.notify();
    }

    // ------------------------------------------ (G-194, G-195) sign-in steps

    /// Something happened on the steps after signing in (`signin.rs`):
    /// carries out what comes next.
    pub fn signin_event(&mut self, event: crate::signin::Event, cx: &mut Context<Self>) {
        // the retry jitter (`Math.random()`): enough from the clock
        let random = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| f64::from(d.subsec_nanos() % 1000) / 1000.)
            .unwrap_or(0.5);
        let effect = self.signin.on(event, random);
        self.signin_effect(effect, cx);
        cx.notify();
    }

    fn signin_effect(&mut self, effect: crate::signin::Effect, cx: &mut Context<Self>) {
        use crate::signin::{Effect, Event};
        match effect {
            Effect::Nothing => {}
            Effect::Hello {
                token, after_ms, ..
            } => {
                let Some(api) = self.core.api() else { return };
                cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
                    if after_ms > 0 {
                        cx.background_executor()
                            .timer(Duration::from_millis(after_ms))
                            .await;
                    }
                    let answer =
                        match crate::runtime::run(async move { api.onboard_hello().await }).await {
                            // `({ onboarding }) => if (onboarding)`
                            Ok(Ok(v)) => Ok(v
                                .get("onboarding")
                                .and_then(serde_json::Value::as_bool)
                                .unwrap_or(false)),
                            _ => Err(()),
                        };
                    let _ = this.update(cx, |s, cx| {
                        s.signin_event(Event::Hello { token, answer }, cx)
                    });
                })
                .detach();
            }
            Effect::Connect => {
                self.core.connect();
                self.api = self.core.api();
                self.phase = Phase::Connecting;
                self.connection = Connection::Connecting(0);
                self.error = None;
            }
            // the age step waits with the session kept, the socket closed
            // (it would only be refused again)
            Effect::Disconnect => {
                self.core.disconnect();
                self.store = Store::new();
                self.phase = Phase::SignedOut;
            }
            Effect::SignOut => self.sign_out(cx),
        }
    }

    pub fn sign_out(&mut self, cx: &mut Context<Self>) {
        crate::voice::leave(cx);
        // (lane accounts) a lane's development token is shared: never ended
        if self.accounts.current().is_some_and(crate::accounts::is_dev) {
            self.core.stop();
        } else {
            self.core.sign_out();
        }
        self.drop_session(cx);
        crate::ui::interactions::forget_account(cx);
        // (lane accounts) another account is signed in here: open it instead
        // of the sign-in page (the web's `logout`)
        self.open_next_account(cx);
    }

    /// (lane accounts) Opens the first other account signed in here, after
    /// the open one ended. False when there is none.
    fn open_next_account(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(next) = self.accounts.ordered().first().map(|a| a.key().to_owned()) else {
            return false;
        };
        let Some(token) = self.core.token_for(&next) else {
            return false;
        };
        self.open_account(&next, token, cx);
        true
    }

    /// (lane dlgsrv, SwitchAccounts) Leaves the open account without
    /// signing it out: socket stopped, its cache kept, everything on screen
    /// cleared.
    fn leave_account(&mut self, cx: &mut Context<Self>) {
        crate::voice::leave(cx);
        // (lane accounts) settings still waiting go to the server first
        // (`state.sync.save`), then its synced settings and drafts are taken
        // out of the stores into its own encrypted cache (`exportAccount`,
        // `account-drafts:<user>`), and the next account starts from defaults
        let payload = crate::logic::stores().lock().take_sync_payload();
        if let (Some((body, ts)), Some(api)) = (payload, self.api.clone()) {
            crate::runtime::runtime().spawn(async move {
                let _ = api.set_settings(&body, Some(ts)).await;
            });
        }
        let kept = crate::logic::stores().lock().take_account();
        self.set_cached_value(crate::accounts::KEPT, Some(&kept));
        self.core.stop();
        self.reset_account_state();
        crate::accounts::close_open_parts(cx);
        // the bots' private answers were this account's alone (`forgetStoredEphemeral`)
        crate::ui::interactions::forget_account(cx);
    }

    /// (lane accounts) Nothing of the account left stays in memory: its
    /// store, cache, places, outbox copy and the UI's own per-account parts.
    fn reset_account_state(&mut self) {
        crate::logic::stores().lock().detach_private();
        self.cache = None;
        self.api = None;
        self.store = Store::new();
        self.sync_outbox();
        self.route = Route::Friends;
        self.settings = None;
        self.last_channel.clear();
        self.loading_older = None;
        self.error = None;
        self.connection = Connection::Connecting(0);
        crate::accounts::forget_ui();
    }

    /// (lane accounts) Makes a saved account the open one with its own
    /// settings and drafts back, and starts it (the web's `openAccount`).
    fn open_account(&mut self, user_id: &str, token: String, cx: &mut Context<Self>) {
        // (secfix) `user_id` is the account's key (`Account::key`: the user
        // id on the default server, server and user elsewhere)
        // (secfix) a saved server address must be https (or this computer)
        if !self
            .accounts
            .get(user_id)
            .is_none_or(|a| zrzur_core::net_policy::api_url_allowed(&a.api))
        {
            log::warn!("accounts: a saved account's server address is not https; not opened");
            return;
        }
        let Some(account) = self.core.select_account(user_id) else {
            return;
        };
        if let Some(kept) = crate::accounts::take_kept(user_id) {
            crate::logic::stores().lock().put_account(&kept);
        }
        self.accounts = self.core.accounts();
        self.api_base = account.api;
        self.start(token, cx);
    }

    /// (lane dlgsrv, SwitchAccounts) Opens another account signed in on
    /// this device (the web's `switchAccount`).
    pub fn switch_account(&mut self, user_id: &str, cx: &mut Context<Self>) {
        if self.accounts.get(user_id).is_none() {
            return;
        }
        let Some(token) = self.core.token_for(user_id) else {
            return;
        };
        self.leave_account(cx);
        self.open_account(user_id, token, cx);
    }

    /// The person chose the server to sign in to (`ui/login_server.rs`, the
    /// only caller: no link and no server answer sets it).
    pub fn choose_server(&mut self, api: &str, cx: &mut Context<Self>) {
        if self.phase != Phase::SignedOut {
            return;
        }
        session::approve_server(api);
        session::save_sign_in_server(api);
        self.api_base = api.to_owned();
        self.sign_in_api = api.to_owned();
        cx.notify();
    }

    /// (lane accounts) "Back to {name}" on the sign-in page: open an account
    /// already signed in here (the web's `returnToAccount`).
    pub fn return_to_account(&mut self, user_id: &str, cx: &mut Context<Self>) {
        if self.phase != Phase::SignedOut {
            return;
        }
        let Some(token) = self.core.token_for(user_id) else {
            return;
        };
        self.open_account(user_id, token, cx);
    }

    /// (lane dlgsrv, SwitchAccounts) The sign-in screen for one more
    /// account; the open one stays signed in (the web's `addAccount`).
    pub fn add_account(&mut self, cx: &mut Context<Self>) {
        if !self.accounts.can_add() {
            return;
        }
        self.leave_account(cx);
        self.api_base = self.sign_in_api.clone();
        self.phase = Phase::SignedOut;
        cx.notify();
    }

    /// (lane accounts) Remembers how the open account looks in the account
    /// list (the web's `describeActive` on Ready).
    fn describe_open_account(&mut self) {
        let Some(me) = self.store.me.clone() else {
            return;
        };
        // debug builds: `ZRZUR_DEV_REMEMBER=1` keeps a lane's development
        // token as an account here (multi-account checks); never in release
        #[cfg(debug_assertions)]
        if std::env::var("ZRZUR_DEV_REMEMBER").is_ok_and(|v| v == "1")
            && !self.accounts.list.iter().any(|a| a.user_id == me)
            && let Ok(token) = std::env::var("ZRZUR_DEV_TOKEN")
            && let Ok(dev) = serde_json::from_value::<v0::Session>(serde_json::json!({
                "_id": "dev", "user_id": me, "token": token, "name": "dev", "last_seen": "2026-12-15T00:00:00Z"
            }))
        {
            for old in self.core.remember(&self.api_base, &dev) {
                session::wipe_local_account(old.key());
            }
        }
        let Some(user) = self.store.user(&me) else {
            return;
        };
        let name = user
            .display_name
            .clone()
            .unwrap_or_else(|| user.username.clone());
        let username = user.username.clone();
        let avatar = crate::ui::avatar::user_avatar(self, &me, None);
        let key = self.open_account_key().unwrap_or(me);
        self.core
            .describe_account(&key, &name, &username, avatar.as_deref());
        self.accounts = self.core.accounts();
    }

    /// (lane dlgsrv, SwitchAccounts) Logs out of an account that is signed
    /// in on this device but not open (the web's `logoutSavedAccount`).
    pub fn log_out_saved(&mut self, user_id: &str, cx: &mut Context<Self>) {
        // (lane accounts) a lane's development token is shared: never ended
        if self
            .accounts
            .get(user_id)
            .is_some_and(crate::accounts::is_dev)
        {
            self.core.forget_account(user_id, true);
        } else {
            self.core.log_out_saved(user_id);
        }
        // its local cache and the key that opens it go too
        let _ = zrzur_cache::Cache::wipe_account(&session::data_dir().join("cache"), user_id);
        session::delete_cache_key(user_id);
        self.accounts = self.core.accounts();
        cx.notify();
    }

    fn drop_session(&mut self, cx: &mut Context<Self>) {
        self.core.stop();
        // (lane accounts) nothing the account set or was writing stays for
        // the next one (synced settings back to defaults, drafts gone)
        crate::logic::stores().lock().forget_open_account();
        // its cache is wiped below: the drafts' handle on it closes first
        crate::logic::stores().lock().detach_private();
        let open = self.open_account_key();
        let gone = self.accounts.current().map(|a| a.key().to_owned());
        if let Some(a) = &gone {
            self.core.forget_account(a, false);
        }
        self.accounts = self.core.accounts();
        if let Some(cache) = self.cache.take() {
            let _ = cache.wipe();
        }
        if let Some(key) = open.or(gone) {
            session::delete_cache_key(&key);
        }
        self.last_channel.clear();
        crate::accounts::forget_ui();
        crate::accounts::close_open_parts(cx);
        self.api = None;
        self.store = Store::new();
        self.sync_outbox();
        self.route = Route::Friends;
        self.phase = Phase::SignedOut;
        cx.notify();
    }

    // ------------------------------------------------------------ events

    /// Applies one socket event. False stops the event loop.
    fn on_gateway(&mut self, event: GatewayEvent, cx: &mut Context<Self>) -> bool {
        // (G-195) the server refuses the session until the account has a
        // month and year of birth (`AgeNotDeclared`): asked on the sign-in
        // page, before anything else loads (the web's `AgeMissing`)
        if let GatewayEvent::Event(e) = &event
            && crate::signin::server_error_type(e).as_deref() == Some("AgeNotDeclared")
        {
            self.signin_event(crate::signin::Event::AgeMissing, cx);
            return false;
        }
        match event {
            GatewayEvent::Connecting(n) => self.connection = Connection::Connecting(n),
            GatewayEvent::Disconnected { retry_in, .. } => {
                self.connection = Connection::Offline { retry_in }
            }
            // (the core sends what waits in the outbox on Resumed and Ready)
            GatewayEvent::Resumed => self.connection = Connection::Online,
            GatewayEvent::LoggedOut => {
                self.drop_session(cx);
                // (lane wiring) another account is signed in here: open it,
                // and say this session ended elsewhere (`SignedOutModal`)
                if self.open_next_account(cx) {
                    crate::ui::SIGNED_OUT_NOTICE.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                return false;
            }
            GatewayEvent::Event(e) => {
                // (lane motion) a removed message in the open channel fades
                // out first (Messages.tsx, area "messages" exit), then goes
                if let zrzur_core::types::EventV1::MessageDelete { id, channel } = e.as_ref()
                    && self.current_channel().as_deref() == Some(channel.as_str())
                    && let Some(ms) = crate::ui::kit::presence::leave_first(id, cx)
                {
                    let later = GatewayEvent::Event(e.clone());
                    cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
                        cx.background_executor()
                            .timer(Duration::from_millis(ms))
                            .await;
                        let _ = this.update(cx, |this, cx| this.on_gateway(later, cx));
                    })
                    .detach();
                    cx.notify();
                    return true;
                }
                if let zrzur_core::types::EventV1::Message(m) = e.as_ref() {
                    // (lane motion) someone else's message rises in (Messages.tsx)
                    if self.store.me.as_deref() != Some(m.author.as_str()) {
                        crate::ui::kit::presence::mark_arrival(&m.id);
                    }
                    let focused = cx.active_window().is_some();
                    let open = self.current_channel();
                    if let Some((title, body)) = crate::logic::notifications::for_message(
                        &self.store,
                        m,
                        open.as_deref(),
                        focused,
                        true,
                        cx,
                    ) {
                        // (lane overlay) also over the game for a few seconds
                        crate::overlay::note(
                            title.clone(),
                            body.clone(),
                            m.author.clone(),
                            m.channel.clone(),
                            cx,
                        );
                        // (lane parity) click opens it, reply, picture, taskbar flash
                        crate::parity::toast::show(self, title, body, m);
                    }
                }
                // (lane core) the modules that follow the socket (overlay activity,
                // calls ringing, live profiles, Ask to Join, soundboard, bot
                // interactions) get it after the store: `crate::subscribers`
                let shared = std::sync::Arc::new((*e).clone());
                // (settings changed on another device: the core applies them to
                // the stores, SyncWorker REMOTE->LOCAL)
                let typing = matches!(*e, zrzur_core::types::EventV1::ChannelStartTyping { .. });
                // the channel on screen, if this may take it away
                let shown = match e.as_ref() {
                    zrzur_core::types::EventV1::ChannelDelete { id }
                    | zrzur_core::types::EventV1::ChannelGroupLeave { id, .. }
                        if self.current_channel().as_deref() == Some(id.as_str())
                            && self.store.channels.contains_key(id) =>
                    {
                        Some(id.clone())
                    }
                    _ => None,
                };
                let changes = self.store.apply(*e);
                if typing {
                    crate::wake::started();
                }
                // (lane functest) the open server went away for us (kicked,
                // banned, deleted, left on another device): away from it, as
                // the web's `ServerHome.tsx` (`!server()` -> "/") does
                // (was: the dead channel stayed open, loading for ever)
                if changes.servers
                    && let Some(server) = self.current_server().map(str::to_owned)
                    && !self.store.servers.contains_key(&server)
                {
                    self.navigate(Route::Friends, cx);
                }
                // the same for one channel or group: someone else deleted it, or
                // we lost it (it stayed open, loading for ever, and the
                // placeholders kept most of a core busy)
                if shown.is_some_and(|id| !self.store.channels.contains_key(&id)) {
                    match self.current_server().map(str::to_owned) {
                        Some(server) if self.store.servers.contains_key(&server) => {
                            self.last_channel.remove(&server);
                            self.open_server(&server, cx);
                        }
                        Some(_) => {}
                        None => {
                            self.navigate(Route::Friends, cx);
                        }
                    }
                }
                if changes.all {
                    self.connection = Connection::Online;
                    if self.phase != Phase::Ready {
                        self.phase = Phase::Ready;
                        self.open_cache();
                        self.describe_open_account();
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
                        // (synced settings: the core fetches them on this Ready and
                        // sends what changes here, zrzur_core::session)
                    }
                    if let Some(c) = self.current_channel() {
                        self.load_messages(c, cx);
                    }
                }
                cx.emit(StateEvent::Gateway(shared));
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

    /// (privacy lane) A small value in this account's local cache, which is
    /// encrypted at rest; `None` without a cache.
    pub fn cached_value<T: serde::de::DeserializeOwned>(&self, key: &str) -> Option<T> {
        self.cache.as_ref()?.get_value(key).ok()?
    }

    /// (privacy lane) Keeps (`Some`) or removes (`None`) a value in the
    /// encrypted local cache. Returns false when there is no cache.
    pub fn set_cached_value<T: serde::Serialize + ?Sized>(
        &mut self,
        key: &str,
        value: Option<&T>,
    ) -> bool {
        let Some(cache) = self.cache.as_mut() else {
            return false;
        };
        match value {
            Some(v) => cache.set_value(key, v).is_ok(),
            None => cache.remove_value(key).is_ok(),
        }
    }

    /// Opens this account's local cache and returns to the last place.
    /// (security M1) Saves the chats known to be encrypted when that changed
    pub fn save_known_encrypted(&mut self) {
        if !zrzur_core::known_encrypted::take_changed() {
            return;
        }
        if let Some(cache) = &mut self.cache {
            let _ = cache.set_value("known_encrypted", &zrzur_core::known_encrypted::all());
        }
    }

    fn open_cache(&mut self) {
        // another account's list never carries over
        zrzur_core::known_encrypted::clear();
        // (secfix) the cache file and its key are the account's (server and
        // user), not the bare user id another server could also answer with
        let Some(me) = self.open_account_key() else {
            return;
        };
        let dir = session::data_dir().join("cache");
        if let Err(e) = std::fs::create_dir_all(&dir) {
            log::warn!("cache folder: {e}");
            return;
        }
        // encrypted at rest (privacy lane): the key lives in the credential
        // store; without one there is no cache, never a plain one
        let started = std::time::Instant::now();
        let Some((key, fresh)) = session::cache_key(&me) else {
            log::warn!("cache: no key in the credential store, running without a local cache");
            return;
        };
        if fresh {
            // an older cache (plain, or under a lost key) cannot be read: drop it
            let _ = zrzur_cache::Cache::wipe_account(&dir, &me);
        }
        let cipher = Box::new(zrzur_cache::XChaCha::new(&key));
        let opened =
            zrzur_cache::Cache::open_with(&dir, &me, zrzur_cache::Options::default(), cipher);
        log::info!("cache: key and open took {:?}", started.elapsed());
        match opened {
            Ok(cache) => {
                if let Ok(Some(route)) = cache.get_value::<Route>("route") {
                    self.route = route;
                }
                if let Ok(Some(last)) = cache.get_value::<HashMap<String, String>>("last_channel") {
                    self.last_channel = last;
                }
                // (security M1) the chats this account knows to be encrypted
                zrzur_core::known_encrypted::load(
                    cache
                        .get_value::<Vec<String>>("known_encrypted")
                        .ok()
                        .flatten()
                        .unwrap_or_default(),
                );
                // (secfix) drafts and unsent messages are saved only here, in
                // this account's encrypted cache (a handle of its own)
                let own = zrzur_cache::Cache::open_with(
                    &dir,
                    &me,
                    zrzur_cache::Options::default(),
                    Box::new(zrzur_cache::XChaCha::new(&key)),
                );
                if let Ok(own) = own {
                    let own = parking_lot::Mutex::new(own);
                    crate::logic::stores().lock().attach_private(
                        Box::new(move |k, v| {
                            own.lock().set_value(&format!("store:{k}"), v).is_ok()
                        }),
                        |k| {
                            cache
                                .get_value::<serde_json::Value>(&format!("store:{k}"))
                                .ok()
                                .flatten()
                        },
                    );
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
            Route::ServerTournaments { server, .. }
            | Route::ServerApplications { server, .. }
            | Route::Lobby { server } => self.store.servers.contains_key(server),
            Route::Leagues { .. }
            | Route::Designs { .. }
            | Route::Developers { .. }
            | Route::Browse { .. }
            | Route::Video { .. } => true,
            Route::EventLink { .. } | Route::EventInvitation { .. } => true,
            // nothing to finish after a restart
            Route::ConnectionReturn { .. } => false,
            Route::PublicTournament { .. } => true,
            Route::DiscordMove => true,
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
            Route::ServerTournaments { server, .. }
            | Route::ServerApplications { server, .. }
            | Route::Lobby { server } => Some(server),
            _ => None,
        }
    }

    /// (lane features) `GET /channels/:id` for a group, into the store.
    pub fn refresh_group(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let got = crate::runtime::run(async move { api.channel(&id).await }).await;
            if let Ok(Ok(c @ v0::Channel::Group { .. })) = got {
                let _ = this.update(cx, |s, cx| {
                    let key = c.id().to_owned();
                    s.store.channels.insert(key, c);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn navigate(&mut self, route: Route, cx: &mut Context<Self>) {
        // (lane screens) a channel already on screen in another pane: that
        // pane takes the focus and flashes (ui/screens/unique.rs)
        if !crate::ui::tabs::driving() && crate::ui::screens::unique::claim(&self.route, &route, cx)
        {
            cx.notify();
            return;
        }
        // (lane voicex) split view with the side focused: the side tab goes there
        if crate::ui::tabs::divert(&route) {
            cx.notify();
            return;
        }
        if let Route::Channel { server, channel } = &route {
            self.last_channel.insert(server.clone(), channel.clone());
        }
        // (lane parity) back and forward (Alt+Left/Right, the mouse's side buttons)
        crate::parity::history::record(&self.route, &route);
        self.route = route;
        // (0058, test builds) `ZRZUR_KEEP_PLACE`: a test run moves around
        // without changing where the app opens next or its recent places
        if !keep_place() {
            // recent places for the quick switcher (Ctrl+K)
            crate::ui::modals::switcher::note_place(self.store.me.as_deref(), &self.route);
            if let Some(cache) = &mut self.cache {
                let _ = cache.set_value("route", &self.route);
                let _ = cache.set_value("last_channel", &self.last_channel);
            }
        }
        self.save_known_encrypted();
        if let Some(c) = self.current_channel() {
            self.sync_members_for(&c);
            self.load_messages(c, cx);
        } else {
            // a page with no channel (Home, Designs, Discover): no channel is
            // on screen, so each keeps only its newest messages
            self.trim_hidden_channels();
        }
        // (lane features) a group is read again when it opens, so its
        // members match the server's (a missed join/leave event)
        if let Route::Conversation(id) = &self.route
            && matches!(self.store.channels.get(id), Some(v0::Channel::Group { .. }))
        {
            self.refresh_group(id.clone(), cx);
        }
        cx.notify();
    }

    /// (members) The member list load `channel`'s server still needs:
    /// (server, online only). TextChannel.tsx `syncMembers(isLargeServer)`.
    pub fn member_sync_wanted(&self, channel: &str) -> Option<(String, bool)> {
        let Some(v0::Channel::TextChannel { server, .. }) = self.store.channels.get(channel) else {
            return None;
        };
        // largeServer.ts: above 1000 members only the online ones load
        let large = self
            .store
            .servers
            .get(server)
            .is_some_and(|s| s.approximate_member_count > 1000);
        self.store
            .needs_member_sync(server, large)
            .then(|| (server.clone(), large))
    }

    /// (members) Loads the member list of `channel`'s server once per
    /// connection (Ready starts it over), as the web does on opening a channel.
    pub fn sync_members_for(&mut self, channel: &str) {
        if let Some((server, large)) = self.member_sync_wanted(channel)
            && self.store.begin_member_sync(&server, large)
        {
            self.core.sync_members(&server, large);
        }
    }

    /// Opens a server at its last channel, else its first text channel.
    pub fn open_server(&mut self, server: &str, cx: &mut Context<Self>) {
        // (lane screens) phones: a server picked shows its channel list first
        crate::ui::screens::server_picked();
        let channel = self
            .last_channel
            .get(server)
            .filter(|c| self.store.channels.contains_key(*c))
            .cloned()
            .or_else(|| self.first_text_channel(server));
        let route = match channel {
            Some(channel) => Route::Channel {
                server: server.into(),
                channel,
            },
            None => Route::Server(server.into()),
        };
        self.navigate(route, cx);
        self.core.subscribe(server);
    }

    /// (lane overlay) Sends one message on the socket, if connected
    /// (`SetActivity` from overlay/activity.rs).
    pub fn socket_send(&self, message: zrzur_core::types::ClientMessage) {
        self.core.socket_send(message);
    }

    pub fn first_text_channel(&self, server: &str) -> Option<String> {
        let s = self.store.servers.get(server)?;
        self.store
            .server_layout(s)
            .into_iter()
            .flat_map(|(_, list)| list)
            .find(|id| {
                matches!(
                    self.store.channels.get(id),
                    Some(v0::Channel::TextChannel { .. })
                )
            })
    }

    // ----------------------------------------------------------- messages

    /// (0058 A6) The window out of sight (minimised, in the tray): channels
    /// not on screen let their messages go (they load again when opened, as
    /// those past the last `KEEP_CHANNELS` already do); the one on screen
    /// keeps its newest, back to the one being read.
    pub fn release_hidden(&mut self) {
        let main = self.current_channel();
        let shown = |id: &str| main.as_deref() == Some(id) || on_screen(id);
        self.store.messages.retain(|id, _| shown(id));
        for (id, list) in self.store.messages.iter_mut() {
            prune_hidden(id, list);
        }
        self.store.messages.shrink_to_fit();
    }

    /// Every channel keeps only its newest `KEEP_HIDDEN` messages: none is on
    /// screen (a page such as Home or Designs is).
    fn trim_hidden_channels(&mut self) {
        for (id, list) in self.store.messages.iter_mut() {
            if !on_screen(id) {
                prune_hidden(id, list);
            }
        }
    }

    /// The web's message pruner: channels not on screen keep their newest
    /// `KEEP_HIDDEN` messages, and only the last `KEEP_CHANNELS` channels
    /// opened keep any (a dropped one loads again when opened). Before
    /// 27.0.1 every message of every channel visited stayed in memory.
    fn trim_message_history(&mut self, opening: &str) {
        const KEEP_CHANNELS: usize = 20;
        let recent = {
            let mut recent = RECENT_CHANNELS.lock().unwrap_or_else(|e| e.into_inner());
            recent.retain(|c| c != opening);
            recent.push_front(opening.to_string());
            recent.truncate(KEEP_CHANNELS);
            recent.clone()
        };
        // the main view's channel, when a side view opens another one
        let main = self.current_channel();
        let shown = |id: &str| id == opening || main.as_deref() == Some(id) || on_screen(id);
        self.store
            .messages
            .retain(|id, _| recent.contains(id) || shown(id));
        for (id, list) in self.store.messages.iter_mut() {
            if !shown(id) {
                prune_hidden(id, list);
            }
        }
    }

    pub const PAGE: usize = zrzur_core::session::PAGE;

    /// Fetches the newest page when the channel is not live in the store.
    pub fn load_messages(&mut self, channel: String, cx: &mut Context<Self>) {
        self.trim_message_history(&channel);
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
        let Some(list) = self.store.messages.get(&channel) else {
            return;
        };
        if list.reached_start || self.loading_older.as_deref() == Some(channel.as_str()) {
            return;
        }
        let before = list.oldest().map(str::to_owned);
        self.loading_older = Some(channel.clone());
        self.fetch_page(channel, before, cx);
    }

    fn fetch_page(&mut self, channel: String, before: Option<String>, _cx: &mut Context<Self>) {
        self.core.fetch_page(&channel, before);
    }

    /// Marks the open channel read up to its newest message.
    pub fn ack_current(&mut self, _cx: &mut Context<Self>) {
        let Some(channel) = self.current_channel() else {
            return;
        };
        let Some(newest) = self
            .store
            .messages
            .get(&channel)
            .and_then(|l| l.newest())
            .map(str::to_owned)
        else {
            return;
        };
        // NewMessages: the last read mark as the channel opened (messages/bars.rs)
        crate::ui::messages::bars::note_last_read(
            &channel,
            self.store.is_unread(&channel),
            self.store
                .unreads
                .get(&channel)
                .and_then(|u| u.last_id.clone()),
            _cx,
        );
        if !self.store.is_unread(&channel) && self.store.mention_count(&channel) == 0 {
            return;
        }
        // (perf, test builds) a test run looks at channels without marking them read
        if keep_place() {
            return;
        }
        self.store.mark_read(&channel, &newest);
        self.core.ack(&channel, &newest);
    }

    // -------------------------------------------------------------- send

    /// Queues a message and sends it (the web's outbox, in the core).
    pub fn send_message(
        &mut self,
        channel: &str,
        content: &str,
        replies: Vec<(String, bool)>,
        cx: &mut Context<Self>,
    ) {
        if !self.core.send(channel, content, replies) {
            return;
        }
        self.sync_outbox();
        cx.emit(StateEvent::Messages(channel.into()));
        cx.notify();
    }

    pub fn retry(&mut self, nonce: &str, cx: &mut Context<Self>) {
        self.core.retry(nonce);
        self.sync_outbox();
        cx.notify();
    }

    pub fn discard(&mut self, nonce: &str, cx: &mut Context<Self>) {
        self.core.discard(nonce);
        self.sync_outbox();
        cx.notify();
    }

    /// Pending messages of a channel, oldest first.
    pub fn pending_in(&self, channel: &str) -> impl Iterator<Item = &Pending> {
        self.outbox.iter().filter(move |p| p.channel == channel)
    }

    // ------------------------------------------------------------ typing

    pub fn typing(&mut self, channel: &str) {
        // (perf, test builds) nor tells anyone that it types
        if keep_place() {
            return;
        }
        self.core.begin_typing(channel);
    }

    // ------------------------------------------------------- reactions

    pub fn toggle_reaction(
        &mut self,
        channel: &str,
        message: &str,
        emoji: &str,
        _cx: &mut Context<Self>,
    ) {
        let me = self.store.me.clone().unwrap_or_default();
        let reacted = self
            .store
            .messages
            .get(channel)
            .and_then(|l| l.by_id.get(message))
            .and_then(|m| m.reactions.get(emoji))
            .is_some_and(|set| set.contains(&me));
        self.core.react(channel, message, emoji, !reacted);
    }

    pub fn delete_message(&mut self, channel: &str, message: &str, _cx: &mut Context<Self>) {
        self.core.delete_message(channel, message);
    }

    pub fn edit_message(
        &mut self,
        channel: &str,
        message: &str,
        content: &str,
        _cx: &mut Context<Self>,
    ) {
        self.core.edit_message(channel, message, content);
    }

    /// Friend and block actions (the web's user context menu).
    pub fn relation(&mut self, action: Relation, user: &str, _cx: &mut Context<Self>) {
        self.core.relation(action, user);
    }

    /// Opens (or creates) the direct message with someone and goes there
    /// (when [`CoreEvent::DmOpened`] comes back).
    pub fn open_dm(&mut self, user: &str, _cx: &mut Context<Self>) {
        self.core.open_dm(user);
    }

    /// Hands a development command to the views (debug builds only).
    #[cfg(debug_assertions)]
    pub fn dev(&mut self, command: DevCommand, cx: &mut Context<Self>) {
        match command.name.as_str() {
            "settings" => {
                let page = if command.arg.is_empty() {
                    "account".to_owned()
                } else {
                    command.arg.clone()
                };
                self.open_settings(SettingsTarget::User(page), cx);
            }
            "server-settings" => {
                let mut it = command.arg.split_whitespace();
                if let Some(server) = it.next() {
                    // `.`: the server on screen
                    let server = match &self.route {
                        Route::Channel { server: on, .. } if server == "." => on.clone(),
                        _ => server.to_owned(),
                    };
                    let page = it.next().unwrap_or("overview").to_owned();
                    self.open_settings(SettingsTarget::Server { server, page }, cx);
                }
            }
            "channel-settings" => {
                let mut it = command.arg.split_whitespace();
                if let Some(channel) = it.next() {
                    let page = it.next().unwrap_or("overview").to_owned();
                    self.open_settings(
                        SettingsTarget::Channel {
                            channel: channel.to_owned(),
                            page,
                        },
                        cx,
                    );
                }
            }
            "close" => self.close_settings(cx),
            // (lane core) checks of the core's actions on the local stack
            "core-open" => {
                let mut ids: Vec<String> = self.store.servers.keys().cloned().collect();
                ids.sort();
                if let Some(id) = ids.first() {
                    self.open_server(id, cx);
                }
            }
            "core-react" | "core-edit" | "core-delete" => {
                let Some(c) = self.current_channel() else {
                    return;
                };
                let me = self.store.me.clone();
                let mine = self
                    .store
                    .messages
                    .get(&c)
                    .and_then(|l| {
                        l.by_id
                            .values()
                            .rev()
                            .find(|m| Some(&m.author) == me.as_ref())
                    })
                    .map(|m| m.id.clone());
                let Some(m) = mine else { return };
                match command.name.as_str() {
                    "core-react" => {
                        let emoji = if command.arg.is_empty() {
                            "\u{1F44D}".to_owned()
                        } else {
                            command.arg.clone()
                        };
                        self.toggle_reaction(&c, &m, &emoji, cx)
                    }
                    "core-edit" => self.edit_message(&c, &m, &command.arg, cx),
                    _ => self.delete_message(&c, &m, cx),
                }
            }
            // (lane core) `core-room <voice channel name>`: makes it a room
            // maker, asks for your room and joins it; `core-room-off <name>`
            // makes it a plain voice channel again
            "core-room" | "core-room-off" => {
                let name = command.arg.trim().to_owned();
                let Some(api) = self.api.clone() else { return };
                let found = self.store.channels.iter().find_map(|(id, c)| match c {
                    v0::Channel::TextChannel {
                        name: n, server, ..
                    } if *n == name => Some((server.clone(), id.clone())),
                    _ => None,
                });
                let Some((server, maker)) = found else { return };
                let off = command.name == "core-room-off";
                cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
                    let made = crate::runtime::run(async move {
                        api.edit_channel_json(
                            &maker,
                            &serde_json::json!({ "voice": { "maker": !off } }),
                        )
                        .await?;
                        if off {
                            return Ok::<_, zrzur_core::ApiError>(None);
                        }
                        api.make_room_as::<serde_json::Value>(&maker)
                            .await
                            .map(Some)
                    })
                    .await;
                    let room = match made {
                        Ok(Ok(Some(room))) => room["_id"].as_str().map(str::to_owned),
                        Ok(Err(e)) => {
                            log::warn!("core-room: {e}");
                            None
                        }
                        _ => None,
                    };
                    if let Some(room) = room {
                        let _ = this.update(cx, |s, cx| {
                            s.navigate(
                                Route::Channel {
                                    server,
                                    channel: room.clone(),
                                },
                                cx,
                            )
                        });
                        // joined outside the update: `join` reads the state
                        if let Some(me) = this.upgrade() {
                            let _ = cx.update(|cx| crate::voice::join(&me, &room, cx));
                        }
                    }
                })
                .detach();
            }
            // (lane core) the synced prefs through the shared stores:
            // `core-pin <channel>`, `core-mute <server> on|off`
            "core-pin" | "core-mute" => {
                let me = cx.entity();
                let mut it = command.arg.split_whitespace();
                let id = it.next().unwrap_or_default().to_owned();
                let on = it.next() != Some("off");
                let name = command.name.clone();
                cx.defer(move |cx| {
                    if name == "core-pin" {
                        crate::ui::menus::prefs::toggle_pin(&me, &id, cx);
                    } else {
                        let mute = on.then(|| crate::ui::menus::prefs::Mute { until: None });
                        crate::ui::menus::prefs::set_server_mute(&me, &id, mute, cx);
                    }
                });
            }
            "core-file" => {
                let Some(c) = self.current_channel() else {
                    return;
                };
                let path = std::path::PathBuf::from(command.arg.trim());
                let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let file = OutgoingFile {
                    name,
                    size,
                    content_type: "text/plain".into(),
                    source: FileSource::Path(path),
                };
                self.send_with_files(&c, "file from the core", vec![], vec![file], cx);
            }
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
        // a narrow window shows the list or one page: a button that names a
        // page gets that page, settings in general start at the list
        let general = match &target {
            SettingsTarget::User(page) => page == "account",
            SettingsTarget::Server { page, .. } | SettingsTarget::Channel { page, .. } => {
                page == "overview"
            }
        };
        crate::ui::screens::settings_start(self.settings.is_some() || !general);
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
        crate::ui::spellcheck::sync_menu_locale(); // lane select: the text fields' menu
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
    pub fn joined_server(
        &mut self,
        server: v0::Server,
        channels: Vec<v0::Channel>,
        cx: &mut Context<Self>,
    ) {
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
        // (opening its channel may have started that load already)
        if self.store.begin_member_sync(&id, false) {
            self.core.sync_members(&id, false);
        }
    }

    /// Marks one channel read up to its last message (menu "Mark as read").
    pub fn ack_channel(&mut self, channel: &str, cx: &mut Context<Self>) {
        // posts opened before have a mark of their own
        for post in self.store.unread_posts(channel) {
            if self.store.unreads.contains_key(&post)
                && let Some(last) = self.store.newest(&post)
            {
                self.store.mark_read(&post, &last);
                self.core.ack(&post, &last);
            }
        }
        let Some(last) = self.store.newest(channel) else {
            return;
        };
        self.store.mark_read(channel, &last);
        self.core.ack(channel, &last);
        cx.notify();
    }

    /// Marks every channel of a server read (`PUT /servers/:id/ack`).
    pub fn ack_server(&mut self, server: &str, cx: &mut Context<Self>) {
        let channels = self
            .store
            .servers
            .get(server)
            .map(|s| s.channels.clone())
            .unwrap_or_default();
        for c in channels {
            for post in self.store.unread_posts(&c) {
                if let Some(last) = self.store.newest(&post) {
                    self.store.mark_read(&post, &last);
                }
            }
            if let Some(last) = self.store.newest(&c) {
                self.store.mark_read(&c, &last);
            }
        }
        self.core.ack_server(server);
        cx.notify();
    }

    /// We left (or lost) a server: out of the store, and away from it.
    pub fn forget_server(&mut self, server: &str, cx: &mut Context<Self>) {
        self.store.apply(zrzur_core::types::EventV1::ServerDelete {
            id: server.to_owned(),
        });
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
        if !matches!(
            self.store.channels.get(channel),
            Some(v0::Channel::DirectMessage { .. })
        ) {
            self.store.apply(zrzur_core::types::EventV1::ChannelDelete {
                id: channel.to_owned(),
            });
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

/// Friend and block actions (now in the core).
pub use zrzur_core::session::Relation;

/// An action's failure in the person's language.
fn failure_text(f: &Failure) -> String {
    match f {
        Failure::Api(e) => crate::errors::error_text(e),
        Failure::Task(e) => e.clone(),
    }
}

/// Why an upload stopped, in the person's language.
fn upload_error_text(e: &zrzur_core::session::UploadError) -> String {
    use zrzur_core::session::UploadError;
    let too_large =
        || zrzur_i18n::t("The file could not be uploaded. It may be too large.").into_owned();
    match e {
        UploadError::Read => zrzur_i18n::t("That file can't be read.").into_owned(),
        UploadError::NoFileServer => too_large(),
        UploadError::Api(e) if e.kind().is_some() => crate::errors::error_text(e),
        UploadError::Api(_) => too_large(),
        UploadError::Task(e) => e.clone(),
    }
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
    let state = cx.new(|cx| AppState::new(api_base, cx));
    // (lane core) the modules that follow the socket
    crate::subscribers::subscribe(&state, cx);
    // (lane e2ee) end-to-end encryption follows the session (0023)
    crate::e2ee::init(&state, cx);
    state
}

// ------------------------------------------------------------ attachments

/// Files to send (now in the core).
pub use zrzur_core::session::{FileSource, OutgoingFile};

/// The uploads of one pending message: files, the ids of those done, and
/// the error (in the person's language) that stopped them.
#[derive(Clone, Debug)]
pub struct UploadJob {
    pub files: Vec<OutgoingFile>,
    pub ids: Vec<String>,
    pub error: Option<String>,
}

impl AppState {
    /// The biggest attachment and the most files per message, from the
    /// instance's limits (`features.limits.default`), like the web's
    /// `limits().file_upload_size_limits.attachments`.
    pub fn attachment_limits(&self) -> (u64, usize) {
        self.core.attachment_limits()
    }

    /// Queues a message with files: the core uploads them one after the
    /// other (`POST {files}/attachments`), then sends the message through
    /// the outbox with their ids.
    pub fn send_with_files(
        &mut self,
        channel: &str,
        content: &str,
        replies: Vec<(String, bool)>,
        files: Vec<OutgoingFile>,
        cx: &mut Context<Self>,
    ) {
        self.core.send_with_files(channel, content, replies, files);
        self.sync_outbox();
        cx.emit(StateEvent::Messages(channel.into()));
        cx.notify();
    }
}

/// Messages a channel not on screen keeps (the web's pruner).
const KEEP_HIDDEN: usize = 100;
/// ... or back to the message being read there, up to this many.
const KEEP_READING: usize = 400;

thread_local! {
    /// Channels drawn beside the main view (a split view's side, a window of
    /// their own, a call's chat, the overlay), and by how many views
    static ON_SCREEN: std::cell::RefCell<std::collections::HashMap<String, usize>> = Default::default();
    /// The message at the top of each channel left scrolled up
    static READING: std::cell::RefCell<std::collections::HashMap<String, String>> = Default::default();
}

/// While it lives, a channel's history is never pruned: a view shows it.
pub struct OnScreen(String);

impl OnScreen {
    pub fn new(channel: &str) -> Self {
        ON_SCREEN.with(|o| *o.borrow_mut().entry(channel.to_owned()).or_default() += 1);
        Self(channel.to_owned())
    }

    pub fn channel(&self) -> &str {
        &self.0
    }
}

impl Drop for OnScreen {
    fn drop(&mut self) {
        // (the thread's own end: nothing left to count)
        let _ = ON_SCREEN.try_with(|o| {
            let mut o = o.borrow_mut();
            if let Some(n) = o.get_mut(&self.0) {
                *n -= 1;
                if *n == 0 {
                    o.remove(&self.0);
                }
            }
        });
    }
}

fn on_screen(channel: &str) -> bool {
    ON_SCREEN.with(|o| o.borrow().contains_key(channel))
}

/// Where a channel is being read (`None`: at its newest message), so its
/// place is still there on return.
pub fn set_reading(channel: &str, message: Option<&str>) {
    READING.with(|r| {
        let mut r = r.borrow_mut();
        match message {
            Some(m) if r.get(channel).is_some_and(|x| x == m) => {}
            Some(m) => {
                r.insert(channel.to_owned(), m.to_owned());
            }
            None => {
                r.remove(channel);
            }
        }
    });
}

/// (0058) Test builds with `ZRZUR_KEEP_PLACE` set: the place is not saved
/// (test scripts share the person's data folder). Release builds: never.
pub fn keep_place() -> bool {
    #[cfg(debug_assertions)]
    {
        static KEEP: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *KEEP.get_or_init(|| std::env::var_os("ZRZUR_KEEP_PLACE").is_some())
    }
    #[cfg(not(debug_assertions))]
    false
}

/// A channel not on screen keeps its newest messages, and those back to the
/// one being read.
fn prune_hidden(channel: &str, list: &mut zrzur_core::store::ChannelMessages) {
    let read = READING.with(|r| r.borrow().get(channel).cloned());
    let back = read.map_or(0, |m| list.by_id.range(m..).count());
    let keep = back.clamp(KEEP_HIDDEN, KEEP_READING);
    if list.len() > keep {
        list.prune(keep);
    }
}

#[cfg(test)]
mod history_tests {
    use super::*;

    fn message(n: usize) -> v0::Message {
        serde_json::from_value(serde_json::json!({ "_id": format!("{n:026}"), "channel": "c", "author": "a", "content": "x" })).expect("a message")
    }

    fn filled(range: std::ops::Range<usize>) -> zrzur_core::store::ChannelMessages {
        let mut list = zrzur_core::store::ChannelMessages::default();
        range.for_each(|n| list.insert(message(n)));
        list
    }

    #[test]
    fn a_channel_left_keeps_its_newest_and_the_place_being_read() {
        let mut list = filled(0..600);
        set_reading("read", Some(&format!("{:026}", 350)));
        prune_hidden("read", &mut list);
        assert_eq!(list.len(), 250);
        assert_eq!(list.oldest(), Some(format!("{:026}", 350).as_str()));
        // very far up: bounded
        set_reading("read", Some(&format!("{:026}", 0)));
        let mut far = filled(0..600);
        prune_hidden("read", &mut far);
        assert_eq!(far.len(), KEEP_READING);
        // at the newest message
        set_reading("read", None);
        prune_hidden("read", &mut list);
        assert_eq!(list.len(), KEEP_HIDDEN);
    }

    #[test]
    fn a_channel_is_on_screen_while_any_view_shows_it() {
        let (a, b) = (OnScreen::new("two"), OnScreen::new("two"));
        drop(a);
        assert!(on_screen("two"));
        drop(b);
        assert!(!on_screen("two"));
    }

    #[test]
    fn an_older_page_joins_only_the_history_it_was_asked_for() {
        let mut store = zrzur_core::store::Store::default();
        assert!(store.joins("c", None));
        assert!(!store.joins("c", Some("x")), "the channel was dropped");
        store.messages.insert("c".into(), filled(0..300));
        let before = store.messages["c"].oldest().map(str::to_owned);
        assert!(store.joins("c", before.as_deref()));
        store.messages.get_mut("c").expect("there").prune(100);
        assert!(
            !store.joins("c", before.as_deref()),
            "it was pruned meanwhile"
        );
    }
}

/// Channels opened most recently first (`AppState::trim_message_history`).
static RECENT_CHANNELS: std::sync::Mutex<std::collections::VecDeque<String>> =
    std::sync::Mutex::new(std::collections::VecDeque::new());
