//! Message text: `zrzur-markdown`'s document drawn with GPUI, the same
//! dialect and look as the web's `components/markdown`.

use std::ops::Range;

use gpui::{
    AnyElement, App, FontStyle, FontWeight, HighlightStyle, IntoElement, ParentElement, SharedString,
    StrikethroughStyle, Styled, UnderlineStyle, div, prelude::FluentBuilder, px,
};
use gpui_component::{h_flex, v_flex};
use zrzur_core::Store;
use zrzur_core::models as v0;
use zrzur_markdown::{Block, Direction, Document, Inline};

use super::bidi_text::BidiText;
use crate::theme::{MONO_FONT, Palette};

/// The file server (`autumn`), for custom emoji pictures: set once the
/// instance config is known.
static FILES_URL: std::sync::RwLock<Option<String>> = std::sync::RwLock::new(None);

pub fn set_files_url(url: Option<String>) {
    if let Ok(mut f) = FILES_URL.write() {
        *f = url.map(|u| u.trim_end_matches('/').to_owned());
    }
}

fn files_url() -> Option<String> {
    FILES_URL.read().ok().and_then(|f| f.clone())
}

pub struct Ctx<'a> {
    pub store: &'a Store,
    pub server: Option<&'a str>,
    pub p: &'a Palette,
    /// Unique per message, for the clickable-text element ids.
    pub key: &'a str,
}

/// One paragraph as styled text plus its link ranges.
#[derive(Default)]
struct Runs {
    text: String,
    styles: Vec<(Range<usize>, HighlightStyle)>,
    links: Vec<(Range<usize>, String)>,
    /// each link's address and the words it shows (`RenderAnchor`'s
    /// `children`): a masked link `[text](url)` warns on click
    shown: Vec<(String, String)>,
}

impl Runs {
    fn push(&mut self, s: &str, style: HighlightStyle) {
        let start = self.text.len();
        self.text.push_str(s);
        if style != HighlightStyle::default() && !s.is_empty() {
            self.styles.push((start..self.text.len(), style));
        }
    }
}

fn merge(a: HighlightStyle, b: HighlightStyle) -> HighlightStyle {
    a.highlight(b)
}

