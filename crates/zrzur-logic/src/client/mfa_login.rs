//! Port of `components/client/mfaLogin.ts`.
//!
//! The two-factor step of signing in, answered from the dialog. The server
//! answers `InvalidToken` both for a wrong code and for a ticket that is gone
//! (five minutes old, or three tries used), so after any `InvalidToken` the
//! next try runs on a new ticket, asked for with the password the person
//! already gave (`POST /auth/session/login` again, see
//! `controller::mfa_retry_bodies`). Wrong codes still count towards the
//! account's pause, which the server keeps.
//!
//! Sans I/O: [`MfaLoginStep::answer`] gives the body to send; the app sends
//! it to `POST /auth/session/login` (with `friendly_name` etc.) and feeds
//! the result to [`MfaLoginStep::on_sent`]; when that asks for a
//! [`Step::NewTicket`], the app signs in with the password again and feeds
//! [`MfaLoginStep::on_new_ticket`].

use serde_json::{Value, json};

/// msgids of the dialog
pub mod msg {
    pub const LOCKED_OUT: &str = "Too many wrong codes. Wait 15 minutes and try again.";
    pub const RAN_OUT: &str = "The sign-in step ran out. Please sign in again.";
    pub const WRONG_RECOVERY: &str = "This recovery code didn't work. Check it and try again.";
    pub const WRONG_PASSWORD: &str = "This password didn't work. Check it and try again.";
    pub const WRONG_CODE: &str = "This code didn't work. Wait for the next code and enter it once.";
}

/// Authenticator apps show a code as `123 456` and a paste can bring a space
/// or a line break: only the digits are sent. A recovery code is sent as
/// written, without the space around it. Anything else as it is.
pub fn normalise_mfa_response(response: &Value) -> Value {
    if let Some(code) = response.get("totp_code").and_then(Value::as_str) {
        let digits: String = code.chars().filter(|c| !c.is_whitespace()).collect();
        return json!({ "totp_code": digits });
    }
    if let Some(code) = response.get("recovery_code").and_then(Value::as_str) {
        return json!({ "recovery_code": code.trim() });
    }
    response.clone()
}

/// The server's error type, from an error object or a JSON string
pub fn error_type(error: &Value) -> Option<String> {
    let parsed;
    let value = match error {
        Value::String(text) => {
            parsed = serde_json::from_str::<Value>(text).ok()?;
            &parsed
        }
        other => other,
    };
    value.get("type").and_then(Value::as_str).map(str::to_owned)
}

/// An error the dialog shows (`translatedError(msgid, cause)`)
#[derive(Clone, Debug, PartialEq)]
pub struct MfaError {
    pub msgid: &'static str,
    /// The server's answer, for the details
    pub cause: Option<Value>,
}

/// How the step ends
#[derive(Clone, Debug, PartialEq)]
pub enum MfaLoginOutcome {
    /// The server took the code: the new session (or `Disabled`)
    SignedIn(Value),
    /// The step can't go on: back to the password form with this message
    Restart(MfaError),
}

/// What the app does next
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Done(MfaLoginOutcome),
    /// Show this in the dialog; the person can try again there
    Error(MfaError),
    /// Network trouble and the like: show the error as it is; the ticket
    /// stays good
    Rethrow(Value),
    /// Sign in with the password again for a new ticket, then
    /// [`MfaLoginStep::on_new_ticket`]
    NewTicket,
}

/// `MfaLoginStep`
#[derive(Clone, Debug)]
pub struct MfaLoginStep {
    ticket: String,
    /// The answer last sent (normalised), and the refusal of it
    last: Value,
    refusal: Option<Value>,
}

impl MfaLoginStep {
    /// `ticket`: the ticket of the password step
    pub fn new(ticket: impl Into<String>) -> Self {
        Self {
            ticket: ticket.into(),
            last: Value::Null,
            refusal: None,
        }
    }

    pub fn ticket(&self) -> &str {
        &self.ticket
    }

    /// The body of one answer: `{ mfa_response, mfa_ticket }`
    pub fn answer(&mut self, response: &Value) -> Value {
        let mfa_response = normalise_mfa_response(response);
        self.last = mfa_response.clone();
        json!({ "mfa_response": mfa_response, "mfa_ticket": self.ticket })
    }

