//! (lane setx) `ui/components/design/DataTable.tsx`: rows and columns with
//! an optional header and, when an item count is given, pages of 12 with
//! "1-12 of 40" and first / previous / next / last. On the web only the
//! developer playground (`src/interface/Development.tsx`) uses it; here it
//! is ready for any page that lists data. The rows are drawn by the caller
//! for the page shown (`children(page, itemsPerPage)`).

use gpui::{
    AnyElement, App, Context, InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, v_flex};
use gpui_kit_assets::IconName as L;

use super::parts::{card_border, hrow};
use zrzur_ui_kit::colors;

type Rows = Box<dyn Fn(usize, usize, &mut App) -> Vec<Vec<AnyElement>>>;

pub struct DataTable {
    id: SharedString,
    page: usize,
    per_page: usize,
    item_count: Option<usize>,
    header: Option<SharedString>,
    columns: Vec<SharedString>,
    rows: Rows,
}

impl DataTable {
    /// `columns`: the column titles; `rows(page, per_page)`: the cells of
    /// the rows on that page.
    pub fn new(
        id: impl Into<SharedString>,
        columns: Vec<SharedString>,
        rows: impl Fn(usize, usize, &mut App) -> Vec<Vec<AnyElement>> + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            page: 0,
            per_page: 0,
            item_count: None,
            header: None,
            columns,
            rows: Box::new(rows),
        }
    }

    pub fn header(mut self, h: impl Into<SharedString>) -> Self {
        self.header = Some(h.into());
        self
    }

    /// The number of items: turns the pages on (12 a page).
    pub fn set_item_count(&mut self, count: Option<usize>) {
        self.item_count = count;
        if self.per_page == 0 && count.is_some_and(|c| c > 0) {
            self.per_page = 12;
        }
        self.page = self.page.min(self.last_page());
    }

    /// `lastPage`
    fn last_page(&self) -> usize {
        match self.item_count {
            Some(c) if self.per_page > 0 => (c.div_ceil(self.per_page)).saturating_sub(1),
            _ => 0,
        }
    }
}

impl Render for DataTable {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let line = card_border();
        let cell = |e: AnyElement| div().flex_1().min_w_0().p(px(16.)).child(e);
        let mut table = v_flex()
            .w_full()
            .rounded(px(8.))
            .border_1()
            .border_color(line)
            .overflow_hidden();
        if let Some(h) = self.header.clone() {
            table = table.child(div().p(px(16.)).text_color(p.fg_secondary).child(h));
        }
        let mut head = hrow().w_full().text_color(p.fg_secondary);
        for c in &self.columns {
            head = head.child(cell(div().child(c.clone()).into_any_element()));
        }
        table = table.child(head);
        for r in (self.rows)(self.page, self.per_page, cx) {
            let mut row = hrow()
                .w_full()
                .border_t_1()
                .border_color(line)
                .text_color(p.fg_primary);
            for c in r {
                row = row.child(cell(c));
            }
            table = table.child(row);
        }
        if let Some(count) = self.item_count.filter(|c| *c > 0) {
            let first = self.page * self.per_page + 1;
            let last = count.min(self.page * self.per_page + self.per_page);
            let range = zrzur_i18n::t_args(
                "{0}-{1} of {2}",
                &[
                    ("0", zrzur_ui_kit::arg(&first.to_string())),
                    ("1", zrzur_ui_kit::arg(&last.to_string())),
                    ("2", zrzur_ui_kit::arg(&count.to_string())),
                ],
            );
            let (at_start, at_end, end) = (
                self.page == 0,
                self.page == self.last_page(),
                self.last_page(),
            );
            let rtl = zrzur_ui_kit::is_rtl();
            let me = cx.entity().downgrade();
            let button =
                move |key: &'static str, icon: L, off: bool, to: Box<dyn Fn(usize) -> usize>| {
                    let me = me.clone();
                    div()
                        .id(key)
                        .size(px(32.))
                        .rounded(px(zrzur_ui_kit::shape::button())) // (lane buttons) no icon in a circle
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(p.fg_secondary)
                        .when(off, |d| d.opacity(0.4))
                        .when(!off, |d| d.cursor_pointer().hover(|d| d.bg(p.hover)))
                        .child(Icon::new(icon).size(px(18.)))
                        .on_click(move |_, _, cx| {
                            if !off {
                                let _ = me.update(cx, |this, cx| {
                                    this.page = to(this.page);
                                    cx.notify();
                                });
                            }
                        })
                };
            // the arrows point the way the pages go (mirrored in Arabic)
            let (back, fwd) = if rtl {
                (L::ChevronRight, L::ChevronLeft)
            } else {
                (L::ChevronLeft, L::ChevronRight)
            };
            let (first_i, last_i) = if rtl {
                (L::ChevronsRight, L::ChevronsLeft)
            } else {
                (L::ChevronsLeft, L::ChevronsRight)
            };
            table = table.child(
                hrow()
                    .w_full()
                    .border_t_1()
                    .border_color(line)
                    .p(px(16.))
                    .items_center()
                    .map(zrzur_ui_kit::justify_row_end)
                    .gap(px(32.))
                    .text_color(p.fg_secondary)
                    .child(range)
                    .child(
                        hrow()
                            .child(button("dt-first", first_i, at_start, Box::new(|_| 0)))
                            .child(button(
                                "dt-prev",
                                back,
                                at_start,
                                Box::new(|p| p.saturating_sub(1)),
                            ))
                            .child(button(
                                "dt-next",
                                fwd,
                                at_end,
                                Box::new(move |p| (p + 1).min(end)),
                            ))
                            .child(button("dt-last", last_i, at_end, Box::new(move |_| end))),
                    ),
            );
        }
        div().id(self.id.clone()).w_full().child(table)
    }
}
