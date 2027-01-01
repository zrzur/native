//! (lane devportal) The Bot API documentation inside the app, ported from
//! `src/interface/developers/docs/DocsPortal.tsx` and the in-app frame of
//! `src/interface/DevelopersDocs.tsx` (header, the Developers server line).
//!
//! | web                                   | here                                  |
//! |---------------------------------------|---------------------------------------|
//! | `DevelopersDocs` (header, footer)     | [`DocsPortal`]'s `render`             |
//! | `DocsPortal` sidebar, search, results | `sidebar`, `results`, `search_index`  |
//! | `DocsPortal` article, pager, On this page | `content`, `pager`, `on_this_page` |
//! | `Markdown`, `Directives`, `EndpointReference`, `CodeBlock` | `docs/render.rs` |
//! | `pages.ts`, `pageOrder.ts`, `links.ts`, `markdownTree.ts`, `examples.ts`, `reference.ts` | `docs/pages.rs` |
//! | `inventory.ts`                        | `docs/inventory.rs`                   |
//! | lowlight colours                      | `docs/highlight.rs`                   |
//!
//! The pages and the inventory are bundled (`docs/bundle.rs`), so a page
//! opens at once and never fails to load; the language switch of the web's
//! header is the app's own language setting here.

mod bundle;
mod highlight;
mod inventory;
mod pages;
mod render;

use std::collections::HashSet;
use std::rc::Rc;
use std::sync::{Arc, LazyLock, Mutex};

use gpui::{
    AnyElement, AppContext, ClipboardItem, Context, Entity, FocusHandle, Focusable, FontWeight,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    input::{Input, InputEvent, InputState},
    v_flex,
};
use markdown::mdast::Node;
use serde_json::Value;
use zrzur_i18n::t;

use crate::state::{AppState, Route};
use crate::ui::home_kit::tok;
use crate::ui::kit::icon::icon;
use pages::{DEFAULT_PAGE, Target};

/// `FOLDED_KEY`: sections folded away by the reader (kept while the app runs)
static FOLDED: LazyLock<Mutex<Vec<String>>> = LazyLock::new(Default::default);

/// `SearchEntry`
#[derive(Clone)]
struct Entry {
    kind: &'static str,
    label: String,
    detail: String,
    href: String,
}

/// The open page: its text, its tree and its sections
struct Loaded {
    id: String,
    locale: &'static str,
    source: Arc<str>,
    tree: Rc<Node>,
    sections: Vec<(String, String)>,
}

