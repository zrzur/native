//! Port of the non-visual logic of `components/client/Controller.ts`
//! (`Lifecycle` and `ClientController`), with `Controller.test.ts` and
//! `keptStart.test.ts`.
//!
//! The lifecycle is a pure state machine: the app feeds it transitions and
//! events (hello answer, connection state, Ready) and carries out the
//! [`Effect`]s it returns (requests, timers, connecting, disposing the
//! client). No clocks, no I/O: the app passes `online` (the web's
//! `navigator.onLine`) and a random number for the reconnect jitter.
//!
//! Routes: `GET /onboard/hello` ([`Effect::Hello`]), `POST /auth/session/login`
//! ([`login_body`]), `POST /onboard/complete` ([`select_username_body`]),
//! `PATCH /auth/account/change/age`-like `client.account.changeAge` (age.rs).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::reconnect_delay::reconnect_delay;

/// Wider screens wait this long for the server's first answer, then open
/// from the kept state too (ms)
pub const KEPT_START_WIDE_MS: i64 = 1500;

/// Tries of the first "does this account exist" question after the first
pub const HELLO_RETRIES: u32 = 3;

/// Lifecycle states (the web's string values via [`State::as_str`])
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum State {
    Ready,
    LoggingIn,
    Onboarding,
    AgeRequired,
    Error,
    Dispose,
    Connecting,
    Connected,
    Disconnected,
    Reconnecting,
    Offline,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            State::Ready => "Ready",
            State::LoggingIn => "Logging In",
            State::Onboarding => "Onboarding",
            State::AgeRequired => "Age Required",
            State::Error => "Error",
            State::Dispose => "Dispose",
            State::Connecting => "Connecting",
            State::Connected => "Connected",
            State::Disconnected => "Disconnected",
            State::Reconnecting => "Reconnecting",
            State::Offline => "Offline",
        }
    }

    /// `isLoggedIn`: steady while reconnecting
    pub fn is_logged_in(self) -> bool {
        matches!(
            self,
            State::Connecting
                | State::Connected
                | State::Disconnected
                | State::Offline
                | State::Reconnecting
        )
    }
}

/// A session this device keeps (`state.auth` `Session`)
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginSession {
    #[serde(rename = "_id")]
    pub id: String,
    pub token: String,
    #[serde(rename = "userId")]
    pub user_id: String,
    pub valid: bool,
}

/// By hand: a logged session never shows its token
impl std::fmt::Debug for LoginSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoginSession")
            .field("id", &self.id)
            .field("token", &"<redacted>")
            .field("user_id", &self.user_id)
            .field("valid", &self.valid)
            .finish()
    }
}

/// Lifecycle transitions
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Transition {
    LoginUncached(LoginSession),
    LoginCached(LoginSession),
    SocketConnected,
    DeviceOffline,
    DeviceOnline,
    PermanentFailure(String),
    TemporaryFailure,
    UserCreated,
    NoUser,
    AgeMissing,
    AgeDeclared,
    Cancel,
    Dispose,
    DisposeOnly,
    Dismiss,
    Ready,
    Retry,
    Logout,
}

/// What a timer does when it fires
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetryAction {
    /// Ask `/onboard/hello` again with this attempt number ([`Lifecycle::hello`])
    Hello { attempt: u32 },
    /// [`Transition::Retry`]
    Retry,
}

