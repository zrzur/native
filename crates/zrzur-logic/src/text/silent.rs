//! Port of `components/app/interface/scheduled/silent.ts`: silent messages,
//! sent without a push or desktop notification (message flag
//! SuppressNotifications, bit 1). Start the text with `@silent` or turn on
//! "Send silently" for the next message.

/// `SILENT_FLAG`: the message flags value of a silent message.
pub const SILENT_FLAG: u32 = 1 << 1;

const WORD: &str = "@silent";

/// JavaScript's `\s`.
fn is_js_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

/// `takeSilentPrefix`: a leading `@silent` (any case, then white space or the
/// end, `/^@silent(?:\s+|$)/i`) taken off. Returns `(content, silent)`.
pub fn take_silent_prefix(content: Option<&str>) -> (String, bool) {
    let text = content.unwrap_or("");
    let matched = text
        .get(..WORD.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(WORD));
    if !matched {
        return (text.to_string(), false);
    }
    let rest = &text[WORD.len()..];
    let after = rest.trim_start_matches(is_js_space);
    if !rest.is_empty() && after.len() == rest.len() {
        // "@silently": not the whole word
        return (text.to_string(), false);
    }
    (after.to_string(), true)
}

/// `flagsFor`: the flags to send with a message.
pub fn flags_for(silent: bool) -> Option<u32> {
    silent.then_some(SILENT_FLAG)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taken_off_and_silent() {
        assert_eq!(
            take_silent_prefix(Some("@silent good night")),
            ("good night".into(), true)
        );
        assert_eq!(
            take_silent_prefix(Some("@SILENT\nline")),
            ("line".into(), true)
        );
        assert_eq!(take_silent_prefix(Some("@silent")), ("".into(), true));
    }

    #[test]
    fn only_at_start_whole_word() {
        assert!(!take_silent_prefix(Some("hi @silent")).1);
        assert!(!take_silent_prefix(Some("@silently")).1);
        assert!(!take_silent_prefix(Some(" @silent x")).1);
        assert_eq!(take_silent_prefix(None), ("".into(), false));
        assert_eq!(take_silent_prefix(Some("@sil")), ("@sil".into(), false));
        assert_eq!(
            take_silent_prefix(Some("@silenté")),
            ("@silenté".into(), false)
        );
    }

    #[test]
    fn suppress_notifications_bit() {
        assert_eq!(SILENT_FLAG, 2);
        assert_eq!(flags_for(true), Some(2));
        assert_eq!(flags_for(false), None);
    }
}
