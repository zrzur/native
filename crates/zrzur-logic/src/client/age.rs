//! Port of `components/client/age.ts` (and the msgids of `ageTexts.tsx`).
//!
//! The signed-in account's age information. Zrzur keeps only the year and
//! month of birth, as stated by the user. The server works out the age group
//! and enforces every rule; this module only mirrors its answer so the app
//! can show the right screen. Nothing here grants access.
//!
//! Routes: `client.account.fetchAge()` (`GET /auth/account/age`-like, see
//! routes.rs) on sign-in, `client.account.changeAge(birthMonth)` from the
//! AgeRequired step (controller.rs). A failed fetch keeps the age unknown.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The youngest age Zrzur allows
pub const MINIMUM_AGE: i64 = 16;

/// msgid: the "are you sure?" text for an under-16 answer (`UnderMinimumConfirmText`)
pub const UNDER_MINIMUM_CONFIRM_TEXT: &str = "Zrzur is only for people aged 16 and older. If you continue, a new account is removed. An account that already exists is limited and our team reviews it; entering an older age afterwards does not lift the limit. If you made a mistake, go back.";
/// msgid: the sentence after a new account was refused and removed (`AgeRefusedText`)
pub const AGE_REFUSED_TEXT: &str =
    "Zrzur is only for people aged 16 and older. We did not keep anything from your sign-up.";

/// Age group (`AgeBand`)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgeBand {
    Unknown,
    UnderMinimum,
    Teen,
    AdultDeclared,
}

/// Access to mature content (`MatureAccess`)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatureAccess {
    Allowed,
    AgeUnknown,
    Minor,
    VerificationRequired,
}

/// `AccountAgeInfo`, only ever returned to the account owner
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountAge {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub birth_month: Option<String>,
    pub band: AgeBand,
    pub mature_access: MatureAccess,
    pub can_raise: bool,
}

/// The account's age (the web's signals). `age`: `None` not loaded yet,
/// `Some(None)` the server has no age rules, `Some(Some(_))` its answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgeState {
    pub age: Option<Option<AccountAge>>,
    /// "Add your month and year of birth" is closed unless the person opens it
    pub prompt_dismissed: bool,
}

impl Default for AgeState {
    fn default() -> Self {
        Self {
            age: None,
            prompt_dismissed: true,
        }
    }
}

impl AgeState {
    fn known(&self) -> Option<&AccountAge> {
        self.age.as_ref().and_then(Option::as_ref)
    }

    /// `setAccountAge`
    pub fn set_account_age(&mut self, age: Option<Option<AccountAge>>) {
        self.age = age;
    }

    /// `refreshAccountAge`: the fetch's answer; a failure keeps it unknown
    pub fn take_fetched(&mut self, answer: Result<Option<AccountAge>, ()>) {
        if let Ok(age) = answer {
            self.age = Some(age);
        }
    }

    /// `setAgePromptDismissed`
    pub fn set_age_prompt_dismissed(&mut self, dismissed: bool) {
        self.prompt_dismissed = dismissed;
    }

    /// Whether mature content may be opened, and if not, why
    pub fn mature_access(&self) -> MatureAccess {
        self.known()
            .map_or(MatureAccess::AgeUnknown, |a| a.mature_access)
    }

    /// Whether content marked as mature may be shown
    pub fn can_view_mature(&self) -> bool {
        self.mature_access() == MatureAccess::Allowed
    }

    /// Whether this account gets the privacy kept for minors (under 18 or
    /// no age given: fails closed, as the server does)
    pub fn direct_messages_friends_only(&self) -> bool {
        direct_messages_friends_only(self.known())
    }

    /// Whether to show the month and year of birth prompt (only once opened)
    pub fn should_ask_for_age(&self) -> bool {
        self.known().is_some_and(|a| a.band == AgeBand::Unknown) && !self.prompt_dismissed
    }

