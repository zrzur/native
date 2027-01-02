//! A creator's designs on their profile: "Their creations"
//! (`CommunityCreations.tsx`, `GET /community/creators/{id}/designs`) and
//! "Wearing" (`ProfileWearing.tsx`: the nameplate, decoration, frame,
//! effect and name style they have on), as rows of equal tiles
//! (`ProfileTiles.tsx`) that open the design's page. Both show only when
//! the profile says the person is a creator.

use std::collections::HashMap;

use gpui::{
    Context, Entity, FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::sections::{row, section};
use super::tone;
use super::worn::art;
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
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// `communityStillUrl`: one still frame of a community picture.
fn still(s: &AppState, file: Option<&str>) -> Option<String> {
    let file = file.filter(|f| safe_id(f))?;
    let base = s.config.as_ref()?.files_url()?;
    Some(format!("{}/decorations/{file}", base.trim_end_matches('/')))
}

/// The ids of the `c:<id>` designs a style wears
fn worn_ids(style: &v0::UserStyle) -> Vec<String> {
    [
        &style.nameplate,
        &style.decoration,
        &style.profile_frame,
        &style.effect,
    ]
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
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let a = api.clone();
    let creator = user.id.clone();
    cx.spawn_in(window, async move |this, cx| {
        let result = crate::runtime::run(async move { a.creator_designs(&creator).await }).await;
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
        let item = id.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = crate::runtime::run(async move { a.community_item(&item).await }).await;
            let name = match result {
                Ok(Ok(v)) => v
                    .get("item")
                    .and_then(|i| i.get("name"))
                    .and_then(|n| n.as_str())
                    .map(str::to_owned),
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
    /// a wide design (a nameplate) at its real shape: a row of its own,
    /// above the square ones, once all are shown
    wide: Option<gpui::AnyElement>,
}

/// The square a worn design is drawn in (`Stage`, aspect 1:1)
const STAGE: f32 = 96.;

/// `ProfileTilesMore`: "Show more" / "Show less"
fn more(
    id: &'static str,
    open: bool,
    on: impl Fn(&mut gpui::App) + 'static,
) -> gpui::Stateful<gpui::Div> {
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
    let mut grid = v_flex().gap(px(8.));
    // all shown: the wide ones first, one under the other at the full width
    let shown: Vec<Tile> = if all {
        let (wide, square): (Vec<Tile>, Vec<Tile>) =
            list.into_iter().partition(|t| t.wide.is_some());
        for tile in wide {
            let (st, path) = (state.clone(), tile.path.clone());
            grid = grid.child(
                v_flex()
                    .id(SharedString::from(format!("design-wide-{}", tile.key)))
                    .w_full()
                    .gap(px(6.))
                    .p(px(8.))
                    .rounded(px(10.))
                    // (lane profile) `itemBox`: the chip's tint and its line
                    .border_1()
                    .border_color(tone::border_subtle())
                    .bg(tone::bg_raised())
                    .cursor_pointer()
                    .hover(|d| d.bg(tone::nav_hover()))
                    .on_click(move |_, window, cx| {
                        super::close_shown(window, cx);
                        let path = path.clone();
                        st.update(cx, |s, cx| s.navigate(Route::Designs { path }, cx));
                    })
                    .children(tile.wide)
                    .child(
                        row()
                            .gap(px(6.))
                            .text_size(px(12.))
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tone::fg_primary())
                                    .child(tile.name),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_color(tone::fg_muted())
                                    .child(tile.note),
                            ),
                    ),
            );
        }
        square
    } else {
        list.into_iter().take(ROW).collect()
    };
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
                    .on_hover(super::worn::track_hover(hover_key(&tile.key)))
                    .flex_1()
                    .min_w(px(0.))
                    .items_center()
                    .gap(px(6.))
                    .p(px(8.))
                    .rounded(px(10.))
                    // (lane profile) `itemBox`: the chip's tint and its line
                    .border_1()
                    .border_color(tone::border_subtle())
                    .bg(tone::bg_raised())
                    .cursor_pointer()
                    .hover(|d| d.bg(tone::nav_hover()))
                    .on_click(move |_, window, cx| {
                        super::close_shown(window, cx);
                        let path = path.clone();
                        st.update(cx, |s, cx| s.navigate(Route::Designs { path }, cx));
                    })
                    .child(
                        div()
                            .w_full()
                            .h(px(STAGE))
                            .flex()
                            .items_center()
                            .justify_center()
                            .children(tile.picture),
                    )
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
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_center()
                            .text_size(px(12.))
                            .text_color(tone::fg_muted())
                            .child(tile.note),
                    ),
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

fn picture(url: Option<String>, moving: bool) -> Option<gpui::AnyElement> {
    url.map(|u| {
        art(&u, STAGE, STAGE, ObjectFit::Contain, moving)
            .size_full()
            .into_any_element()
    })
}

/// The pointer rests on the tile `key`: its design plays
fn plays(key: &str, cx: &gpui::App) -> bool {
    super::looks::motion(cx) && super::worn::hovered(&hover_key(key))
}

fn hover_key(key: &str) -> SharedString {
    SharedString::from(format!("design-tile:{key}"))
}

/// The section's title with its "Show more" at the end.
fn titled(title: String, action: Option<gpui::Stateful<gpui::Div>>) -> gpui::Div {
    section(None).child(
        row()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tone::fg_muted())
                    .child(title),
            )
            .children(action),
    )
}