/// `DocsPortal` (`/developers/docs/<page>`): the page comes from the route.
pub struct DocsPortal {
    state: Entity<AppState>,
    search: Entity<InputState>,
    query: String,
    page: Option<Loaded>,
    /// headings, endpoints and events of every page, built on first search
    index: Option<(&'static str, Rc<Vec<Entry>>)>,
    building: Option<&'static str>,
    scroll: ScrollHandle,
    /// anchor → child of the scrolled column, from the last frame
    anchors: Vec<(String, usize)>,
    /// where to scroll once the page is drawn (`location.hash`)
    pending_anchor: Option<String>,
    to_top: bool,
    copied: Option<String>,
    /// endpoints whose Example is open (`<details>`)
    open: HashSet<String>,
    focus: FocusHandle,
    focused_once: bool,
    /// the section being read, marked in On this page
    reading: Option<String>,
    /// the route's page and anchor as last seen (a new anchor scrolls)
    seen: (String, Option<String>),
}

impl DocsPortal {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("Search the docs").into_owned()));
        cx.subscribe_in(
            &search,
            window,
            |this: &mut Self, input, ev: &InputEvent, window, cx| match ev {
                InputEvent::Focus => this.prepare_search(cx),
                InputEvent::Change => {
                    this.prepare_search(cx);
                    this.query = input.read(cx).value().to_string();
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    if let Some(first) = this.results().first().cloned() {
                        this.go(&first.href, window, cx);
                    }
                }
                _ => {}
            },
        )
        .detach();
        Self {
            state,
            search,
            query: String::new(),
            page: None,
            index: None,
            building: None,
            scroll: ScrollHandle::new(),
            anchors: vec![],
            pending_anchor: None,
            to_top: false,
            copied: None,
            open: HashSet::new(),
            focus: cx.focus_handle(),
            focused_once: false,
            reading: None,
            seen: (String::new(), None),
        }
    }

    /// The page and anchor the route asks for (`developers docs events#message` too)
    fn asked(&self, cx: &gpui::App) -> (String, Option<String>) {
        let path = match &self.state.read(cx).route {
            Route::Developers { path } => path.clone(),
            _ => vec![],
        };
        let raw = path.get(1).cloned().unwrap_or_default();
        let (page, anchor) = match raw.split_once('#') {
            Some((p, a)) => (p.to_owned(), Some(a.to_owned())),
            None => (
                raw,
                path.get(2)
                    .and_then(|a| a.strip_prefix('#'))
                    .map(str::to_owned),
            ),
        };
        (
            if page.is_empty() {
                DEFAULT_PAGE.to_owned()
            } else {
                page
            },
            anchor,
        )
    }

    /// Open a documentation address (`go`)
    pub(crate) fn go(&mut self, href: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.query.is_empty() {
            self.query.clear();
            self.search.update(cx, |s, cx| s.set_value("", window, cx));
        }
        match pages::target(href) {
            Target::Anchor(a) => self.jump(&a, cx),
            Target::Page(page, anchor) => {
                if self.page.as_ref().is_some_and(|p| p.id == page) {
                    match anchor {
                        Some(a) => self.jump(&a, cx),
                        None => {
                            self.to_top = true;
                            cx.notify();
                        }
                    }
                    return;
                }
                self.pending_anchor = anchor;
                self.state.update(cx, |s, cx| {
                    s.navigate(
                        Route::Developers {
                            path: vec!["docs".into(), page],
                        },
                        cx,
                    )
                });
            }
            Target::Portal(path) => self
                .state
                .update(cx, |s, cx| s.navigate(Route::Developers { path }, cx)),
            Target::Outside(url) => crate::ui::link_open::open_user_link(&url, &url, window, cx),
        }
    }

    /// Scroll to a section of the open page
    pub(crate) fn jump(&mut self, anchor: &str, cx: &mut Context<Self>) {
        self.pending_anchor = Some(anchor.to_owned());
        cx.notify();
    }

    pub(crate) fn copy(&mut self, key: &str, value: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(value));
        self.copied = Some(key.to_owned());
        cx.notify();
        let key = key.to_owned();
        cx.spawn(
            async move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(1500))
                    .await;
                let _ = this.update(cx, |v, cx| {
                    if v.copied.as_deref() == Some(key.as_str()) {
                        v.copied = None;
                        cx.notify();
                    }
                });
            },
        )
        .detach();
    }

    pub(crate) fn toggle(&mut self, key: &str, cx: &mut Context<Self>) {
        if !self.open.remove(key) {
            self.open.insert(key.to_owned());
        }
        cx.notify();
    }

    fn load(&mut self, id: &str) {
        let locale = pages::language();
        self.page = pages::load_source(id, locale).map(|source| {
            let tree = pages::parse(&source);
            let sections = pages::headings_of(&tree);
            Loaded {
                id: id.to_owned(),
                locale,
                source,
                tree: Rc::new(tree),
                sections,
            }
        });
        self.anchors.clear();
        self.reading = None;
    }

    /// `prepareSearch`: every page of this language, read on first use
    fn prepare_search(&mut self, cx: &mut Context<Self>) {
        let locale = pages::language();
        if self.index.as_ref().is_some_and(|(l, _)| *l == locale) || self.building == Some(locale) {
            return;
        }
        self.building = Some(locale);
        let task = cx.background_spawn(async move { search_index(locale) });
        cx.spawn(
            async move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                let entries = task.await;
                let _ = this.update(cx, |v, cx| {
                    if v.building == Some(locale) {
                        v.building = None;
                        v.index = Some((locale, Rc::new(entries)));
                        cx.notify();
                    }
                });
            },
        )
        .detach();
    }

    /// `results`: what was typed in full first, then what starts with it
    fn results(&self) -> Vec<Entry> {
        let lower = self.query.to_lowercase();
        let words: Vec<&str> = lower.split_whitespace().collect();
        if words.is_empty() {
            return vec![];
        }
        let asked = words.join(" ");
        let mut all: Vec<Entry> = page_entries();
        if let Some((_, index)) = &self.index {
            all.extend(index.iter().cloned());
        }
        let mut found: Vec<(u8, usize, Entry)> = all
            .into_iter()
            .enumerate()
            .filter(|(_, e)| {
                let text = format!("{} {}", e.label, e.detail).to_lowercase();
                words.iter().all(|w| text.contains(w))
            })
            .map(|(at, e)| {
                let label = e.label.to_lowercase();
                let rank = if label == asked {
                    0
                } else if label.starts_with(&asked) {
                    1
                } else {
                    2
                };
                (rank, at, e)
            })
            .collect();
        found.sort_by_key(|(rank, at, _)| (*rank, *at));
        found.into_iter().take(20).map(|(_, _, e)| e).collect()
    }

    // ---------------------------------------------------------- sidebar

    fn sidebar(&mut self, rtl: bool, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let row = || crate::ui::kit::hrow();
        let current = self.page.as_ref().map(|l| l.id.clone());
        let this = cx.entity().downgrade();

        // back to the portal, apart from the pages
        let portal = {
            let this = this.clone();
            row()
                .id("docs-portal-link")
                .items_center()
                .gap(px(10.))
                .mx(px(8.))
                .min_h(px(38.))
                .px(px(12.))
                .rounded(px(8.))
                .border_1()
                .border_color(tok::border_subtle())
                .bg(tok::box_bg())
                .hover(|d| d.bg(tok::card_bg_hover()))
                .cursor_pointer()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.fg_primary)
                .on_click(move |_, window, cx| {
                    let _ = this.update(cx, |v, cx| v.go("/developers", window, cx));
                })
                .child(icon("squares-four", 16., p.fg_secondary))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .when(rtl, |d| d.text_right())
                        .child(t("My applications").into_owned()),
                )
                .child(div().opacity(0.6).child(icon(
                    if rtl { "arrow-left" } else { "arrow-right" },
                    14.,
                    p.fg_secondary,
                )))
        };

        let search = row()
            .items_center()
            .gap(px(8.))
            .mx(px(8.))
            .px(px(12.))
            .min_h(px(36.))
            .rounded(px(8.))
            .bg(crate::ui::frame::tok::current().field_bg)
            .border_1()
            .border_color(crate::ui::settings::parts::field_border())
            .text_color(p.fg_muted)
            .child(icon("magnifying-glass", 16., p.fg_muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.search).appearance(false)),
            )
            .when(self.query.is_empty(), |d| {
                d.child(
                    div()
                        .flex_none()
                        .min_w(px(20.))
                        .h(px(20.))
                        .px(px(5.))
                        .rounded(px(5.))
                        .border_1()
                        .border_color(tok::border_subtle())
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.))
                        .text_color(p.fg_muted)
                        .child("/"),
                )
            });

        let mut col = v_flex()
            .id("docs-sidebar")
            .w(px(256.))
            .flex_none()
            .h_full()
            .gap(px(12.))
            .pt(px(16.))
            .px(px(8.))
            .pb(px(92.))
            .overflow_y_scroll()
            .when(!rtl, |d| d.border_r_1())
            .when(rtl, |d| d.border_l_1())
            .border_color(tok::border_subtle())
            .child(portal)
            .child(search);

        if !self.query.trim().is_empty() {
            let results = self.results();
            let mut list = v_flex().gap(px(2.));
            if results.is_empty() {
                list = list.child(
                    div()
                        .px(px(12.))
                        .text_size(px(14.))
                        .text_color(p.fg_muted)
                        .when(rtl, |d| d.text_right())
                        .child(t("Nothing found.").into_owned()),
                );
            }
            for (i, e) in results.into_iter().enumerate() {
                let kind = match e.kind {
                    "page" => t("Page"),
                    "heading" => t("Section"),
                    "endpoint" => t("Endpoint"),
                    _ => t("Event"),
                };
                let this = this.clone();
                let href = e.href.clone();
                list = list.child(
                    v_flex()
                        .id(SharedString::from(format!("docs-result-{i}")))
                        .gap(px(2.))
                        .px(px(12.))
                        .py(px(8.))
                        .rounded(px(6.))
                        .hover(|d| d.bg(tok::nav_hover()))
                        .cursor_pointer()
                        .on_click(move |_, window, cx| {
                            let _ = this.update(cx, |v, cx| v.go(&href, window, cx));
                        })
                        .child(div().text_size(px(14.)).text_color(p.fg_primary).child(
                            render::bidi_line(
                                SharedString::from(format!("docs-result-l-{i}")),
                                &e.label,
                                rtl,
                            ),
                        ))
                        .child(div().text_size(px(12.)).text_color(p.fg_muted).child(
                            render::bidi_line(
                                SharedString::from(format!("docs-result-d-{i}")),
                                &format!("{kind} · {}", e.detail),
                                rtl,
                            ),
                        )),
                );
            }
            col = col.child(list);
        } else {
            let folded = FOLDED.lock().map(|f| f.clone()).unwrap_or_default();
            let open_group = current.as_deref().and_then(pages::group_of);
            for (gid, ids) in pages::PAGE_ORDER {
                let is_open = open_group == Some(gid) || !folded.iter().any(|f| f == gid);
                let (label, gicon) = pages::group(gid);
                let this_g = this.clone();
                let fold = if is_open {
                    "caret-down"
                } else if rtl {
                    "caret-left"
                } else {
                    "caret-right"
                };
                let head = row()
                    .id(SharedString::from(format!("docs-group-{gid}")))
                    .w_full()
                    .items_center()
                    .gap(px(8.))
                    .min_h(px(32.))
                    .px(px(12.))
                    .rounded(px(6.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.fg_primary)
                    .hover(|d| d.bg(tok::nav_hover()))
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        if let Ok(mut f) = FOLDED.lock() {
                            f.retain(|g| g != gid);
                            if is_open {
                                f.push(gid.to_owned());
                            }
                        }
                        let _ = this_g.update(cx, |_, cx| cx.notify());
                    })
                    .child(icon(gicon, 16., tok::accent()))
                    .child(div().flex_1().min_w_0().child(render::bidi_line(
                        SharedString::from(format!("docs-group-t-{gid}")),
                        &label,
                        rtl,
                    )))
                    .child(icon(fold, 12., p.fg_muted));
                let mut group = v_flex().child(head);
                if is_open {
                    let mut ul = v_flex()
                        .mt(px(2.))
                        .gap(px(1.))
                        .when(!rtl, |d| d.ml(px(19.)).pl(px(8.)).border_l_1())
                        .when(rtl, |d| d.mr(px(19.)).pr(px(8.)).border_r_1())
                        .border_color(tok::border_subtle());
                    for id in ids.iter() {
                        let selected = current.as_deref() == Some(*id);
                        let this = this.clone();
                        let href = format!("/developers/docs/{id}");
                        ul = ul.child(
                            row()
                                .id(SharedString::from(format!("docs-nav-{id}")))
                                .relative()
                                .items_center()
                                .min_h(px(30.))
                                .px(px(10.))
                                .rounded(px(6.))
                                .text_size(px(14.))
                                .text_color(p.fg_secondary)
                                .hover(|d| d.bg(tok::nav_hover()).text_color(p.fg_primary))
                                .when(selected, |d| {
                                    d.bg(tok::nav_selected())
                                        .text_color(p.fg_primary)
                                        .font_weight(FontWeight::SEMIBOLD)
                                })
                                .cursor_pointer()
                                .on_click(move |_, window, cx| {
                                    let _ = this.update(cx, |v, cx| v.go(&href, window, cx));
                                })
                                .child(div().flex_1().min_w_0().child(render::bidi_line(
                                    SharedString::from(format!("docs-nav-t-{id}")),
                                    &pages::title(id),
                                    rtl,
                                )))
                                .when(selected, |d| {
                                    // the accent on the guide line
                                    let bar = div()
                                        .absolute()
                                        .top(px(6.))
                                        .bottom(px(6.))
                                        .w(px(2.))
                                        .rounded(px(2.))
                                        .bg(tok::accent());
                                    d.child(if rtl {
                                        bar.right(px(-9.))
                                    } else {
                                        bar.left(px(-9.))
                                    })
                                }),
                        );
                    }
                    group = group.child(ul);
                }
                col = col.child(group);
            }
        }
        col.into_any_element()
    }

    // ---------------------------------------------------------- content

    fn content(&mut self, rtl: bool, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let this = cx.entity().downgrade();
        let row = || crate::ui::kit::hrow();
        let wrap = |el: AnyElement, mt: f32| {
            div()
                .w_full()
                .max_w(px(800.))
                .mt(px(mt))
                .child(el)
                .into_any_element()
        };
        let mut children: Vec<AnyElement> = vec![];
        let mut anchors = vec![];
        let mut pager_for: Option<String> = None;

        match &self.page {
            None => {
                // `Page not found`
                let this = this.clone();
                children.push(wrap(
                    div()
                        .text_size(px(28.))
                        .line_height(px(35.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.fg_primary)
                        .when(rtl, |d| d.text_right())
                        .child(t("Page not found").into_owned())
                        .into_any_element(),
                    8.,
                ));
                children.push(wrap(
                    div()
                        .id("docs-overview-link")
                        .text_size(px(16.))
                        .text_color(p.link)
                        .underline()
                        .cursor_pointer()
                        .when(rtl, |d| d.text_right())
                        .on_click(move |_, window, cx| {
                            let _ = this
                                .update(cx, |v, cx| v.go("/developers/docs/overview", window, cx));
                        })
                        .child(t("Go to the overview").into_owned())
                        .into_any_element(),
                    12.,
                ));
            }
            Some(loaded) => {
                let reference = pages::reference(loaded.locale);
                let rcx = render::Ctx::new(
                    this.clone(),
                    &p,
                    rtl,
                    self.copied.as_deref(),
                    &self.open,
                    &reference,
                );
                // which section of the docs this page belongs to
                if let Some(g) = pages::group_of(&loaded.id) {
                    let (label, gicon) = pages::group(g);
                    children.push(wrap(
                        row()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.accent_text)
                            .child(icon(gicon, 14., p.accent_text))
                            .child(label)
                            .into_any_element(),
                        8.,
                    ));
                }
                let mut prev_bottom = 8f32;
                for (i, top) in render::page(&rcx, &loaded.tree).into_iter().enumerate() {
                    let gap = if i == 0 {
                        top.top
                    } else {
                        prev_bottom.max(top.top)
                    };
                    prev_bottom = top.bottom;
                    if let Some(a) = top.anchor {
                        anchors.push((a, children.len()));
                    }
                    children.push(wrap(top.el, gap));
                }
                // only where the page shows generated reference
                if inventory::shows_generated(&loaded.source) {
                    let meta = inventory::part("meta");
                    let generated = inventory::get(&meta, "generated");
                    let line = crate::ui::tf(
                        "Reference generated from backend {0} and OpenAPI {1}. Descriptions that come from the API stay in English.",
                        &[
                            crate::ui::arg(inventory::s(generated, "backend")),
                            crate::ui::arg(
                                generated
                                    .get("openapi")
                                    .and_then(Value::as_str)
                                    .unwrap_or("null"),
                            ),
                        ],
                    );
                    children.push(wrap(
                        div()
                            .text_size(px(12.))
                            .line_height(px(20.))
                            .text_color(p.fg_muted)
                            .when(rtl, |d| d.text_right())
                            .child(line)
                            .into_any_element(),
                        40f32.max(prev_bottom),
                    ));
                }
                // a page that names what to read next needs no pager
                if !loaded.sections.iter().any(|(_, id)| id == render::NEXT) {
                    pager_for = Some(loaded.id.clone());
                }
            }
        }
        if let Some(id) = pager_for {
            children.push(self.pager(&id, rtl, cx).into_any_element());
        }
        children.push(
            div()
                .w_full()
                .max_w(px(800.))
                .child(
                    crate::ui::pages::official_server_link::official_server_link(
                        &self.state,
                        crate::ui::pages::official_server_link::OfficialServer::Developers,
                        cx,
                    ),
                )
                .into_any_element(),
        );

        // jump to the anchor, or to the top of a new page, once it is drawn
        if let Some(a) = self.pending_anchor.take() {
            match anchors.iter().find(|(id, _)| *id == a) {
                Some((_, ix)) => self.scroll.scroll_to_top_of_item(*ix),
                None => self.scroll.set_offset(gpui::point(px(0.), px(0.))),
            }
        } else if self.to_top {
            self.scroll.set_offset(gpui::point(px(0.), px(0.)));
        }
        let moved = self.to_top || self.reading.is_none();
        self.to_top = false;
        self.anchors = anchors;
        // after a jump the mark of On this page follows once laid out
        if moved {
            cx.spawn(async move |this, cx| {
                // a jump lands one frame after the page is laid out
                for wait in [80, 250] {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(wait))
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        let now = this.compute_reading();
                        if now != this.reading {
                            this.reading = now;
                            cx.notify();
                        }
                    });
                }
            })
            .detach();
        }
        div()
            .id("docs-content")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            // only On this page follows the scrolling: redraw when its mark moves
            .on_scroll(cx.listener(|this, _, _, cx| {
                let now = this.compute_reading();
                if now != this.reading {
                    this.reading = now;
                    cx.notify();
                }
            }))
            .flex()
            .flex_col()
            .items_center()
            .pt(px(24.))
            .px(px(32.))
            .pb(px(48.))
            .children(children)
            .into_any_element()
    }

    /// `Pager`: the pages before and after this one
    fn pager(&self, id: &str, rtl: bool, cx: &mut Context<Self>) -> gpui::Div {
        let p = crate::ui::colors(cx);
        let all: Vec<&str> = pages::pages().map(|(id, _)| id).collect();
        let at = all.iter().position(|x| *x == id);
        let previous = at.and_then(|i| i.checked_sub(1)).map(|i| all[i]);
        let next = at.and_then(|i| all.get(i + 1)).copied();
        let row = || crate::ui::kit::hrow();
        let this = cx.entity().downgrade();
        let card = |key: &str, page: &str, small: String, arrow: &'static str, end: bool| {
            let this = this.clone();
            let href = format!("/developers/docs/{page}");
            let words = v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .when(end != rtl, |d| d.items_end())
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(p.fg_muted)
                        .child(small),
                )
                .child(div().child(render::bidi_line(
                    SharedString::from(format!("docs-pager-t-{page}")),
                    &pages::title(page),
                    rtl,
                )));
            let arrow_el = icon(arrow, 16., p.fg_muted);
            let (first, second): (AnyElement, AnyElement) = if end {
                (words.into_any_element(), arrow_el)
            } else {
                (arrow_el, words.into_any_element())
            };
            row()
                .id(SharedString::from(format!("docs-pager-{key}")))
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(12.))
                .min_h(px(64.))
                .px(px(16.))
                .py(px(12.))
                .rounded(px(10.))
                .border_1()
                .border_color(tok::border_subtle())
                .text_color(p.fg_primary)
                .font_weight(FontWeight::SEMIBOLD)
                .hover(|d| d.border_color(tok::border_strong()).bg(tok::nav_hover()))
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    let _ = this.update(cx, |v, cx| v.go(&href, window, cx));
                })
                .child(first)
                .child(second)
        };
        let (back, fwd) = if rtl {
            ("arrow-right", "arrow-left")
        } else {
            ("arrow-left", "arrow-right")
        };
        row()
            .w_full()
            .max_w(px(800.))
            .mt(px(48.))
            .pt(px(24.))
            .border_t_1()
            .border_color(tok::border_subtle())
            .gap(px(12.))
            .child(match previous {
                Some(pg) => {
                    card("previous", pg, t("Previous").into_owned(), back, false).into_any_element()
                }
                None => div().flex_1().into_any_element(),
            })
            .child(match next {
                Some(pg) => card("next", pg, t("Next").into_owned(), fwd, true).into_any_element(),
                None => div().flex_1().into_any_element(),
            })
    }

    /// The section being read: the last whose title passed the top quarter
    /// of the text; at the very end, the last section, however short
    fn compute_reading(&self) -> Option<String> {
        let loaded = self.page.as_ref()?;
        let view = self.scroll.bounds();
        let line = view.top() + view.size.height / 4.;
        let mut current = None;
        for (id, ix) in &self.anchors {
            if !loaded.sections.iter().any(|(_, s)| s == id) {
                continue;
            }
            match self.scroll.bounds_for_item(*ix) {
                Some(b) if b.top() <= line => current = Some(id.clone()),
                _ => break,
            }
        }
        let max = self.scroll.max_offset().y;
        if max > px(0.) && -self.scroll.offset().y >= max - px(2.) {
            current = loaded.sections.last().map(|(_, id)| id.clone());
        }
        current
    }

    /// `OnThisPage`: the sections of the open page, the one being read marked
    fn on_this_page(&self, rtl: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let loaded = self.page.as_ref()?;
        if loaded.sections.len() < 2 {
            return None;
        }
        let p = crate::ui::colors(cx);
        let reading = self.reading.clone();
        let mut ul = v_flex()
            .when(!rtl, |d| d.border_l_1())
            .when(rtl, |d| d.border_r_1())
            .border_color(tok::border_subtle());
        for (text, id) in &loaded.sections {
            let on = reading.as_deref() == Some(id.as_str());
            let this = cx.entity().downgrade();
            let href = format!("#{id}");
            ul = ul.child(
                div()
                    .id(SharedString::from(format!("docs-toc-{id}")))
                    .relative()
                    .px(px(12.))
                    .py(px(4.))
                    .text_size(px(13.))
                    .line_height(px(18.85))
                    .text_color(if on { p.fg_primary } else { p.fg_secondary })
                    .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .hover(|d| d.text_color(p.fg_primary))
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        let _ = this.update(cx, |v, cx| v.go(&href, window, cx));
                    })
                    .child(render::bidi_line(
                        SharedString::from(format!("docs-toc-t-{id}")),
                        text,
                        rtl,
                    ))
                    .when(on, |d| {
                        let bar = div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .w(px(2.))
                            .bg(tok::accent());
                        d.child(if rtl { bar.right_0() } else { bar.left_0() })
                    }),
            );
        }
        Some(
            v_flex()
                .id("docs-on-this-page")
                .w(px(224.))
                .flex_none()
                .h_full()
                .py(px(32.))
                .when(!rtl, |d| d.pr(px(16.)))
                .when(rtl, |d| d.pl(px(16.)))
                .overflow_y_scroll()
                .child(
                    div()
                        .mb(px(8.))
                        .when(!rtl, |d| d.pl(px(12.)))
                        .when(rtl, |d| d.pr(px(12.)).text_right())
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.fg_muted)
                        .child(t("On this page").into_owned()),
                )
                .child(ul)
                .into_any_element(),
        )
    }
}

