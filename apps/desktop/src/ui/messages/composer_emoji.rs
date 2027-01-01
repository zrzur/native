//! (lane media) Custom emoji in the message box, as the web's composer
//! (`markdown/prosemirror/schema.ts`: `img[emoji-id]`, `--emoji-size`
//! 1.4em, `object-fit: contain`): the text underneath stays the `:ID:`
//! token that is sent, and the box shows the emoji's picture in its place.
//!
//! Built on gpui-component's atomic inline tokens: every `:ID:` (a 26
//! character ULID between colons, the SDK's `RE_CUSTOM_EMOJI`) in the box
//! becomes one token, kept in step after each edit ([`sync`]); the
//! textarea draws a token with [`render`]. The cursor steps over a token
//! and Backspace removes it whole.
//!
//! Mentions (`<@ID>`, `<%ID>`, `<#ID>`) are tokens too, drawn by name as in
//! a sent message (`codeMirrorWidgets.ts`); in code they stay as typed.

use gpui::{
    AnyElement, App, Entity, IntoElement, ParentElement as _, SharedString, Styled as _,
    StyledImage as _, Window, div, px,
};
use gpui_component::input::{InlineToken, InlineTokenContext, InputContent, TextareaState};
use zrzur_core::models as v0;

use crate::state::AppState;

/// The byte ranges and ids of the `:ID:` custom emoji in `text`.
pub fn find(text: &str) -> Vec<(std::ops::Range<usize>, String)> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 28 <= b.len() {
        if b[i] == b':'
            && b[i + 27] == b':'
            && b[i + 1..i + 27]
                .iter()
                .all(|c| c.is_ascii_digit() || c.is_ascii_uppercase())
        {
            out.push((i..i + 28, text[i + 1..i + 27].to_owned()));
            i += 28;
        } else {
            i += 1;
        }
    }
    out
}

/// Whether `at` is inside inline code or a code block (`isInCodeBlock`)
fn in_code(text: &str, at: usize) -> bool {
    let before = &text[..at];
    if before.matches("```").count() % 2 == 1 {
        return true;
    }
    let line = before.rfind('\n').map_or(0, |i| i + 1);
    let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
    // an opening ` counts only when something closes it
    text[line..at].replace("```", "").matches('`').count() % 2 == 1 && text[at..end].contains('`')
}

/// The byte ranges of the `<@ID>`, `<%ID>` and `<#ID>` in `text`: the sign
/// and the id.
fn find_mentions(text: &str) -> Vec<(std::ops::Range<usize>, char, String)> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 29 <= b.len() {
        if b[i] == b'<'
            && matches!(b[i + 1], b'@' | b'%' | b'#')
            && b[i + 28] == b'>'
            && b[i + 2..i + 28]
                .iter()
                .all(|c| c.is_ascii_digit() || c.is_ascii_uppercase())
        {
            if !in_code(text, i) {
                out.push((i..i + 29, b[i + 1] as char, text[i + 2..i + 28].to_owned()));
            }
            i += 29;
        } else {
            i += 1;
        }
    }
    out
}

/// A mention's words, as a sent message shows them (markdown.rs)
fn mention_label(s: &AppState, server: Option<&str>, sign: char, id: &str) -> String {
    let store = &s.store;
    match sign {
        '@' => {
            let name = crate::ui::people::name_in(store, id, server);
            if name == zrzur_i18n::t("Unknown user") {
                name
            } else {
                format!("@{name}")
            }
        }
        '%' => match server
            .and_then(|sv| store.servers.get(sv))
            .and_then(|sv| sv.roles.get(id))
        {
            Some(r) => format!("@{}", r.name),
            None => zrzur_i18n::t("Unknown role").into_owned(),
        },
        _ => match store.channels.get(id) {
            Some(v0::Channel::TextChannel { name, .. } | v0::Channel::Group { name, .. }) => {
                format!("#{name}")
            }
            Some(v0::Channel::DirectMessage { .. }) => store
                .channels
                .get(id)
                .and_then(|c| store.dm_partner(c))
                .map(|u| format!("@{}", crate::ui::people::name_in(store, &u.id, None)))
                .unwrap_or_else(|| format!("#{}", zrzur_i18n::t("Private channel"))),
            Some(_) => zrzur_i18n::t("Notes").into_owned(),
            None => format!("#{}", zrzur_i18n::t("Private channel")),
        },
    }
}

/// The server `channel` is in
pub fn server_of(s: &AppState, channel: Option<&str>) -> Option<String> {
    match s.store.channels.get(channel?) {
        Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
        _ => None,
    }
}