/// "Their creations", "Your creations" on your own
pub fn creations(
    state: &Entity<AppState>,
    s: &AppState,
    d: &Designs,
    mine: bool,
    cx: &gpui::App,
    toggle: impl Fn(&mut gpui::App) + 'static,
) -> Option<gpui::Div> {
    if d.creations.is_empty() {
        return None;
    }
    let list: Vec<Tile> = d
        .creations
        .iter()
        .filter_map(|item| {
            let id = item.get("_id")?.as_str()?.to_owned();
            let file = item
                .get("file")
                .and_then(|f| f.get("_id"))
                .and_then(|f| f.as_str());
            Some(Tile {
                key: id.clone(),
                name: item
                    .get("name")
                    .and_then(|n| n.as_str())
                    .unwrap_or("")
                    .to_owned(),
                note: t("Free").into_owned(),
                picture: picture(still(s, file), plays(&id, cx)),
                path: vec![id],
                wide: None,
            })
        })
        .collect();
    let action = (list.len() > ROW).then(|| more("creations-more", d.all_creations, toggle));
    Some(
        titled(
            if mine {
                t("Your creations")
            } else {
                t("Their creations")
            }
            .into_owned(),
            action,
        )
        .child(tiles(state, list, d.all_creations)),
    )
}

/// "Wearing"
pub fn wearing(
    state: &Entity<AppState>,
    s: &AppState,
    user: &v0::User,
    d: &Designs,
    p: &crate::theme::Palette,
    cx: &gpui::App,
    toggle: impl Fn(&mut gpui::App) + 'static,
) -> Option<gpui::Div> {
    let style = user.style.as_ref()?;
    let name_of = |r: &str| {
        r.strip_prefix("c:")
            .and_then(|id| d.names.get(id).cloned())
            .unwrap_or_default()
    };
    let path_of = |r: &str, fallback: &str| match r.strip_prefix("c:").filter(|id| safe_id(id)) {
        Some(id) => vec![id.to_owned()],
        None => vec![fallback.to_owned()],
    };
    let named = |r: &str, label: &str| {
        let n = name_of(r);
        if !n.is_empty() {
            n
        } else if r.starts_with("c:") {
            t(label).into_owned()
        } else {
            t("None").into_owned()
        }
    };
    let base = s
        .config
        .as_ref()
        .and_then(|c| c.files_url())
        .map(|b| b.trim_end_matches('/').to_owned());
    let effect_still = |file: Option<&str>| {
        Some(format!(
            "{}/effects/{}",
            base.clone()?,
            file.filter(|f| safe_id(f))?
        ))
    };
    let shown = user
        .display_name
        .clone()
        .unwrap_or_else(|| user.username.clone());
    let face = crate::ui::avatar::user_avatar(s, &user.id, None);
    let p = *p;
    let theme = tone::current();
    let mut list: Vec<Tile> = Vec::new();
    if let Some(r) = &style.nameplate {
        let plate = still(s, style.nameplate_file.as_deref());
        // `WornPlate`: their avatar and name on the plate's art (448 × 84)
        let wide = gpui::div()
            .relative()
            .w_full()
            .h(px(64.))
            .rounded(px(10.))
            .overflow_hidden()
            .when_some(plate.clone(), |d, u| {
                d.child(
                    art(&u, 448., 64., ObjectFit::Cover, plays("nameplate", cx))
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                )
            })
            .child(
                row()
                    .size_full()
                    .px(px(12.))
                    .gap(px(12.))
                    .items_center()
                    .child(crate::ui::avatar::avatar(face.clone(), 40., &p, None))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(gpui::white())
                            .child(shown.clone()),
                    ),
            )
            .into_any_element();
        list.push(Tile {
            key: "nameplate".into(),
            name: named(r, "Community nameplate"),
            note: t("Nameplate").into_owned(),
            picture: picture(plate, plays("nameplate", cx)),
            path: path_of(r, "nameplates"),
            wide: Some(wide),
        });
    }
    if let Some(r) = &style.decoration {
        // `WornDecoration`: on their own avatar, the art 1.5 times it
        let deco = still(s, style.decoration_file.as_deref());
        let size = 56.;
        list.push(Tile {
            key: "decoration".into(),
            name: named(r, "Community decoration"),
            note: t("Decoration").into_owned(),
            picture: Some(
                div()
                    .relative()
                    .size(px(size * 1.5))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(crate::ui::avatar::avatar(face.clone(), size, &p, None))
                    .when_some(deco, |d, u| {
                        d.child(
                            art(
                                &u,
                                size * 1.5,
                                size * 1.5,
                                ObjectFit::Contain,
                                plays("decoration", cx),
                            )
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full(),
                        )
                    })
                    .into_any_element(),
            ),
            path: path_of(r, "decorations"),
            wide: None,
        });
    }
    if let Some(r) = &style.profile_frame {
        // `WornFrame`: the frame round a small copy of their card, the whole
        // of it fitted to the square (the template: 400 × 510, the card at
        // 30,70 and 340 × 400)
        let frame = still(s, style.profile_frame_file.as_deref());
        let (fh, fw) = (STAGE, STAGE * 400. / 510.);
        let (cw, ch) = (fw * 340. / 400., fh * 400. / 510.);
        let (cx0, cy0) = ((STAGE - fw) / 2. + fw * 30. / 400., fh * 70. / 510.);
        let band = theme.as_ref().map_or(p.accent, |th| th.top);
        let mini = v_flex()
            .absolute()
            .left(px(cx0))
            .top(px(cy0))
            .w(px(cw))
            .h(px(ch))
            .rounded(px(6.))
            .overflow_hidden()
            .bg(tone::bg_raised())
            .child(div().w_full().h(px(ch * 0.3)).bg(band))
            .child(
                div()
                    .ml(px(6.))
                    .mt(px(-10.))
                    .child(crate::ui::avatar::avatar(face.clone(), 20., &p, None)),
            )
            .child(
                div()
                    .mx(px(6.))
                    .mt(px(4.))
                    .truncate()
                    .text_size(px(8.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(tone::fg_primary())
                    .child(shown.clone()),
            )
            .child(
                div()
                    .mx(px(6.))
                    .mt(px(4.))
                    .h(px(4.))
                    .w(px(cw * 0.6))
                    .rounded(px(2.))
                    .bg(tone::fg_muted().opacity(0.3)),
            )
            .child(
                div()
                    .mx(px(6.))
                    .mt(px(3.))
                    .h(px(4.))
                    .w(px(cw * 0.35))
                    .rounded(px(2.))
                    .bg(tone::fg_muted().opacity(0.3)),
            );
        list.push(Tile {
            key: "frame".into(),
            name: named(r, "Community frame"),
            note: t("Profile frame").into_owned(),
            picture: Some(
                div()
                    .relative()
                    .size(px(STAGE))
                    .child(mini)
                    .when_some(frame, |d, u| {
                        d.child(
                            art(&u, STAGE, STAGE, ObjectFit::Contain, plays("frame", cx))
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full(),
                        )
                    })
                    .into_any_element(),
            ),
            path: path_of(r, "frames"),
            wide: None,
        });
    }
    if let Some(r) = &style.effect {
        // `WornEffect` at rest: its still, in a window onto the card
        let pic = effect_still(style.effect_file.as_deref()).map(|u| {
            div()
                .size(px(STAGE))
                .rounded(px(6.))
                .overflow_hidden()
                .bg(tone::bg_raised())
                .child(art(&u, STAGE, STAGE, ObjectFit::Cover, plays("effect", cx)).size_full())
                .into_any_element()
        });
        list.push(Tile {
            key: "effect".into(),
            name: if r.starts_with("c:") {
                named(r, "Community effect")
            } else {
                t("No effect").into_owned()
            },
            note: t("Effect").into_owned(),
            picture: pic,
            path: path_of(r, "effects"),
            wide: None,
        });
    }
    // `wearsNameStyle`: a font, an effect or colours of their own
    let font = style.name_font.clone().filter(|f| f != "default");
    if font.is_some()
        || style.name_effect.as_deref().is_some_and(|e| !e.is_empty())
        || !style.name_colour.is_empty()
    {
        let inks: Vec<gpui::Hsla> = style
            .name_colour
            .iter()
            .filter_map(|c| crate::ui::chat::css_colour(c))
            .collect();
        let weight = font
            .as_deref()
            .and_then(|f| {
                crate::ui::pages::designs::data::NAME_FONTS
                    .iter()
                    .find(|(id, _)| *id == f)
            })
            .map_or(FontWeight::BOLD, |(_, w)| FontWeight(*w as f32));
        list.push(Tile {
            key: "name".into(),
            name: match &font {
                Some(f) => crate::ui::pages::designs::data::font_label(f),
                None if !style.name_colour.is_empty() => t("Colours").into_owned(),
                None => crate::ui::pages::designs::data::font_label("default"),
            },
            note: t("Name style").into_owned(),
            picture: Some(
                div()
                    .max_w_full()
                    .flex()
                    .child(super::name_style::styled_name(
                        shown.clone(),
                        super::name_style::NameLook {
                            chosen: inks.clone(),
                            inks,
                            plate: tone::current().is_some(),
                            ..super::name_style::NameLook::of(Some(style), true)
                        },
                        20.,
                        26.,
                        weight,
                        tone::fg_primary(),
                    ))
                    .into_any_element(),
            ),
            path: vec![if font.is_some() { "name" } else { "colours" }.to_owned()],
            wide: None,
        });
    }
    if list.is_empty() {
        return None;
    }
    let action = (list.len() > ROW).then(|| more("wearing-more", d.all_wearing, toggle));
    Some(titled(t("Wearing").into_owned(), action).child(tiles(state, list, d.all_wearing)))
}
