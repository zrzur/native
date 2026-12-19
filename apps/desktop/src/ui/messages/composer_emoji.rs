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

use gpui::{AnyElement, App, Entity, IntoElement, ParentElement as _, SharedString, Styled as _, StyledImage as _, Window, div, px};
use gpui_component::input::{InlineToken, InlineTokenContext, InputContent, TextareaState};

/// The byte ranges and ids of the `:ID:` custom emoji in `text`.
pub fn find(text: &str) -> Vec<(std::ops::Range<usize>, String)> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 28 <= b.len() {
        if b[i] == b':'
            && b[i + 27] == b':'
            && b[i + 1..i + 27].iter().all(|c| c.is_ascii_digit() || c.is_ascii_uppercase())
        {
            out.push((i..i + 28, text[i + 1..i + 27].to_owned()));
            i += 28;
        } else {
            i += 1;
        }
    }
    out
}

/// Make every `:ID:` in the box one emoji token (and drop tokens whose
/// text was edited away). Cheap when nothing changed.
pub fn sync(input: &Entity<TextareaState>, cx: &mut App) {
    input.update(cx, |s, cx| {
        let text = s.value();
        let found = find(&text);
        let same = s.tokens().len() == found.len()
            && s.tokens().iter().zip(&found).all(|(t, (r, id))| t.range() == *r && t.token().id().to_string() == *id);
        if same {
            return;
        }
        let mut content = InputContent::new(text.clone());
        for (range, id) in found {
            let token = InlineToken::new(id.clone(), format!(":{id}:"));
            match content.clone().with_token(range, token) {
                Ok(c) => content = c,
                Err(e) => log::debug!("emoji token: {e:?}"),
            }
        }
        // a selection inside a half-typed token: tried again after the next edit
        let _ = s.set_tokens(content, cx);
    });
}

/// Put the picked custom emoji in at the cursor (one token, then a space
/// as the web's picker leaves the caret after it).
pub fn insert(input: &Entity<TextareaState>, id: &str, window: &mut Window, cx: &mut App) {
    input.update(cx, |s, cx| {
        let token = InlineToken::new(id.to_owned(), format!(":{id}:"));
        if s.replace_with_token(token, window, cx).is_err() {
            s.insert(format!(":{id}:"), window, cx);
        }
    });
    sync(input, cx);
}

/// A token as the emoji's picture: a square of the line's emoji size
/// (1.4em of the 16 px text), the picture contained, nothing behind it;
/// the selection shows as the accent ring.
pub fn render(ctx: &InlineTokenContext, _window: &mut Window, cx: &mut App) -> AnyElement {
    use gpui::prelude::FluentBuilder as _;
    use gpui_component::ActiveTheme as _;
    let size = crate::ui::markdown::EMOJI_SIZE.min(f32::from(ctx.line_height()));
    let id = ctx.token().id().clone();
    let picture = match crate::ui::markdown::custom_emoji_url(&id) {
        Some(url) => gpui::img(SharedString::from(url))
            .size(px(size))
            .object_fit(gpui::ObjectFit::Contain)
            .with_fallback(move || div().size(px(size)).flex().items_center().justify_center().child("◇").into_any_element())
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
    fn finds_ulid_tokens() {
        let t = "hi :01M9XQ5WD6T2XB09WWYT13CEJR: and :smile: :01M9XQ5WD6T2XB09WWYT13CEJR:";
        let f = super::find(t);
        assert_eq!(f.len(), 2);
        assert_eq!(f[0].0, 3..31);
        assert_eq!(f[0].1, "01M9XQ5WD6T2XB09WWYT13CEJR");
        assert!(super::find(":01m9xq5wd6t2xb09wwyt13cejr:").is_empty());
    }
}
