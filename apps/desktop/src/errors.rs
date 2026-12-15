//! Server error types in the person's language: a port of the web's
//! `components/i18n/errors.tsx` (same English keys, so the same translations).
//! The keys live in `zrzur_core::errors` (shared); this only translates.

use zrzur_core::ApiError;
use zrzur_i18n::t;

/// Text for a server error type (as kept on a failed outbox entry).
pub fn error_kind_text(kind: &str) -> String {
    t(zrzur_core::errors::outbox_key(kind)).into_owned()
}

/// Text for an API error, as the web shows it.
pub fn error_text(e: &ApiError) -> String {
    t(zrzur_core::errors::error_key(e)).into_owned()
}