/// What the app must do, in order
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// Throw away the client and make a new one (`dispose`); `logout`:
    /// sign out on the server first (a failure is ignored). The new
    /// client gets the ignored/spam/mute hooks (ignored.rs, spam_requests.rs).
    Dispose { logout: bool },
    /// `client.useExistingSession(session)`
    UseSession(LoginSession),
    /// Start keeping state for offline reading (`#keepOffline`); then ask
    /// [`Lifecycle::kept_start`] when to open from it
    KeepOffline { user_id: String },
    /// Cancel the pending retry timer
    CancelRetry,
    /// `GET /onboard/hello`; answer with [`Lifecycle::on_hello`] and this token
    Hello { attempt: u32, token: u64 },
    /// Connect the gateway; a failure → [`Lifecycle::on_connect_failed`]
    Connect { resume: bool },
    /// Start a timer; on firing call [`Lifecycle::on_timer`] with `action`
    Schedule { after_ms: f64, action: RetryAction },
    /// `state.auth.markValid()`
    MarkValid,
    /// What was written without a connection goes out now, in order
    FlushOutbox,
    /// No connection at the first try: open from the kept state, if allowed
    /// ([`Lifecycle::may_start_from_kept`])
    StartFromKept,
    /// The session ended elsewhere (`InvalidSession`): forget creators,
    /// recent places, this account's offline data, and remove the session
    ForgetSession,
}

/// The connection's last server error type (`events.lastError.data.type`)
pub type ServerErrorType<'a> = Option<&'a str>;

/// `Lifecycle`
#[derive(Clone, Debug)]
pub struct Lifecycle {
    state: State,
    loaded_once: bool,
    connection_failures: u32,
    permanent_error: Option<String>,
    hello_token: u64,
    session_gone: bool,
    keep_session: bool,
    /// Policy changes waiting for an answer (`policyAttentionRequired`)
    pub policy_attention: Option<Value>,
    out: Vec<Effect>,
}

impl Default for Lifecycle {
    fn default() -> Self {
        Self::new()
    }
}

