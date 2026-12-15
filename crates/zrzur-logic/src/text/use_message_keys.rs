//! Port of the logic of `components/app/interface/channels/text/useMessageKeys.ts`:
//! keys on messages while a conversation is open. The listener itself is the
//! view's; the order it tries things in and the texts it shows are here.
//!
//! Order on a key press (capture phase, before "start typing"):
//! 1. key handled already → nothing;
//! 2. [`super::message_keys::move_message_focus`] (Up/Down) → stop;
//! 3. [`super::message_keys::page_messages`] → stop;
//! 4. a repeated key → nothing;
//! 5. [`super::message_keys::handle_message_key`] → run the action, stop.
//!
//! Actions: reply → `draft.addReply(message, me)` and announce
//! [`replying_to`]; edit → `draft.setEditingMessage`; delete → the
//! `delete_message` modal (delete now: `DELETE /channels/:c/messages/:m`,
//! errors to the error modal); pin → the `pin_message` modal; copy → the
//! text as it reads (`markdownToText`) to the clipboard, then announce
//! [`COPIED`], or show [`COPY_FAILED`] in a snackbar.

/// Announced after a copy (msgid).
pub const COPIED: &str = "Copied";
/// Shown when the clipboard refused (msgid).
pub const COPY_FAILED: &str = "The text could not be copied.";
/// Announced on reply (msgid, `{name}` placeholder).
pub const REPLYING_TO: &str = "Replying to {name}";

/// The name in "Replying to {name}": masquerade name, member nickname,
/// author display name, username, else empty.
pub fn reply_name(
    masquerade: Option<&str>,
    nickname: Option<&str>,
    display_name: Option<&str>,
    username: Option<&str>,
) -> String {
    masquerade
        .or(nickname)
        .or(display_name)
        .or(username)
        .unwrap_or("")
        .to_string()
}

/// The msgid and its `name` argument for the reply announcement.
pub fn replying_to(name: &str) -> (&'static str, [(&'static str, String); 1]) {
    (REPLYING_TO, [("name", name.to_string())])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reply_name_falls_back() {
        assert_eq!(reply_name(Some("Bot"), Some("Nick"), None, None), "Bot");
        assert_eq!(reply_name(None, Some("Nick"), Some("Disp"), None), "Nick");
        assert_eq!(reply_name(None, None, Some("Disp"), Some("user")), "Disp");
        assert_eq!(reply_name(None, None, None, Some("user")), "user");
        assert_eq!(reply_name(None, None, None, None), "");
        assert_eq!(replying_to("x").1[0].1, "x");
    }
}
