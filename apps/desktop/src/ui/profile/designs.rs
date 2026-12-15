//! A creator's designs on their profile: "Their creations"
//! (`CommunityCreations.tsx`, `GET /community/creators/{id}/designs`) and
//! "Wearing" (`ProfileWearing.tsx`: the nameplate, decoration, frame,
//! effect and name style they have on), as rows of equal tiles
//! (`ProfileTiles.tsx`) that open the design's page. Both show only when
//! the profile says the person is a creator.

use std::collections::HashMap;

use gpui::{
    Context, Entity, FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, StyledImage, Window, div, img, px,
};
use gpui_component::{WindowExt as _, v_flex};
use serde_json::Value;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::sections::{row, section};
use super::tone;
use crate::state::{AppState, Route};

/// Tiles in a row (`tilesShown`)
const ROW: usize = 3;

#[derive(Default)]
pub struct Designs {
    /// Their published designs
    pub creations: Vec<Value>,
    /// Names of the worn designs, by id
    pub names: HashMap<String, String>,
    pub all_creations: bool,
    pub all_wearing: bool,
}

fn safe_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// `communityStillUrl`: one still frame of a community picture.
fn still(s: &AppState, file: Option<&str>) -> Option<String> {
    let file = file.filter(|f| safe_id(f))?;
    let base = s.config.as_ref()?.files_url()?;
    Some(format!("{}/decorations/{file}", base.trim_end_matches('/')))
}

/// The ids of the `c:<id>` designs a style wears
fn worn_ids(style: &v0::UserStyle) -> Vec<String> {
    [&style.nameplate, &style.decoration, &style.profile_frame, &style.effect]
        .into_iter()
        .flatten()
        .filter_map(|r| r.strip_prefix("c:"))
        .filter(|id| safe_id(id))
        .map(str::to_owned)
        .collect()
}