impl Lifecycle {
    /// Starts in `Ready`; the app makes its first client ([`Effect::Dispose`]
    /// without logout is implied).
    pub fn new() -> Self {
        Self {
            state: State::Ready,
            loaded_once: false,
            connection_failures: 0,
            permanent_error: None,
            hello_token: 0,
            session_gone: false,
            keep_session: false,
            policy_attention: None,
            out: Vec::new(),
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn loaded_once(&self) -> bool {
        self.loaded_once
    }

    pub fn is_error(&self) -> bool {
        self.state == State::Error
    }

    pub fn is_logged_in(&self) -> bool {
        self.state.is_logged_in()
    }

    pub fn connection_failures(&self) -> u32 {
        self.connection_failures
    }

    /// The permanent error (`permanentError`)
    pub fn permanent_error(&self) -> Option<&str> {
        self.permanent_error.as_deref()
    }

    fn take(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.out)
    }

    /// Feed a transition. `online`: the device has a network; `random`:
    /// `0..1` for the reconnect jitter.
    pub fn transition(&mut self, t: Transition, online: bool, random: f64) -> Vec<Effect> {
        self.do_transition(t, online, random);
        self.take()
    }

    fn do_transition(&mut self, t: Transition, online: bool, random: f64) {
        log::debug!("Received transition {t:?}");
        if t == Transition::DisposeOnly {
            self.out.push(Effect::Dispose { logout: false });
            return;
        }
        let current = self.state;
        use State as S;
        use Transition as T;
        let next = match (current, t) {
            (S::Ready, T::LoginUncached(session)) => {
                let user_id = session.user_id.clone();
                self.out.push(Effect::UseSession(session));
                self.out.push(Effect::KeepOffline { user_id });
                Some(S::LoggingIn)
            }
            (S::Ready, T::LoginCached(session)) => {
                let user_id = session.user_id.clone();
                self.out.push(Effect::UseSession(session));
                self.out.push(Effect::KeepOffline { user_id });
                Some(S::Connecting)
            }
            (S::LoggingIn, T::SocketConnected) => Some(S::Connected),
            (S::LoggingIn, T::NoUser) => Some(S::Onboarding),
            (S::LoggingIn, T::AgeMissing) => Some(S::AgeRequired),
            (S::LoggingIn, T::PermanentFailure(error)) => {
                self.permanent_error = Some(error);
                Some(S::Error)
            }
            (S::LoggingIn, T::TemporaryFailure) => Some(S::Disconnected),
            (S::Onboarding, T::UserCreated) => Some(S::Connecting),
            (S::Onboarding, T::Cancel) => Some(S::Dispose),
            (S::AgeRequired, T::AgeDeclared) => Some(S::Connecting),
            (S::AgeRequired, T::Cancel | T::Logout) => Some(S::Dispose),
            (S::Error, T::Dismiss) => {
                self.keep_session = !self.session_gone;
                Some(S::Dispose)
            }
            (S::Dispose, T::Ready) => Some(S::Ready),
            (S::Connecting, T::SocketConnected) => Some(S::Connected),
            (S::Connecting, T::AgeMissing) => Some(S::AgeRequired),
            (S::Connecting, T::TemporaryFailure) => Some(S::Disconnected),
            (S::Connecting, T::PermanentFailure(error)) => {
                self.permanent_error = Some(error);
                Some(S::Error)
            }
            (S::Connecting, T::Logout) => Some(S::Dispose),
            (S::Connected, T::TemporaryFailure) => Some(S::Disconnected),
            (S::Connected, T::Logout) => Some(S::Dispose),
            // the network is back: retry now instead of waiting out the backoff
            (S::Disconnected, T::DeviceOffline) => Some(S::Offline),
            (S::Disconnected, T::DeviceOnline | T::Retry) => Some(S::Reconnecting),
            (S::Disconnected, T::Logout) => Some(S::Dispose),
            (S::Reconnecting, T::SocketConnected) => Some(S::Connected),
            (S::Reconnecting, T::AgeMissing) => Some(S::AgeRequired),
            (S::Reconnecting, T::TemporaryFailure) => Some(S::Disconnected),
            // the web does not relay this error (TODO there)
            (S::Reconnecting, T::PermanentFailure(_)) => Some(S::Error),
            (S::Reconnecting, T::Logout) => Some(S::Dispose),
            (S::Offline, T::DeviceOnline | T::Retry) => Some(S::Reconnecting),
            (S::Offline, T::Logout) => Some(S::Dispose),
            (_, t) => {
                log::error!("An unhandled transition occurred! {t:?} was received on {current:?}");
                None
            }
        };
        if let Some(next) = next {
            self.enter(next, online, random);
        }
    }

    fn enter(&mut self, next: State, online: bool, random: f64) {
        self.hello_token += 1;
        if matches!(next, State::Ready | State::LoggingIn) {
            self.session_gone = false;
        }
        log::debug!("[lifecycle] entering state {}", next.as_str());
        self.state = next;
        self.out.push(Effect::CancelRetry);

        match next {
            State::LoggingIn => self.push_hello(0),
            State::Connecting => self.out.push(Effect::Connect { resume: false }),
            State::Reconnecting => self.out.push(Effect::Connect { resume: true }),
            State::Connected => {
                self.out.push(Effect::MarkValid);
                self.loaded_once = true;
                self.connection_failures = 0;
                self.out.push(Effect::FlushOutbox);
            }
            State::Dispose => {
                // an error dismissed with a session the server still knows
                // must not log it out
                self.out.push(Effect::Dispose {
                    logout: !self.keep_session,
                });
                self.keep_session = false;
                self.do_transition(Transition::Ready, online, random);
                self.loaded_once = false;
            }
            State::Disconnected => {
                self.connection_failures += 1;
                // no connection at the first try: start from what was kept
                self.out.push(Effect::StartFromKept);
                if !online {
                    self.do_transition(Transition::DeviceOffline, online, random);
                } else {
                    let retry_in = reconnect_delay(self.connection_failures, random);
                    log::info!("Will try to reconnect in {retry_in:.2} seconds!");
                    self.out.push(Effect::Schedule {
                        after_ms: retry_in * 1e3,
                        action: RetryAction::Retry,
                    });
                }
            }
            _ => {}
        }
    }

    fn push_hello(&mut self, attempt: u32) {
        self.hello_token += 1;
        self.out.push(Effect::Hello {
            attempt,
            token: self.hello_token,
        });
    }

    /// `/onboard/hello` answered: `Ok(onboarding)` or `Err(())` (any failure).
    /// A late answer (another state since) is ignored.
    pub fn on_hello(
        &mut self,
        token: u64,
        attempt: u32,
        answer: Result<bool, ()>,
        online: bool,
        random: f64,
    ) -> Vec<Effect> {
        if token != self.hello_token {
            return Vec::new();
        }
        match answer {
            Ok(true) => self.do_transition(Transition::NoUser, online, random),
            Ok(false) => self.out.push(Effect::Connect { resume: false }),
            Err(()) => {
                // Not asked yet: connecting blindly would be refused for a new
                // account (no user row yet) and drop a good session.
                if attempt >= HELLO_RETRIES {
                    self.do_transition(
                        Transition::PermanentFailure("InternalError".into()),
                        online,
                        random,
                    );
                } else {
                    self.out.push(Effect::Schedule {
                        after_ms: reconnect_delay(attempt + 1, random) * 1e3,
                        action: RetryAction::Hello {
                            attempt: attempt + 1,
                        },
                    });
                }
            }
        }
        self.take()
    }

    /// A timer from [`Effect::Schedule`] fired (the app drops it on
    /// [`Effect::CancelRetry`])
    pub fn on_timer(&mut self, action: RetryAction, online: bool, random: f64) -> Vec<Effect> {
        match action {
            RetryAction::Hello { attempt } => {
                self.push_hello(attempt);
                self.take()
            }
            RetryAction::Retry => self.transition(Transition::Retry, online, random),
        }
    }

    /// `client.connect()` threw (no gateway address yet)
    pub fn on_connect_failed(&mut self, online: bool, random: f64) -> Vec<Effect> {
        self.transition(Transition::TemporaryFailure, online, random)
    }

    /// The connection went to Disconnected (`onState`). `server_error`: the
    /// type of the last error when it was the server's, else `None`.
    pub fn on_disconnected(
        &mut self,
        server_error: ServerErrorType<'_>,
        online: bool,
        random: f64,
    ) -> Vec<Effect> {
        if let Some(kind) = server_error {
            if kind == "InvalidSession" {
                self.session_gone = true;
                self.out.push(Effect::ForgetSession);
            }
            if kind == "AgeNotDeclared" {
                return self.transition(Transition::AgeMissing, online, random);
            }
            // the server had a problem of its own: the session may be fine
            if kind == "DatabaseError" || kind == "InternalError" {
                return self.transition(Transition::TemporaryFailure, online, random);
            }
            return self.transition(
                Transition::PermanentFailure(kind.to_owned()),
                online,
                random,
            );
        }
        self.transition(Transition::TemporaryFailure, online, random)
    }

    /// Ready or a resumed session (`onReady`). `restoring`: the kept state on
    /// its way in (not the gateway's answer). The app also sets the account
    /// name and Switch-accounts description from the user first.
    pub fn on_ready(&mut self, restoring: bool, online: bool, random: f64) -> Vec<Effect> {
        if restoring {
            return Vec::new();
        }
        self.transition(Transition::SocketConnected, online, random)
    }

    /// `#keepOffline`, after the offline part loaded: open from the kept
    /// state now (`Some(0)`), after a delay (`Some(ms)`), or the gateway
    /// already answered (`early_ready`: keep that state, `None`).
    pub fn kept_start(
        &self,
        early_ready: bool,
        opens_from_kept: bool,
        elapsed_ms: i64,
    ) -> Option<i64> {
        if early_ready {
            None
        } else if self.connection_failures > 0 || opens_from_kept {
            Some(0)
        } else {
            Some((KEPT_START_WIDE_MS - elapsed_ms).max(0))
        }
    }

    /// `#startFromKept` guard: only before the first answer
    pub fn may_start_from_kept(&self) -> bool {
        !self.loaded_once
    }

    /// The kept state was restored: the app shows (`loadedOnce`). Returns
    /// whether it counts (not when the server answered meanwhile).
    pub fn kept_restored(&mut self) -> bool {
        if self.loaded_once {
            return false;
        }
        self.loaded_once = true;
        true
    }
}

/// Phones open from the kept state at once: `(max-width: 600px)`
pub fn opens_from_kept(window_width: f32) -> bool {
    window_width <= 600.0
}

/// `POST /auth/session/login` body: the credentials plus `friendly_name`
pub fn login_body(credentials: &Value, friendly_name: &str) -> Value {
    let mut body = credentials.as_object().cloned().unwrap_or_default();
    body.insert("friendly_name".into(), json!(friendly_name));
    Value::Object(body)
}

/// The MFA step's bodies: `(answer extras, password again)`. The password
/// was right, so a captcha (single use) is not sent again; "Keep my
/// account" holds for the code step.
pub fn mfa_retry_bodies(credentials: &Value, friendly_name: &str) -> (Map<String, Value>, Value) {
    let mut extras = Map::new();
    if credentials.get("keep_account") == Some(&Value::Bool(true)) {
        extras.insert("keep_account".into(), Value::Bool(true));
    }
    extras.insert("friendly_name".into(), json!(friendly_name));
    let mut again = credentials.as_object().cloned().unwrap_or_default();
    again.remove("captcha");
    again.insert("friendly_name".into(), json!(friendly_name));
    (extras, Value::Object(again))
}

/// The login answer (`session.result`)
#[derive(Clone, Debug, PartialEq)]
pub enum LoginAnswer {
    Success(LoginSession),
    /// `ticket`, `allowed_methods`
    Mfa {
        ticket: String,
        allowed_methods: Vec<String>,
    },
    /// The account is restricted (`{ type: "AccountRestricted", restriction }`)
    Disabled {
        restriction: Option<Value>,
    },
    Unknown,
}

/// Reads `POST /auth/session/login`'s answer. A session is stored with
/// `valid: false` until the first connection.
pub fn read_login(answer: &Value) -> LoginAnswer {
    let s = |k: &str| answer.get(k).and_then(Value::as_str).map(str::to_owned);
    match answer.get("result").and_then(Value::as_str) {
        Some("Success") => match (s("_id"), s("token"), s("user_id")) {
            (Some(id), Some(token), Some(user_id)) => LoginAnswer::Success(LoginSession {
                id,
                token,
                user_id,
                valid: false,
            }),
            _ => LoginAnswer::Unknown,
        },
        Some("MFA") => LoginAnswer::Mfa {
            ticket: s("ticket").unwrap_or_default(),
            allowed_methods: answer
                .get("allowed_methods")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|m| m.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
        },
        Some("Disabled") => LoginAnswer::Disabled {
            restriction: answer.get("restriction").cloned(),
        },
        _ => LoginAnswer::Unknown,
    }
}

/// `enterWithSession`: a session the server just made (sign-up from an invite)
pub fn session_from(id: &str, token: &str, user_id: &str) -> LoginSession {
    LoginSession {
        id: id.into(),
        token: token.into(),
        user_id: user_id.into(),
        valid: false,
    }
}

/// `POST /onboard/complete`
pub fn select_username_body(username: &str) -> Value {
    json!({ "username": username })
}

/// What `logout()` does, in order: forget creators, recent places, stored
/// ephemeral answers; reset the notification switches; drop push (no
/// unsubscribe request); forget offline data and drafts; remove the
/// session. Then, when another account is signed in here, open it
/// (`next_account`) instead of the sign-in page: no Logout transition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogoutPlan {
    /// Forget this account's kept switch data (`accountSwitch.forgetKept`)
    pub forget_kept: Option<String>,
    /// Account to open after the server ended this session
    pub open_next: Option<String>,
    /// Feed [`Transition::Logout`]
    pub transition_logout: bool,
}