/// The pages, always searchable
fn page_entries() -> Vec<Entry> {
    pages::pages()
        .map(|(id, _)| Entry {
            kind: "page",
            label: pages::title(id),
            detail: id.to_owned(),
            href: format!("/developers/docs/{id}"),
        })
        .collect()
}

/// `index`: page sections, endpoints and events (built off the UI thread)
fn search_index(locale: &'static str) -> Vec<Entry> {
    let mut out = vec![];
    for (id, _) in pages::pages() {
        let Some(src) = pages::load_source(id, locale) else {
            continue;
        };
        let title = pages::title(id);
        for (text, anchor) in pages::headings_of(&pages::parse(&src)) {
            out.push(Entry {
                kind: "heading",
                label: text,
                detail: title.clone(),
                href: format!("/developers/docs/{id}#{anchor}"),
            });
        }
    }
    let index = inventory::part("index");
    for e in inventory::arr(&index) {
        out.push(Entry {
            kind: "endpoint",
            label: inventory::s(e, "id").to_owned(),
            detail: inventory::s(e, "title").to_owned(),
            href: format!(
                "/developers/docs/{}#{}",
                inventory::page_of_section(inventory::s(e, "section")),
                inventory::slug_of(e)
            ),
        });
    }
    let gw = inventory::part("gateway");
    for e in inventory::arr(inventory::get(&gw, "events"))
        .iter()
        .filter(|e| inventory::s(e, "audience") != "users")
    {
        let name = inventory::s(e, "name");
        out.push(Entry {
            kind: "event",
            label: name.to_owned(),
            detail: inventory::s(e, "docs").to_owned(),
            href: format!("/developers/docs/events#{}", name.to_lowercase()),
        });
    }
    out
}

