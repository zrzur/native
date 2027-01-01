//! `DesignsStrip` (Designs.tsx): "New from creators" at the end of Home, six
//! community decorations on your own avatar, each a still until the pointer
//! rests on it. It shows nothing until there is one.

use std::rc::Rc;

use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_i18n::t;

use super::super::super::home_kit::{self as kit, hrow, tok};
use super::data::{self, s};
use crate::state::{AppState, Route};

/// `communityApi.list(client, "decorations", { limit: 6 })`
pub async fn load(api: zrzur_core::Api) -> Result<Value, zrzur_core::ApiError> {
    api.community_list("decorations", "", false, 0, 6).await
}

/// The section, or nothing while there is no design. `playing` is the
/// design the pointer rests on; `set_playing` is told of each design the
/// pointer comes to or leaves.
pub fn strip(
    state: &Entity<AppState>,
    page: &Value,
    playing: Option<&str>,
    set_playing: Rc<dyn Fn(&str, bool, &mut App)>,
    cx: &App,
) -> Option<AnyElement> {
    let items = page
        .get("items")
        .and_then(Value::as_array)
        .filter(|i| !i.is_empty())?;
    let creators = page.get("creators").and_then(Value::as_array);
    let s_ = state.read(cx);
    let me = s_.store.me.clone().unwrap_or_default();
    let avatar_url = crate::ui::avatar::user_avatar(s_, &me, None);
    let p = crate::ui::colors(cx);
    let motion = crate::ui::profile::looks::motion(cx);
    let files = s_
        .config
        .as_ref()
        .and_then(|c| c.files_url())
        .map(|b| b.trim_end_matches('/').to_owned());

    // `StripHead`: 15/24 600, "All designs" 13/600 in accent
    let go = state.clone();
    let head = hrow()
        .min_h(px(24.))
        .gap(px(12.))
        .items_center()
        .justify_between()
        .child(
            kit::start(div())
                .text_size(px(15.))
                .line_height(px(24.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_primary())
                .child(t("New from creators").into_owned()),
        )
        .child(
            div()
                .id("home-designs-all")
                .min_h(px(24.))
                .flex()
                .items_center()
                .cursor_pointer()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::accent_text())
                .hover(|d| d.underline())
                .on_click(move |_, _, cx| {
                    go.update(cx, |s, cx| s.navigate(Route::Designs { path: vec![] }, cx))
                })
                .child(t("All designs").into_owned()),
        );

    // `Strip`: repeat(auto-fill, minmax(112px, 1fr)), 8 apart
    let mut grid = div()
        .w_full()
        .flex()
        .flex_wrap()
        .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
        .gap(px(8.));
    for item in items.iter().take(6) {
        let id = s(item, "_id").to_owned();
        let name = s(item, "name").to_owned();
        let maker = data::creator_name(
            creators.and_then(|c| c.iter().find(|c| s(c, "_id") == s(item, "creator_id"))),
        );
        let file = item
            .get("file")
            .and_then(|f| f.get("_id").and_then(Value::as_str).or_else(|| f.as_str()))
            .unwrap_or("")
            .to_owned();
        let moving = motion && playing == Some(id.as_str());
        let art = files
            .as_ref()
            .filter(|_| !file.is_empty())
            .map(|b| format!("{b}/decorations/{file}"));
        let go = state.clone();
        let (enter, leave) = (set_playing.clone(), id.clone());
        grid = grid.child(
            v_flex()
                .id(SharedString::from(format!("home-design-{id}")))
                .flex_grow(1.)
                .flex_basis(px(112.))
                .min_w(px(112.))
                .max_w(px(220.))
                .items_center()
                .gap(px(4.))
                .p(px(12.))
                .rounded(px(crate::ui::kit::shape::card()))
                .border_1()
                .border_color(tok::border_subtle())
                .bg(tok::bg_raised())
                .text_color(tok::fg_primary())
                .cursor_pointer()
                .hover(|d| d.border_color(tok::border_strong()))
                .active(|d| d.bg(tok::nav_selected()))
                .on_hover(move |on: &bool, _, cx| enter(&leave, *on, cx))
                .on_click(move |_, _, cx| {
                    go.update(cx, |s, cx| {
                        s.navigate(
                            Route::Designs {
                                path: vec!["decorations".into()],
                            },
                            cx,
                        )
                    })
                })
                // `Preview` size 48: the art 1.5x the avatar, room kept for all of it
                .child(
                    div()
                        .m(px(12.))
                        .relative()
                        .size(px(48.))
                        .child(crate::ui::avatar::avatar(avatar_url.clone(), 48., &p, None))
                        .children(art.map(|u| {
                            crate::ui::profile::worn::art(&u, 72., 72., ObjectFit::Contain, moving)
                                .absolute()
                                .top(px(-12.))
                                .left(px(-12.))
                                .size(px(72.))
                        })),
                )
                .child(
                    kit::auto_dir(&name)
                        .max_w_full()
                        .truncate()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(
                    kit::auto_dir(&maker)
                        .max_w_full()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(tok::fg_muted()),
                ),
        );
    }
    Some(
        v_flex()
            .w_full()
            .gap(px(12.))
            .child(head)
            .child(grid)
            .into_any_element(),
    )
}
