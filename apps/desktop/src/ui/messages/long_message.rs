//! (G-038) A message longer than the limit becomes a text file,
//! `message.txt`, as on the web (`composition/longMessage.ts`, Discord's
//! name): pasted text that would take the message over the limit, or the
//! whole text when Enter (or "Send as a file") is pressed on a message that
//! is already too long.

use std::sync::Arc;

use gpui::App;

use crate::state::{FileSource, OutgoingFile};
use crate::ui::composer_files::ComposerFile;

/// The name Discord gives the file, kept so people recognise it.
pub const FILE_NAME: &str = "message.txt";

/// The server's default when the instance says nothing (`message_length`).
const DEFAULT_MAX: usize = 2000;

/// `messageLength`: Unicode characters, as the server counts them (Rust
/// `chars().count()`).
pub fn message_length(text: &str) -> usize {
    text.chars().count()
}

/// What decides whether text may become `message.txt` here.
#[derive(Clone, Copy, Debug)]
pub struct Rules {
    pub max_length: usize,
    pub can_upload: bool,
    pub max_file_size: u64,
    pub files_in_draft: usize,
    pub max_files: usize,
}

/// `canBecomeFile`: files are allowed here, there is room for one more,
/// and the file is not too big.
pub fn can_become_file(text: &str, rules: &Rules) -> bool {
    rules.can_upload
        && !text.trim().is_empty()
        && rules.files_in_draft < rules.max_files
        && text.len() as u64 <= rules.max_file_size
}

/// `pasteBecomesFile`: the message would be over the limit with the pasted
/// text (judged on the whole message, trimmed as it is sent). Exactly at the
/// limit it is pasted as text.
pub fn paste_becomes_file(pasted: &str, before: &str, after: &str, rules: &Rules) -> bool {
    let result = format!("{before}{pasted}{after}");
    message_length(result.trim()) > rules.max_length && can_become_file(pasted, rules)
}

/// `longMessageFile`: the text, kept exactly as written.
pub fn file(text: &str) -> ComposerFile {
    let bytes = Arc::new(text.as_bytes().to_vec());
    ComposerFile {
        file: OutgoingFile {
            name: FILE_NAME.to_owned(),
            size: bytes.len() as u64,
            content_type: "text/plain".to_owned(),
            source: FileSource::Bytes(bytes),
        },
        image: None,
    }
}

/// `limits().message_length`: the instance's limit, Feather's when it is
/// higher and you have it (Instance.ts `limits`).
pub fn max_length(config: Option<&zrzur_core::routes::InstanceConfig>, cx: &App) -> usize {
    let limits = config.and_then(|c| c.features.get("limits"));
    let base = limits
        .and_then(|l| l.get("default").or_else(|| l.get("new_user")))
        .and_then(|l| l.get("message_length"))
        .and_then(|v| v.as_u64())
        .map(|v| v as usize)
        .unwrap_or(DEFAULT_MAX);
    let plus = crate::ui::modals::plus::plus_active(cx)
        .then(|| crate::ui::modals::plus::plans(cx).map(|p| p.plus.message_length as usize))
        .flatten()
        .unwrap_or(0);
    base.max(plus)
}

/// `isAlmostTooLong`: the counter shows from 200 characters before the limit.
pub fn almost_too_long(len: usize, max: usize) -> bool {
    len + 200 > max
}

/// The counter: what is left (`−` before a negative number), or "Too long"
/// when far over (`wayTooLong`, 9999 past the limit).
pub fn counter(len: usize, max: usize) -> String {
    if len > max + 9999 {
        return zrzur_i18n::t("Too long").into_owned();
    }
    let left = max as i64 - len as i64;
    left.to_string().replace('-', "\u{2212}")
}

/// `tooLongText`: what to do about a message over the limit.
pub fn too_long_text(len: usize, max: usize) -> String {
    // plain digits, like the counter next to the box
    zrzur_i18n::t_args(
        "{over, plural, one {This message is too long. Remove # character to send it (up to {max}).} other {This message is too long. Remove # characters to send it (up to {max}).}}",
        &[
            ("over", zrzur_i18n::Arg::Int(len.saturating_sub(max) as i64)),
            ("max", crate::ui::arg(max.to_string())),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules() -> Rules {
        Rules {
            max_length: 10,
            can_upload: true,
            max_file_size: 1000,
            files_in_draft: 0,
            max_files: 5,
        }
    }

    #[test]
    fn length_counts_characters_not_bytes() {
        assert_eq!(message_length("مرحبا"), 5);
        assert_eq!(message_length("😀"), 1);
    }

    #[test]
    fn paste_over_the_limit_becomes_a_file() {
        assert!(paste_becomes_file("67890X", "12345", "", &rules()));
        // exactly at the limit stays text
        assert!(!paste_becomes_file("67890", "12345", "", &rules()));
        // surrounding spaces do not count, as the box sends trimmed text
        assert!(!paste_becomes_file("67890   ", "  12345", "", &rules()));
    }

    #[test]
    fn no_file_without_room_or_permission() {
        let long = "x".repeat(20);
        assert!(!paste_becomes_file(
            &long,
            "",
            "",
            &Rules {
                can_upload: false,
                ..rules()
            }
        ));
        assert!(!paste_becomes_file(
            &long,
            "",
            "",
            &Rules {
                files_in_draft: 5,
                ..rules()
            }
        ));
        assert!(!paste_becomes_file(
            &long,
            "",
            "",
            &Rules {
                max_file_size: 5,
                ..rules()
            }
        ));
        assert!(!can_become_file("   ", &rules()));
    }

    #[test]
    fn counter_and_note() {
        assert!(!almost_too_long(1799, 2000));
        assert!(almost_too_long(1801, 2000));
        assert_eq!(counter(1990, 2000), "10");
        assert_eq!(counter(2003, 2000), "\u{2212}3");
        assert_eq!(counter(12_001, 2000), "Too long");
        assert_eq!(
            too_long_text(2001, 2000),
            "This message is too long. Remove 1 character to send it (up to 2000)."
        );
        assert_eq!(
            too_long_text(2003, 2000),
            "This message is too long. Remove 3 characters to send it (up to 2000)."
        );
    }

    #[test]
    fn the_file_keeps_the_text() {
        let f = file("a\nb");
        assert_eq!(f.file.name, "message.txt");
        assert_eq!(f.file.content_type, "text/plain");
        assert_eq!(f.file.size, 3);
    }
}