/// Make every `:ID:` and mention in the box one token (and drop tokens whose
/// text was edited away). Cheap when nothing changed.
pub fn sync(
    input: &Entity<TextareaState>,
    state: &Entity<AppState>,
    channel: Option<&str>,
    cx: &mut App,
) {
    let text = input.read(cx).value();
    let mut found: Vec<(std::ops::Range<usize>, InlineToken)> = find(&text)
        .into_iter()
        .map(|(r, id)| (r, InlineToken::new(id.clone(), format!(":{id}:"))))
        .collect();
    let mentions = find_mentions(&text);
    if !mentions.is_empty() {
        let s = state.read(cx);
        let server = server_of(s, channel);
        found.extend(mentions.into_iter().map(|(r, sign, id)| {
            // the name is the token's label: a name that arrives later is
            // another token, measured and drawn anew
            let label = mention_label(s, server.as_deref(), sign, &id);
            (
                r,
                InlineToken::new(id.clone(), format!("<{sign}{id}>")).with_label(label),
            )
        }));
        found.sort_by_key(|(r, _)| r.start);
    }
    if found.is_empty() && input.read(cx).tokens().is_empty() {
        return;
    }
    input.update(cx, |s, cx| {
        let same = s.tokens().len() == found.len()
            && s.tokens()
                .iter()
                .zip(&found)
                .all(|(t, (r, token))| t.range() == *r && t.token() == token);
        if same {
            return;
        }
        let mut content = InputContent::new(text.clone());
        for (range, token) in found {
            match content.clone().with_token(range, token) {
                Ok(c) => content = c,
                Err(e) => log::debug!("composer token: {e:?}"),
            }
        }
        // a selection inside a half-typed token: tried again after the next edit
        let _ = s.set_tokens(content, cx);
    });
}

/// Put the picked custom emoji in at the cursor (one token, then a space
/// as the web's picker leaves the caret after it).
pub fn insert(
    input: &Entity<TextareaState>,
    state: &Entity<AppState>,
    channel: Option<&str>,
    id: &str,
    window: &mut Window,
    cx: &mut App,
) {
    input.update(cx, |s, cx| {
        let token = InlineToken::new(id.to_owned(), format!(":{id}:"));
        if s.replace_with_token(token, window, cx).is_err() {
            s.insert(format!(":{id}:"), window, cx);
        }
    });
    sync(input, state, channel, cx);
}

/// A token as the emoji's picture: a square of the line's emoji size
/// (1.4em of the 16 px text), the picture contained, nothing behind it;
/// the selection shows as the accent ring.
pub fn render(ctx: &InlineTokenContext, _window: &mut Window, cx: &mut App) -> AnyElement {
    use gpui::prelude::FluentBuilder as _;
    use gpui_component::ActiveTheme as _;
    // a mention: its name on the mention pill, as in the sent message
    if ctx.token().text().starts_with('<') {
        let tk = crate::ui::frame::tok::current();
        let selection = cx.theme().selection;
        return div()
            .flex_none()
            .max_w(ctx.available_width())
            .h(ctx.line_height())
            .flex()
            .items_center()
            .px(px(2.))
            .rounded(px(4.))
            .bg(crate::ui::chat::tokens::mention_pill())
            .when(ctx.is_selected(), |d| d.bg(selection))
            .text_color(tk.mention_text)
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(crate::ui::dir_text::name_one(ctx.token().label())),
            )
            .into_any_element();
    }
    let size = crate::ui::markdown::EMOJI_SIZE.min(f32::from(ctx.line_height()));
    let id = ctx.token().id().clone();
    let picture = match crate::ui::markdown::custom_emoji_url(&id) {
        Some(url) => gpui::img(SharedString::from(url))
            .size(px(size))
            .object_fit(gpui::ObjectFit::Contain)
            .with_fallback(move || {
                div()
                    .size(px(size))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child("◇")
                    .into_any_element()
            })
            .into_any_element(),
        None => div().child(ctx.token().text().clone()).into_any_element(),
    };
    let selection = cx.theme().selection;
    div()
        .flex_none()
        .h(ctx.line_height())
        .flex()
        .items_center()
        .px(px(1.))
        .rounded(px(4.))
        .when(ctx.is_selected(), |d| d.bg(selection))
        .child(picture)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    #[test]
    fn finds_mentions_outside_code() {
        let id = "01M7ZJ6D8K9CW8E8C2FYXK6WTG";
        let t = format!("سلام <@{id}> <%{id}><#{id}> <@short> `<@{id}>`");
        let f = super::find_mentions(&t);
        assert_eq!(f.iter().map(|m| m.1).collect::<String>(), "@%#");
        assert!(
            f.iter()
                .all(|(r, sign, i)| t[r.clone()] == format!("<{sign}{id}>") && i == id)
        );
        assert!(super::find_mentions(&format!("```\n<@{id}>\n```")).is_empty());
        // a lone ` opens nothing
        assert_eq!(super::find_mentions(&format!("it` <@{id}>")).len(), 1);
    }

    #[test]
    fn finds_ulid_tokens() {
        let t = "hi :01M9XQ5WD6T2XB09WWYT13CEJR: and :smile: :01M9XQ5WD6T2XB09WWYT13CEJR:";
        let f = super::find(t);
        assert_eq!(f.len(), 2);
        assert_eq!(f[0].0, 3..31);
        assert_eq!(f[0].1, "01M9XQ5WD6T2XB09WWYT13CEJR");
        assert!(super::find(":01m9xq5wd6t2xb09wwyt13cejr:").is_empty());
    }
}