fn inlines(cx: &Ctx, items: &[Inline], style: HighlightStyle, out: &mut Runs) {
    let p = cx.p;
    for item in items {
        match item {
            Inline::Text(t) => out.push(&shortcodes(t), style),
            Inline::Emoji(t) => out.push(t, style),
            Inline::Strong(c) => inlines(cx, c, merge(style, HighlightStyle { font_weight: Some(FontWeight::BOLD), ..Default::default() }), out),
            Inline::Emphasis(c) => inlines(cx, c, merge(style, HighlightStyle { font_style: Some(FontStyle::Italic), ..Default::default() }), out),
            Inline::Underline(c) => inlines(
                cx,
                c,
                merge(style, HighlightStyle { underline: Some(UnderlineStyle { thickness: px(1.), ..Default::default() }), ..Default::default() }),
                out,
            ),
            Inline::Strike(c) => inlines(
                cx,
                c,
                merge(style, HighlightStyle { strikethrough: Some(StrikethroughStyle { thickness: px(1.), ..Default::default() }), ..Default::default() }),
                out,
            ),
            Inline::Spoiler(c) => {
                inlines(cx, c, merge(style, HighlightStyle { color: Some(p.field), background_color: Some(p.field), ..Default::default() }), out)
            }
            // elements.ts `inlineCodeStyles`: fg-primary on fg-primary 10%
            Inline::Code(code) => out.push(code, merge(style, HighlightStyle { background_color: Some(p.fg_primary.opacity(0.10)), color: Some(p.fg_primary), ..Default::default() })),
            // (lane routes) anchors.tsx `internalLink`: a link to one of our
            // channels shows as a pill, `#name` (voice: 🔊), "› 💬" for a
            // message; a channel we cannot see is "Private channel", unlinked
            Inline::Link { url, .. } if let Some((channel, message)) = super::app_links::channel_link(url) => {
                let label = match cx.store.channels.get(&channel) {
                    Some(v0::Channel::TextChannel { name, voice, .. }) => {
                        Some(format!("{}{name}", if voice.is_some() { "🔊 " } else { "#" }))
                    }
                    Some(v0::Channel::Group { name, .. }) => Some(format!("#{name}")),
                    Some(v0::Channel::DirectMessage { recipients, .. }) => {
                        let me = cx.store.me.as_deref().unwrap_or_default();
                        let other = recipients.iter().find(|r| r.as_str() != me).or(recipients.first());
                        Some(format!("@{}", other.map(|u| cx.store.display_name(u, None)).unwrap_or_default()))
                    }
                    Some(_) => Some(zrzur_i18n::t("Notes").into_owned()),
                    None => None,
                };
                match label {
                    Some(label) => {
                        let start = out.text.len();
                        let label = if message.is_some() { format!("{label} › 💬") } else { label };
                        out.push(&label, mention(p, style));
                        out.links.push((start..out.text.len(), url.clone()));
                        // the pill's words are not a masked address: no warning
                        out.shown.push((url.clone(), url.clone()));
                    }
                    None => out.push(&format!("#{}", zrzur_i18n::t("Private channel")), mention(p, style)),
                }
            }
            Inline::Link { url, children, .. } => {
                let start = out.text.len();
                inlines(cx, children, merge(style, HighlightStyle { color: Some(p.link), ..Default::default() }), out);
                out.links.push((start..out.text.len(), url.clone()));
                out.shown.push((url.clone(), out.text[start..].to_owned()));
            }
            Inline::UserMention(id) => out.push(&format!("@{}", cx.store.display_name(id, cx.server)), mention(p, style)),
            Inline::RoleMention(id) => {
                let name = cx
                    .server
                    .and_then(|s| cx.store.servers.get(s))
                    .and_then(|s| s.roles.get(id))
                    .map(|r| r.name.clone())
                    .unwrap_or_else(|| "role".into());
                out.push(&format!("@{name}"), mention(p, style))
            }
            Inline::EveryoneMention => out.push("@everyone", mention(p, style)),
            Inline::HereMention => out.push("@here", mention(p, style)),
            Inline::ChannelMention(id) => {
                let name = match cx.store.channels.get(id) {
                    Some(v0::Channel::TextChannel { name, .. }) | Some(v0::Channel::Group { name, .. }) => name.clone(),
                    _ => "channel".into(),
                };
                out.push(&format!("#{name}"), mention(p, style))
            }
            Inline::CommandMention { name, .. } => out.push(&format!("/{name}"), mention(p, style)),
            Inline::Timestamp { unix, style: ts } => {
                out.push(&super::time::timestamp(*unix, *ts), merge(style, HighlightStyle { background_color: Some(p.fg_primary.opacity(0.10)), color: Some(p.fg_primary), ..Default::default() }))
            }
            Inline::CustomEmoji(id) => {
                let name = cx.store.emojis.get(id).map(|e| e.name.clone()).unwrap_or_else(|| "emoji".into());
                out.push(&format!(":{name}:"), style)
            }
            Inline::Math(tex) => out.push(tex, merge(style, HighlightStyle { font_style: Some(FontStyle::Italic), ..Default::default() })),
            Inline::LineBreak => out.push("\n", style),
        }
    }
}

/// `:smile:` → 😀: a shorthand of the emoji list (ui/emoji_data.rs, the
/// web's `emojiMapping.json`) written in text shows as its emoji, as the
/// web's composer puts it in. Unknown names stay as written.
pub fn shortcodes(text: &str) -> std::borrow::Cow<'_, str> {
    use std::collections::HashMap;
    use std::sync::LazyLock;
    static MAP: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
        let mut m = HashMap::new();
        for (emoji, names, _) in super::emoji_data::EMOJI {
            for n in names.split(' ') {
                m.entry(n).or_insert(*emoji);
            }
        }
        m
    });
    if !text.contains(':') {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut changed = false;
    while let Some(start) = rest.find(':') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let name_len = after
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '+'))
            .unwrap_or(after.len());
        if name_len > 0
            && after[name_len..].starts_with(':')
            && let Some(e) = MAP.get(&after[..name_len])
        {
            out.push_str(e);
            rest = &after[name_len + 1..];
            changed = true;
        } else {
            out.push(':');
            rest = after;
        }
    }
    out.push_str(rest);
    if changed { std::borrow::Cow::Owned(out) } else { std::borrow::Cow::Borrowed(text) }
}