/// Loads their creations and the names of what they wear.
pub fn load<V: 'static>(
    state: &Entity<AppState>,
    user: &v0::User,
    window: &mut Window,
    cx: &mut Context<V>,
    get: fn(&mut V) -> &mut Designs,
) {
    let Some(api) = state.read(cx).api.clone() else { return };
    let path = format!("/community/creators/{}/designs", zrzur_core::api::seg(&user.id));
    let a = api.clone();
    cx.spawn_in(window, async move |this, cx| {
        let result = crate::runtime::run(async move { a.get::<Value>(&path).await }).await;
        if let Ok(Ok(Value::Array(list))) = result {
            let _ = this.update(cx, |view, cx| {
                get(view).creations = list;
                cx.notify();
            });
        }
    })
    .detach();
    for id in user.style.as_ref().map(worn_ids).unwrap_or_default() {
        let a = api.clone();
        let path = format!("/community/items/{}", zrzur_core::api::seg(&id));
        cx.spawn_in(window, async move |this, cx| {
            let result = crate::runtime::run(async move { a.get::<Value>(&path).await }).await;
            let name = match result {
                Ok(Ok(v)) => v.get("item").and_then(|i| i.get("name")).and_then(|n| n.as_str()).map(str::to_owned),
                _ => None,
            };
            if let Some(name) = name {
                let _ = this.update(cx, |view, cx| {
                    get(view).names.insert(id, name);
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

struct Tile {
    key: String,
    name: String,
    note: String,
    picture: Option<gpui::AnyElement>,
    path: Vec<String>,
}

/// `ProfileTilesMore`: "Show more" / "Show less"
fn more(id: &'static str, open: bool, on: impl Fn(&mut gpui::App) + 'static) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_shrink_0()
        .cursor_pointer()
        .text_size(px(12.))
        .line_height(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(tone::accent_text())
        .hover(|d| d.underline())
        .on_click(move |_, _, cx| on(cx))
        .child(if open { t("Show less") } else { t("Show more") }.into_owned())
}

/// `ProfileTiles`: rows of three equal tiles; the first row unless all.
fn tiles(state: &Entity<AppState>, list: Vec<Tile>, all: bool) -> gpui::Div {
    let shown: Vec<Tile> = if all { list } else { list.into_iter().take(ROW).collect() };
    let mut grid = v_flex().gap(px(8.));
    let mut rest = shown.into_iter().peekable();
    while rest.peek().is_some() {
        let chunk: Vec<Tile> = rest.by_ref().take(ROW).collect();
        let filled = chunk.len();
        let mut line = row().gap(px(8.));
        for tile in chunk {
            let (st, path) = (state.clone(), tile.path.clone());
            line = line.child(
                v_flex()
                    .id(SharedString::from(format!("design-tile-{}", tile.key)))
                    .flex_1()
                    .min_w(px(0.))
                    .items_center()
                    .gap(px(6.))
                    .p(px(8.))
                    .rounded(px(10.))
                    .bg(tone::bg_raised())
                    .cursor_pointer()
                    .hover(|d| d.bg(tone::nav_hover()))
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        let path = path.clone();
                        st.update(cx, |s, cx| s.navigate(Route::Designs { path }, cx));
                    })
                    .child(div().w_full().h(px(48.)).flex().items_center().justify_center().children(tile.picture))
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_center()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tone::fg_primary())
                            .child(tile.name),
                    )
                    .child(div().w_full().truncate().text_center().text_size(px(12.)).text_color(tone::fg_muted()).child(tile.note)),
            );
        }
        // a short last row keeps the tiles' size
        for _ in filled..ROW {
            line = line.child(div().flex_1());
        }
        grid = grid.child(line);
    }
    grid
}

fn picture(url: Option<String>) -> Option<gpui::AnyElement> {
    url.map(|u| img(SharedString::from(u)).size_full().object_fit(ObjectFit::Contain).into_any_element())
}

/// The section's title with its "Show more" at the end.
fn titled(title: String, action: Option<gpui::Stateful<gpui::Div>>) -> gpui::Div {
    section(None).child(
        row()
            .items_center()
            .justify_between()
            .child(div().text_size(px(12.)).line_height(px(16.)).font_weight(FontWeight::SEMIBOLD).text_color(tone::fg_muted()).child(title))
            .children(action),
    )
}

/// "Their creations"
pub fn creations(state: &Entity<AppState>, s: &AppState, d: &Designs, toggle: impl Fn(&mut gpui::App) + 'static) -> Option<gpui::Div> {
    if d.creations.is_empty() {
        return None;
    }
    let list: Vec<Tile> = d
        .creations
        .iter()
        .filter_map(|item| {
            let id = item.get("_id")?.as_str()?.to_owned();
            let file = item.get("file").and_then(|f| f.get("_id")).and_then(|f| f.as_str());
            Some(Tile {
                key: id.clone(),
                name: item.get("name").and_then(|n| n.as_str()).unwrap_or("").to_owned(),
                note: t("Free").into_owned(),
                picture: picture(still(s, file)),
                path: vec![id],
            })
        })
        .collect();
    let action = (list.len() > ROW).then(|| more("creations-more", d.all_creations, toggle));
    Some(titled(t("Their creations").into_owned(), action).child(tiles(state, list, d.all_creations)))
}

/// "Wearing"
pub fn wearing(
    state: &Entity<AppState>,
    s: &AppState,
    user: &v0::User,
    d: &Designs,
    toggle: impl Fn(&mut gpui::App) + 'static,
) -> Option<gpui::Div> {
    let style = user.style.as_ref()?;
    let name_of = |r: &str| r.strip_prefix("c:").and_then(|id| d.names.get(id).cloned()).unwrap_or_default();
    let path_of = |r: &str, fallback: &str| match r.strip_prefix("c:").filter(|id| safe_id(id)) {
        Some(id) => vec![id.to_owned()],
        None => vec![fallback.to_owned()],
    };
    let mut list: Vec<Tile> = Vec::new();
    if let Some(r) = &style.nameplate {
        list.push(Tile {
            key: "nameplate".into(),
            name: name_of(r),
            note: t("Nameplate").into_owned(),
            picture: picture(still(s, style.nameplate_file.as_deref())),
            path: path_of(r, "nameplates"),
        });
    }
    if let Some(r) = &style.decoration {
        list.push(Tile {
            key: "decoration".into(),
            name: name_of(r),
            note: t("Decoration").into_owned(),
            picture: picture(still(s, style.decoration_file.as_deref())),
            path: path_of(r, "decorations"),
        });
    }
    if let Some(r) = &style.profile_frame {
        list.push(Tile {
            key: "frame".into(),
            name: name_of(r),
            note: t("Profile frame").into_owned(),
            picture: picture(still(s, style.profile_frame_file.as_deref())),
            path: path_of(r, "frames"),
        });
    }
    if let Some(r) = &style.effect {
        list.push(Tile {
            key: "effect".into(),
            name: name_of(r),
            note: t("Effect").into_owned(),
            picture: picture(still(s, style.effect_file.as_deref())),
            path: path_of(r, "effects"),
        });
    }
    let font = style.name_font.clone().filter(|f| f != "default");
    if font.is_some() || !style.name_colour.is_empty() {
        let colour = tone::name_colour(user, tone::current().as_ref()).unwrap_or_else(tone::fg_primary);
        let shown = user.display_name.clone().unwrap_or_else(|| user.username.clone());
        list.push(Tile {
            key: "name".into(),
            name: match &font {
                Some(f) => f.clone(),
                None => t("Colours").into_owned(),
            },
            note: t("Name style").into_owned(),
            picture: Some(div().truncate().text_size(px(16.)).font_weight(FontWeight::BOLD).text_color(colour).child(shown).into_any_element()),
            path: vec![if font.is_some() { "name" } else { "colours" }.to_owned()],
        });
    }
    if list.is_empty() {
        return None;
    }
    let action = (list.len() > ROW).then(|| more("wearing-more", d.all_wearing, toggle));
    Some(titled(t("Wearing").into_owned(), action).child(tiles(state, list, d.all_wearing)))
}
