//! Port of `components/app/interface/channels/text/linkPreviews.ts`: which
//! embeds a message shows, and who may remove its link previews.
//!
//! The own-link rule (`parseOwnLink` of `components/modal/modals/ownLink.ts`)
//! is not ported here: callers pass it as `is_own_link(url)` (true when the
//! web's `parseOwnLink(url, options)` gives a link).

use serde_json::Value;

/// `PreviewEmbed`: the part of an embed the own-link rule looks at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PreviewEmbed<'a> {
    /// the embed type: "Website", "Image", "Video", "Text", ...
    pub kind: &'a str,
    pub url: Option<&'a str>,
    pub original_url: Option<&'a str>,
}

impl<'a> PreviewEmbed<'a> {
    /// Reads an API embed (`{"type": ..., "url": ..., "original_url": ...}`).
    pub fn from_json(embed: &'a Value) -> Self {
        let s = |k: &str| embed.get(k).and_then(Value::as_str);
        PreviewEmbed {
            kind: s("type").unwrap_or(""),
            url: s("url"),
            original_url: s("original_url").or_else(|| s("originalUrl")),
        }
    }
}

/// `isOwnLinkPreview`: a website preview of one of our own invite or bot
/// links (the link shows the server or bot card instead).
pub fn is_own_link_preview(embed: &PreviewEmbed<'_>, is_own_link: impl Fn(&str) -> bool) -> bool {
    if embed.kind != "Website" {
        return false;
    }
    // `originalUrl || url`: an empty string counts as missing
    let posted = embed.original_url.filter(|u| !u.is_empty()).or(embed.url);
    posted.is_some_and(|p| !p.is_empty() && is_own_link(p))
}

/// `shownEmbeds`: the embeds a message shows, in order: all but previews of
/// our own links.
pub fn shown_embeds<'v>(
    embeds: Option<&'v [Value]>,
    is_own_link: impl Fn(&str) -> bool,
) -> Vec<&'v Value> {
    embeds
        .unwrap_or(&[])
        .iter()
        .filter(|e| !is_own_link_preview(&PreviewEmbed::from_json(e), &is_own_link))
        .collect()
}

/// `PreviewMessage`: the part of a message the link-preview rules look at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PreviewMessage<'a> {
    /// the types of its embeds
    pub embed_kinds: Vec<&'a str>,
    pub author_self: bool,
    pub author_official: bool,
    /// the channel's `havePermission("ManageMessages")`
    pub can_manage_messages: bool,
}

/// `hasLinkPreviews`: previews the link check made (not a bot's own Text
/// embeds).
pub fn has_link_previews(message: &PreviewMessage<'_>) -> bool {
    message.embed_kinds.iter().any(|k| *k != "Text")
}

/// `canRemoveLinkPreviews`: the author for their own message, or anyone who
/// may manage messages; never on official messages.
pub fn can_remove_link_previews(message: &PreviewMessage<'_>) -> bool {
    if !has_link_previews(message) || message.author_official {
        return false;
    }
    message.author_self || message.can_manage_messages
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A stand-in for `parseOwnLink` with `inviteOrigin: https://zrzur.cc`
    /// and the app at app.zrzur.com, enough for these cases.
    fn own(url: &str) -> bool {
        url.starts_with("https://zrzur.cc/") && url.len() > "https://zrzur.cc/".len()
            || url.starts_with("https://app.zrzur.com/invite/")
    }

    fn site<'a>(original: Option<&'a str>, url: &'a str) -> PreviewEmbed<'a> {
        PreviewEmbed {
            kind: "Website",
            url: Some(url),
            original_url: original,
        }
    }
    const APP: &str = "https://app.zrzur.com/";

    #[test]
    fn own_previews_are_not_shown() {
        assert!(is_own_link_preview(
            &site(Some("https://zrzur.cc/Dm8w7T5p"), APP),
            own
        ));
        assert!(is_own_link_preview(
            &site(Some("https://zrzur.cc/b/01M70R4TN68KPSV0TYV7GV6K6E"), APP),
            own
        ));
        assert!(is_own_link_preview(
            &site(Some("https://app.zrzur.com/invite/Dm8w7T5p"), APP),
            own
        ));
        assert!(is_own_link_preview(
            &site(None, "https://app.zrzur.com/invite/Dm8w7T5p"),
            own
        ));
    }

    #[test]
    fn other_previews_stay() {
        assert!(!is_own_link_preview(
            &site(Some("https://example.com/"), APP),
            own
        ));
        assert!(!is_own_link_preview(
            &site(Some("https://zrzur.cc.evil.com/Dm8w7T5p"), APP),
            own
        ));
        assert!(!is_own_link_preview(
            &site(Some("https://zrzur.com/"), APP),
            own
        ));
        assert!(!is_own_link_preview(&site(None, APP), own));
        let text = PreviewEmbed {
            kind: "Text",
            url: Some("https://zrzur.cc/Dm8w7T5p"),
            original_url: None,
        };
        assert!(!is_own_link_preview(&text, own));
    }

    #[test]
    fn shown_embeds_keeps_order() {
        let a = json!({"type": "Website", "url": APP, "original_url": "https://example.com/a"});
        let b = json!({"type": "Website", "url": APP, "original_url": "https://zrzur.cc/Dm8w7T5p"});
        let c = json!({"type": "Image"});
        let list = vec![a.clone(), b, c.clone()];
        assert_eq!(shown_embeds(Some(&list), own), vec![&a, &c]);
        assert!(shown_embeds(None, own).is_empty());
    }

    fn msg<'a>(kinds: &[&'a str], me: bool, official: bool, manage: bool) -> PreviewMessage<'a> {
        PreviewMessage {
            embed_kinds: kinds.to_vec(),
            author_self: me,
            author_official: official,
            can_manage_messages: manage,
        }
    }

    #[test]
    fn counts_previews_not_cards() {
        assert!(has_link_previews(&msg(&["Website"], false, false, false)));
        assert!(has_link_previews(&msg(&["Image"], false, false, false)));
        assert!(!has_link_previews(&msg(&["Text"], false, false, false)));
        assert!(!has_link_previews(&msg(&[], false, false, false)));
    }

    #[test]
    fn who_removes() {
        assert!(can_remove_link_previews(&msg(
            &["Website"],
            true,
            false,
            false
        )));
        assert!(!can_remove_link_previews(&msg(
            &["Website"],
            false,
            false,
            false
        )));
        assert!(can_remove_link_previews(&msg(
            &["Website"],
            false,
            false,
            true
        )));
        assert!(!can_remove_link_previews(&msg(
            &["Website"],
            false,
            true,
            true
        )));
        assert!(!can_remove_link_previews(&msg(
            &["Text"],
            true,
            false,
            true
        )));
    }
}