/// plugins/mentions.tsx `mention`: --z-mention-text on --z-mention-pill, 600.
fn mention(p: &Palette, style: HighlightStyle) -> HighlightStyle {
    merge(
        style,
        HighlightStyle {
            color: Some(p.mention_text),
            background_color: Some(super::chat::tokens::mention_pill()),
            font_weight: Some(FontWeight::SEMIBOLD),
            ..Default::default()
        },
    )
}

fn text_element(cx: &Ctx, id: String, items: &[Inline], dir: Direction) -> AnyElement {
    let mut runs = Runs::default();
    inlines(cx, items, HighlightStyle::default(), &mut runs);
    // GPUI lays every line out left to right; BidiText breaks and orders
    // the paragraph itself, right-to-left paragraphs aligned right.
    // A block without letters (`Auto`) reads in the interface's direction.
    let base = match dir {
        Direction::Rtl => zrzur_bidi::BaseDirection::Fixed(zrzur_bidi::Direction::Rtl),
        Direction::Ltr => zrzur_bidi::BaseDirection::Fixed(zrzur_bidi::Direction::Ltr),
        // a block with one direction for all its lines (an embed field)
        Direction::Auto if BLOCK_FIXED.with(|f| f.get()) => {
            zrzur_bidi::BaseDirection::Fixed(if fallback_rtl() { zrzur_bidi::Direction::Rtl } else { zrzur_bidi::Direction::Ltr })
        }
        Direction::Auto => zrzur_bidi::BaseDirection::Auto {
            fallback: if fallback_rtl() { zrzur_bidi::Direction::Rtl } else { zrzur_bidi::Direction::Ltr },
        },
    };
    let shown = std::rc::Rc::new(runs.shown);
    // (lane select) the mouse selects and copies message text
    let order = super::selection::order_for_id(&id);
    BidiText::new(SharedString::from(id), SharedString::from(runs.text))
        .selectable(order)
        .base(base)
        .highlights(runs.styles)
        .links(runs.links)
        // every link goes through link_safety::link_click and the web's
        // link warning (LinkWarning.tsx, "You clicked on" when the words
        // shown are not the address); gift links open the redeem dialog
        .on_link_click(move |url, window, cx: &mut App| {
            if zrzur_markdown::is_allowed_link(url) {
                let display = shown.iter().find(|(u, _)| u == url).map(|(_, d)| d.as_str()).unwrap_or(url);
                super::link_open::open_user_link(url, display, window, cx);
            }
        })
        .into_any_element()
}