    /// The server answered the body of [`answer`](Self::answer): `Ok(session)`
    /// or `Err(error)` (an API error object, its JSON text, or anything
    /// else for network trouble).
    pub fn on_sent(&mut self, result: Result<Value, Value>) -> Step {
        let session = match result {
            Ok(session) => session,
            Err(error) => {
                return match error_type(&error).as_deref() {
                    Some("LockedOut") => Step::Done(MfaLoginOutcome::Restart(MfaError {
                        msgid: msg::LOCKED_OUT,
                        cause: Some(error),
                    })),
                    Some("InvalidToken") => {
                        self.refusal = Some(error);
                        Step::NewTicket
                    }
                    _ => Step::Rethrow(error),
                };
            }
        };
        if session.get("result").and_then(Value::as_str) == Some("MFA") {
            // not expected after an answer; carry on with what the server sent
            self.ticket = session
                .get("ticket")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            return Step::Error(MfaError {
                msgid: wrong_answer(&self.last),
                cause: None,
            });
        }
        Step::Done(MfaLoginOutcome::SignedIn(session))
    }

    /// The password sign-in for a new ticket answered
    pub fn on_new_ticket(&mut self, result: Result<Value, Value>) -> Step {
        let fresh = match result {
            Ok(fresh) => fresh,
            Err(error) => {
                return Step::Done(MfaLoginOutcome::Restart(MfaError {
                    msgid: msg::RAN_OUT,
                    cause: Some(error),
                }));
            }
        };
        // two-factor was turned off meanwhile: the password was enough
        if fresh.get("result").and_then(Value::as_str) != Some("MFA") {
            return Step::Done(MfaLoginOutcome::SignedIn(fresh));
        }
        self.ticket = fresh
            .get("ticket")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        Step::Error(MfaError {
            msgid: wrong_answer(&self.last),
            cause: self.refusal.take(),
        })
    }
}

