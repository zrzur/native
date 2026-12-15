//! (lane pagesx) The start screen, ported from
//! `components/ui/components/design/LoadingScreen.tsx`: the approved B mark
//! glides (`assets/web/loader-glide.svg`: 2400 ms, translateX ±12 and
//! rotate ±2deg on cubic-bezier(.45,0,.25,1), still under reduced motion)
//! in a 72 px box at the centre; after `TROUBLESHOOTING_DELAY` one quiet
//! line under the logo says Zrzur is reconnecting. The status API probe is
//! off on the web (`STATUS_API_URL` is empty), so no incident notice.

use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, App, FontWeight, Hsla, IntoElement, ParentElement, Styled, Transformation, div,
    point, px, radians, svg,
};
use gpui_component::v_flex;
use zrzur_i18n::t;

use crate::ui::kit::motion;

/// How long to wait before the quiet line shows (ms)
const TROUBLESHOOTING_DELAY: u64 = 6_000;
/// The spinner box (`Spinner`: 72 x 72)
const BOX: f32 = 72.;
/// loader-glide.svg's viewBox is -24 -24 304 304 around the 256 mark
const SCALE: f32 = BOX / 304.;

/// The start screen; `bg` is the page behind it, `muted` the quiet line.
pub fn loading_screen(bg: Hsla, muted: Hsla, cx: &App) -> impl IntoElement {
    let still = motion::reduced(cx);
    let ease = motion::cubic_bezier(0.45, 0., 0.25, 1.);
    let mark = svg()
        .path("frame/mark-white.svg")
        .size(px(256. * SCALE))
        .text_color(gpui::white());
    let mark = if still {
        mark.into_any_element()
    } else {
        mark.with_animation(
            "loading-glide",
            Animation::new(Duration::from_millis(2400)).repeat(),
            move |el, d| {
                // keyframes 0%,100% → -1, 50% → +1, the curve on each half
                let pos = if d < 0.5 { -1. + 2. * ease(d * 2.) } else { 1. - 2. * ease((d - 0.5) * 2.) };
                el.with_transformation(
                    Transformation::translate(point(px(12. * SCALE * pos), px(0.)))
                        .with_rotation(radians((2. * pos).to_radians())),
                )
            },
        )
        .into_any_element()
    };

    div()
        .relative()
        .flex()
        .flex_1()
        .size_full()
        .min_h_0()
        .items_center()
        .justify_center()
        .bg(bg)
        .child(
            div()
                .flex_none()
                .size(px(BOX))
                .flex()
                .items_center()
                .justify_center()
                .child(mark),
        )
        // `Quiet`: absolute at calc(50% + 52px), 14 px / 500, centred
        .child(
            v_flex()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .items_center()
                .justify_center()
                .child(
                    div()
                        // a centred block of 124 + 20 puts the line's top 52 px below the middle
                        .mt(px(124.))
                        .h(px(20.))
                        .line_height(px(20.))
                        .w_full()
                        .text_center()
                        .text_size(px(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(muted)
                        .child(t("Zrzur is reconnecting…").into_owned())
                        .with_animation(
                            "loading-quiet",
                            Animation::new(Duration::from_millis(TROUBLESHOOTING_DELAY)),
                            |el, d| el.opacity(if d >= 1. { 1. } else { 0. }),
                        ),
                ),
        )
}