thread_local! {
    /// The direction a paragraph without letters reads in, while
    /// [`with_block_dir`] runs (else the interface's).
    static BLOCK_DIR: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    /// Every paragraph takes the block's direction ([`with_fixed_dir`]).
    static BLOCK_FIXED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Renders a block whose lines all read in one direction (`dir="auto"` on
/// the block, as the web's embed field: its name and value share it).
pub fn with_fixed_dir<R>(rtl: bool, f: impl FnOnce() -> R) -> R {
    let before = BLOCK_FIXED.with(|d| d.replace(true));
    let out = with_block_dir(rtl, f);
    BLOCK_FIXED.with(|d| d.set(before));
    out
}

fn fallback_rtl() -> bool {
    BLOCK_DIR.with(|d| d.get()).unwrap_or_else(super::is_rtl)
}

/// Renders inside a block with its own `dir` (an embed card): paragraphs
/// without letters ("1", "2") follow the block, not the interface.
pub fn with_block_dir<R>(rtl: bool, f: impl FnOnce() -> R) -> R {
    let before = BLOCK_DIR.with(|d| d.replace(Some(rtl)));
    let out = f();
    BLOCK_DIR.with(|d| d.set(before));
    out
}

/// A custom emoji's picture, `{files}/emojis/:id` (reactions use it too).
pub fn custom_emoji_url(id: &str) -> Option<String> {
    files_url().map(|f| format!("{f}/emojis/{id}"))
}

/// `RenderCustomEmoji` (plugins/customEmoji.tsx): a paragraph that holds
/// custom emoji is drawn as its text pieces with each emoji's picture
/// (`{files}/emojis/:id`) between them (the web tries the picture even
/// for an emoji it has not loaded). Big ("jumbo") emoji are 48 px, else 1.375em
/// (22 px at 16 px text). None: no custom emoji, the usual text element.
fn with_custom_emoji(cx: &Ctx, id: &str, items: &[Inline], dir: Direction, big: bool) -> Option<AnyElement> {
    if !items.iter().any(|i| matches!(i, Inline::CustomEmoji(_))) {
        return None;
    }
    let files = files_url()?;
    let size = if big { 48. } else { 22. };
    let rtl = match dir {
        Direction::Rtl => true,
        Direction::Ltr => false,
        Direction::Auto => fallback_rtl(),
    };
    let mut row = h_flex().flex_wrap().items_center().when(rtl, |d| d.flex_row_reverse()); // ltr-ok: the paragraph's own direction
    let mut run: Vec<Inline> = Vec::new();
    let mut n = 0;
    let flush = |row: gpui::Div, run: &mut Vec<Inline>, n: &mut usize| {
        if run.is_empty() {
            return row;
        }
        *n += 1;
        let el = text_element(cx, format!("{id}.e{n}"), run, dir);
        run.clear();
        row.child(el)
    };
    for item in items {
        match item {
            Inline::CustomEmoji(e) => {
                row = flush(row, &mut run, &mut n);
                row = row.child(
                    gpui::img(SharedString::from(format!("{files}/emojis/{e}")))
                        .size(px(size))
                        .mx(px(1.))
                        .flex_none(),
                );
            }
            other => run.push(other.clone()),
        }
    }
    row = flush(row, &mut run, &mut n);
    Some(row.into_any_element())
}

fn aligned(dir: Direction, el: impl IntoElement) -> gpui::Div {
    // Right-to-left paragraphs line up on the right, like `dir="auto"`.
    div().w_full().when(dir == Direction::Rtl, |d| d.flex().justify_end().text_right()).child(el)
}

fn block(cx: &Ctx, b: &Block, path: String) -> AnyElement {
    let p = cx.p;
    match b {
        // a blank line kept by the parser (the web keeps it as `<br>`): one empty line
        Block::Paragraph { content, .. } if content.iter().all(|i| matches!(i, Inline::LineBreak)) => {
            div().h(gpui::rems(1.25 * content.len().max(1) as f32 - 0.5)).into_any_element()
        }
        Block::Paragraph { dir, content } => {
            let big = BIG.with(|b| b.get());
            match with_custom_emoji(cx, &path, content, *dir, big) {
                Some(el) => aligned(*dir, el).into_any_element(),
                None => aligned(*dir, text_element(cx, path, content, *dir)).into_any_element(),
            }
        }
        Block::Subtext { dir, content } => aligned(*dir, text_element(cx, path, content, *dir)).text_xs().text_color(p.fg_muted).into_any_element(),
        Block::Heading { dir, level, content } => {
            let el = aligned(*dir, text_element(cx, path, content, *dir)).font_weight(FontWeight::BOLD).text_color(p.header_primary);
            match level {
                1 => el.text_2xl(),
                2 => el.text_xl(),
                _ => el.text_lg(),
            }
            .into_any_element()
        }
        // elements.ts `blockquote`: margin 4 0, padding 4 8, radius 8, a
        // 4 px start border; --md-sys-color-secondary(-container) of zrzurTheme
        Block::Quote { blocks, .. } => v_flex()
            .my(px(4.))
            .py(px(4.))
            .px(px(8.))
            .rounded(px(8.))
            .gap_1()
            .when(!super::is_rtl(), |d| d.border_l_4())
            .when(super::is_rtl(), |d| d.border_r_4())
            // (lane kit) secondary / secondary-container / on-secondary-container
            // of the theme in effect
            .border_color(crate::ui::frame::tok::current().md_secondary)
            .bg(crate::ui::frame::tok::current().md_secondary_container)
            .text_color({
                let t = crate::ui::frame::tok::current();
                if t.dark { t.fg_secondary } else { t.fg_primary }
            })
            .children(blocks.iter().enumerate().map(|(i, b)| block(cx, b, format!("{path}.{i}"))))
            .into_any_element(),
        Block::List { ordered, start, items, .. } => v_flex()
            .gap_0p5()
            .children(items.iter().enumerate().map(|(i, item)| {
                let marker = match (ordered, item.checked) {
                    (_, Some(true)) => "☑".to_string(),
                    (_, Some(false)) => "☐".to_string(),
                    (true, None) => format!("{}.", start.unwrap_or(1) as usize + i),
                    (false, None) => "•".to_string(),
                };
                h_flex() // ltr-ok: mirrors by the block's direction (dir="auto" message)
                    .when(fallback_rtl(), |d| d.flex_row_reverse())
                    .items_start()
                    .gap_2()
                    .child(div().min_w(px(16.)).text_color(p.fg_muted).child(marker))
                    .child(v_flex().flex_1().children(item.blocks.iter().enumerate().map(|(j, b)| block(cx, b, format!("{path}.{i}.{j}")))))
            }))
            .into_any_element(),
        // plugins/Codeblock.tsx: #c9d1d9 on #0d1117, fit-content, padding 8,
        // margin 4 0, radius 10, always left to right
        Block::CodeBlock { lang, text } => v_flex()
            .self_start()
            .max_w_full()
            .p(px(8.))
            .my(px(4.))
            .rounded(px(10.))
            .bg(super::chat::tokens::hex(0x0D1117))
            .text_color(super::chat::tokens::hex(0xC9D1D9))
            .font_family(MONO_FONT)
            // (lane select) code stays left aligned in the Arabic interface too
            .text_left()
            .when_some(lang.clone().filter(|_| false), |d, l: String| d.child(l))
            // (lane select) selectable like the paragraphs (selection.rs)
            .child(
                gpui_base::SelectableText::new(SharedString::from(format!("{path}:code")), text.trim_end_matches('\n').to_owned())
                    .document_order(super::selection::order_for_id(&path))
                    .selection_color(p.accent.opacity(0.35)),
            )
            .into_any_element(),
        Block::Table { header, rows, .. } => {
            let row = |cells: &[zrzur_markdown::TableCell], head: bool, key: String| {
                h_flex().when(fallback_rtl(), |d| d.flex_row_reverse()).children(cells.iter().enumerate().map(|(i, c)| { // ltr-ok: the block's direction
                    div()
                        .flex_1()
                        .px_2()
                        .py_1()
                        .border_1()
                        .border_color(p.border_soft)
                        .when(head, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .child(text_element(cx, format!("{key}.{i}"), &c.content, c.dir))
                }))
            };
            v_flex()
                .child(row(header, true, format!("{path}.h")))
                .children(rows.iter().enumerate().map(|(i, r)| row(r, false, format!("{path}.{i}"))))
                .into_any_element()
        }
        Block::MathBlock { tex } => div().font_family(MONO_FONT).text_color(p.fg_secondary).child(tex.clone()).into_any_element(),
        Block::ThematicBreak => div().w_full().h(px(1.)).my_1().bg(p.float_divider).into_any_element(),
    }
}

/// The whole message body.
thread_local! {
    /// The message being drawn holds only emoji (`emoji_size`).
    static BIG: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn render(cx: &Ctx, doc: &Document) -> AnyElement {
    let big = doc.emoji_size.is_some();
    BIG.with(|b| b.set(big));
    v_flex()
        .w_full()
        .gap_1()
        .when(big, |d| d.text_3xl())
        .children(doc.blocks.iter().enumerate().map(|(i, b)| block(cx, b, format!("{}:{i}", cx.key))))
        .into_any_element()
}
