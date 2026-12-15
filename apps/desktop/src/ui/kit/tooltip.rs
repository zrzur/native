//! `components/floating/Tooltip.tsx` `TooltipBase`: at most 260 wide,
//! padding 6/10, radius `--z-radius` (10), 13/20 medium in
//! `--z-fg-primary`, the floating sheet (sheen over `--z-popover-bg`),
//! 1px `--z-popover-border`, `--z-popover-lift`. Shown 5px above its
//! anchor, centred, below when there is no room. Use: `.tooltip(kit::tooltip("text"))` on an element
//! with an id.

use gpui::{
    AnyView, App, AppContext, Context, FontWeight, IntoElement, ParentElement, Render,
    SharedString, Styled, Window, div, px,
};

use super::tokens;

pub struct Tooltip {
    text: SharedString,
    /// a new number per tooltip, so each one plays its enter animation
    serial: usize,
}

/// `offset(5)`: the gap between the tooltip and its anchor.
pub const TIP_GAP: f32 = 5.;
/// Half the height of the band taken as the anchor around the pointer.
const ANCHOR_HALF: f32 = 12.;

static SERIAL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

impl Render for Tooltip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        // GPUI places the tooltip at the pointer; a small gap keeps it off
        // the anchor as `offset(5)` does on the web
        // FloatingManager's MotionPresence, area "tooltips" (rise 110ms
        // settle); GPUI removes tooltips itself, so only the enter plays
        let card = div()
                .max_w(px(260.))
                .py(px(6.))
                .px(px(10.))
                .rounded(px(t.radius))
                .text_size(px(13.))
                .line_height(px(20.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.fg_primary)
                .bg(t.popover_bg)
                .border_1()
                .border_color(t.popover_border)
                .shadow(t.popover_lift())
                .child(tip_text(&self.text));
        // (lane kit, review item 18) the web floats the tooltip above its
        // anchor (`placement: "top"`, `offset(5)`), centred, flipping below
        // when there is no room. GPUI puts tooltips at the pointer and does
        // not hand the anchor's box to the builder, so the anchor is the
        // band the pointer rests in (a 24 px control row): the tooltip sits
        // 5 px above it, centred on the pointer.
        let m = window.mouse_position();
        let band = gpui::Bounds::new(
            gpui::point(m.x, m.y - px(ANCHOR_HALF)),
            gpui::size(px(0.), px(ANCHOR_HALF * 2.)),
        );
        div().size_0().child(
            gpui::anchored()
                .attach(band, gpui::Anchor::TopCenter)
                .anchor(gpui::Anchor::BottomCenter)
                .offset(gpui::point(px(0.), px(-TIP_GAP)))
                .snap_to_window_with_margin(px(8.))
                .child(super::motion::enter(
                    card,
                    ("kit-tooltip", self.serial),
                    super::motion::MotionArea::Tooltips,
                    cx,
                )),
        )
    }
}

/// The tooltip builder for `.tooltip(..)`.
pub fn tooltip(
    text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text: SharedString = text.into();
    move |_, cx| {
        let serial = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        cx.new(|_| Tooltip { text: text.clone(), serial }).into()
    }
}

/// The tooltip's box on its own (for a gallery or a pinned hint).
pub fn tooltip_box(text: impl Into<SharedString>, cx: &App) -> gpui::Div {
    let t = tokens(cx);
    div()
        .max_w(px(260.))
        .py(px(6.))
        .px(px(10.))
        .rounded(px(t.radius))
        .text_size(px(13.))
        .line_height(px(20.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(t.fg_primary)
        .bg(t.popover_bg)
        .border_1()
        .border_color(t.popover_border)
        .shadow(t.popover_lift())
        .child(tip_text(&text.into()))
}

/// (lane kit) A tooltip's words: in a left-to-right interface a name with
/// Arabic in it ("Native زرزور") takes the direction of its own first
/// letter, like the web's dir="auto"; in Arabic the sentence order stays.
fn tip_text(s: &SharedString) -> gpui::AnyElement {
    if crate::ui::is_rtl() {
        s.clone().into_any_element()
    } else {
        crate::ui::dir_text::auto_one(s.as_ref())
    }
}
