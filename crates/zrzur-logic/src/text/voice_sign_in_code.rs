//! Port of `src/interface/voiceSignInCode.ts`.

use url::form_urlencoded;

/// `handoffCode`: the `code` of a Zrzur Voice sign-in page address, only as
/// the server makes them (24 of `A-Za-z0-9_-`); anything else is never sent
pub fn handoff_code(search: &str) -> Option<String> {
    let query = search.strip_prefix('?').unwrap_or(search);
    let code = form_urlencoded::parse(query.as_bytes())
        .find(|(k, _)| k == "code")
        .map(|(_, v)| v.into_owned())?;
    (code.len() == 24
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
    .then_some(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_a_server_code() {
        assert_eq!(
            handoff_code("?code=AbCdEfGhIjKlMnOpQrSt_-12").as_deref(),
            Some("AbCdEfGhIjKlMnOpQrSt_-12")
        );
    }

    #[test]
    fn nothing_else() {
        assert_eq!(handoff_code(""), None);
        assert_eq!(handoff_code("?code=short"), None);
        assert_eq!(handoff_code("?code=../../users/@me/aaaaaaaaaaaa"), None);
        assert_eq!(handoff_code("?code=AbCdEfGhIjKlMnOpQrSt_-12x"), None);
    }
}
