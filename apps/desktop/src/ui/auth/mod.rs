//! The sign-in and sign-up flows of the web's `src/mount.tsx`
//! `loginRoutes()` (`components/auth/src/flows/*`), drawn inside the
//! signed-out page of `login.rs`. One [`Route`] per web path; the state a
//! flow keeps while it is open lives in [`Flow`].
//!
//! | web path | route | web file | native |
//! |---|---|---|---|
//! | `/login`, `/login/auth` | [`Route::Login`] | `FlowLogin.tsx`, `FlowMfaStep.tsx` | `login.rs` |
//! | `/login/create[/:code]` | [`Route::Create`] | `FlowCreate.tsx`, `SignUpConsent.tsx` | `flows.rs` |
//! | `/login/reset` | [`Route::Reset`] | `FlowReset.tsx` | `flows.rs` |
//! | `/login/reset/:token` | [`Route::ConfirmReset`] | `FlowConfirmReset.tsx` | `flows.rs` |
//! | `/login/resend` | [`Route::Resend`] | `FlowResend.tsx` | `flows.rs` |
//! | `/login/check` | [`Route::Check`] | `FlowCheck.tsx`, `MailProvider.tsx` | `flows.rs`, [`mail_provider`] |
//! | `/login/verify/:token` | [`Route::Verify`] | `FlowVerify.tsx` | `flows.rs` |
//! | `/login/confirm-change/:token` | [`Route::ConfirmChange`] | `FlowConfirmChange.tsx` | `flows.rs` |
//! | `/login/revert-email/:id/:token` | [`Route::RevertEmail`] | `FlowRevertEmail.tsx` | `flows.rs` |
//! | `/login/delete/:token` | [`Route::Delete`] | `FlowDelete.tsx` | `flows.rs` |
//! | (sign-in refused) | [`Flow::Restricted`] | `FlowRestricted.tsx` | `flows.rs` |
//!
//! Links from e-mails (`https://<app>/login/verify/…` and the same path
//! under `zrzur://`) come in through [`open_link`].

pub(crate) mod flows;
pub(super) mod invite;
// (G-194, G-195) username and age after signing in
pub(crate) mod steps;

#[allow(unused_imports)]
pub use invite::take_pending_invite;

use std::sync::Mutex;

use serde_json::Value;
use zrzur_core::ApiError;

/// One page of the signed-out flows, as the web's router names them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    Login,
    Create {
        code: Option<String>,
    },
    Reset,
    ConfirmReset {
        token: String,
    },
    Resend,
    Check {
        email: String,
        reset: bool,
    },
    Verify {
        token: String,
    },
    ConfirmChange {
        token: String,
    },
    RevertEmail {
        id: String,
        token: String,
    },
    Delete {
        token: String,
    },
    /// `/invite/:code`: the invite page (signed out)
    Invite {
        code: String,
    },
}

/// A token or id from a link: only the characters the server makes them
/// of, so nothing else reaches a request path.
fn token(s: &str) -> Option<String> {
    let ok = !s.is_empty()
        && s.len() <= 128
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    ok.then(|| s.to_owned())
}

impl Route {
    /// The route of a web path (`/login/verify/abc`), of a full link to the
    /// app (`https://zrzur.com/login/verify/abc`, `zrzur://login/verify/abc`)
    /// or of the same under an instance (`/i/<host>/login/…`). `None` when
    /// it is not a sign-in page.
    pub fn parse(link: &str) -> Option<Route> {
        let mut path = link.trim();
        if let Some(rest) = path.strip_prefix("zrzur://") {
            path = rest;
        } else if let Some(i) = path.find("://") {
            let rest = &path[i + 3..];
            path = rest.find('/').map(|j| &rest[j..]).unwrap_or("");
        }
        let path = path.split(['?', '#']).next().unwrap_or("");
        let mut parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        if parts.first() == Some(&"i") && parts.len() >= 2 {
            parts.drain(..2);
        }
        if let ["invite", code] = parts[..] {
            return invite::is_invite_code(code).then(|| Route::Invite {
                code: code.to_owned(),
            });
        }
        if parts.first() != Some(&"login") {
            return None;
        }
        Some(match parts[1..] {
            [] | ["auth"] => Route::Login,
            ["create"] => Route::Create { code: None },
            ["create", code] => Route::Create { code: token(code) },
            ["reset"] => Route::Reset,
            ["reset", t] => Route::ConfirmReset { token: token(t)? },
            ["resend"] => Route::Resend,
            ["check"] => Route::Check {
                email: String::new(),
                reset: false,
            },
            ["verify", t] => Route::Verify { token: token(t)? },
            ["confirm-change", t] => Route::ConfirmChange { token: token(t)? },
            ["revert-email", id, t] => Route::RevertEmail {
                id: token(id)?,
                token: token(t)?,
            },
            ["delete", t] => Route::Delete { token: token(t)? },
            // the web's catch-all `/*` is the login form
            _ => Route::Login,
        })
    }
}