pub fn logout_plan(user_id: Option<&str>, next_account: Option<&str>) -> LogoutPlan {
    LogoutPlan {
        forget_kept: user_id.map(str::to_owned),
        open_next: next_account.map(str::to_owned),
        transition_logout: next_account.is_none(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> LoginSession {
        session_from("s", "t", "u")
    }

    /// A cached login, like the web controller's constructor
    fn cached() -> Lifecycle {
        let mut l = Lifecycle::new();
        let fx = l.transition(Transition::LoginCached(session()), true, 0.5);
        assert!(fx.contains(&Effect::Connect { resume: false }));
        l
    }

    #[test]
    fn age_asked_when_server_refuses_for_it() {
        let mut l = cached();
        assert_eq!(l.state(), State::Connecting);
        l.on_disconnected(Some("AgeNotDeclared"), true, 0.5);
        assert_eq!(l.state(), State::AgeRequired);
        assert!(!l.is_logged_in());
    }

    #[test]
    fn connects_again_once_age_declared() {
        let mut l = cached();
        l.on_disconnected(Some("AgeNotDeclared"), true, 0.5);
        let fx = l.transition(Transition::AgeDeclared, true, 0.5);
        assert_eq!(l.state(), State::Connecting);
        assert_eq!(
            fx.iter()
                .filter(|e| matches!(e, Effect::Connect { .. }))
                .count(),
            1
        );
    }

    #[test]
    fn stays_on_question_when_age_refused() {
        // a refused changeAge never sends AgeDeclared
        let mut l = cached();
        l.on_disconnected(Some("AgeNotDeclared"), true, 0.5);
        assert_eq!(l.state(), State::AgeRequired);
    }

    #[test]
    fn can_log_out_instead() {
        let mut l = cached();
        l.on_disconnected(Some("AgeNotDeclared"), true, 0.5);
        let fx = l.transition(Transition::Logout, true, 0.5);
        assert_eq!(l.state(), State::Ready);
        assert!(fx.contains(&Effect::Dispose { logout: true }));
    }

    #[test]
    fn failed_hello_retried_then_error() {
        let mut l = Lifecycle::new();
        let mut fx = l.transition(Transition::LoginUncached(session()), true, 0.5);
        assert_eq!(l.state(), State::LoggingIn);
        let mut hellos = 0;
        loop {
            let Some(&Effect::Hello { attempt, token }) =
                fx.iter().find(|e| matches!(e, Effect::Hello { .. }))
            else {
                break;
            };
            hellos += 1;
            assert!(!fx.iter().any(|e| matches!(e, Effect::Connect { .. })));
            fx = l.on_hello(token, attempt, Err(()), true, 0.5);
            if let Some(&Effect::Schedule { action, .. }) = fx.first() {
                fx = l.on_timer(action, true, 0.5);
            }
        }
        assert_eq!(hellos, 4);
        assert_eq!(l.state(), State::Error);
        assert_eq!(l.permanent_error(), Some("InternalError"));
    }

    #[test]
    fn late_hello_ignored() {
        let mut l = Lifecycle::new();
        l.transition(Transition::LoginUncached(session()), true, 0.5);
        assert!(l.on_hello(0, 0, Ok(true), true, 0.5).is_empty());
        assert_eq!(l.state(), State::LoggingIn);
    }

    #[test]
    fn refused_session_while_logging_in_is_error() {
        let mut l = Lifecycle::new();
        l.transition(Transition::LoginUncached(session()), true, 0.5);
        let fx = l.on_disconnected(Some("InvalidSession"), true, 0.5);
        assert!(fx.contains(&Effect::ForgetSession));
        assert_eq!(l.state(), State::Error);
        assert_eq!(l.permanent_error(), Some("InvalidSession"));
    }

    #[test]
    fn connect_that_throws_is_temporary() {
        let mut l = cached();
        l.on_connect_failed(true, 0.5);
        assert_ne!(l.state(), State::Error);
        assert_eq!(l.state(), State::Disconnected);
    }

    #[test]
    fn server_trouble_keeps_session_and_retries() {
        for kind in ["DatabaseError", "InternalError"] {
            let mut l = cached();
            let fx = l.on_disconnected(Some(kind), true, 0.5);
            assert_eq!(l.state(), State::Disconnected);
            assert!(fx.iter().any(|e| matches!(
                e,
                Effect::Schedule {
                    action: RetryAction::Retry,
                    ..
                }
            )));
            let mut l = cached();
            l.on_disconnected(Some(kind), false, 0.5);
            assert_eq!(l.state(), State::Offline);
        }
    }

    #[test]
    fn dismissing_error_keeps_known_session() {
        let mut l = cached();
        l.on_disconnected(Some("SomethingFatal"), true, 0.5);
        assert_eq!(l.state(), State::Error);
        let fx = l.transition(Transition::Dismiss, true, 0.5);
        assert!(fx.contains(&Effect::Dispose { logout: false }));
        assert_eq!(l.state(), State::Ready);
    }

    #[test]
    fn dismissing_error_of_gone_session_logs_out() {
        let mut l = cached();
        l.on_disconnected(Some("InvalidSession"), true, 0.5);
        let fx = l.transition(Transition::Dismiss, true, 0.5);
        assert!(fx.contains(&Effect::Dispose { logout: true }));
    }

    #[test]
    fn kept_start_rules() {
        let l = cached();
        // a phone opens from it at once
        assert_eq!(l.kept_start(false, true, 0), Some(0));
        // a wide screen waits for the server first
        assert_eq!(l.kept_start(false, false, 300), Some(1200));
        assert_eq!(l.kept_start(false, false, 5000), Some(0));
        // the gateway answered before the part loaded
        assert_eq!(l.kept_start(true, true, 0), None);
    }

    #[test]
    fn slow_answer_opens_from_kept_and_still_waits() {
        let mut l = cached();
        assert!(l.may_start_from_kept());
        assert!(l.kept_restored());
        assert!(l.loaded_once());
        assert_eq!(l.state(), State::Connecting);
    }

    #[test]
    fn answer_while_reading_kept_wins() {
        let mut l = cached();
        l.on_ready(false, true, 0.5);
        assert_eq!(l.state(), State::Connected);
        assert!(!l.may_start_from_kept());
        assert!(!l.kept_restored());
    }

    #[test]
    fn reconnect_resumes() {
        let mut l = cached();
        l.on_ready(false, true, 0.5);
        assert_eq!(l.state(), State::Connected);
        l.transition(Transition::TemporaryFailure, false, 0.5);
        assert_eq!(l.state(), State::Offline);
        let fx = l.transition(Transition::DeviceOnline, true, 0.5);
        assert_eq!(l.state(), State::Reconnecting);
        assert!(fx.contains(&Effect::Connect { resume: true }));
        l.on_ready(false, true, 0.5);
        assert_eq!(l.state(), State::Connected);
        assert_eq!(l.connection_failures(), 0);
    }

    #[test]
    fn restoring_ready_is_not_the_answer() {
        let mut l = cached();
        assert!(l.on_ready(true, true, 0.5).is_empty());
        assert_eq!(l.state(), State::Connecting);
    }

    #[test]
    fn login_answers_and_bodies() {
        let creds = json!({"email": "a@b", "password": "p", "captcha": "c", "keep_account": true});
        let body = login_body(&creds, "n");
        assert_eq!(body["friendly_name"], "n");
        let (extras, again) = mfa_retry_bodies(&creds, "n");
        assert_eq!(extras.get("keep_account"), Some(&json!(true)));
        assert!(again.get("captcha").is_none());
        assert_eq!(
            read_login(&json!({"result": "Success", "_id": "s", "token": "t", "user_id": "u"})),
            LoginAnswer::Success(session())
        );
        assert!(matches!(
            read_login(&json!({"result": "MFA", "ticket": "x", "allowed_methods": ["Totp"]})),
            LoginAnswer::Mfa { .. }
        ));
        assert_eq!(
            serde_json::to_value(session()).unwrap(),
            json!({"_id": "s", "token": "t", "userId": "u", "valid": false})
        );
    }

    #[test]
    fn logout_opens_next_account() {
        assert!(logout_plan(Some("u"), None).transition_logout);
        let p = logout_plan(Some("u"), Some("v"));
        assert!(!p.transition_logout);
        assert_eq!(p.open_next.as_deref(), Some("v"));
    }
}
