//! Port of `components/app/interface/channels/text/editable.ts`.

use serde_json::Value;

/// `editableByMe`: your own message, and neither a forwarded copy nor a poll
/// (the server refuses both).
pub fn editable_by_me(author_is_self: bool, forwarded: bool, poll: bool) -> bool {
    author_is_self && !forwarded && !poll
}

/// [`editable_by_me`] for a raw API message (`v0::Message` JSON); `me` is the
/// signed-in user's id (the SDK's `author.self`). A present, truthy
/// `forwarded` / `poll` field counts, as in JavaScript.
pub fn editable_by_me_json(message: &Value, me: &str) -> bool {
    let author_is_self = message.get("author").and_then(Value::as_str) == Some(me);
    editable_by_me(
        author_is_self,
        truthy(message.get("forwarded")),
        truthy(message.get("poll")),
    )
}

/// JavaScript truthiness of an optional JSON value.
pub(crate) fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn your_own_plain_message() {
        assert!(editable_by_me(true, false, false));
        assert!(!editable_by_me(false, false, false));
    }

    #[test]
    fn never_forwarded_or_poll() {
        assert!(!editable_by_me(true, true, false));
        assert!(!editable_by_me(true, false, true));
        assert!(!editable_by_me_json(
            &json!({"author": "me", "forwarded": {"message": "M"}}),
            "me"
        ));
        assert!(!editable_by_me_json(
            &json!({"author": "me", "poll": {"question": "q"}}),
            "me"
        ));
        assert!(editable_by_me_json(
            &json!({"author": "me", "poll": null}),
            "me"
        ));
        assert!(!editable_by_me_json(&json!({"author": "you"}), "me"));
    }
}
