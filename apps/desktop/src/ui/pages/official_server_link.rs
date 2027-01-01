//! (lane pagesx) `src/interface/OfficialServerLink.tsx`: "Questions? Ask in
//! the Zrzur … server.", the line at the end of Designs, Discover and the
//! developer docs. The link opens the server's invite.

use gpui::{
    App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};
use zrzur_i18n::{RichNode, t};

use crate::state::AppState;
use crate::ui::home_kit::{hrow, tok};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfficialServer {
    Designs,
    Discover,
    Developers,
}

impl OfficialServer {
    /// `OFFICIAL_SERVER_CODE`
    pub fn code(self) -> &'static str {
        match self {
            OfficialServer::Designs => "designs",
            OfficialServer::Discover => "discover",
            OfficialServer::Developers => "developers",
        }
    }
}

/// `Line`: centred, 24 above and 32 below, 14/20 muted; the link 600 in the
/// link colour, underlined on hover.
pub fn official_server_link(
    state: &Entity<AppState>,
    server: OfficialServer,
    cx: &App,
) -> impl IntoElement {
    let message = match server {
        OfficialServer::Designs => {
            t("Questions about designs? Ask in the <0>Zrzur Designs server</0>.")
        }
        OfficialServer::Discover => {
            t("Questions about Discover? Ask in the <0>Zrzur Discover server</0>.")
        }
        OfficialServer::Developers => {
            t("Questions about building on Zrzur? Ask in the <0>Zrzur Developers server</0>.")
        }
    };
    let link = crate::ui::colors(cx).link;
    let mut words = hrow().flex_wrap().justify_center();
    for node in zrzur_i18n::parse_rich(&message) {
        match node {
            RichNode::Text(s) => words = words.child(div().whitespace_nowrap().child(s)),
            RichNode::Element { children, .. } => {
                let text: String = children
                    .iter()
                    .filter_map(|c| {
                        if let RichNode::Text(s) = c {
                            Some(s.as_str())
                        } else {
                            None
                        }
                    })
                    .collect();
                let st = state.clone();
                words = words.child(
                    div()
                        .id(SharedString::from(format!("official-{}", server.code())))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(link)
                        .cursor_pointer()
                        .hover(|d| d.underline())
                        .on_click(move |_, window, cx| {
                            crate::ui::modals::invite_preview(window, cx, &st, server.code())
                        })
                        .child(text),
                );
            }
        }
    }
    hrow()
        .w_full()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .pt(px(24.))
        .pb(px(32.))
        .px(px(16.))
        .text_size(px(14.))
        .line_height(px(20.))
        .text_color(tok::fg_muted())
        .child(crate::ui::menus::icons::icon(
            "chats-circle",
            18.,
            tok::fg_muted(),
        ))
        .child(words)
}
