//! Message text: `zrzur-markdown`'s document drawn with GPUI, the same
//! dialect and look as the web's `components/markdown`.

use std::ops::Range;

use gpui::{
    AnyElement, App, FontStyle, FontWeight, HighlightStyle, IntoElement, ParentElement, SharedString,
    StrikethroughStyle, Styled, StyledImage as _, UnderlineStyle, div, prelude::FluentBuilder, px,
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
    /// (lane regress) custom emoji drawn as pictures: the text range that
    /// stands for each (`:name:`, what a copy gives) and its emoji id
    objects: Vec<(Range<usize>, Object)>,
    /// spoilers met so far in this paragraph (their keys)
    spoilers: usize,
    /// code (monospace) and timestamp chips (`BidiText::chips`)
    chips: Vec<(Range<usize>, bool)>,
}

thread_local! {
    /// Spoilers opened by a click (`RenderSpoiler`'s `shown`), by message
    /// and place, for this session
    static REVEALED: std::cell::RefCell<std::collections::HashSet<String>> = Default::default();
}
const SPOILER_LINK: &str = "zrzur-spoiler:";

/// What an inline picture stands for
enum Object {
    /// a custom emoji's id
    Emoji(String),
    /// a formula, laid out (ui/math.rs)
    Math(std::sync::Arc<super::math::Formula>),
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
            // hidden until clicked, then on a soft fill (plugins/spoiler.tsx)
            Inline::Spoiler(c) => {
                out.spoilers += 1;
                let key = format!("{}#{}", cx.key, out.spoilers);
                if REVEALED.with(|r| r.borrow().contains(&key)) {
                    inlines(cx, c, merge(style, HighlightStyle { background_color: Some(p.fg_primary.opacity(0.12)), ..Default::default() }), out)
                } else {
                    let start = out.text.len();
                    inlines(cx, c, merge(style, HighlightStyle { color: Some(p.field), background_color: Some(p.field), ..Default::default() }), out);
                    out.links.push((start..out.text.len(), format!("{SPOILER_LINK}{key}")));
                }
            }
            // elements.ts `inlineCodeStyles` + `code`: #c9d1d9 on #0d1117,
            // monospace, padding 4 at the ends; Discord's 85 % size and
            // 4 px corners. One chip per line however the font fallback or
            // the bidi layout split it (`BidiText::chips`). A code span
            // keeps its own direction: `/quran start` inside an Arabic line
            // stays `/quran start`, not `quran start/` (FSI … PDI)
            Inline::Code(code) => {
                let start = out.text.len();
                out.push(&isolated_code(code), merge(style, code_style()));
                out.chips.push((start..out.text.len(), true));
            }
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
                        Some(format!("@{}", other.map(|u| crate::ui::people::name_in(&cx.store, u, None)).unwrap_or_default()))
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
            // (lane people) never "@" alone or the id
            Inline::UserMention(id) => out.push(&format!("@{}", crate::ui::people::name_in(cx.store, id, cx.server)), mention(p, style)),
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
            Inline::CommandMention { name, .. } => out.push(&format!("\u{200E}/{name}\u{200E}"), mention(p, style)),
            // elements.ts `time`: the code chip's colours and padding, in
            // the text's own font
            Inline::Timestamp { unix, style: ts } => {
                let start = out.text.len();
                out.push(&super::time::timestamp(*unix, *ts), merge(style, code_style()));
                out.chips.push((start..out.text.len(), false));
            }
            Inline::CustomEmoji(id) => {
                let name = cx.store.emojis.get(id).map(|e| e.name.clone()).unwrap_or_else(|| "emoji".into());
                let start = out.text.len();
                out.push(&format!(":{name}:"), style);
                if files_url().is_some() {
                    out.objects.push((start..out.text.len(), Object::Emoji(id.clone())));
                }
            }
            // `.katex { font-size: 1.21em }` of the 16 px text; a formula
            // KaTeX cannot read stays as its source
            Inline::Math(tex) => match super::math::formula(tex, false, style.color.unwrap_or(cx.p.fg_primary), 16. * 1.21) {
                Some(f) => {
                    let start = out.text.len();
                    out.push(tex, style);
                    out.objects.push((start..out.text.len(), Object::Math(f)));
                }
                None => out.push(tex, merge(style, HighlightStyle { font_style: Some(FontStyle::Italic), ..Default::default() })),
            },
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

/// elements.ts `inlineCodeStyles`: #c9d1d9 on #0d1117 (the code block's).
fn code_style() -> HighlightStyle {
    HighlightStyle {
        color: Some(super::chat::tokens::hex(0xC9D1D9)),
        background_color: Some(super::chat::tokens::hex(0x0D1117)),
        ..Default::default()
    }
}

/// Inline code at 85 % in the code font, with the system's monospace
/// fonts for the symbols it lacks (`▬ ● ▶` of a bot's progress bar: in the
/// text font they fell back to tall boxes), 4 px inside each end.
pub const CODE_SCALE: f32 = 0.85;
pub const CODE_PAD: f32 = 4.;
fn code_chips(ranges: Vec<(Range<usize>, bool)>) -> super::bidi_text::Chips {
    super::bidi_text::Chips {
        ranges,
        family: SharedString::from(MONO_FONT),
        fallbacks: ["Consolas", "Cascadia Mono", "Segoe UI Symbol"].map(String::from).to_vec(),
        scale: CODE_SCALE,
        pad: CODE_PAD,
    }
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
    let objects = runs
        .objects
        .into_iter()
        .filter_map(|(range, o)| match o {
            Object::Emoji(emoji) => custom_emoji_object(range, &emoji),
            Object::Math(f) => Some(super::bidi_text::InlineObject {
                range,
                width: f.width,
                height: f.height,
                element: gpui::img(f.image.clone()).w(px(f.width)).h(px(f.height)).flex_none().into_any_element(),
            }),
        })
        .collect();
    // (lane select) the mouse selects and copies message text
    let order = super::selection::order_for_id(&id);
    BidiText::new(SharedString::from(id), SharedString::from(runs.text))
        .objects(objects)
        .selectable(order)
        .base(base)
        // every line starts on the message's (or card's) side, the
        // interface's: Arabic lines on the left in English, each read in
        // its own order (Maher 2026-12-18)
        .align(Some(side_dir()))
        .highlights(runs.styles)
        .chips(code_chips(runs.chips))
        .links(runs.links)
        // every link goes through link_safety::link_click and the web's
        // link warning (LinkWarning.tsx, "You clicked on" when the words
        // shown are not the address); gift links open the redeem dialog
        .on_link_click(move |url, window, cx: &mut App| {
            if let Some(key) = url.strip_prefix(SPOILER_LINK) {
                REVEALED.with(|r| r.borrow_mut().insert(key.to_owned()));
                cx.refresh_windows();
                return;
            }
            if zrzur_markdown::is_allowed_link(url) {
                let display = shown.iter().find(|(u, _)| u == url).map(|(_, d)| d.as_str()).unwrap_or(url);
                super::link_open::open_user_link(url, display, window, cx);
            }
        })
        .into_any_element()
}

/// `renderSimpleMarkdown` (MessageReply.tsx `renderReplyContent`): a
/// replied-to message on one line, at most 128 characters, with its
/// emoji, mentions, timestamps and hidden spoilers drawn as in the message
/// (was its raw source: `:smile:`, `<t:…:R>`). No links: a click on the
/// line jumps to the message.
pub fn reply_line(cx: &Ctx, content: &str) -> AnyElement {
    simple_line(cx, content, 128, "...")
}

/// [`reply_line`] cut at `limit` characters with `tail` after the cut
/// (ThreadChip.tsx `preview`: 160 and "…"): one paragraph in the bidi
/// layout, so mixed Arabic and Latin words read in their order.
pub fn simple_line(cx: &Ctx, content: &str, limit: usize, tail: &str) -> AnyElement {
    let mut text = content.replace('\n', " ");
    if text.chars().count() > limit {
        text = text.chars().take(limit).collect::<String>() + tail;
    }
    let doc = zrzur_markdown::parse(&shortcodes(&text));
    fn flat(blocks: &[Block], out: &mut Vec<Inline>) {
        for b in blocks {
            if !out.is_empty() {
                out.push(Inline::Text(" ".into()));
            }
            match b {
                Block::Paragraph { content, .. } | Block::Subtext { content, .. } | Block::Heading { content, .. } => {
                    out.extend(content.iter().cloned())
                }
                Block::Quote { blocks, .. } => flat(blocks, out),
                Block::List { items, .. } => {
                    for item in items {
                        flat(&item.blocks, out)
                    }
                }
                Block::CodeBlock { text, .. } => out.push(Inline::Code(text.clone())),
                Block::MathBlock { tex } => out.push(Inline::Math(tex.clone())),
                Block::Table { .. } | Block::ThematicBreak => {}
            }
        }
    }
    let mut items = Vec::new();
    flat(&doc.blocks, &mut items);
    let mut runs = Runs::default();
    inlines(cx, &items, HighlightStyle::default(), &mut runs);
    let objects = runs
        .objects
        .into_iter()
        .filter_map(|(range, o)| match o {
            Object::Emoji(emoji) => custom_emoji_object(range, &emoji),
            Object::Math(_) => None,
        })
        .collect();
    let fallback = if fallback_rtl() { zrzur_bidi::Direction::Rtl } else { zrzur_bidi::Direction::Ltr };
    BidiText::new(SharedString::from(format!("reply-line:{}", cx.key)), SharedString::from(runs.text.replace('\n', " ")))
        .objects(objects)
        .base(zrzur_bidi::BaseDirection::Auto { fallback })
        .align(Some(side_dir()))
        .highlights(runs.styles)
        .chips(code_chips(runs.chips))
        .into_any_element()
}

thread_local! {
    /// The direction a paragraph without letters reads in, while
    /// [`with_block_dir`] runs (else the interface's).
    static BLOCK_DIR: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    /// Every paragraph takes the block's direction ([`with_fixed_dir`]).
    static BLOCK_FIXED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The side every paragraph starts on, while [`with_start_side`] runs.
    static BLOCK_SIDE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Renders text (a message, a card, a bot's components) that starts on one
/// side whatever its own words read (Maher 2026-12-18: in Arabic everything
/// starts from the right, English words too; in English from the left):
/// paragraphs, lists, quotes and tables line up on that side; each line is
/// still ordered in its own direction. Outside it: the interface's side.
pub fn with_start_side<R>(rtl: bool, f: impl FnOnce() -> R) -> R {
    let before = BLOCK_SIDE.with(|d| d.replace(Some(rtl)));
    let out = f();
    BLOCK_SIDE.with(|d| d.set(before));
    out
}

fn start_side() -> bool {
    BLOCK_SIDE.with(|d| d.get()).unwrap_or_else(super::is_rtl)
}

fn side_dir() -> zrzur_bidi::Direction {
    if start_side() { zrzur_bidi::Direction::Rtl } else { zrzur_bidi::Direction::Ltr }
}

/// The side lists, quotes and tables start on ([`start_side`]).
fn layout_rtl() -> bool {
    start_side()
}

/// A code span is isolated (FSI … PDI): letters or not, it reads as one
/// unit in its own order (`0:44 / 3:39` in an Arabic line stayed split by
/// the line's direction into `3:39 / 0:44`).
fn isolated_code(code: &str) -> String {
    format!("\u{2068}{code}\u{2069}")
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

/// `RenderCustomEmoji` (plugins/customEmoji.tsx): a custom emoji is a
/// picture inside the paragraph's text (`{files}/emojis/:id`; the web tries
/// the picture even for an emoji it has not loaded). (lane regress) It is
/// one neutral character of the one bidi paragraph, as the web's `<img>`:
/// "مرحبا :e: عالم" reads right to left across it. 1.4em (22.4 px at 16 px
/// text), or the jumbo size of an emoji-only message (`BIG`).
fn custom_emoji_object(range: Range<usize>, emoji: &str) -> Option<super::bidi_text::InlineObject> {
    let url = custom_emoji_url(emoji)?;
    let big = BIG.with(|b| b.get());
    let size = if big > 0. { big } else { EMOJI_SIZE };
    // `EmojiBase`: margin 0 0.05em 0 0.1em
    let (ml, mr) = (size / 1.4 * 0.1, size / 1.4 * 0.05);
    let element = div()
        .w(px(size + ml + mr))
        .h(px(size))
        .pl(px(ml))
        .child(
            // a square of the emoji size, the picture contained in it (its
            // own shape, no fill behind it); GIF/WebP animate
            gpui::img(SharedString::from(url))
                .size(px(size))
                .object_fit(gpui::ObjectFit::Contain)
                // `CustomEmoji`'s fallback: an emoji that cannot be loaded
                // shows "◇" in its square
                .with_fallback(move || div().size(px(size)).flex().items_center().justify_center().child("◇").into_any_element()),
        )
        .into_any_element();
    Some(super::bidi_text::InlineObject { range, width: size + ml + mr, height: size, element })
}

fn aligned(el: impl IntoElement) -> gpui::Div {
    // (Maher 2026-12-18, evening) every paragraph on one side, the
    // message's or card's ([`start_side`]), whatever its words read
    let right = start_side();
    div().w_full().when(right, |d| d.flex().justify_end().text_right()).child(el)
}

fn block(cx: &Ctx, b: &Block, path: String) -> AnyElement {
    let p = cx.p;
    match b {
        // a blank line kept by the parser (the web keeps it as `<br>`): one empty line
        Block::Paragraph { content, .. } if content.iter().all(|i| matches!(i, Inline::LineBreak)) => {
            div().h(gpui::rems(1.25 * content.len().max(1) as f32 - 0.5)).into_any_element()
        }
        Block::Paragraph { dir, content } => aligned(text_element(cx, path, content, *dir)).into_any_element(),
        Block::Subtext { dir, content } => aligned(text_element(cx, path, content, *dir)).text_xs().text_color(p.fg_muted).into_any_element(),
        Block::Heading { dir, level, content } => {
            let el = aligned(text_element(cx, path, content, *dir)).font_weight(FontWeight::BOLD).text_color(p.header_primary);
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
            // the start edge of its message (or card)
            .when(!layout_rtl(), |d| d.border_l_4())
            .when(layout_rtl(), |d| d.border_r_4())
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
        Block::List { ordered, start, items, .. } => {
            // numbers end on one line, so 9. and 10. start their words together
            let last = start.unwrap_or(1) as usize + items.len().saturating_sub(1);
            let marker_w = if *ordered { 8. * last.to_string().len() as f32 + 8. } else { 16. };
            let rtl_list = layout_rtl();
            v_flex()
            .gap_0p5()
            .children(items.iter().enumerate().map(|(i, item)| {
                let marker = match (ordered, item.checked) {
                    (_, Some(true)) => "☑".to_string(),
                    (_, Some(false)) => "☐".to_string(),
                    (true, None) => format!("{}.", start.unwrap_or(1) as usize + i),
                    (false, None) => "•".to_string(),
                };
                h_flex() // ltr-ok: mirrors by the block's direction (dir="auto" message)
                    .when(rtl_list, |d| d.flex_row_reverse())
                    .items_start()
                    .gap_2()
                    .child(
                        div()
                            .flex_none()
                            .w(px(marker_w))
                            .when(*ordered && !rtl_list, |d| d.text_right())
                            .when(*ordered && rtl_list, |d| d.text_left())
                            .text_color(p.fg_muted)
                            .child(marker),
                    )
                    .child(v_flex().flex_1().children(item.blocks.iter().enumerate().map(|(j, b)| block(cx, b, format!("{path}.{i}.{j}")))))
            }))
            .into_any_element()
        }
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
                h_flex().when(layout_rtl(), |d| d.flex_row_reverse()).children(cells.iter().enumerate().map(|(i, c)| { // ltr-ok: the block's direction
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
        // `.katex-display`: centred, 1em above and below, scrolls when wider
        Block::MathBlock { tex } => match super::math::formula(tex, true, p.fg_primary, 16. * 1.21) {
            Some(f) => div()
                .w_full()
                .py(px(8.))
                .flex()
                .justify_center()
                .child(gpui::img(f.image.clone()).w(px(f.width)).h(px(f.height)).flex_none())
                .into_any_element(),
            None => div().font_family(MONO_FONT).text_color(p.fg_secondary).child(tex.clone()).into_any_element(),
        },
        Block::ThematicBreak => div().w_full().h(px(1.)).my_1().bg(p.float_divider).into_any_element(),
    }
}

/// The whole message body.
thread_local! {
    /// The message being drawn holds only emoji (`emoji_size`): the
    /// emoji's size in px, 0 when it does not.
    static BIG: std::cell::Cell<f32> = const { std::cell::Cell::new(0.) };
}

/// (lane media) `--emoji-size`: 1.4em (22.4 px at the message's 16 px),
/// `--emoji-size-medium` 36 px when the message is only emoji (two or
/// more), `--emoji-size-large` 40 px for a single one (stoatWebTheme.ts,
/// markdown/elements.ts `emojiSize`).
pub const EMOJI_SIZE: f32 = 22.4;
const EMOJI_SIZE_MEDIUM: f32 = 36.;
const EMOJI_SIZE_LARGE: f32 = 40.;

pub fn render(cx: &Ctx, doc: &Document) -> AnyElement {
    let big = match doc.emoji_size {
        Some(zrzur_markdown::EmojiSize::Large) => EMOJI_SIZE_LARGE,
        Some(_) => EMOJI_SIZE_MEDIUM,
        None => 0.,
    };
    BIG.with(|b| b.set(big));
    let children: Vec<AnyElement> = match with_bars(cx, &doc.blocks) {
        Some(children) => children,
        None => doc.blocks.iter().enumerate().map(|(i, b)| block(cx, b, format!("{}:{i}", cx.key))).collect(),
    };
    v_flex()
        .w_full()
        .gap_1()
        .when(big > 0., |d| d.text_size(px(big)).line_height(px(big + 4.)))
        .children(children)
        .into_any_element()
}

// ------------------------------------------------------- progress bars

/// The words of a line made only of text, code and emoji (bold or italic
/// too); `None` when it holds a mention, a link or anything else.
fn plain_line(items: &[Inline]) -> Option<String> {
    fn walk(items: &[Inline], out: &mut String) -> bool {
        items.iter().all(|i| match i {
            Inline::Text(t) => {
                out.push_str(&shortcodes(t));
                true
            }
            Inline::Code(t) | Inline::Emoji(t) => {
                out.push_str(t);
                true
            }
            Inline::Strong(c) | Inline::Emphasis(c) | Inline::Underline(c) => walk(c, out),
            _ => false,
        })
    }
    let mut out = String::new();
    walk(items, &mut out).then_some(out)
}

/// A paragraph's lines (split at its line breaks).
fn split_lines(content: &[Inline]) -> Vec<Vec<Inline>> {
    let mut lines = vec![Vec::new()];
    for i in content {
        match i {
            Inline::LineBreak => lines.push(Vec::new()),
            other => lines.last_mut().expect("one line at least").push(other.clone()),
        }
    }
    lines
}

/// A bot's text progress bar (`▬▬🔘▬▬▬` and its `0:44 / 3:39`) drawn as the
/// real bar (ui/progress_bar.rs, design C). `None`: the text has none, it
/// is drawn as written.
fn with_bars(cx: &Ctx, blocks: &[Block]) -> Option<Vec<AnyElement>> {
    use super::progress_bar::{LineKind, classify};
    // every top-level paragraph's lines, one after the other; anything
    // else stands between them
    struct Line {
        block: usize,
        inlines: Vec<Inline>,
    }
    let mut lines: Vec<Line> = Vec::new();
    let mut texts: Vec<Option<String>> = Vec::new();
    for (i, b) in blocks.iter().enumerate() {
        match b {
            Block::Paragraph { content, .. } if content.iter().all(|x| matches!(x, Inline::LineBreak)) => {
                lines.push(Line { block: i, inlines: Vec::new() });
                texts.push(Some(String::new()));
            }
            Block::Paragraph { content, .. } => {
                for l in split_lines(content) {
                    texts.push(plain_line(&l));
                    lines.push(Line { block: i, inlines: l });
                }
            }
            _ => {
                lines.push(Line { block: i, inlines: Vec::new() });
                texts.push(None);
            }
        }
    }
    // quick way out: no line holds a track character
    if !texts.iter().flatten().any(|t| t.chars().any(|c| matches!(c, '▬' | '━' | '─' | '=' | '▭' | '■' | '▰' | '═' | '—' | '█' | '▓' | '-'))) {
        return None;
    }
    let kinds = classify(&texts);
    if !kinds.iter().any(|k| matches!(k, LineKind::Bar(_))) {
        return None;
    }
    let mut out = Vec::new();
    for (i, b) in blocks.iter().enumerate() {
        let path = format!("{}:{i}", cx.key);
        let mine: Vec<(&Line, &LineKind)> = lines.iter().zip(&kinds).filter(|(l, _)| l.block == i).collect();
        let Block::Paragraph { dir, content } = b else {
            out.push(block(cx, b, path));
            continue;
        };
        if mine.iter().all(|(_, k)| **k == LineKind::Text) || content.iter().all(|x| matches!(x, Inline::LineBreak)) {
            out.push(block(cx, b, path));
            continue;
        }
        // runs of text lines stay paragraphs; the bar takes its line
        let mut run: Vec<Inline> = Vec::new();
        let mut part = 0;
        let flush = |run: &mut Vec<Inline>, part: &mut usize, out: &mut Vec<AnyElement>| {
            if !run.is_empty() {
                out.push(aligned(text_element(cx, format!("{path}.{part}"), run, *dir)).into_any_element());
                *part += 1;
                run.clear();
            }
        };
        for (line, kind) in mine {
            match kind {
                LineKind::Text => {
                    if !run.is_empty() {
                        run.push(Inline::LineBreak);
                    }
                    run.extend(line.inlines.iter().cloned());
                }
                LineKind::Consumed => {}
                LineKind::Bar(bar) => {
                    flush(&mut run, &mut part, &mut out);
                    out.extend(super::progress_bar::text_bar(cx.p, bar));
                }
            }
        }
        flush(&mut run, &mut part, &mut out);
    }
    Some(out)
}

/// Development: `panel-preview markdown [text]` draws every text style a
/// message can have (or the given text, `\n` for a new line).
pub fn dev_preview(state: gpui::Entity<crate::state::AppState>, text: String, cx: &mut App) -> gpui::AnyView {
    struct Preview {
        state: gpui::Entity<crate::state::AppState>,
        text: String,
    }
    impl gpui::Render for Preview {
        fn render(&mut self, _window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            let p = crate::ui::colors(cx);
            let s = self.state.read(cx);
            let ctx = Ctx { store: &s.store, server: None, p: &p, key: "md-preview" };
            let doc = zrzur_markdown::parse(&self.text);
            div().p(px(24.)).size_full().text_color(p.fg_primary).child(render(&ctx, &doc))
        }
    }
    let text = if text.is_empty() {
        [
            "# Heading 1", "## Heading 2", "### Heading 3",
            "**bold** *italic* __underline__ ~~strike~~ ||spoiler|| `code` ***bold italic***",
            "-# small text under a message",
            "> a quote", "- one", "- two", "1. first", "2. second",
            "Inline maths $$x^2 + \\frac{a}{b}$$ and a sum:",
            "$$", "\\sum_{i=1}^{n} i = \\frac{n(n+1)}{2}", "$$",
            "| A | B |", "|---|---|", "| 1 | 2 |",
            "```rust", "fn main() { println!(\"hi\"); }", "```",
            "<t:1765000000:F> and <t:1765000000:R>",
            "عربي **غامق** و *مائل* و __تحته خط__",
        ]
        .join("\n")
    } else {
        text.replace("\\n", "\n")
    };
    gpui::AppContext::new(cx, |_| Preview { state, text }).into()
}
