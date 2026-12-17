//! (lane profile, Maher 2026-12-15) The profile's glass, with the web's own
//! values (`profileTheme.ts`, `ProfileBanner.tsx`, `ProfileActions.tsx`,
//! `ProfileCard.tsx`):
//!
//! - the body: `linear-gradient(180deg, --profile-top, --profile-bottom)`
//!   (their theme, else the banner's colour, else the picture's);
//! - chips, fields, edge buttons, item tiles: `--profile-chip` (black 24 %
//!   over the gradient) with a 1 px `--profile-line` (ink 12 %) — `tone`;
//! - the corner buttons: the web's dark glass (black 42 %, a 1 px white
//!   18 % edge, radius 10); the status bubble (Maher 2026-12-18) clear glass
//!   tinted by the profile's colour, see [`status_bubble`];
//! - lines between sections: `--profile-line`, faded out at both ends
//!   ([`hairline`], beyond the web);
//! - (beyond the web, Maher) anything floating out of a profile (badge and
//!   button tooltips, the "..." menu) is the same tinted glass, solid:
//!   `--z-btn-tonal-bg` (the chip's tint made solid), ink-12 % edge, the
//!   profile's inks ([`float_look`]).

use gpui::{
    App, BoxShadow, Hsla, IntoElement, ParentElement, Rgba, Styled, Window, div, linear_color_stop, linear_gradient, point,
    prelude::FluentBuilder, px,
};
use gpui::{InteractiveElement, StatefulInteractiveElement};
use gpui_component::h_flex;

use super::tone;

/// A 1 px `--profile-line` that fades out at both ends
pub fn hairline(line: Hsla) -> gpui::Div {
    let clear = line.opacity(0.);
    h_flex() // ltr-ok: the line is the same both ways
        .w_full()
        .h(px(1.))
        .flex_none()
        .child(div().flex_1().h_full().bg(linear_gradient(90., linear_color_stop(clear, 0.), linear_color_stop(line, 0.6))))
        .child(div().flex_1().h_full().bg(linear_gradient(90., linear_color_stop(line, 0.4), linear_color_stop(clear, 1.))))
}

/// `cornerButton`: white on the web's dark glass, a rounded square
pub fn corner_button(id: &'static str, icon: &'static str, tip: String) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .size(px(32.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(10.))
        .border_1()
        .border_color(gpui::white().opacity(0.18))
        .bg(gpui::black().opacity(0.42))
        .hover(|d| d.bg(gpui::black().opacity(0.58)))
        .active(|d| d.bg(gpui::black().opacity(0.70)))
        .cursor_pointer()
        .tooltip(tooltip(tip))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(crate::ui::menus::icons::icon(icon, 18., gpui::white()))
}

/// `Bubble`: the custom status across the banner's edge, as wide as its
/// words (`width: fit-content`), one line with "…".
/// (Maher 2026-12-18) Glass, not the dark disc: a see-through tint of the
/// colour under it, lighter at the top like a sheen, a light edge and a
/// soft shadow, so the banner and the body show through on any colour.
/// `under` is the profile's top colour; without one, clear white glass.
pub fn status_bubble(text: String, under: Option<Hsla>, rtl: bool) -> gpui::Div {
    let (top, bottom) = match under {
        Some(c) => {
            let c: Rgba = c.into();
            // a little deeper than the colour, so white words still read
            // where the banner is pale
            let deep = |k: f32, a: f32| Hsla::from(Rgba { r: c.r * k, g: c.g * k, b: c.b * k, a });
            (deep(0.92, 0.34), deep(0.70, 0.46))
        }
        None => (gpui::white().opacity(0.16), gpui::black().opacity(0.22)),
    };
    div()
        .flex_none()
        .max_w_full()
        .min_w(px(0.))
        .mt(px(-24.))
        .py(px(4.))
        .px(px(12.))
        .rounded(px(10.))
        .border_1()
        .border_color(gpui::white().opacity(0.26))
        .bg(linear_gradient(180., linear_color_stop(top, 0.), linear_color_stop(bottom, 1.)))
        .shadow(vec![BoxShadow {
            color: gpui::black().opacity(0.18),
            offset: point(px(0.), px(2.)),
            blur_radius: px(8.),
            spread_radius: px(0.),
            inset: false,
        }, BoxShadow {
            // the glass's lit top edge
            color: gpui::white().opacity(0.16),
            offset: point(px(0.), px(1.)),
            blur_radius: px(0.),
            spread_radius: px(0.),
            inset: true,
        }])
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(gpui::white())
        .when(rtl, |d| d.text_right())
        .truncate()
        // `text-overflow: ellipsis` as a browser draws it in Arabic: the
        // logical end cut, the ellipsis on the left (GPUI's truncate cut
        // the Arabic words and left "/help ,…"); text with no Arabic stays
        // plain and is cut by `truncate`
        .child(crate::ui::dir_text::auto_one(&text))
}