static PENDING: Mutex<Option<Route>> = Mutex::new(None);

/// Hands a link from outside (the `zrzur://` protocol, a second start of
/// the app with a link) to the signed-out page: e.g.
/// `zrzur://login/verify/<token>` or `https://zrzur.com/login/reset/<token>`.
/// Returns false (and does nothing) when the link is not a sign-in page.
/// The page shows it on its next frame; a signed-in window keeps it until
/// it shows the signed-out page again.
pub fn open_link(link: &str, cx: &mut gpui::App) -> bool {
    let Some(route) = Route::parse(link) else {
        return false;
    };
    if let Ok(mut pending) = PENDING.lock() {
        *pending = Some(route);
    }
    cx.refresh_windows();
    true
}

/// Development: `ZRZUR_AUTH_LINK=/login/reset` opens that page at start
/// (for screenshots of every flow).
pub(super) fn dev_link() {
    if cfg!(debug_assertions)
        && let Some(route) = std::env::var("ZRZUR_AUTH_LINK")
            .ok()
            .and_then(|l| Route::parse(&l))
        && let Ok(mut pending) = PENDING.lock()
    {
        *pending = Some(route);
    }
}

/// The link [`open_link`] left for the page, once.
pub(super) fn take_pending() -> Option<Route> {
    PENDING.lock().ok().and_then(|mut p| p.take())
}

/// What a flow keeps while it is open (the web's signals).
pub(super) enum Flow {
    /// `FlowLogin` (its steps are `login.rs`'s `Step`)
    Login,
    /// `FlowRestricted`, in place of the login form
    Restricted(Restriction),
    Create {
        code: Option<String>,
    },
    Reset,
    ConfirmReset {
        token: String,
    },
    Resend,
    Check {
        email: String,
        reset: bool,
    },
    Verify {
        token: String,
        state: Verify,
    },
    ConfirmChange {
        token: String,
        state: Change,
    },
    RevertEmail {
        id: String,
        token: String,
        state: Revert,
    },
    Delete {
        state: Deleted,
    },
    /// `InvitePage`, a page of its own
    Invite {
        code: String,
        state: invite::Invite,
    },
}

pub(super) enum Verify {
    Verifying,
    /// an account made from an invite link has no password yet
    Password,
    Error {
        bad_link: bool,
        message: String,
    },
    Success {
        ticket: Option<String>,
        login_error: Option<String>,
    },
}

pub(super) enum Change {
    Loading,
    Invalid,
    Open {
        two_factor: bool,
        new_email: Option<String>,
        reason: String,
        failed: bool,
    },
    Done {
        accepted: bool,
        two_factor: bool,
    },
}

pub(super) enum Revert {
    Ask,
    Done,
    Error {
        kind: Option<String>,
        message: String,
    },
}

pub(super) enum Deleted {
    Waiting,
    Done,
    Error,
}

/// `AccountRestriction`: what the server says about a closed account.
#[derive(Clone, Debug, Default)]
pub(super) struct Restriction {
    pub kind: String,
    pub until: Option<String>,
    pub reason: Option<String>,
    pub reference: Option<String>,
    pub appealable: Option<bool>,
}

