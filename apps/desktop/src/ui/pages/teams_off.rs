//! (lane pagesx) `components/app/interface/teams/TeamsRoutes.tsx`: the
//! routes themselves are `Route::Teams` and the team pages in `ui/teams.rs`;
//! this is `TeamsOff`, shown when the instance turns teams off
//! (`features.teams`).

use gpui::{AnyElement, App, Entity, FontWeight, IntoElement, ParentElement, Styled, div, px};
use gpui_component::v_flex;
use zrzur_i18n::t;

use crate::state::AppState;
use crate::ui::home_kit::{self as kit, hrow, icon, tok};

/// `teamsAvailable`: the instance says `features.teams: true`.
pub fn teams_available(state: &Entity<AppState>, cx: &App) -> bool {
    state
        .read(cx)
        .config
        .as_ref()
        .is_none_or(|c| c.feature("teams"))
}

/// `TeamsOff`: the page header and one quiet line.
pub fn teams_off() -> AnyElement {
    let header = kit::page_header("users-three").child(
        div()
            .text_size(px(18.))
            .font_weight(FontWeight::SEMIBOLD)
            .truncate()
            .child(t("Teams").into_owned()),
    );
    // `Empty`: 14/20 secondary, the mark muted
    let empty = hrow()
        .items_center()
        .gap(px(8.))
        .text_size(px(14.))
        .line_height(px(20.))
        .text_color(tok::fg_secondary())
        .child(icon("users-three", 20., tok::fg_muted()))
        .child(t("Teams aren't available here.").into_owned());
    v_flex()
        .size_full()
        .child(header)
        .child(
            v_flex()
                .flex_1()
                .w_full()
                .max_w(px(1008.))
                .mx_auto()
                .p(px(24.))
                .gap(px(20.))
                .child(empty),
        )
        .into_any_element()
}
