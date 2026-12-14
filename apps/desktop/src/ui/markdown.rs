//! Message text: `zrzur-markdown`'s document drawn with GPUI, the same
//! dialect and look as the web's `components/markdown`.

use std::ops::Range;

use gpui::{
    AnyElement, App, FontStyle, FontWeight, HighlightStyle, InteractiveText, IntoElement, ParentElement, SharedString,
    StrikethroughStyle, Styled, StyledText, UnderlineStyle, div, prelude::FluentBuilder, px,
};
use gpui_component::{h_flex, v_flex};
use zrzur_core::Store;
use zrzur_core::models as v0;
use zrzur_markdown::{Block, Direction, Document, Inline};

use crate::theme::{MONO_FONT, Palette};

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
            Inline::Text(t) | Inline::Emoji(t) => out.push(t, style),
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
            Inline::Code(code) => out.push(code, merge(style, HighlightStyle { background_color: Some(p.bg_input), color: Some(p.fg_primary), ..Default::default() })),
            Inline::Link { url, children, .. } => {
                let start = out.text.len();
                inlines(cx, children, merge(style, HighlightStyle { color: Some(p.link), ..Default::default() }), out);
                out.links.push((start..out.text.len(), url.clone()));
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
                out.push(&super::time::timestamp(*unix, *ts), merge(style, HighlightStyle { background_color: Some(p.field), ..Default::default() }))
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

fn mention(p: &Palette, style: HighlightStyle) -> HighlightStyle {
    merge(style, HighlightStyle { color: Some(p.mention_text), background_color: Some(p.highlight), font_weight: Some(FontWeight::MEDIUM), ..Default::default() })
}

fn text_element(cx: &Ctx, id: String, items: &[Inline], dir: Direction) -> AnyElement {
    let mut runs = Runs::default();
    // The paragraph's base direction for the platform shaper: right-to-left
    // paragraphs are wrapped in RLI … PDI, like `dir="rtl"` on the web.
    let rtl = dir == Direction::Rtl;
    if rtl {
        runs.text.push('\u{2067}');
    }
    inlines(cx, items, HighlightStyle::default(), &mut runs);
    if rtl {
        runs.text.push('\u{2069}');
    }
    let styled = StyledText::new(SharedString::from(runs.text)).with_highlights(runs.styles);
    if runs.links.is_empty() {
        return styled.into_any_element();
    }
    let (ranges, urls): (Vec<_>, Vec<_>) = runs.links.into_iter().unzip();
    InteractiveText::new(SharedString::from(id), styled)
        .on_click(ranges, move |ix, _window, cx: &mut App| {
            if let Some(url) = urls.get(ix)
                && zrzur_markdown::is_allowed_link(url)
            {
                cx.open_url(url);
            }
        })
        .into_any_element()
}

fn aligned(dir: Direction, el: impl IntoElement) -> gpui::Div {
    // Right-to-left paragraphs line up on the right, like `dir="auto"`.
    div().w_full().when(dir == Direction::Rtl, |d| d.flex().justify_end().text_right()).child(el)
}

fn block(cx: &Ctx, b: &Block, path: String) -> AnyElement {
    let p = cx.p;
    match b {
        Block::Paragraph { dir, content } => aligned(*dir, text_element(cx, path, content, *dir)).into_any_element(),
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
        Block::Quote { blocks, .. } => v_flex()
            .pl_3()
            .gap_1()
            .border_l_4()
            .border_color(p.float_divider)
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
                h_flex()
                    .items_start()
                    .gap_2()
                    .child(div().min_w(px(16.)).text_color(p.fg_muted).child(marker))
                    .child(v_flex().flex_1().children(item.blocks.iter().enumerate().map(|(j, b)| block(cx, b, format!("{path}.{i}.{j}")))))
            }))
            .into_any_element(),
        Block::CodeBlock { lang, text } => v_flex()
            .w_full()
            .p_2()
            .rounded(px(6.))
            .bg(p.bg_input)
            .border_1()
            .border_color(p.border_soft)
            .font_family(MONO_FONT)
            .text_sm()
            .when_some(lang.clone(), |d, l| d.child(div().text_xs().text_color(p.fg_muted).child(l)))
            .child(text.trim_end_matches('\n').to_owned())
            .into_any_element(),
        Block::Table { header, rows, .. } => {
            let row = |cells: &[zrzur_markdown::TableCell], head: bool, key: String| {
                h_flex().children(cells.iter().enumerate().map(|(i, c)| {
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
pub fn render(cx: &Ctx, doc: &Document) -> AnyElement {
    let big = doc.emoji_size.is_some();
    v_flex()
        .w_full()
        .gap_1()
        .when(big, |d| d.text_3xl())
        .children(doc.blocks.iter().enumerate().map(|(i, b)| block(cx, b, format!("{}:{i}", cx.key))))
        .into_any_element()
}
