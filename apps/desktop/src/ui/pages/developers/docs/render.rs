//! `Markdown.tsx`, `Directives.tsx`, `EndpointReference.tsx` and
//! `CodeBlock.tsx`: a documentation page drawn from its Markdown tree
//! (remark + GFM there, `markdown` 1.0 here, the same mdast). Fences named
//! `endpoints`, `events`, `types`, `client-messages`, `permissions`,
//! `errors`, `ratelimits`, `unsupported`, `coverage` and `example` insert
//! generated content from the Bot API inventory; other fences are code.
//!
//! The page is a list of top-level blocks, each with the article's margins
//! (`Article` in DocsPortal.tsx) and the anchor it carries, so the portal
//! can scroll to a section and mark the one being read.

use std::cell::Cell;
use std::collections::HashSet;
use std::ops::Range;

use gpui::{
    AnyElement, FontStyle, FontWeight, HighlightStyle, Hsla, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, StrikethroughStyle, Styled,
    StyledText, UnderlineStyle, WeakEntity, div, prelude::FluentBuilder, px,
};
use gpui_component::{h_flex, v_flex};
use markdown::mdast::Node;
use serde_json::Value;
use zrzur_bidi::{BaseDirection, Direction as BidiDir};
use zrzur_i18n::t;

use super::DocsPortal;
use super::highlight::{Tok, highlight};
use super::inventory::{self as inv, arr, get, s};
use super::pages::{self, heading_id, heading_text, text_of};
use crate::theme::Palette;
use crate::ui::bidi_text::BidiText;
use crate::ui::home_kit::tok;
use crate::ui::kit::icon::icon;

/// `NEXT`: the anchor of the section that ends a page with what to read next
pub const NEXT: &str = "next";

/// What the page draws with.
pub struct Ctx<'a> {
    pub this: WeakEntity<DocsPortal>,
    pub p: &'a Palette,
    pub rtl: bool,
    pub copied: Option<&'a str>,
    pub open: &'a HashSet<String>,
    pub reference: &'a Value,
    /// numbering of text elements and code blocks, for stable ids
    n: Cell<usize>,
}

impl<'a> Ctx<'a> {
    pub fn new(
        this: WeakEntity<DocsPortal>,
        p: &'a Palette,
        rtl: bool,
        copied: Option<&'a str>,
        open: &'a HashSet<String>,
        reference: &'a Value,
    ) -> Self {
        Self {
            this,
            p,
            rtl,
            copied,
            open,
            reference,
            n: Cell::new(0),
        }
    }
    fn id(&self, kind: &str) -> SharedString {
        let n = self.n.get();
        self.n.set(n + 1);
        SharedString::from(format!("docs-{kind}-{n}"))
    }
    fn base(&self) -> BaseDirection {
        BaseDirection::Fixed(if self.rtl { BidiDir::Rtl } else { BidiDir::Ltr })
    }
    /// a row laid out in the page's direction
    fn row(&self) -> gpui::Div {
        h_flex().when(self.rtl, |d| d.flex_row_reverse()) // ltr-ok: mirrors by self.rtl (the page's direction)
    }
}

/// One block of the article: the element, its margins (block start, end;
/// collapsed with its neighbours as the browser does) and its anchor.
pub struct Top {
    pub el: AnyElement,
    pub top: f32,
    pub bottom: f32,
    pub anchor: Option<String>,
}

fn top(el: impl IntoElement, top: f32, bottom: f32) -> Top {
    Top {
        el: el.into_any_element(),
        top,
        bottom,
        anchor: None,
    }
}

// --------------------------------------------------------------- inline

/// Styled text of a paragraph plus its links.
#[derive(Default)]
pub struct Runs {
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
    fn len(&self) -> usize {
        self.text.chars().count()
    }
}

fn code_style(p: &Palette) -> HighlightStyle {
    // `:not(pre) > code`: --z-bg-input behind, --z-fg-primary
    HighlightStyle {
        background_color: Some(tok::bg_input()),
        color: Some(p.fg_primary),
        ..Default::default()
    }
}