/// What to tell the person whose answer was refused
pub fn wrong_answer(response: &Value) -> &'static str {
    if response.get("recovery_code").is_some() {
        msg::WRONG_RECOVERY
    } else if response.get("password").is_some() {
        msg::WRONG_PASSWORD
    } else {
        msg::WRONG_CODE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signed_in() -> Value {
        json!({"result": "Success", "_id": "s", "token": "t", "user_id": "u"})
    }
    fn api_error(kind: &str) -> Value {
        json!({"type": kind})
    }
    fn fresh(ticket: &str) -> Value {
        json!({"result": "MFA", "ticket": ticket, "allowed_methods": ["Totp"]})
    }

    #[test]
    fn code_loses_spaces() {
        assert_eq!(
            normalise_mfa_response(&json!({"totp_code": " 123 456\n"})),
            json!({"totp_code": "123456"})
        );
        assert_eq!(
            normalise_mfa_response(&json!({"totp_code": "12\t34 56"})),
            json!({"totp_code": "123456"})
        );
    }

    #[test]
    fn recovery_code_trimmed() {
        assert_eq!(
            normalise_mfa_response(&json!({"recovery_code": "  abcd-efgh "})),
            json!({"recovery_code": "abcd-efgh"})
        );
    }

    #[test]
    fn sends_code_without_spaces_and_signs_in() {
        let mut s = MfaLoginStep::new("first");
        let body = s.answer(&json!({"totp_code": "123 456"}));
        assert_eq!(
            body,
            json!({"mfa_response": {"totp_code": "123456"}, "mfa_ticket": "first"})
        );
        assert_eq!(
            s.on_sent(Ok(signed_in())),
            Step::Done(MfaLoginOutcome::SignedIn(signed_in()))
        );
    }

    #[test]
    fn wrong_code_said_and_next_try_new_ticket() {
        let mut s = MfaLoginStep::new("first");
        s.answer(&json!({"totp_code": "000000"}));
        assert_eq!(s.on_sent(Err(api_error("InvalidToken"))), Step::NewTicket);
        let step = s.on_new_ticket(Ok(fresh("fresh")));
        assert!(matches!(
            step,
            Step::Error(MfaError {
                msgid: msg::WRONG_CODE,
                ..
            })
        ));
        let body = s.answer(&json!({"totp_code": "123456"}));
        assert_eq!(body["mfa_ticket"], "fresh");
        assert!(matches!(
            s.on_sent(Ok(signed_in())),
            Step::Done(MfaLoginOutcome::SignedIn(_))
        ));
    }

    #[test]
    fn three_wrong_then_right_never_same_ticket() {
        let mut s = MfaLoginStep::new("first");
        let mut used = vec![];
        for i in 1..=3 {
            used.push(s.answer(&json!({"totp_code": "000000"}))["mfa_ticket"].clone());
            assert_eq!(s.on_sent(Err(api_error("InvalidToken"))), Step::NewTicket);
            assert!(matches!(
                s.on_new_ticket(Ok(fresh(&format!("t{i}")))),
                Step::Error(_)
            ));
        }
        used.push(s.answer(&json!({"totp_code": "123456"}))["mfa_ticket"].clone());
        assert!(matches!(
            s.on_sent(Ok(signed_in())),
            Step::Done(MfaLoginOutcome::SignedIn(_))
        ));
        assert_eq!(
            used,
            vec![json!("first"), json!("t1"), json!("t2"), json!("t3")]
        );
    }

    #[test]
    fn wrong_code_details_name_server_answer() {
        let mut s = MfaLoginStep::new("first");
        s.answer(&json!({"totp_code": "000000"}));
        s.on_sent(Err(api_error("InvalidToken")));
        let Step::Error(error) = s.on_new_ticket(Ok(fresh("fresh"))) else {
            panic!()
        };
        assert_eq!(error.cause.unwrap()["type"], "InvalidToken");
    }

    #[test]
    fn wrong_recovery_code_own_words() {
        let mut s = MfaLoginStep::new("first");
        s.answer(&json!({"recovery_code": "nope"}));
        s.on_sent(Err(api_error("InvalidToken")));
        assert!(matches!(
            s.on_new_ticket(Ok(fresh("f"))),
            Step::Error(MfaError {
                msgid: msg::WRONG_RECOVERY,
                ..
            })
        ));
    }

    #[test]
    fn no_new_ticket_goes_back_to_password() {
        let mut s = MfaLoginStep::new("first");
        s.answer(&json!({"totp_code": "123456"}));
        s.on_sent(Err(api_error("InvalidToken")));
        assert!(matches!(
            s.on_new_ticket(Err(api_error("InvalidCredentials"))),
            Step::Done(MfaLoginOutcome::Restart(MfaError {
                msgid: msg::RAN_OUT,
                ..
            }))
        ));
    }

    #[test]
    fn locked_out_goes_back_with_wait() {
        let mut s = MfaLoginStep::new("first");
        s.answer(&json!({"totp_code": "123456"}));
        assert!(matches!(
            s.on_sent(Err(api_error("LockedOut"))),
            Step::Done(MfaLoginOutcome::Restart(MfaError {
                msgid: msg::LOCKED_OUT,
                ..
            }))
        ));
    }

    #[test]
    fn json_string_answer_read_same() {
        let mut s = MfaLoginStep::new("first");
        s.answer(&json!({"totp_code": "123456"}));
        assert!(matches!(
            s.on_sent(Err(json!("{\"type\":\"LockedOut\"}"))),
            Step::Done(MfaLoginOutcome::Restart(_))
        ));
    }

    #[test]
    fn network_failure_keeps_ticket() {
        let mut s = MfaLoginStep::new("first");
        s.answer(&json!({"totp_code": "123456"}));
        let offline = json!("Failed to fetch");
        assert_eq!(s.on_sent(Err(offline.clone())), Step::Rethrow(offline));
        assert_eq!(
            s.answer(&json!({"totp_code": "123456"}))["mfa_ticket"],
            "first"
        );
    }

    #[test]
    fn two_factor_turned_off_meanwhile() {
        let mut s = MfaLoginStep::new("first");
        s.answer(&json!({"totp_code": "123456"}));
        s.on_sent(Err(api_error("InvalidToken")));
        assert_eq!(
            s.on_new_ticket(Ok(signed_in())),
            Step::Done(MfaLoginOutcome::SignedIn(signed_in()))
        );
    }
}
