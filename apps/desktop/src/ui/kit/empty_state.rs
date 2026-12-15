//! `components/design/EmptyState.tsx`: a centred column (gap 4, padding
//! 40 24, compact 24 12, at most 420 wide): the mood face (64, in
//! `--z-header-primary`, 12 below), the title (15/24 semibold), the
//! description (13/20 `--z-fg-secondary`) and an action 12 below.

use gpui::{
    AnyElement, App, FontWeight, IntoElement, ParentElement, RenderOnce, SharedString, Styled,
    Window, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;

use super::{icon::mood, tokens};

/// `EmptyArt`: which empty place it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmptyArt {
    Friends,
    Online,
    Pending,
    Blocked,
    Chats,
    Communities,
    Search,
    Offline,
}

impl EmptyArt {
    /// The mood of `moods` in EmptyState.tsx.
    pub fn mood(self) -> &'static str {
        match self {
            EmptyArt::Friends => "relaxed",
            EmptyArt::Online => "sleepy",
            EmptyArt::Pending => "look-up",
            EmptyArt::Blocked => "focused",
            EmptyArt::Chats | EmptyArt::Communities => "cheerful",
            EmptyArt::Search => "look-down",
            EmptyArt::Offline => "alert",
        }
    }
}

#[derive(IntoElement)]
pub struct EmptyState {
    art: EmptyArt,
    title: SharedString,
    description: Option<SharedString>,
    action: Option<AnyElement>,
    compact: bool,
}

impl EmptyState {
    pub fn new(art: EmptyArt, title: impl Into<SharedString>) -> Self {
        Self {
            art,
            title: title.into(),
            description: None,
            action: None,
            compact: false,
        }
    }
    pub fn description(mut self, d: impl Into<SharedString>) -> Self {
        self.description = Some(d.into());
        self
    }
    pub fn action(mut self, e: impl IntoElement) -> Self {
        self.action = Some(e.into_any_element());
        self
    }
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }
}

impl RenderOnce for EmptyState {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = tokens(cx);
        v_flex()
            .w_full()
            .max_w(px(420.))
            .mx_auto()
            .items_center()
            .text_center()
            .gap(px(4.))
            .map(|d| {
                if self.compact {
                    d.py(px(24.)).px(px(12.))
                } else {
                    d.py(px(40.)).px(px(24.))
                }
            })
            .child(
                div()
                    .mb(px(12.))
                    .child(mood(self.art.mood(), 64., t.header_primary)),
            )
            .child(
                div()
                    .text_size(px(15.))
                    .line_height(px(24.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.fg_primary)
                    .child(self.title),
            )
            .when_some(self.description, |d, s| {
                d.child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .text_color(t.fg_secondary)
                        .child(s),
                )
            })
            .when_some(self.action, |d, a| d.child(div().mt(px(12.)).child(a)))
    }
}