/// `isRestrictedSignIn`: the sign-in refusal for a closed account, with
/// what the server said about it. The pinned error types do not know
/// `AccountRestricted`, so it arrives as an unread body.
pub(super) fn restriction_of(e: &ApiError) -> Option<Restriction> {
    let body = match e {
        ApiError::Status { body, .. } => body.clone(),
        ApiError::Server { error, .. } => serde_json::to_string(error).ok()?,
        _ => return None,
    };
    match serde_json::from_str::<Value>(&body) {
        Ok(v) => {
            if v.get("type").and_then(Value::as_str) != Some("AccountRestricted") {
                return None;
            }
            let r = v.get("restriction").cloned().unwrap_or(Value::Null);
            let text = |k: &str| {
                r.get(k)
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .filter(|s| !s.is_empty())
            };
            Some(Restriction {
                kind: text("kind").unwrap_or_else(|| "Disabled".into()),
                until: text("until"),
                reason: text("reason"),
                reference: text("reference"),
                appealable: r.get("appealable").and_then(Value::as_bool),
            })
        }
        // cut short (a long reason): the kind is still readable
        Err(_) if body.contains("\"AccountRestricted\"") => {
            let kind = ["DeletionScheduled", "Banned", "Suspended"]
                .into_iter()
                .find(|k| body.contains(&format!("\"{k}\"")))
                .unwrap_or("Disabled");
            Some(Restriction {
                kind: kind.into(),
                ..Default::default()
            })
        }
        Err(_) => None,
    }
}

/// The server's error type of a failed request, also for bodies the
/// pinned error types cannot read.
pub(super) fn error_kind(e: &ApiError) -> Option<String> {
    e.kind().or_else(|| match e {
        ApiError::Status { body, .. } => serde_json::from_str::<Value>(body)
            .ok()?
            .get("type")
            .and_then(Value::as_str)
            .map(str::to_owned),
        _ => None,
    })
}

/// `mapMailProvider`: the name and web address of the mail service of an
/// address, so "Open Gmail" can take the person there.
pub fn mail_provider(email: &str) -> Option<(String, String)> {
    let domain = email.split_once('@')?.1.trim();
    // the address was typed by the person: keep only a plain host name
    if domain.is_empty()
        || !domain
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    {
        return None;
    }
    let named = |name: &str, url: &str| Some((name.to_owned(), url.to_owned()));
    match domain {
        "gmail.com" | "googlemail.com" => named("Gmail", "https://gmail.com"),
        "tuta.io" => named("Tutanota", "https://mail.tutanota.com"),
        "outlook.com" | "hotmail.com" | "outlook.jp" | "outlook.fr" | "outlook.dk"
        | "outlook.com.ar" | "outlook.com.au" | "outlook.at" | "outlook.be" | "outlook.com.br"
        | "outlook.cl" | "outlook.cz" | "outlook.com.gr" | "outlook.co.il" | "outlook.in"
        | "outlook.co.id" | "outlook.ie" | "outlook.it" | "outlook.hu" | "outlook.kr"
        | "outlook.lv" | "outlook.my" | "outlook.co.nz" | "outlook.com.pe" | "outlook.ph"
        | "outlook.pt" | "outlook.sa" | "outlook.sg" | "outlook.sk" | "outlook.es"
        | "outlook.co.th" | "outlook.com.tr" | "outlook.com.vn" => {
            named("Outlook", "https://outlook.live.com")
        }
        "yahoo.com" => named("Yahoo", "https://mail.yahoo.com"),
        "wp.pl" => named("WP Poczta", "https://poczta.wp.pl"),
        "protonmail.com" | "protonmail.ch" | "pm.me" => {
            named("ProtonMail", "https://mail.protonmail.com")
        }
        "seznam.cz" | "email.cz" | "post.cz" => named("Seznam", "https://email.seznam.cz"),
        "zoho.com" => named("Zoho Mail", "https://mail.zoho.com/zm/"),
        "aol.com" | "aim.com" => named("AOL Mail", "https://mail.aol.com/"),
        "icloud.com" => named("iCloud Mail", "https://mail.icloud.com/"),
        "mail.com" | "email.com" => named("mail.com", "https://www.mail.com/mail/"),
        "yandex.ru" | "yandex.by" | "yandex.ua" | "yandex.com" => {
            named("Yandex Mail", "https://mail.yandex.com/")
        }
        "hey.com" => named("HEY", "https://app.hey.com/"),
        "mail.ru" | "bk.ru" | "inbox.ru" | "list.ru" | "internet.ru" => {
            named("Mail.ru", "https://mail.ru/")
        }
        "rambler.ru" | "lenta.ru" | "autorambler.ru" | "myrambler.ru" | "ro.ru" | "rambler.ua" => {
            named("Rambler", "https://rambler.ru/")
        }
        _ => Some((domain.to_owned(), format!("https://{domain}"))),
    }
}

