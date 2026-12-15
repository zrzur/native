//! Port of `src/interface/channels/text/searchLabels.ts`: localised words
//! for the search filters (the keywords stay English in the box; the chips
//! and hints speak the user's language). Returns msgids for `zrzur_i18n`:
//! labels with the `search filter` context go through `t_ctx`.

use super::search_syntax::{HasValue, SearchKey, SearchProblem, SearchProblemReason};

/// The msgctxt of the filter and `has:` labels
pub const CONTEXT: &str = "search filter";

/// `key`: the chip label of a filter (`t_ctx(CONTEXT, …)`)
pub fn key_label(key: SearchKey) -> &'static str {
    match key {
        SearchKey::From => "From",
        SearchKey::Mentions => "Mentions",
        SearchKey::Has => "Has",
        SearchKey::Before => "Before",
        SearchKey::After => "After",
        SearchKey::During => "On day",
        SearchKey::In => "In",
        SearchKey::Pinned => "Pinned",
    }
}

/// `hint`: what a filter does (`t`)
pub fn hint(key: SearchKey) -> &'static str {
    match key {
        SearchKey::From => "Messages from a member",
        SearchKey::Mentions => "Messages that mention a member",
        SearchKey::Has => "Messages with a link, file, image, video, embed or sound",
        SearchKey::Before => "Messages before a day",
        SearchKey::After => "Messages after a day",
        SearchKey::During => "Messages on a day",
        SearchKey::In => "Messages in a channel, across the server",
        SearchKey::Pinned => "Only pinned messages",
    }
}

/// `has`: a `has:` value's label (`t_ctx(CONTEXT, …)`)
pub fn has_label(value: HasValue) -> &'static str {
    match value {
        HasValue::Link => "Link",
        HasValue::File => "File",
        HasValue::Image => "Image",
        HasValue::Video => "Video",
        HasValue::Embed => "Embed",
        HasValue::Sound => "Sound",
    }
}

/// `yes` / `no` (`t`)
pub const YES: &str = "Yes";
pub const NO: &str = "No";

/// `problem`: the msgid and its `{value}` argument (`t_args(msgid,
/// &[("value", …)])`). The value is isolated (FSI…PDI), so a Latin value
/// keeps its quotes and full stop on the right side in Arabic.
pub fn problem(problem: &SearchProblem) -> (&'static str, String) {
    let value = format!("\u{2068}{}\u{2069}", problem.value);
    let msgid = match problem.reason {
        SearchProblemReason::UnknownUser => "No member called \"{value}\".",
        SearchProblemReason::UnknownChannel => "No channel called \"{value}\".",
        SearchProblemReason::BadDate => "\"{value}\" is not a day. Write it like 2026-11-09.",
        SearchProblemReason::BadHas => "has: takes link, file, image, video, embed or sound.",
        SearchProblemReason::BadPinned => "pinned: takes true or false.",
        SearchProblemReason::OneOnly => {
            "Only one mentions: filter is used, so \"{value}\" was left out."
        }
        SearchProblemReason::TooMany if problem.key == SearchKey::In => {
            "Up to 50 in: filters are used, so \"{value}\" was left out."
        }
        SearchProblemReason::TooMany => {
            "Up to 10 from: filters are used, so \"{value}\" was left out."
        }
        SearchProblemReason::NoServer => "in: works in servers only.",
    };
    (msgid, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn problems_isolate_the_value() {
        let p = SearchProblem {
            key: SearchKey::In,
            value: "x".into(),
            reason: SearchProblemReason::TooMany,
        };
        assert_eq!(
            problem(&p),
            (
                "Up to 50 in: filters are used, so \"{value}\" was left out.",
                "\u{2068}x\u{2069}".into()
            )
        );
        assert_eq!(key_label(SearchKey::During), "On day");
    }

    #[test]
    fn msgids_exist_in_the_catalogue() {
        let po = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/i18n/en/messages.po"
        ));
        let Ok(po) = po else { return };
        let escaped = |m: &str| format!("msgid \"{}\"", m.replace('"', "\\\""));
        let mut all: Vec<&str> = super::super::search_syntax::SEARCH_KEYS
            .iter()
            .map(|k| hint(*k))
            .collect();
        all.extend(
            super::super::search_syntax::SEARCH_KEYS
                .iter()
                .map(|k| key_label(*k)),
        );
        all.extend(
            super::super::search_syntax::HAS_VALUES
                .iter()
                .map(|v| has_label(*v)),
        );
        for reason in [
            SearchProblemReason::UnknownUser,
            SearchProblemReason::UnknownChannel,
            SearchProblemReason::BadDate,
            SearchProblemReason::BadHas,
            SearchProblemReason::BadPinned,
            SearchProblemReason::OneOnly,
            SearchProblemReason::TooMany,
            SearchProblemReason::NoServer,
        ] {
            for key in [SearchKey::In, SearchKey::From] {
                all.push(
                    problem(&SearchProblem {
                        key,
                        value: String::new(),
                        reason,
                    })
                    .0,
                );
            }
        }
        for m in all {
            assert!(po.contains(&escaped(m)), "{m}");
        }
    }
}
