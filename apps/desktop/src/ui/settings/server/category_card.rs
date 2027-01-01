//! (lane setx) `settings/category/CategoryCard.tsx`: the top of a
//! category's settings sidebar: the lock (private category) or folder
//! glyph, the category's name and "Category settings".

use gpui::{FontWeight, IntoElement, ParentElement, Styled, div, px};
use gpui_component::{Icon, v_flex};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use super::channel::{find_category, visibility};
use super::layout;
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::settings::parts::{hrow, text};

/// The card, or `None` when `id` is no category (then the channel card).
pub fn card(s: &AppState, p: &Palette, id: &str) -> Option<gpui::AnyElement> {
    let (server, category) = find_category(s, id)?;
    let private = visibility::is_private(s, server, &visibility::category_overrides(category));
    let glyph = div()
        .flex_none()
        .size(px(36.))
        .flex()
        .items_center()
        .justify_center()
        .text_color(p.fg_secondary)
        .child(Icon::new(if private { L::Lock } else { L::Folder }).size(px(20.)));
    Some(
        hrow()
            .min_h(px(56.))
            .p(px(8.))
            .mb(px(4.))
            .gap(px(10.))
            .items_center()
            .child(glyph)
            .child(
                v_flex()
                    .min_w_0()
                    .child(layout::start(
                        crate::ui::settings::parts::text_one(
                            category.title.clone(),
                            14.,
                            18.,
                            FontWeight::SEMIBOLD,
                            p.fg_primary,
                        )
                        .truncate(),
                    ))
                    .child(layout::start(text(
                        t("Category settings").into_owned(),
                        12.,
                        16.,
                        FontWeight::MEDIUM,
                        p.fg_muted,
                    ))),
            )
            .into_any_element(),
    )
}
