//! (G-194, G-195) The steps between a sign-in and the app, as the web's
//! `components/client/Controller.ts` lifecycle has them (`LoggingIn`,
//! `Onboarding`, `AgeRequired`) and `flows/FlowLogin.tsx` shows them on the
//! sign-in page:
//!
//! - a new sign-in first asks `GET /onboard/hello`; an account without a
//!   user yet chooses a username (`POST /onboard/complete`), then connects;
//! - the events socket refusing with `AgeNotDeclared` asks for the month and
//!   year of birth (`PATCH /auth/account/age`), then connects again; below
//!   the minimum the server removes a new account and the page says so.
//!
//! Pure: [`SignIn::on`] takes what happened and returns what the app does
//! (`state.rs` carries it out). A start from a kept session connects
//! directly, as the web's `LoginCached` does.

use zrzur_logic::client::controller::HELLO_RETRIES;
use zrzur_logic::client::reconnect_delay::reconnect_delay;

/// What the sign-in page shows instead of its form
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// "Logging you in…": `/onboard/hello` is asked
    LoggingIn,
    /// "Choose a username"
    Onboarding,
    /// "Add your month and year of birth"
    AgeRequired,
    /// "Sorry, we can't create your account" (under the minimum age)
    Refused,
    /// "Something went wrong" (the server did not answer the hello)
    Failed,
}

/// What happened
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// `/onboard/hello` answered (`Ok(onboarding)`) or failed, for the ask
    /// with this token (a late answer is ignored)
    Hello {
        token: u64,
        answer: Result<bool, ()>,
    },
    /// The username was taken (`/onboard/complete` answered)
    UserCreated,
    /// The socket refused the session: `AgeNotDeclared`
    AgeMissing,
    /// The month and year of birth were accepted
    AgeDeclared,
    /// The server refused the age (`AgeRequirementNotMet`): a new account is gone
    AgeRefused,
    /// "Cancel" / "Log out" on a step
    Cancel,
    /// "OK" / "Try again" on the refused or failed page
    Dismiss,
}

/// What the app does next
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Nothing,
    /// Ask `/onboard/hello` after `after_ms`, answering with this token
    Hello {
        token: u64,
        attempt: u32,
        after_ms: u64,
    },
    /// Open the events socket (the app follows)
    Connect,
    /// Close the events socket and keep the session (the age step waits)
    Disconnect,
    /// End the session on the server and here
    SignOut,
}

#[derive(Clone, Debug, Default)]
pub struct SignIn {
    step: Option<Step>,
    attempt: u32,
    /// bumped on every change, so a late hello answer is ignored
    token: u64,
}

impl SignIn {
    pub fn step(&self) -> Option<&Step> {
        self.step.as_ref()
    }

    fn enter(&mut self, step: Option<Step>) {
        self.token += 1;
        self.step = step;
    }

    /// A new sign-in (`LoginUncached`): ask whether the account is set up.
    pub fn begin(&mut self) -> Effect {
        self.enter(Some(Step::LoggingIn));
        self.attempt = 0;
        Effect::Hello {
            token: self.token,
            attempt: 0,
            after_ms: 0,
        }
    }

    /// Forget every step (signed out, another account opened)
    pub fn reset(&mut self) {
        self.enter(None);
        self.attempt = 0;
    }

    /// `random`: `0..1`, the retry jitter (the web's `Math.random()`)
    pub fn on(&mut self, event: Event, random: f64) -> Effect {
        use Event as E;
        use Step as S;
        match (self.step.clone(), event) {
            (Some(S::LoggingIn), E::Hello { token, answer }) if token == self.token => match answer
            {
                Ok(true) => {
                    self.enter(Some(S::Onboarding));
                    Effect::Nothing
                }
                Ok(false) => {
                    self.enter(None);
                    Effect::Connect
                }
                // not asked yet: connecting blindly would be refused for a
                // new account (no user yet) and drop a good session
                Err(()) if self.attempt >= HELLO_RETRIES => {
                    self.enter(Some(S::Failed));
                    Effect::Nothing
                }
                Err(()) => {
                    self.attempt += 1;
                    self.token += 1;
                    let after = reconnect_delay(self.attempt, random) * 1e3;
                    Effect::Hello {
                        token: self.token,
                        attempt: self.attempt,
                        after_ms: after.max(0.) as u64,
                    }
                }
            },
            (Some(S::Onboarding), E::UserCreated) | (Some(S::AgeRequired), E::AgeDeclared) => {
                self.enter(None);
                Effect::Connect
            }
            (Some(S::Onboarding | S::AgeRequired), E::Cancel) => {
                self.enter(None);
                Effect::SignOut
            }
            (Some(S::AgeRequired), E::AgeRefused) => {
                self.enter(Some(S::Refused));
                Effect::SignOut
            }
            // the server asks for the age before anything else loads: from
            // the hello's connect, a kept session, or after the username
            (None | Some(S::LoggingIn), E::AgeMissing) => {
                self.enter(Some(S::AgeRequired));
                Effect::Disconnect
            }
            (Some(S::Refused), E::Dismiss) => {
                self.enter(None);
                Effect::Nothing
            }
            (Some(S::Failed), E::Dismiss) => {
                self.enter(None);
                Effect::SignOut
            }
            _ => Effect::Nothing,
        }
    }