fn inlines(cx: &Ctx, nodes: &[Node], style: HighlightStyle, out: &mut Runs) {
    for node in nodes {
        match node {
            Node::Text(t) => out.push(&heading_text(&t.value), style),
            Node::Strong(n) => inlines(
                cx,
                &n.children,
                style.highlight(HighlightStyle {
                    font_weight: Some(FontWeight::SEMIBOLD),
                    color: Some(cx.p.fg_primary),
                    ..Default::default()
                }),
                out,
            ),
            Node::Emphasis(n) => inlines(
                cx,
                &n.children,
                style.highlight(HighlightStyle {
                    font_style: Some(FontStyle::Italic),
                    ..Default::default()
                }),
                out,
            ),
            Node::Delete(n) => inlines(
                cx,
                &n.children,
                style.highlight(HighlightStyle {
                    strikethrough: Some(StrikethroughStyle {
                        thickness: px(1.),
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                out,
            ),
            Node::InlineCode(c) => out.push(&c.value, style.highlight(code_style(cx.p))),
            Node::Break(_) => out.push("\n", style),
            Node::Link(l) => {
                let start = out.text.len();
                let link = HighlightStyle {
                    color: Some(cx.p.link),
                    underline: Some(UnderlineStyle {
                        thickness: px(1.),
                        color: Some(cx.p.link),
                        wavy: false,
                    }),
                    ..Default::default()
                };
                inlines(cx, &l.children, style.highlight(link), out);
                out.links.push((start..out.text.len(), l.url.clone()));
            }
            // raw HTML is shown as text, never rendered
            Node::Html(h) => out.push(&h.value, style.highlight(code_style(cx.p))),
            Node::Image(i) => out.push(&i.alt, style),
            other => {
                if let Some(c) = other.children() {
                    inlines(cx, c, style, out);
                }
            }
        }
    }
}

/// `Inline`: one line of reference text, `code` stays code
fn inline_text(cx: &Ctx, text: &str, out: &mut Runs) {
    for (i, part) in text.split('`').enumerate() {
        if i % 2 == 1 {
            out.push(part, code_style(cx.p));
        } else {
            out.push(part, HighlightStyle::default());
        }
    }
}

/// A paragraph of runs, in `size` / `line` px and `color`.
fn text_el(
    cx: &Ctx,
    runs: Runs,
    base: BaseDirection,
    size: f32,
    line: f32,
    color: Hsla,
) -> gpui::Div {
    let this = cx.this.clone();
    div()
        .w_full()
        .min_w_0()
        .text_size(px(size))
        .line_height(px(line))
        .text_color(color)
        .child(
            BidiText::new(cx.id("t"), SharedString::from(runs.text))
                .base(base)
                .highlights(runs.styles)
                .links(runs.links)
                .on_link_click(move |url, window, cx| {
                    let url = url.to_owned();
                    let _ = this.update(cx, |v, cx| v.go(&url, window, cx));
                }),
        )
}

fn para(cx: &Ctx, nodes: &[Node], size: f32, line: f32, color: Hsla) -> gpui::Div {
    let mut runs = Runs::default();
    inlines(cx, nodes, HighlightStyle::default(), &mut runs);
    text_el(cx, runs, cx.base(), size, line, color)
}

/// Text that is always left to right (code, names)
fn ltr_text(cx: &Ctx, runs: Runs, size: f32, line: f32, color: Hsla) -> gpui::Div {
    text_el(
        cx,
        runs,
        BaseDirection::Fixed(BidiDir::Ltr),
        size,
        line,
        color,
    )
}

fn code_runs(cx: &Ctx, s: &str) -> Runs {
    let mut r = Runs::default();
    r.push(s, code_style(cx.p));
    r
}

/// One line of chrome text (a page title, a section name) in the page's
/// direction, its Latin words kept in their place by the bidi algorithm
pub fn bidi_line(id: impl Into<gpui::ElementId>, text: &str, rtl: bool) -> BidiText {
    BidiText::new(id, SharedString::from(text.to_owned())).base(BaseDirection::Fixed(if rtl {
        BidiDir::Rtl
    } else {
        BidiDir::Ltr
    }))
}

// --------------------------------------------------------------- blocks

/// The page: every top-level block with its margins and anchors.
pub fn page(cx: &Ctx, tree: &Node) -> Vec<Top> {
    let nodes = tree.children().map(Vec::as_slice).unwrap_or(&[]);
    let mut out = vec![];
    for (at, node) in nodes.iter().enumerate() {
        let before = at.checked_sub(1).and_then(|i| nodes.get(i));
        // the list under "Next": the pages to read now, as cards
        if let (Node::List(_), Some(Node::Heading(_))) = (node, before)
            && heading_id(&text_of(before.unwrap_or(node))) == NEXT
        {
            out.push(top(next_cards(cx, node), 0., 20.));
            continue;
        }
        // `h1 + p`: the first lines under the title say what the page is for
        let lead =
            matches!((node, before), (Node::Paragraph(_), Some(Node::Heading(h))) if h.depth == 1);
        top_block(cx, node, lead, &mut out);
    }
    out
}

fn top_block(cx: &Ctx, node: &Node, lead: bool, out: &mut Vec<Top>) {
    let p = cx.p;
    match node {
        Node::Heading(h) => {
            let id = heading_id(&text_of(node));
            let (size, line, weight, mt, mb) = match h.depth {
                1 => (28., 35., FontWeight::BOLD, 0., 12.),
                2 => (22., 28.6, FontWeight(650.), 48., 12.),
                3 => (18., 24.3, FontWeight(650.), 32., 8.),
                _ => (16., 27.2, FontWeight::BOLD, 21., 21.),
            };
            let el = heading(cx, &h.children, &id, h.depth, size, line, weight);
            out.push(Top {
                el,
                top: mt,
                bottom: mb,
                anchor: Some(id),
            });
        }
        Node::Code(c) => match directive(
            cx,
            c.lang.as_deref().unwrap_or(""),
            c.meta.as_deref().unwrap_or(""),
            out,
        ) {
            true => {}
            false => out.push(top(
                code_block(
                    cx,
                    &c.value,
                    c.lang.as_deref(),
                    c.meta.as_deref().or(c.lang.as_deref()),
                ),
                0.,
                20.,
            )),
        },
        Node::Paragraph(n) if lead => out.push(top(
            para(cx, &n.children, 18., 28.8, p.fg_secondary),
            0.,
            20.,
        )),
        _ => {
            let (el, mt, mb) = block(cx, node);
            out.push(top(el, mt, mb));
        }
    }
}

/// A heading with the "#" that shows on hover (`SectionLink`)
fn heading(
    cx: &Ctx,
    children: &[Node],
    id: &str,
    depth: u8,
    size: f32,
    line: f32,
    weight: FontWeight,
) -> AnyElement {
    let mut runs = Runs::default();
    inlines(
        cx,
        children,
        HighlightStyle {
            font_weight: Some(weight),
            ..Default::default()
        },
        &mut runs,
    );
    let text = text_el(cx, runs, cx.base(), size, line, cx.p.fg_primary)
        .font_weight(weight)
        .w_auto();
    if depth != 2 && depth != 3 {
        return text.into_any_element();
    }
    let group = SharedString::from(format!("h-{id}"));
    let this = cx.this.clone();
    let anchor = id.to_owned();
    let mark = div()
        .id(SharedString::from(format!("docs-anchor-{id}")))
        .flex_none()
        .px(px(4.))
        .mx(px(4.))
        .text_size(px(size))
        .line_height(px(line))
        .text_color(tok::fg_muted())
        .opacity(0.)
        .group_hover(group.clone(), |d| d.opacity(1.))
        .hover(|d| d.text_color(tok::accent()))
        .cursor_pointer()
        .tooltip(crate::ui::kit::tooltip::tooltip(
            t("Link to this section").into_owned(),
        ))
        .on_click(move |_, _, cx| {
            let anchor = anchor.clone();
            let _ = this.update(cx, |v, cx| v.jump(&anchor, cx));
        })
        .child("#");
    cx.row()
        .group(group)
        .items_start()
        .w_full()
        .child(div().min_w_0().child(text))
        .child(mark)
        .into_any_element()
}

/// Any block that is not at the top of the page: (element, margin top, bottom)
fn block(cx: &Ctx, node: &Node) -> (AnyElement, f32, f32) {
    let p = cx.p;
    match node {
        Node::Paragraph(n) => (
            para(cx, &n.children, 16., 27.2, p.fg_secondary).into_any_element(),
            0.,
            16.,
        ),
        Node::Heading(h) => {
            let id = heading_id(&text_of(node));
            (
                heading(cx, &h.children, &id, h.depth, 16., 27.2, FontWeight::BOLD),
                8.,
                8.,
            )
        }
        Node::ThematicBreak(_) => (
            div()
                .w_full()
                .h(px(1.))
                .bg(tok::border_subtle())
                .into_any_element(),
            24.,
            24.,
        ),
        Node::Blockquote(b) => (note(cx, &b.children).into_any_element(), 0., 20.),
        Node::List(l) => (list(cx, l).into_any_element(), 0., 16.),
        Node::Table(tb) => (md_table(cx, tb).into_any_element(), 0., 20.),
        Node::Code(c) => (
            code_block(
                cx,
                &c.value,
                c.lang.as_deref(),
                c.meta.as_deref().or(c.lang.as_deref()),
            )
            .into_any_element(),
            0.,
            20.,
        ),
        Node::Html(h) => (
            ltr_text(cx, code_runs(cx, &h.value), 16., 27.2, p.fg_primary).into_any_element(),
            0.,
            16.,
        ),
        other => {
            // phrasing content outside a paragraph
            let mut runs = Runs::default();
            inlines(
                cx,
                std::slice::from_ref(other),
                HighlightStyle::default(),
                &mut runs,
            );
            (
                text_el(cx, runs, cx.base(), 16., 27.2, p.fg_secondary).into_any_element(),
                0.,
                0.,
            )
        }
    }
}

/// Blocks inside a container (list item, note), with collapsed margins
fn blocks(cx: &Ctx, nodes: &[Node], last_margin: bool) -> gpui::Div {
    let mut col = v_flex().w_full().min_w_0();
    let mut prev_bottom: Option<f32> = None;
    let count = nodes.len();
    for (i, n) in nodes.iter().enumerate() {
        let (el, mt, mb) = block(cx, n);
        let gap = match prev_bottom {
            Some(b) => b.max(mt),
            None => 0.,
        };
        col = col.child(div().w_full().min_w_0().mt(px(gap)).child(el));
        prev_bottom = Some(mb);
        if i + 1 == count && last_margin {
            col = col.pb(px(mb));
        }
    }
    col
}

/// `Note` (a blockquote): the info mark and the text
fn note(cx: &Ctx, children: &[Node]) -> gpui::Div {
    cx.row()
        .w_full()
        .items_start()
        .gap(px(12.))
        .px(px(16.))
        .py(px(12.))
        .rounded(px(8.))
        .border_1()
        .border_color(tok::border_subtle())
        .bg(tok::box_bg())
        .child(div().mt(px(3.)).child(icon("info", 18., tok::accent())))
        .child(div().flex_1().min_w_0().child(note_blocks(cx, children)))
}

/// `& p { margin: 0 } & p + p { margin-block-start: 8px }`
fn note_blocks(cx: &Ctx, nodes: &[Node]) -> gpui::Div {
    let mut col = v_flex().w_full().min_w_0();
    for (i, n) in nodes.iter().enumerate() {
        let el = match n {
            Node::Paragraph(pn) => {
                para(cx, &pn.children, 16., 27.2, cx.p.fg_secondary).into_any_element()
            }
            other => block(cx, other).0,
        };
        col = col.child(div().w_full().when(i > 0, |d| d.mt(px(8.))).child(el));
    }
    col
}

/// Lists: bullets, or numbered steps joined by a line (`ol > li::before`)
fn list(cx: &Ctx, l: &markdown::mdast::List) -> gpui::Div {
    let mut col = v_flex().w_full().min_w_0();
    let start = l.start.unwrap_or(1);
    let count = l.children.len();
    for (i, item) in l.children.iter().enumerate() {
        let Node::ListItem(li) = item else { continue };
        // tight list items render their paragraph inline
        let content: AnyElement = if li.children.len() == 1
            && let Node::Paragraph(pn) = &li.children[0]
        {
            para(cx, &pn.children, 16., 27.2, cx.p.fg_secondary).into_any_element()
        } else {
            blocks(cx, &li.children, false).into_any_element()
        };
        if l.ordered {
            let last = i + 1 == count;
            let number = div()
                .size(px(26.))
                .mt(px(1.))
                .flex_none()
                .rounded_full()
                .border_1()
                .border_color(tok::border_subtle())
                .bg(tok::box_bg())
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.p.fg_primary)
                .child((start as usize + i).to_string());
            let rail = v_flex()
                .w(px(26.))
                .flex_none()
                .items_center()
                .child(number)
                .when(!last, |d| {
                    d.child(div().mt(px(4.)).w(px(1.)).flex_1().bg(tok::border_subtle()))
                });
            col = col.child(
                cx.row()
                    .w_full()
                    .items_stretch()
                    .gap(px(14.))
                    .min_h(px(28.))
                    .child(rail)
                    .child(div().flex_1().min_w_0().pb(px(10.)).child(content)),
            );
        } else {
            let bullet = div()
                .w(px(24.))
                .flex_none()
                .flex()
                .justify_center()
                .text_size(px(16.))
                .line_height(px(27.2))
                .text_color(tok::fg_muted())
                .child("•");
            col = col.child(
                cx.row()
                    .w_full()
                    .items_start()
                    .mb(px(6.))
                    .child(bullet)
                    .child(div().flex_1().min_w_0().child(content)),
            );
        }
    }
    col
}

/// `NextCards`: the pages to read next, one card each
fn next_cards(cx: &Ctx, list: &Node) -> gpui::Div {
    fn links(n: &Node, out: &mut Vec<(String, String)>) {
        if let Node::Link(l) = n {
            out.push((l.url.clone(), text_of(n)));
        } else if let Some(c) = n.children() {
            for k in c {
                links(k, out);
            }
        }
    }
    let mut found = vec![];
    links(list, &mut found);
    let mut grid = cx.row().w_full().flex_wrap().gap(px(12.));
    for (url, text) in found {
        let this = cx.this.clone();
        let arrow = if cx.rtl { "arrow-left" } else { "arrow-right" };
        grid = grid.child(
            cx.row()
                .id(cx.id("next"))
                .flex_1()
                .min_w(px(240.))
                .items_center()
                .gap(px(12.))
                .min_h(px(56.))
                .px(px(16.))
                .py(px(12.))
                .rounded(px(10.))
                .border_1()
                .border_color(tok::border_subtle())
                .bg(tok::box_bg())
                .hover(|d| d.border_color(tok::border_strong()))
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    let url = url.clone();
                    let _ = this.update(cx, |v, cx| v.go(&url, window, cx));
                })
                .child(
                    crate::ui::home_kit::auto_dir(&text)
                        .flex_1()
                        .min_w_0()
                        .text_size(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(cx.p.fg_primary),
                )
                .child(icon(arrow, 16., tok::fg_muted())),
        );
    }
    grid
}

// --------------------------------------------------------------- tables

/// A table cell: its element, how long its text is and its longest piece
/// that cannot break (names and types stay whole, as in the web)
pub struct Cell2 {
    el: AnyElement,
    len: usize,
    word: usize,
}

fn cell(el: impl IntoElement, len: usize) -> Cell2 {
    Cell2 {
        el: el.into_any_element(),
        len,
        word: len.min(12),
    }
}

fn longest_word(text: &str) -> usize {
    text.split_whitespace()
        .map(|w| w.chars().count())
        .max()
        .unwrap_or(0)
}

/// `TableWrap` + `Table`: a header row and rows. Like an auto table, a
/// column is at least as wide as its longest name and shares the rest
/// after the length of its texts; a table wider than the page scrolls.
fn table(cx: &Ctx, head: Vec<String>, rows: Vec<Vec<Cell2>>) -> gpui::Div {
    let cols = head
        .len()
        .max(rows.iter().map(Vec::len).max().unwrap_or(0))
        .max(1);
    let mut weight = vec![1f32; cols];
    let mut min = vec![0f32; cols];
    for (i, h) in head.iter().enumerate() {
        weight[i] = weight[i].max(h.chars().count() as f32);
        // `th { white-space: nowrap }` at 12 px
        min[i] = min[i].max(h.chars().count() as f32 * 7. + 24.);
    }
    for r in &rows {
        for (i, c) in r.iter().enumerate() {
            weight[i] = weight[i].max((c.len as f32).min(80.));
            min[i] = min[i].max((c.word as f32 * 8.2 + 24.).min(280.));
        }
    }
    let weight: Vec<f32> = weight.iter().map(|w| w.clamp(6., 80.).sqrt()).collect();
    let total_min: f32 = min.iter().sum();
    let col = |i: usize| {
        let mut d = div().min_w_0().flex_shrink_0().px(px(12.)).py(px(8.));
        d.style().flex_basis = Some(px(min[i]).into());
        d.style().flex_grow = Some(weight[i]);
        d
    };
    let mut wrap = v_flex().min_w(px(total_min)).w_full();
    let mut hr = cx
        .row()
        .w_full()
        .bg(tok::box_bg())
        .border_b_1()
        .border_color(tok::border_subtle());
    for (i, h) in head.into_iter().enumerate() {
        hr = hr.child(
            col(i)
                .text_size(px(12.))
                .line_height(px(18.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_muted())
                .whitespace_nowrap()
                .when(cx.rtl, |d| d.text_right())
                .child(h),
        );
    }
    wrap = wrap.child(hr);
    let n = rows.len();
    for (ri, r) in rows.into_iter().enumerate() {
        let mut row = cx.row().w_full().items_start().when(ri + 1 < n, |d| {
            d.border_b_1().border_color(tok::border_subtle())
        });
        for (i, c) in r.into_iter().enumerate() {
            row = row.child(
                col(i.min(cols - 1))
                    .text_size(px(14.))
                    .line_height(px(23.8))
                    .text_color(cx.p.fg_primary)
                    .child(c.el),
            );
        }
        wrap = wrap.child(row);
    }
    div().w_full().child(
        div()
            .id(cx.id("table"))
            .w_full()
            .rounded(px(8.))
            .border_1()
            .border_color(tok::border_subtle())
            .overflow_x_scroll()
            .child(wrap),
    )
}

fn md_table(cx: &Ctx, tb: &markdown::mdast::Table) -> gpui::Div {
    let mut rows = tb.children.iter();
    let head: Vec<String> = match rows.next() {
        Some(Node::TableRow(r)) => r
            .children
            .iter()
            .map(|c| heading_text(&text_of(c)))
            .collect(),
        _ => vec![],
    };
    let body = rows
        .filter_map(|r| match r {
            Node::TableRow(r) => Some(
                r.children
                    .iter()
                    .map(|c| {
                        let kids = c.children().map(Vec::as_slice).unwrap_or(&[]);
                        let text = text_of(c);
                        let mut c2 = cell(
                            para(cx, kids, 14., 23.8, cx.p.fg_primary),
                            text.chars().count(),
                        );
                        c2.word = longest_word(&text).min(24);
                        c2
                    })
                    .collect(),
            ),
            _ => None,
        })
        .collect();
    table(cx, head, body)
}

fn text_cell(cx: &Ctx, text: &str) -> Cell2 {
    let mut r = Runs::default();
    r.push(text, HighlightStyle::default());
    let len = r.len();
    cell(text_el(cx, r, cx.base(), 14., 23.8, cx.p.fg_primary), len)
}

fn code_cell(cx: &Ctx, code: &str) -> Cell2 {
    let mut c = cell(
        ltr_text(cx, code_runs(cx, code), 14., 23.8, cx.p.fg_primary),
        code.chars().count(),
    );
    c.word = longest_word(code);
    c
}

fn inline_cell(cx: &Ctx, text: &str) -> Cell2 {
    let mut r = Runs::default();
    inline_text(cx, text, &mut r);
    let len = r.len();
    cell(text_el(cx, r, cx.base(), 14., 23.8, cx.p.fg_primary), len)
}

/// English text from the API, shown left to right (`lang="en" dir="ltr"`)
fn en_cell(cx: &Ctx, text: &str) -> Cell2 {
    let mut r = Runs::default();
    r.push(text, HighlightStyle::default());
    let len = r.len();
    cell(ltr_text(cx, r, 14., 23.8, cx.p.fg_primary), len)
}

// ------------------------------------------------------------ code block

/// `CodeBlock`: a bar with the title and Copy, then the code, always left
/// to right; the code scrolls sideways instead of wrapping
pub fn code_block(cx: &Ctx, code: &str, lang: Option<&str>, title: Option<&str>) -> gpui::Div {
    let key = cx.id("code").to_string();
    let copied = cx.copied == Some(key.as_str());
    let p = cx.p;
    let code = code.replace('\t', "  ");
    let styles: Vec<(Range<usize>, HighlightStyle)> = highlight(lang, &code)
        .into_iter()
        .map(|(r, k)| {
            let style = match k {
                Tok::Keyword => HighlightStyle {
                    color: Some(p.accent_text),
                    ..Default::default()
                },
                Tok::String => HighlightStyle {
                    color: Some(p.success),
                    ..Default::default()
                },
                Tok::Number => HighlightStyle {
                    color: Some(p.warning),
                    ..Default::default()
                },
                Tok::Title => HighlightStyle {
                    color: Some(p.link),
                    ..Default::default()
                },
                Tok::Comment => HighlightStyle {
                    color: Some(p.fg_muted),
                    font_style: Some(FontStyle::Italic),
                    ..Default::default()
                },
            };
            (r, style)
        })
        .collect();
    let this = cx.this.clone();
    let text = code.clone();
    let k2 = key.clone();
    let copy = h_flex() // ltr-ok: code block header, left to right
        .id(SharedString::from(format!("{key}-copy")))
        .items_center()
        .gap(px(4.))
        .h(px(28.))
        .px(px(8.))
        .rounded(px(6.))
        .text_size(px(12.))
        .text_color(p.fg_secondary)
        .hover(|d| d.bg(p.hover).text_color(p.fg_primary))
        .cursor_pointer()
        .on_click(move |_, _, cx| {
            let (k, v) = (k2.clone(), text.clone());
            let _ = this.update(cx, |view, cx| view.copy(&k, v, cx));
        })
        .child(icon(
            if copied { "check" } else { "copy" },
            16.,
            p.fg_secondary,
        ))
        .child(if copied { t("Copied") } else { t("Copy") }.into_owned());
    let bar = h_flex() // ltr-ok: code block header, left to right
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .pl(px(12.))
        .pr(px(4.))
        .py(px(4.))
        .border_b_1()
        .border_color(tok::border_subtle())
        .text_size(px(12.))
        .text_color(p.fg_muted)
        .font_family(crate::ui::reading::code_font())
        .text_left()
        .child(title.or(lang).unwrap_or("").to_owned())
        .child(copy);
    let pre = div()
        .id(SharedString::from(format!("{key}-pre")))
        .w_full()
        .overflow_x_scroll()
        .px(px(16.))
        .py(px(12.))
        .text_size(px(13.))
        .line_height(px(20.15))
        .font_family(crate::ui::reading::code_font())
        .text_color(p.fg_primary)
        .text_left()
        .child(div().whitespace_nowrap().text_left().child(
            StyledText::new(code.trim_end_matches('\n').to_owned()).with_highlights(styles),
        ));
    v_flex()
        .w_full()
        .min_w_0()
        .rounded(px(8.))
        .border_1()
        .border_color(tok::border_subtle())
        .bg(tok::bg_input())
        .overflow_hidden()
        .child(bar)
        .child(pre)
}

// ------------------------------------------------------------ directives

/// `Directive`: a generated block; false when the fence is plain code
fn directive(cx: &Ctx, name: &str, argument: &str, out: &mut Vec<Top>) -> bool {
    let arg = argument.trim();
    let reference = cx.reference;
    match name {
        "endpoints" => {
            let list = inv::endpoints_for(arg);
            let n = list.len();
            for (i, e) in list.iter().enumerate() {
                let mut tp = top(endpoint_card(cx, e), 0., if i + 1 == n { 20. } else { 16. });
                tp.anchor = Some(inv::slug_of(e));
                out.push(tp);
            }
        }
        "example" => match pages::example_source(arg) {
            Some(src) => out.push(top(
                code_block(cx, &src, Some("javascript"), Some(arg)),
                0.,
                20.,
            )),
            None => out.push(top(
                text_el(
                    cx,
                    plain_runs(argument),
                    cx.base(),
                    16.,
                    27.2,
                    cx.p.fg_secondary,
                ),
                0.,
                16.,
            )),
        },
        "events" => event_reference(cx, out),
        "types" => type_reference(cx, out),
        "client-messages" => {
            let gw = inv::part("gateway");
            let rows = arr(get(&gw, "clientMessages"))
                .iter()
                .map(|m| {
                    let name = s(m, "name");
                    let fields = arr(get(m, "fields"))
                        .iter()
                        .map(|f| s(f, "name"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let docs = reference
                        .get("clientMessages")
                        .and_then(|r| r.get(name))
                        .and_then(Value::as_str)
                        .unwrap_or(s(m, "docs"));
                    vec![
                        code_cell(cx, name),
                        code_cell(cx, &fields),
                        inline_cell(cx, docs),
                    ]
                })
                .collect();
            out.push(top(
                table(
                    cx,
                    vec![t("Message").into(), t("Fields").into(), t("Meaning").into()],
                    rows,
                ),
                0.,
                20.,
            ));
        }
        "permissions" => {
            let meta = inv::part("meta");
            let mut perms: Vec<&Value> = arr(get(&meta, "permissions")).iter().collect();
            perms.sort_by_key(|p| p.get("bit").and_then(Value::as_i64).unwrap_or(0));
            let rows = perms
                .into_iter()
                .map(|p| {
                    let name = s(p, "name");
                    let allows = reference
                        .get("permissions")
                        .and_then(|r| r.get(name))
                        .and_then(Value::as_str)
                        .unwrap_or(s(p, "description"));
                    let bit = p.get("bit").map(|b| b.to_string()).unwrap_or_default();
                    vec![
                        code_cell(cx, name),
                        text_cell(cx, &bit),
                        code_cell(cx, s(p, "value")),
                        text_cell(cx, allows),
                    ]
                })
                .collect();
            out.push(top(
                table(
                    cx,
                    vec![
                        t("Permission").into(),
                        t("Bit").into(),
                        t("Value").into(),
                        t("Allows").into(),
                    ],
                    rows,
                ),
                0.,
                20.,
            ));
        }
        "errors" => {
            let audience = if arg.is_empty() { "bots" } else { arg };
            let errs = inv::part("errors");
            let mut list: Vec<&Value> = arr(&errs)
                .iter()
                .filter(|e| s(e, "audience") == audience)
                .collect();
            list.sort_by(|a, b| s(a, "type").cmp(s(b, "type")));
            let rows = list
                .into_iter()
                .map(|e| {
                    let ty = s(e, "type");
                    let tr = reference
                        .get("errors")
                        .and_then(|r| r.get(ty))
                        .and_then(Value::as_array);
                    let cause = tr
                        .and_then(|a| a.first())
                        .and_then(Value::as_str)
                        .unwrap_or(s(e, "cause"));
                    let fix = tr
                        .and_then(|a| a.get(1))
                        .and_then(Value::as_str)
                        .unwrap_or(s(e, "fix"));
                    let status = e
                        .get("status")
                        .and_then(Value::as_i64)
                        .map(|n| n.to_string())
                        .unwrap_or_else(|| "—".into());
                    let fields = arr(get(e, "fields"))
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", ");
                    vec![
                        code_cell(cx, ty),
                        text_cell(cx, &status),
                        code_cell(cx, &fields),
                        inline_cell(cx, cause),
                        inline_cell(cx, fix),
                    ]
                })
                .collect();
            out.push(top(
                table(
                    cx,
                    vec![
                        t("Error type").into(),
                        t("HTTP status").into(),
                        t("Extra fields").into(),
                        t("Cause").into(),
                        t("Fix").into(),
                    ],
                    rows,
                ),
                0.,
                20.,
            ));
        }
        "ratelimits" => {
            let window = get(&inv::part("meta"), "rateLimits")
                .get("windowSeconds")
                .and_then(Value::as_i64)
                .unwrap_or(10);
            let rows = inv::bucket_rows()
                .into_iter()
                .map(|(b, limit, wher)| {
                    vec![
                        code_cell(cx, &b),
                        text_cell(cx, &format!("{limit} / {window} s")),
                        code_cell(cx, &wher),
                    ]
                })
                .collect();
            out.push(top(
                table(
                    cx,
                    vec![
                        t("Bucket").into(),
                        t("Requests per window").into(),
                        t("Applies to").into(),
                    ],
                    rows,
                ),
                0.,
                20.,
            ));
        }
        "unsupported" => {
            let index = inv::part("index");
            let rows = arr(&index)
                .iter()
                .filter(|e| s(e, "status") == "unsupported")
                .map(|e| {
                    let href = format!(
                        "/developers/docs/{}#{}",
                        inv::page_of_section(s(e, "section")),
                        inv::slug_of(e)
                    );
                    let id = s(e, "id");
                    let mut runs = Runs::default();
                    let link = HighlightStyle {
                        color: Some(cx.p.link),
                        underline: Some(UnderlineStyle {
                            thickness: px(1.),
                            color: Some(cx.p.link),
                            wavy: false,
                        }),
                        ..Default::default()
                    };
                    runs.push(id, code_style(cx.p).highlight(link));
                    runs.links.push((0..id.len(), href));
                    let why = e
                        .get("restriction")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .or_else(|| {
                            e.get("botRejectedWith")
                                .and_then(Value::as_str)
                                .map(|w| crate::ui::tf("Bots get {0}.", &[crate::ui::arg(w)]))
                        })
                        .unwrap_or_else(|| t("Needs a user session.").into_owned());
                    vec![
                        cell(ltr_text(cx, runs, 14., 23.8, cx.p.fg_primary), id.len()),
                        text_cell(cx, &why),
                    ]
                })
                .collect();
            out.push(top(
                table(
                    cx,
                    vec![t("Endpoint").into(), t("Why bots cannot use it").into()],
                    rows,
                ),
                0.,
                20.,
            ));
        }
        "coverage" => {
            let meta = inv::part("meta");
            let by = get(get(&meta, "counts"), "byStatus");
            let rows = [
                (
                    "supported",
                    t("Bots can use it; checked live against a running server."),
                ),
                (
                    "partial",
                    t("Bots can use it with limits, or the live check found a difference."),
                ),
                (
                    "unverified",
                    t("The code accepts bot tokens; not checked live yet."),
                ),
                ("unsupported", t("Bots are refused; listed so you know.")),
            ]
            .into_iter()
            .map(|(status, meaning)| {
                vec![
                    cell(status_badge(cx, status), 12),
                    text_cell(
                        cx,
                        &by.get(status)
                            .and_then(Value::as_i64)
                            .unwrap_or(0)
                            .to_string(),
                    ),
                    text_cell(cx, &meaning),
                ]
            })
            .collect();
            out.push(top(
                table(
                    cx,
                    vec![
                        t("Status").into(),
                        t("Endpoints").into(),
                        t("Meaning").into(),
                    ],
                    rows,
                ),
                0.,
                20.,
            ));
        }
        _ => return false,
    }
    true
}

fn plain_runs(text: &str) -> Runs {
    let mut r = Runs::default();
    r.push(text, HighlightStyle::default());
    r
}

/// `h3` with code inside (events, types)
fn code_heading(cx: &Ctx, name: &str) -> AnyElement {
    let mut runs = Runs::default();
    runs.push(
        name,
        code_style(cx.p).highlight(HighlightStyle {
            font_weight: Some(FontWeight(650.)),
            ..Default::default()
        }),
    );
    div()
        .w_full()
        .when(cx.rtl, |d| d.flex().justify_end())
        .child(
            ltr_text(cx, runs, 18., 24.3, cx.p.fg_primary)
                .font_weight(FontWeight(650.))
                .w_auto(),
        )
        .into_any_element()
}

/// `EventReference`: every event a bot can receive
fn event_reference(cx: &Ctx, out: &mut Vec<Top>) {
    let gw = inv::part("gateway");
    for e in arr(get(&gw, "events"))
        .iter()
        .filter(|e| s(e, "audience") != "users")
    {
        let name = s(e, "name");
        out.push(Top {
            el: code_heading(cx, name),
            top: 32.,
            bottom: 8.,
            anchor: Some(name.to_lowercase()),
        });
        let docs = cx
            .reference
            .get("events")
            .and_then(|r| r.get(name))
            .and_then(Value::as_str)
            .unwrap_or(s(e, "docs"));
        let mut r = Runs::default();
        inline_text(cx, docs, &mut r);
        out.push(top(
            text_el(cx, r, cx.base(), 16., 27.2, cx.p.fg_secondary),
            0.,
            16.,
        ));
        let intent = match e.get("intent").and_then(Value::as_str) {
            Some("always") | None => t("none needed").into_owned(),
            Some(i) => i.to_owned(),
        };
        let mut r = Runs::default();
        r.push(&format!("{} ", t("Intent:")), HighlightStyle::default());
        r.push(&intent, code_style(cx.p));
        out.push(top(
            text_el(cx, r, cx.base(), 16., 27.2, cx.p.fg_secondary),
            0.,
            16.,
        ));
        let fields = arr(get(e, "fields"));
        if !fields.is_empty() {
            out.push(top(field_rows(cx, fields), 0., 16.));
        }
        if let Some(sample) = e.get("sample") {
            let json = serde_json::to_string_pretty(sample).unwrap_or_default();
            out.push(top(
                code_block(
                    cx,
                    &json,
                    Some("json"),
                    Some(&t("Recorded from a running server")),
                ),
                0.,
                20.,
            ));
        }
    }
}

/// `TypeReference`: every type the events refer to
fn type_reference(cx: &Ctx, out: &mut Vec<Top>) {
    let gw = inv::part("gateway");
    let Some(types) = get(&gw, "types").as_object() else {
        return;
    };
    for (name, ty) in types {
        // `type-${name.toLowerCase().replace(/[^a-z0-9]+/g, "-")}`
        let mut id = String::from("type-");
        let mut run = false;
        for c in name.to_lowercase().chars() {
            if c.is_ascii_lowercase() || c.is_ascii_digit() {
                id.push(c);
                run = false;
            } else if !run {
                id.push('-');
                run = true;
            }
        }
        out.push(Top {
            el: code_heading(cx, name),
            top: 32.,
            bottom: 8.,
            anchor: Some(id),
        });
        let desc = s(ty, "description");
        if !desc.is_empty() {
            out.push(top(
                ltr_text(cx, plain_runs(desc), 16., 27.2, cx.p.fg_secondary),
                0.,
                16.,
            ));
        }
        let values: Vec<&str> = arr(get(ty, "values"))
            .iter()
            .filter_map(Value::as_str)
            .collect();
        if !values.is_empty() {
            out.push(top(
                ltr_text(
                    cx,
                    code_runs(cx, &values.join(" | ")),
                    16.,
                    27.2,
                    cx.p.fg_secondary,
                ),
                0.,
                16.,
            ));
        }
        let fields = arr(get(ty, "fields"));
        if !fields.is_empty() {
            out.push(top(field_rows(cx, fields), 0., 16.));
        }
    }
}

/// `FieldRows`
fn field_rows(cx: &Ctx, fields: &[Value]) -> gpui::Div {
    let rows = fields
        .iter()
        .map(|f| {
            let required = f.get("required").and_then(Value::as_bool).unwrap_or(false);
            vec![
                code_cell(cx, s(f, "name")),
                code_cell(cx, s(f, "type")),
                text_cell(cx, &if required { t("Yes") } else { t("No") }),
                en_cell(cx, s(f, "description")),
            ]
        })
        .collect();
    table(
        cx,
        vec![
            t("Field").into(),
            t("Type").into(),
            t("Always there").into(),
            t("Notes").into(),
        ],
        rows,
    )
}

// ------------------------------------------------------------- endpoints

/// `StatusBadge`
fn status_badge(cx: &Ctx, status: &str) -> gpui::Div {
    let (label, color) = match status {
        "supported" => (t("Supported"), cx.p.success),
        "partial" => (t("Partial"), cx.p.warning),
        "unverified" => (t("Unverified"), cx.p.fg_secondary),
        _ => (t("Not for bots"), cx.p.error),
    };
    div()
        .flex_none()
        .px(px(8.))
        .py(px(2.))
        .rounded_full()
        .border_1()
        .border_color(color)
        .text_size(px(12.))
        .line_height(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color)
        .whitespace_nowrap()
        .child(label.into_owned())
}

/// `EndpointReference`: the full reference of one endpoint
fn endpoint_card(cx: &Ctx, e: &Value) -> gpui::Div {
    let p = cx.p;
    let slug = inv::slug_of(e);
    let auth_mode = s(get(e, "auth"), "mode");
    let auth = match auth_mode {
        "user-or-bot" => t("Bot token (x-bot-token) or user session (x-session-token)."),
        "user-only" | "session-only" => t("User session only. Bots are refused."),
        "interaction-token" => t(
            "No header: the interaction id and token in the path authenticate the call (valid 15 minutes).",
        ),
        "webhook-token" => {
            t("No header: the webhook id and token in the path authenticate the call.")
        }
        "public" => t("None. Anyone can call it; a token is ignored."),
        "public-user-only" => t("Optional user session. Bots are refused."),
        other => other.to_owned().into(),
    };
    let ver = get(e, "verification");
    let level = match s(ver, "level") {
        "live" => t("Verified live: called with a bot token on a running Zrzur server."),
        "integration" => t("Local integration test."),
        "type-checked" => t("Type-checked only."),
        "mocked" => t("Mocked test only."),
        "untested" => t("Untested: derived from the source code only."),
        "failed" => t("The last live check failed."),
        other => other.to_owned().into(),
    };
    let params = arr(get(e, "parameters"));
    let of = |kind: &str| {
        params
            .iter()
            .filter(|q| s(q, "in") == kind)
            .collect::<Vec<_>>()
    };
    let (path_p, query_p, header_p) = (of("path"), of("query"), of("header"));

    let muted = HighlightStyle {
        color: Some(p.fg_muted),
        ..Default::default()
    };
    let dd_text = |runs: Runs| text_el(cx, runs, cx.base(), 14., 21., p.fg_secondary);
    let words = |w: &str| plain_runs(w);
    let param_list = |list: &[&Value]| -> AnyElement {
        let mut col = v_flex().w_full();
        for q in list {
            let mut r = Runs::default();
            r.push(s(q, "name"), code_style(p));
            r.push(" ", HighlightStyle::default());
            r.push(&inv::type_label(get(q, "schema")), muted);
            if q.get("required").and_then(Value::as_bool) == Some(true) {
                r.push(&format!(" · {}", t("required")), HighlightStyle::default());
            }
            if let Some(d) = q
                .get("description")
                .and_then(Value::as_str)
                .filter(|d| !d.is_empty())
            {
                r.push(
                    &format!(" — {}", inv::plain_text(d)),
                    HighlightStyle::default(),
                );
            }
            col = col.child(
                cx.row()
                    .items_start()
                    .child(
                        div()
                            .w(px(18.))
                            .flex_none()
                            .text_size(px(14.))
                            .line_height(px(21.))
                            .text_color(tok::fg_muted())
                            .child("•"),
                    )
                    .child(dd_text(r)),
            );
        }
        col.into_any_element()
    };
    let none = || dd_text(words(&t("None."))).into_any_element();

    let perms = arr(get(e, "permissions"));
    let perms_el = if perms.is_empty() {
        dd_text(words(&t("None beyond access to the resource."))).into_any_element()
    } else {
        dd_text(words(
            &perms
                .iter()
                .filter_map(Value::as_str)
                .map(inv::permission_label)
                .collect::<Vec<_>>()
                .join(", "),
        ))
        .into_any_element()
    };
    let body = get(e, "requestBody");
    let body_el = if !body.is_object() {
        none()
    } else {
        let fields = inv::fields_of(body);
        let mut col = v_flex().w_full().child(ltr_text(
            cx,
            code_runs(cx, &inv::type_label(body)),
            14.,
            21.,
            p.fg_secondary,
        ));
        if !fields.is_empty() {
            let rows = fields
                .iter()
                .map(|f| {
                    let mut ty = code_runs(cx, &f.ty);
                    if f.required {
                        ty.push(&format!(" · {}", t("required")), HighlightStyle::default());
                    }
                    let tl = ty.len();
                    let notes = [f.description.as_str(), f.limits.as_str()]
                        .into_iter()
                        .filter(|x| !x.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ");
                    let mut tc = cell(ltr_text(cx, ty, 14., 23.8, p.fg_primary), tl);
                    tc.word = longest_word(&f.ty);
                    vec![code_cell(cx, &f.name), tc, en_cell(cx, &notes)]
                })
                .collect();
            col = col.child(div().mt(px(8.)).child(table(
                cx,
                vec![t("Field").into(), t("Type").into(), t("Notes").into()],
                rows,
            )));
        }
        col.into_any_element()
    };
    let response_el = match e.get("response").filter(|r| r.is_object()) {
        None => dd_text(words(&t("Not documented."))).into_any_element(),
        Some(resp) => {
            let status = resp.get("status").and_then(Value::as_i64).unwrap_or(0);
            let schema = get(resp, "schema");
            let mut r = Runs::default();
            r.push(&status.to_string(), code_style(p));
            r.push(" ", HighlightStyle::default());
            if schema.is_object() {
                r.push(&inv::type_label(schema), code_style(p));
                if let Some(d) = inv::resolve_schema(schema).and_then(|s| {
                    s.get("description")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                }) {
                    r.push(
                        &format!(" — {}", inv::plain_text(&d)),
                        HighlightStyle::default(),
                    );
                }
            } else if status == 204 {
                r.push(&t("No content."), HighlightStyle::default());
            }
            dd_text(r).into_any_element()
        }
    };
    let errors = arr(get(e, "errors"));
    let errors_el = if errors.is_empty() {
        dd_text(words(&t("Only the common errors (see Errors)."))).into_any_element()
    } else {
        let mut r = Runs::default();
        for (i, er) in errors.iter().enumerate() {
            if i > 0 {
                r.push(", ", HighlightStyle::default());
            }
            r.push(s(er, "type"), code_style(p));
            if let Some(st) = er.get("status").and_then(Value::as_i64) {
                r.push(&format!(" ({st})"), HighlightStyle::default());
            }
        }
        dd_text(r).into_any_element()
    };
    let rl = get(e, "rateLimit");
    let rate_el = {
        let mut r = Runs::default();
        r.push(s(rl, "bucket"), code_style(p));
        let n = |k: &str| rl.get(k).and_then(Value::as_i64).unwrap_or(0);
        r.push(
            &format!(
                ": {}",
                crate::ui::tf(
                    "{0} requests per {1} s",
                    &[n("limit").into(), n("windowSeconds").into()]
                )
            ),
            HighlightStyle::default(),
        );
        let scope = match rl.get("scope").and_then(Value::as_str) {
            Some("per server") => t("per server"),
            Some("per channel") => t("per channel"),
            _ => t("per token"),
        };
        r.push(&format!(" · {scope}"), HighlightStyle::default());
        dd_text(r).into_any_element()
    };
    let sdk = inv::bot_sdk(e);
    let sdk_el = if sdk.is_empty() {
        dd_text(words(&t(
            "No helper yet; call it with client.rest.req (@zrzur/sdk/bot) or fetch.",
        )))
        .into_any_element()
    } else {
        let mut r = Runs::default();
        for (i, f) in sdk.iter().enumerate() {
            if i > 0 {
                r.push(", ", HighlightStyle::default());
            }
            r.push(s(f, "fn"), code_style(p));
            r.push(&format!(" ({})", s(f, "package")), muted);
        }
        dd_text(r).into_any_element()
    };
    let events = arr(get(e, "events"));
    let events_el = if events.is_empty() {
        none()
    } else {
        let mut r = Runs::default();
        for (i, ev) in events.iter().filter_map(Value::as_str).enumerate() {
            if i > 0 {
                r.push(", ", HighlightStyle::default());
            }
            r.push(ev, code_style(p));
        }
        dd_text(r).into_any_element()
    };
    let restrictions = arr(get(e, "restrictions"));
    let restrictions_el = if restrictions.is_empty() {
        dd_text(words(&t("None known."))).into_any_element()
    } else {
        let mut col = v_flex().w_full();
        for text in restrictions.iter().filter_map(Value::as_str) {
            col = col.child(
                cx.row()
                    .items_start()
                    .child(
                        div()
                            .w(px(18.))
                            .flex_none()
                            .text_size(px(14.))
                            .line_height(px(21.))
                            .text_color(tok::fg_muted())
                            .child("•"),
                    )
                    .child(dd_text(words(text))),
            );
        }
        col.into_any_element()
    };
    let status_line = match ver.get("checked").and_then(Value::as_str) {
        Some(c) => format!("{level} ({c})"),
        None => level.into_owned(),
    };

    let rows: Vec<(String, AnyElement)> = vec![
        (
            t("Authentication").into(),
            dd_text(words(&auth)).into_any_element(),
        ),
        (t("Permissions").into(), perms_el),
        (
            t("Path parameters").into(),
            if path_p.is_empty() {
                none()
            } else {
                param_list(&path_p)
            },
        ),
        (
            t("Query parameters").into(),
            if query_p.is_empty() {
                none()
            } else {
                param_list(&query_p)
            },
        ),
        (
            t("Headers").into(),
            if header_p.is_empty() {
                dd_text(words(&t("Only the authentication header."))).into_any_element()
            } else {
                param_list(&header_p)
            },
        ),
        (t("Request body").into(), body_el),
        (t("Response").into(), response_el),
        (t("Errors").into(), errors_el),
        (t("Rate limit").into(), rate_el),
        ("SDK".into(), sdk_el),
        (t("Gateway events").into(), events_el),
        (t("Restrictions").into(), restrictions_el),
        (
            t("Status").into(),
            dd_text(words(&status_line)).into_any_element(),
        ),
        (
            t("Source").into(),
            ltr_text(cx, code_runs(cx, s(e, "source")), 14., 21., p.fg_secondary)
                .into_any_element(),
        ),
    ];
    let mut fields = v_flex().w_full().gap(px(8.));
    for (dt, dd) in rows {
        fields = fields.child(
            cx.row()
                .w_full()
                .items_start()
                .gap(px(16.))
                .child(
                    div()
                        .w(px(160.))
                        .flex_none()
                        .text_size(px(14.))
                        .line_height(px(21.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.fg_muted)
                        .when(cx.rtl, |d| d.text_right())
                        .child(dt),
                )
                .child(div().flex_1().min_w_0().child(dd)),
        );
    }

    let open = cx.open.contains(&slug);
    let this = cx.this.clone();
    let key = slug.clone();
    let summary = cx
        .row()
        .id(SharedString::from(format!("docs-example-{slug}")))
        .items_center()
        .gap(px(6.))
        .min_h(px(24.))
        .text_size(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.accent_text)
        .cursor_pointer()
        .on_click(move |_, _, cx| {
            let key = key.clone();
            let _ = this.update(cx, |v, cx| v.toggle(&key, cx));
        })
        .child(icon(
            if open {
                "caret-down"
            } else if cx.rtl {
                "caret-left"
            } else {
                "caret-right"
            },
            12.,
            p.accent_text,
        ))
        .child(t("Example").into_owned());
    let mut details = v_flex().w_full().child(summary);
    if open {
        let mut ex = v_flex().w_full().gap(px(8.)).mt(px(8.)).child(code_block(
            cx,
            &inv::curl_example(e),
            Some("bash"),
            Some(&t("Request")),
        ));
        if let Some(json) = inv::response_example(e) {
            ex = ex.child(code_block(
                cx,
                &json,
                Some("json"),
                Some(&t("Response (recorded live)")),
            ));
        }
        details = details.child(ex);
    }

    let description = s(e, "description");
    let method = s(e, "method").to_owned();
    v_flex()
        .w_full()
        .min_w_0()
        .gap(px(12.))
        .p(px(16.))
        .rounded(px(12.))
        .bg(tok::box_bg())
        .border_1()
        .border_color(tok::border_subtle())
        .child(
            cx.row()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .flex_wrap()
                .child(
                    crate::ui::home_kit::auto_dir(s(e, "title"))
                        .text_size(px(16.))
                        .line_height(px(24.))
                        .font_weight(FontWeight(650.))
                        .text_color(p.fg_primary),
                )
                .child(status_badge(cx, s(e, "status"))),
        )
        .child(
            // the route reads left to right in every language
            h_flex() // ltr-ok: the route reads left to right
                .w_full()
                .items_center()
                .gap(px(8.))
                .flex_wrap()
                .when(cx.rtl, |d| d.justify_end())
                .child(
                    div()
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(tok::border_strong())
                        .font_family(crate::ui::reading::code_font())
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.fg_primary)
                        .child(method),
                )
                .child(
                    div()
                        .font_family(crate::ui::reading::code_font())
                        .text_size(px(14.))
                        .text_color(p.fg_primary)
                        .child(s(e, "path").to_owned()),
                ),
        )
        .when(!description.is_empty(), |d| {
            d.child(text_el(
                cx,
                plain_runs(&inv::plain_text(description)),
                cx.base(),
                16.,
                27.2,
                p.fg_secondary,
            ))
        })
        .child(fields)
        .child(details)
}