/// `passwordStrength`: 1 (weak) to 4 (strong), 0 for nothing typed.
pub fn password_strength(value: &str) -> u8 {
    if value.is_empty() {
        return 0;
    }
    let chars: Vec<char> = value.chars().collect();
    let distinct: std::collections::HashSet<&char> = chars.iter().collect();
    if chars.len() < MIN_PASSWORD || distinct.len() < 4 {
        return 1;
    }
    let lower = chars.iter().any(|c| c.is_lowercase());
    let upper = chars.iter().any(|c| c.is_uppercase());
    let digit = chars.iter().any(|c| c.is_numeric());
    let other = chars.iter().any(|c| !c.is_alphanumeric());
    let kinds = [lower, upper, digit, other]
        .into_iter()
        .filter(|k| *k)
        .count();
    // letters of scripts without case (Arabic, Chinese) count like a mix
    let uncased = chars
        .iter()
        .any(|c| c.is_alphabetic() && !c.is_lowercase() && !c.is_uppercase())
        as usize;
    let mut points = kinds + uncased;
    if chars.len() >= 14 {
        points += 1;
    }
    if chars.len() >= 20 {
        points += 1;
    }
    match points {
        5.. => 4,
        4 => 3,
        2..=3 => 2,
        _ => 1,
    }
}

/// The server's `MIN_PASSWORD_LENGTH` (the web's `new-password` field).
pub const MIN_PASSWORD: usize = 10;

/// A light check of an address, like the browser's `type="email"`.
pub fn looks_like_email(s: &str) -> bool {
    match s.split_once('@') {
        Some((user, host)) => {
            !user.is_empty()
                && !host.is_empty()
                && !s.contains(char::is_whitespace)
                && !host.starts_with('.')
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_web_paths_and_links() {
        assert_eq!(Route::parse("/login"), Some(Route::Login));
        assert_eq!(Route::parse("/login/auth"), Some(Route::Login));
        assert_eq!(
            Route::parse("zrzur://login/verify/abc_D-1"),
            Some(Route::Verify {
                token: "abc_D-1".into()
            })
        );
        assert_eq!(
            Route::parse("https://zrzur.com/login/reset/tok?x=1"),
            Some(Route::ConfirmReset {
                token: "tok".into()
            })
        );
        assert_eq!(
            Route::parse("/i/example.org/login/revert-email/a/b"),
            Some(Route::RevertEmail {
                id: "a".into(),
                token: "b".into()
            })
        );
        assert_eq!(Route::parse("/login/verify/a%2Fb"), None);
        assert_eq!(Route::parse("/server/x"), None);
        assert_eq!(
            Route::parse("zrzur://invite/Ab12"),
            Some(Route::Invite {
                code: "Ab12".into()
            })
        );
    }

    /// A link opens a page, never a server: the host in it is dropped, and
    /// no [`Route`] carries one.
    #[test]
    fn a_link_cannot_choose_the_server() {
        for link in [
            "zrzur://login/verify/abc?api=https://evil.example",
            "https://evil.example/login/verify/abc",
            "/i/evil.example/login/verify/abc#server=evil.example",
        ] {
            assert_eq!(
                Route::parse(link),
                Some(Route::Verify {
                    token: "abc".into()
                }),
                "{link}"
            );
        }
        assert_eq!(
            Route::parse("zrzur://login/server/evil.example"),
            Some(Route::Login)
        );
        assert_eq!(Route::parse("zrzur://connect/evil.example"), None);
    }

    #[test]
    fn strength_like_the_web() {
        assert_eq!(password_strength(""), 0);
        assert_eq!(password_strength("short"), 1);
        assert_eq!(password_strength("aaaaaaaaaa"), 1);
        assert_eq!(password_strength("abcdefghij"), 1);
        assert_eq!(password_strength("abcdefghi1"), 2);
        assert_eq!(password_strength("Abcdefghi1"), 2);
        assert_eq!(password_strength("Abcdefgh1!"), 3);
        assert_eq!(password_strength("Abcdefgh1!xyzw"), 4);
    }

    #[test]
    fn mail_providers() {
        assert_eq!(mail_provider("a@gmail.com").unwrap().0, "Gmail");
        assert_eq!(
            mail_provider("a@example.org").unwrap().1,
            "https://example.org"
        );
        assert!(mail_provider("a@bad host").is_none());
        assert!(mail_provider("nobody").is_none());
    }
}
