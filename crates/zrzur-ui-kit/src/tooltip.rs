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
    /// (lane media) words read again at each paint (a play button whose
    /// tip turns from "Play" to "Pause" while the pointer stays on it)
    live: Option<std::rc::Rc<dyn Fn(&App) -> SharedString>>,
    /// a new number per tooltip, so each one plays its enter animation
    serial: usize,
    /// (lane features) a dialog, menu or card was already up when the
    /// tooltip came: it stays. One that opens later (the tooltip's own
    /// button opened it) hides the tooltip, as on the web.
    born_over: bool,
    /// (lane tall) the anchor's own box, read at each paint: the tooltip
    /// sits above the whole control instead of above the pointer, so it
    /// never covers the control (or the menu it opens under the pointer)
    anchor: Option<std::rc::Rc<dyn Fn() -> Option<gpui::Bounds<gpui::Pixels>>>>,
}

thread_local! {
    /// (lane features) where the pointer was when the last dialog opened
    static OPENED_AT: std::cell::Cell<Option<gpui::Point<gpui::Pixels>>> =
        const { std::cell::Cell::new(None) };
}

/// (lane features) a dialog opens: a tooltip that comes up later at the same
/// spot (the pointer still on the button that opened it) stays hidden.
pub fn note_overlay(window: &Window) {
    OPENED_AT.with(|c| c.set(Some(window.mouse_position())));
}

/// (lane features) a dialog, a context menu or a profile card is up.
fn overlay_up(window: &mut Window, cx: &mut App) -> bool {
    use gpui_component::WindowExt as _;
    window.has_active_dialog(cx) || crate::host::overlay_open(cx)
}

/// `offset(5)`: the gap between the tooltip and its anchor.
pub const TIP_GAP: f32 = 5.;
/// Half the height of the band taken as the anchor around the pointer.
const ANCHOR_HALF: f32 = 12.;
/// (lane tall) The room a one-line tooltip needs above its anchor (its
/// 34 px, the gap and the window margin).
const TIP_ROOM: f32 = 48.;

static SERIAL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

impl Render for Tooltip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        if overlay_up(window, cx)
            && (self.anchor.is_some()
                || !self.born_over
                || OPENED_AT.with(|c| c.get()) == Some(window.mouse_position()))
        {
            return div().size_0();
        }
        if let Some(live) = self.live.as_ref() {
            self.text = live(cx);
        }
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
        // (lane tall) with the anchor's box: centred above it, or below it
        // when there is no room above (never on it)
        let own = self.anchor.as_ref().and_then(|a| a());
        let (band, above) = match own {
            Some(b) => (b, b.origin.y > px(TIP_ROOM)),
            None => (band, true),
        };
        let (attach, anchor, gap) = if above {
            (
                gpui::Anchor::TopCenter,
                gpui::Anchor::BottomCenter,
                -TIP_GAP,
            )
        } else {
            (gpui::Anchor::BottomCenter, gpui::Anchor::TopCenter, TIP_GAP)
        };
        div().size_0().child(
            gpui::anchored()
                .attach(band, attach)
                .anchor(anchor)
                .offset(gpui::point(px(0.), px(gap)))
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
    move |window, cx| {
        let serial = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let born_over = overlay_up(window, cx);
        cx.new(|_| Tooltip {
            text: text.clone(),
            live: None,
            serial,
            born_over,
            anchor: None,
        })
        .into()
    }
}

/// (lane tall) [`tooltip`] placed by the control's own box (`anchor`, the
/// bounds it was painted at) rather than by the pointer: above the whole
/// control, below it at the window's top, and hidden while a menu or
/// dialog is up, so it never covers the control or the menu it opens.
pub fn tooltip_at(
    text: impl Into<SharedString>,
    anchor: impl Fn() -> Option<gpui::Bounds<gpui::Pixels>> + 'static,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text: SharedString = text.into();
    let anchor: std::rc::Rc<dyn Fn() -> Option<gpui::Bounds<gpui::Pixels>>> =
        std::rc::Rc::new(anchor);
    move |window, cx| {
        let serial = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let born_over = overlay_up(window, cx);
        let anchor = Some(anchor.clone());
        cx.new(|_| Tooltip {
            text: text.clone(),
            live: None,
            serial,
            born_over,
            anchor,
        })
        .into()
    }
}

/// (lane media) [`tooltip`] whose words follow a state: `text` is read
/// again whenever the tooltip paints.
pub fn tooltip_live(
    text: impl Fn(&App) -> SharedString + 'static,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text: std::rc::Rc<dyn Fn(&App) -> SharedString> = std::rc::Rc::new(text);
    move |window, cx| {
        let serial = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let first = text(cx);
        let live = Some(text.clone());
        let born_over = overlay_up(window, cx);
        cx.new(|_| Tooltip {
            text: first,
            live,
            serial,
            born_over,
            anchor: None,
        })
        .into()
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
        // glass, not a black slab (Maher, 2026-12-16): the sheet lets what
        // is under it show through a little; the border and the lift keep
        // its edge, the words stay readable on any background
        .bg(zrzur_design::tokens::Paint::vertical(
            t.popover_bg.top.opacity(0.82),
            t.popover_bg.bottom.opacity(0.74),
        ))
        .border_1()
        .border_color(t.popover_border)
        .shadow(t.popover_lift())
        .child(tip_text(&text.into()))
}

/// (lane kit) A tooltip's words: in a left-to-right interface a name with
/// Arabic in it ("Native زرزور") takes the direction of its own first
/// letter, like the web's dir="auto"; in Arabic the sentence order stays.
fn tip_text(s: &SharedString) -> gpui::AnyElement {
    if crate::is_rtl() {
        // (lane giftupd) a long or mixed Arabic tip wraps in reading order
        // (the update tip came out with its lines swapped)
        crate::dir_text::says(s.as_ref())
    } else {
        crate::dir_text::auto_one(s.as_ref())
    }
}