/// The look of anything floating out of a themed profile
#[derive(Clone, Copy)]
pub struct FloatLook {
    pub fill: Hsla,
    pub edge: Hsla,
    pub hover: Hsla,
    pub line: Hsla,
    pub ink: Hsla,
    pub ink2: Hsla,
    pub ink3: Hsla,
}

/// The floating look of the profile drawn now: `None` outside a profile or
/// on a profile in the app's own colours (the app's own floating look)
pub fn float_look() -> Option<FloatLook> {
    let t = tone::current()?;
    Some(FloatLook {
        fill: tone::chip_solid(&t),
        edge: tone::border_subtle(),
        hover: gpui::black().opacity(0.18),
        line: tone::border_subtle(),
        ink: tone::fg_primary(),
        ink2: tone::fg_secondary(),
        ink3: tone::fg_muted(),
    })
}

/// The sheet of a floating box in that look: the tint, its edge, the
/// floating lift and a faint top light
pub fn float_sheet(look: FloatLook, radius: f32) -> gpui::Div {
    div()
        .rounded(px(radius))
        .border_1()
        .border_color(look.edge)
        .bg(look.fill)
        .text_color(look.ink)
        .shadow(vec![
            BoxShadow { color: gpui::white().opacity(0.06), offset: point(px(0.), px(1.)), blur_radius: px(0.), spread_radius: px(0.), inset: true },
            BoxShadow { color: gpui::black().opacity(0.45), offset: point(px(0.), px(12.)), blur_radius: px(14.), spread_radius: px(-8.), inset: false },
        ])
}

/// The "..." menu opened from a themed profile wears its look
pub fn menu_tint(look: Option<FloatLook>) -> Option<crate::ui::menus::look::Tint> {
    look.map(|l| crate::ui::menus::look::Tint {
        bg: l.fill,
        border: l.edge,
        line: l.line,
        hover: l.hover,
        press: gpui::black().opacity(0.26),
        ink: l.ink,
        ink2: l.ink2,
        ink3: l.ink3,
    })
}

struct GlassTip {
    text: gpui::SharedString,
    look: FloatLook,
    serial: usize,
}

static TIP_SERIAL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

impl gpui::Render for GlassTip {
    fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        // `TooltipBase`: 260 wide at most, 6/10 in, radius 10, 13/20 medium
        let card = float_sheet(self.look, 10.)
            .max_w(px(260.))
            .py(px(6.))
            .px(px(10.))
            .text_size(px(13.))
            .line_height(px(20.))
            .font_weight(gpui::FontWeight::MEDIUM)
            .child(crate::ui::dir_text::says(&self.text));
        let m = window.mouse_position();
        let band = gpui::Bounds::new(point(m.x, m.y - px(12.)), gpui::size(px(0.), px(24.)));
        div().size_0().child(
            gpui::anchored()
                .attach(band, gpui::Anchor::TopCenter)
                .anchor(gpui::Anchor::BottomCenter)
                .offset(point(px(0.), px(-crate::ui::kit::tooltip::TIP_GAP)))
                .snap_to_window_with_margin(px(8.))
                .child(crate::ui::kit::motion::enter(card, ("glass-tip", self.serial), crate::ui::kit::motion::MotionArea::Tooltips, cx)),
        )
    }
}

/// `.tooltip(..)` inside a profile: in its tinted glass; elsewhere the kit's.
pub fn tooltip(text: impl Into<gpui::SharedString>) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    let text: gpui::SharedString = text.into();
    let look = float_look();
    let kit = crate::ui::kit::tooltip::tooltip(text.clone());
    move |window, cx| match look {
        Some(look) => {
            let serial = TIP_SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            gpui::AppContext::new(cx, |_| GlassTip { text: text.clone(), look, serial }).into()
        }
        None => kit(window, cx),
    }
}