impl Render for DocsPortal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rtl = crate::ui::is_rtl();
        let (asked, anchor) = self.asked(cx);
        let locale = pages::language();
        let known = pages::pages().any(|(id, _)| id == asked);
        let changed = match &self.page {
            Some(l) => l.id != asked || l.locale != locale,
            None => known,
        };
        let route_moved = self.seen != (asked.clone(), anchor.clone());
        self.seen = (asked.clone(), anchor.clone());
        if changed {
            if known {
                let same_page = self.page.as_ref().is_some_and(|l| l.id == asked);
                self.load(&asked);
                if self.pending_anchor.is_none() && !same_page {
                    self.to_top = true;
                }
            } else {
                self.page = None;
            }
        }
        if route_moved && anchor.is_some() {
            self.pending_anchor = anchor;
        }
        if !self.focused_once {
            self.focused_once = true;
            if window.focused(cx).is_none() {
                self.focus.focus(window, cx);
            }
        }
        let p = crate::ui::colors(cx);
        // `DevelopersDocs` header in the app: the code mark and the title
        let header = crate::ui::kit::hrow()
            .flex_none()
            .h(px(56.))
            .px(px(20.))
            .gap(px(8.))
            .items_center()
            .bg(tok::bg_page())
            .border_b_1()
            .border_color(tok::border_subtle())
            .child(icon("code", 22., tok::icon_muted()))
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.fg_primary)
                    .truncate()
                    .child(t("Developer documentation").into_owned()),
            );
        let sidebar = self.sidebar(rtl, cx);
        let content = self.content(rtl, cx);
        let toc = if window.viewport_size().width >= px(1280.) {
            self.on_this_page(rtl, cx)
        } else {
            None
        };
        let search = self.search.clone();
        v_flex()
            .id("docs-portal")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(move |_, ev: &KeyDownEvent, window, cx| {
                // "/" jumps to the search, as on other documentation sites
                let k = &ev.keystroke;
                if k.key == "/"
                    && !search.read(cx).focus_handle(cx).is_focused(window)
                    && !k.modifiers.control
                    && !k.modifiers.alt
                    && !k.modifiers.platform
                {
                    search.update(cx, |s, cx| s.focus(window, cx));
                    cx.stop_propagation();
                }
            }))
            .flex_1()
            .size_full()
            .min_w_0()
            .min_h_0()
            .bg(tok::bg_page())
            .text_color(p.fg_primary)
            .child(header)
            .child(
                crate::ui::kit::hrow()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .items_start()
                    .child(sidebar)
                    .child(content)
                    .children(toc),
            )
    }
}
