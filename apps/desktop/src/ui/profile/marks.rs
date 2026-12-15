//! Small marks other views put beside a name (`features/profiles/OfficialLabel.tsx`,
//! `ServerStatusBadges.tsx`, `badges/BadgeMark.tsx` `BadgeTag`).

use gpui::{AnyElement, FontWeight, IntoElement, ParentElement, Styled, div, px};
use gpui_component::h_flex;
use zrzur_i18n::t;

use super::badges;
use crate::ui::menus::icons;

/// `BadgeTag`: a 20 px pill on the button surface (`--z-btn-surface-bg`, its
/// border), primary text 12/600, 4 px apart and in from the sides
fn badge_tag(icon: &'static str, label: String) -> gpui::Div {
    let fg = crate::ui::frame::tok::fg_primary();
    crate::ui::kit::hrow()
        .flex_shrink_0()
        .items_center()
        .gap(px(4.))
        .h(px(20.))
        .px(px(4.))
        .rounded(px(8.))
        .bg(gpui::linear_gradient(
            180.,
            gpui::linear_color_stop(crate::ui::frame::tok::current().btn_surface_bg.top, 0.),
            gpui::linear_color_stop(crate::ui::frame::tok::current().btn_surface_bg.bottom, 1.),
        ))
        .border_1()
        .border_color(crate::ui::settings::parts::btn_border())
        .text_color(fg)
        .text_size(px(12.))
        .line_height(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(icons::icon(icon, 12., fg))
        .child(div().child(label))
}

/// `OfficialLabel`: marks an official account next to its name (messages,
/// the conversation header)
pub fn official_label() -> AnyElement {
    badge_tag("shield-check", t("Official").into_owned()).into_any_element()
}

/// `ServerStatusBadges`: Official (flag 1) and Verified (flag 2), the
/// server's trusted flags only
pub fn server_status_badges(flags: u32, size: f32, key: &str) -> Option<AnyElement> {
    let mut ids = vec![];
    if flags & 1 != 0 {
        ids.push("server_official");
    }
    if flags & 2 != 0 {
        ids.push("server_verified");
    }
    if ids.is_empty() {
        return None;
    }
    Some(crate::ui::kit::hrow().flex_none().gap(px(4.)).children(ids.into_iter().filter_map(|id| badges::mark(id, size, key))).into_any_element())
}
