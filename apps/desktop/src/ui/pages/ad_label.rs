//! (lane pagesx) `components/app/interface/discover/AdLabel.tsx`: the "Ad"
//! pill beside the tier on every paid placement; the word itself opens the
//! note "Why am I seeing this?" (264 wide, 8 below, kept in the window).
//! The note uses the window's floating layer, so a click outside or Escape
//! closes it.

use std::rc::Rc;

use gpui::{
    App, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, point, px,
};
use gpui_component::v_flex;
use zrzur_i18n::{RichNode, t};

use crate::ui::home_kit::{hrow, tok};
use crate::ui::menus::{self, Entry, Menu};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AdKind {
    Servers,
    Bots,
}

/// `useAdWord` / `AdWord`: the one place the word lives.
pub fn ad_word() -> String {
    t("discover.paid.ad").into_owned()
}

/// `WhyNote`: for whom, who paid, how it is placed.
pub fn why_note(kind: AdKind, name: &str) -> String {
    let message = match kind {
        AdKind::Bots => t(
            "Paid placement for <0>{0}</0>. The bot's owner paid for it. Paid listings take turns in the top row every hour, and boosted ones move with what you search for. It is not chosen using your data or messages.",
        ),
        AdKind::Servers => t(
            "Paid placement for <0>{0}</0>. A manager of this server paid for it. Paid listings take turns in the top row every hour, and boosted ones move with what you search for. It is not chosen using your data or messages.",
        ),
    };
    // `<bdi>`: the name keeps its own direction
    let filled = message.replace("{0}", &format!("\u{2068}{name}\u{2069}"));
    let mut out = String::new();
    fn walk(nodes: &[RichNode], out: &mut String) {
        for n in nodes {
            match n {
                RichNode::Text(s) => out.push_str(s),
                RichNode::Element { children, .. } => walk(children, out),
            }
        }
    }
    walk(&zrzur_i18n::parse_rich(&filled), &mut out);
    out
}

const NOTE_WIDTH: f32 = 264.;

/// `AdLabel`: the pill (24 high, 8 across, 12/700, the tier pill's plate).
pub fn ad_label(
    id: impl Into<SharedString>,
    kind: AdKind,
    name: impl Into<String>,
) -> impl IntoElement {
    let name: String = name.into();
    hrow()
        .id(id.into())
        .h(px(24.))
        .px(px(8.))
        .items_center()
        .justify_center()
        .rounded(px(999.))
        .bg(tok::bg_raised())
        .border_1()
        .border_color(tok::card_border())
        .text_color(tok::fg_primary())
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .line_height(px(12.))
        .cursor_pointer()
        .hover(|d| d.bg(tok::nav_hover()))
        .tooltip(crate::ui::kit::tooltip::tooltip(
            t("Why am I seeing this?").into_owned(),
        ))
        .on_click(move |ev, window, cx| {
            // the card behind opens details on click
            cx.stop_propagation();
            let pos = ev.position();
            // below the pill, the note kept inside the window
            let rtl = crate::ui::is_rtl();
            let wanted = if rtl {
                pos.x - px(NOTE_WIDTH)
            } else {
                pos.x - px(8.)
            };
            let max = window.viewport_size().width - px(NOTE_WIDTH + 8.);
            let left = wanted.min(max).max(px(8.));
            open_note(point(left, pos.y + px(18.)), kind, name.clone(), window, cx);
        })
        .child(ad_word())
}

fn open_note(
    at: gpui::Point<gpui::Pixels>,
    kind: AdKind,
    name: String,
    window: &mut gpui::Window,
    cx: &mut App,
) {
    let build: menus::Build = Rc::new(move |_, _| {
        let name = name.clone();
        let mut m = Menu::new(vec![Entry::Custom(Rc::new(move |_, _| {
            v_flex()
                .w(px(NOTE_WIDTH - 2.))
                .p(px(12.))
                .text_size(px(13.))
                .line_height(px(20.))
                .text_color(tok::fg_primary())
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .child(t("Why am I seeing this?").into_owned()),
                )
                .child(
                    div()
                        .mt(px(4.))
                        .text_color(tok::fg_secondary())
                        .child(why_note(kind, &name)),
                )
                .into_any_element()
        }))]);
        m.min_w = NOTE_WIDTH;
        m.max_w = Some(NOTE_WIDTH);
        m
    });
    menus::open_at(at, None, build, window, cx);
}