    /// `resetAccountAge`: forget the age when signing out
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// `directMessagesFriendsOnly(age)`
pub fn direct_messages_friends_only(age: Option<&AccountAge>) -> bool {
    age.is_some_and(|a| {
        matches!(
            a.band,
            AgeBand::Teen | AgeBand::UnderMinimum | AgeBand::Unknown
        )
    })
}

/// Format a year and month as the `YYYY-MM` value the API expects
pub fn to_birth_month(year: i64, month: u32) -> String {
    format!("{year:04}-{month:02}")
}

/// `Number(...)` of one part: NaN for anything else
fn js_number(part: Option<&str>) -> f64 {
    match part {
        None => f64::NAN,
        Some(p) if p.trim().is_empty() => 0.0,
        Some(p) => p.trim().parse::<f64>().unwrap_or(f64::NAN),
    }
}

/// Split a `YYYY-MM` value into year and month (NaN where not a number,
/// as `Number()` gives)
pub fn from_birth_month(value: &str) -> (f64, f64) {
    let mut parts = value.split('-');
    (js_number(parts.next()), js_number(parts.next()))
}

/// Whether a `YYYY-MM` birth month is below the minimum age. Only used to
/// ask "are you sure?" before sending it; the server decides.
/// `now_month` is 1-12.
pub fn is_under_minimum_age(value: &str, now_year: i64, now_month: u32) -> bool {
    let (year, month) = from_birth_month(value);
    // `!year || !month`: 0 and NaN
    if year == 0.0 || year.is_nan() || month == 0.0 || month.is_nan() {
        return false;
    }
    let born = year * 12.0 + (month - 1.0);
    let today = (now_year * 12 + (now_month as i64 - 1)) as f64;
    born >= today - (MINIMUM_AGE * 12) as f64
}

/// Whether the server refused an age because the person is under the
/// minimum (the error arrives as an object or as the JSON text of one)
pub fn is_age_refusal(error: &Value) -> bool {
    match error {
        Value::Null | Value::Bool(false) => false,
        Value::String(s) => !s.is_empty() && s.contains("AgeRequirementNotMet"),
        other => other.to_string().contains("AgeRequirementNotMet"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn adult() -> AccountAge {
        AccountAge {
            birth_month: Some("1990-03".into()),
            band: AgeBand::AdultDeclared,
            mature_access: MatureAccess::Allowed,
            can_raise: true,
        }
    }

    fn unknown() -> AccountAge {
        AccountAge {
            birth_month: None,
            band: AgeBand::Unknown,
            mature_access: MatureAccess::AgeUnknown,
            can_raise: false,
        }
    }

    #[test]
    fn birth_month_format_and_round_trip() {
        assert_eq!(to_birth_month(1990, 3), "1990-03");
        assert_eq!(to_birth_month(2008, 12), "2008-12");
        assert_eq!(from_birth_month(&to_birth_month(2001, 7)), (2001.0, 7.0));
    }

    #[test]
    fn mature_closed_while_loading_or_unknown() {
        let mut s = AgeState::default();
        assert_eq!(s.age, None);
        assert!(!s.can_view_mature());
        assert_eq!(s.mature_access(), MatureAccess::AgeUnknown);
        s.set_account_age(Some(None));
        assert!(!s.can_view_mature());
        s.set_account_age(Some(Some(unknown())));
        assert!(!s.can_view_mature());
    }

    #[test]
    fn mature_follows_server_only() {
        let mut s = AgeState::default();
        s.set_account_age(Some(Some(adult())));
        assert!(s.can_view_mature());
        s.set_account_age(Some(Some(AccountAge {
            band: AgeBand::Teen,
            mature_access: MatureAccess::Minor,
            ..adult()
        })));
        assert!(!s.can_view_mature());
        s.set_account_age(Some(Some(AccountAge {
            mature_access: MatureAccess::VerificationRequired,
            ..adult()
        })));
        assert!(!s.can_view_mature());
    }

    #[test]
    fn prompt_never_asks_by_itself() {
        let mut s = AgeState::default();
        s.set_account_age(Some(Some(unknown())));
        assert!(!s.should_ask_for_age());
    }

    #[test]
    fn prompt_asks_once_opened_and_closes() {
        let mut s = AgeState::default();
        s.set_account_age(Some(Some(unknown())));
        s.set_age_prompt_dismissed(false);
        assert!(s.should_ask_for_age());
        s.set_age_prompt_dismissed(true);
        assert!(!s.should_ask_for_age());
        s.set_age_prompt_dismissed(false);
        s.reset();
        s.set_account_age(Some(Some(unknown())));
        assert!(!s.should_ask_for_age());
    }

    #[test]
    fn prompt_not_when_age_on_record() {
        let mut s = AgeState::default();
        s.set_account_age(Some(Some(adult())));
        s.set_age_prompt_dismissed(false);
        assert!(!s.should_ask_for_age());
    }

    #[test]
    fn under_minimum_age() {
        // November 2026
        assert!(is_under_minimum_age("2014-05", 2026, 11));
        assert!(is_under_minimum_age("2010-12", 2026, 11));
        assert!(is_under_minimum_age("2010-11", 2026, 11));
        assert!(!is_under_minimum_age("2010-10", 2026, 11));
        assert!(!is_under_minimum_age("1990-01", 2026, 11));
        assert!(!is_under_minimum_age("", 2026, 11));
    }

    #[test]
    fn age_refusal() {
        assert!(is_age_refusal(&json!(
            "{\"type\":\"AgeRequirementNotMet\"}"
        )));
        assert!(is_age_refusal(&json!({"type": "AgeRequirementNotMet"})));
        assert!(!is_age_refusal(&json!({"type": "AgeNotDeclared"})));
        assert!(!is_age_refusal(&Value::Null));
    }

    #[test]
    fn friends_only_under_18_and_without_age() {
        let teen = AccountAge {
            band: AgeBand::Teen,
            mature_access: MatureAccess::Minor,
            ..adult()
        };
        let under = AccountAge {
            band: AgeBand::UnderMinimum,
            ..teen.clone()
        };
        assert!(direct_messages_friends_only(Some(&teen)));
        assert!(direct_messages_friends_only(Some(&under)));
        assert!(!direct_messages_friends_only(Some(&adult())));
        assert!(direct_messages_friends_only(Some(&unknown())));
        assert!(!direct_messages_friends_only(None));
    }

    #[test]
    fn serde_shape() {
        let a: AccountAge = serde_json::from_value(
            json!({"band": "under_minimum", "mature_access": "verification_required", "can_raise": false}),
        )
        .unwrap();
        assert_eq!(a.band, AgeBand::UnderMinimum);
    }
}