    /// Development: show a step without any request (screenshots)
    #[cfg(debug_assertions)]
    pub fn preview(&mut self, step: Option<Step>) {
        self.enter(step);
    }
}

/// The type of a socket `Error` event (`{"type":"Error","data":{"type":…}}`):
/// `AgeNotDeclared` asks for the age step
pub fn server_error_type(e: &zrzur_core::types::EventV1) -> Option<String> {
    match e {
        zrzur_core::types::EventV1::Error { data } => serde_json::to_value(data)
            .ok()?
            .get("type")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn age_not_declared_from_the_socket() {
        let e: zrzur_core::types::EventV1 =
            serde_json::from_str(r#"{"type":"Error","data":{"type":"AgeNotDeclared"}}"#)
                .expect("an Error event");
        assert_eq!(server_error_type(&e).as_deref(), Some("AgeNotDeclared"));
        let e: zrzur_core::types::EventV1 =
            serde_json::from_str(r#"{"type":"Error","data":{"type":"InternalError"}}"#)
                .expect("an Error event");
        assert_eq!(server_error_type(&e).as_deref(), Some("InternalError"));
    }

    fn hello(s: &SignIn, answer: Result<bool, ()>) -> Event {
        Event::Hello {
            token: s.token,
            answer,
        }
    }

    #[test]
    fn new_account_chooses_a_username_then_connects() {
        let mut s = SignIn::default();
        assert_eq!(s.step(), None);
        assert!(matches!(
            s.begin(),
            Effect::Hello {
                attempt: 0,
                after_ms: 0,
                ..
            }
        ));
        assert_eq!(s.step(), Some(&Step::LoggingIn));
        assert_eq!(s.on(hello(&s, Ok(true)), 0.5), Effect::Nothing);
        assert_eq!(s.step(), Some(&Step::Onboarding));
        assert_eq!(s.on(Event::UserCreated, 0.5), Effect::Connect);
        assert_eq!(s.step(), None);
    }

    #[test]
    fn set_up_account_connects_at_once() {
        let mut s = SignIn::default();
        s.begin();
        assert_eq!(s.on(hello(&s, Ok(false)), 0.5), Effect::Connect);
        assert_eq!(s.step(), None);
    }

    #[test]
    fn hello_is_retried_then_fails() {
        let mut s = SignIn::default();
        s.begin();
        for attempt in 1..=HELLO_RETRIES {
            match s.on(hello(&s, Err(())), 0.5) {
                Effect::Hello {
                    attempt: a,
                    after_ms,
                    ..
                } => {
                    assert_eq!(a, attempt);
                    assert!(after_ms > 0);
                }
                other => panic!("{other:?}"),
            }
            assert_eq!(s.step(), Some(&Step::LoggingIn));
        }
        assert_eq!(s.on(hello(&s, Err(())), 0.5), Effect::Nothing);
        assert_eq!(s.step(), Some(&Step::Failed));
        assert_eq!(s.on(Event::Dismiss, 0.5), Effect::SignOut);
        assert_eq!(s.step(), None);
    }

    #[test]
    fn late_hello_answer_is_ignored() {
        let mut s = SignIn::default();
        s.begin();
        let old = hello(&s, Ok(true));
        s.on(hello(&s, Err(())), 0.5);
        assert_eq!(s.on(old, 0.5), Effect::Nothing);
        assert_eq!(s.step(), Some(&Step::LoggingIn));
        s.reset();
        assert_eq!(s.on(hello(&s, Ok(true)), 0.5), Effect::Nothing);
        assert_eq!(s.step(), None, "no step after a sign-out");
    }

    #[test]
    fn age_step_from_the_socket() {
        let mut s = SignIn::default();
        // a kept session (no hello), or right after the username
        assert_eq!(s.on(Event::AgeMissing, 0.5), Effect::Disconnect);
        assert_eq!(s.step(), Some(&Step::AgeRequired));
        assert_eq!(
            s.on(Event::UserCreated, 0.5),
            Effect::Nothing,
            "not on this step"
        );
        assert_eq!(s.on(Event::AgeDeclared, 0.5), Effect::Connect);
        assert_eq!(s.step(), None);
    }

    #[test]
    fn age_refused_signs_out_and_says_why() {
        let mut s = SignIn::default();
        s.on(Event::AgeMissing, 0.5);
        assert_eq!(s.on(Event::AgeRefused, 0.5), Effect::SignOut);
        assert_eq!(s.step(), Some(&Step::Refused));
        assert_eq!(s.on(Event::Dismiss, 0.5), Effect::Nothing);
        assert_eq!(s.step(), None);
    }

    #[test]
    fn cancel_signs_out() {
        let mut s = SignIn::default();
        s.begin();
        s.on(hello(&s, Ok(true)), 0.5);
        assert_eq!(s.on(Event::Cancel, 0.5), Effect::SignOut);
        assert_eq!(s.step(), None);
        s.on(Event::AgeMissing, 0.5);
        assert_eq!(s.on(Event::Cancel, 0.5), Effect::SignOut);
        assert_eq!(s.step(), None);
    }

    #[test]
    fn age_missing_ignored_while_choosing_a_username() {
        let mut s = SignIn::default();
        s.begin();
        s.on(hello(&s, Ok(true)), 0.5);
        assert_eq!(s.on(Event::AgeMissing, 0.5), Effect::Nothing);
        assert_eq!(s.step(), Some(&Step::Onboarding));
    }
}
