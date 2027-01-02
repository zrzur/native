//! (lane designs) `src/interface/designs/Wall.tsx` `Wall`, `DesignTile`,
//! `Caption`, `PaintBand`, `MoodTile`, `WallHolders` and `pack.ts`
//! `packWall`: the wall of designs as the web draws it.
//!
//! The web's grid: lanes of three columns, as many as the wall's own width
//! holds (1 under 440, 2 under 700, 3 under 940, 4 under 1500, else 5), an
//! 8 px gap; every tile one lane wide, a giant decoration two (one below
//! 700), the colour band the whole width. `packWall` puts each piece where
//! the wall is lowest (a band waits until the lanes under it are level). The
//! tiles here have their sizes worked out from the lane's width, so the
//! wall is placed once per frame without measuring.
//!
//! Not drawn the web's way yet: the 1.05 scale of a tile's art on hover
//! (GPUI has no transform for a box), the effect playing on hover (its still
//! shows), and a look's whole profile card (a smaller card in its colours).

use crate::ui::side::Side as _;
use gpui::{
    AnyElement, App, Context, FontWeight, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, StyledImage, div, img,
    prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use serde_json::{Value, json};
use zrzur_i18n::t;

use crate::image_cache::fit_shown;

use super::super::super::home_kit::{self as kit, hrow, tok};
use super::data::{self, Filter, View, s};
use super::{Page, Tile, try_on};

/// The 8 px gap of the wall's grid, both ways.
const GAP: f32 = 8.;
/// `LEVEL_ROWS` (6 rows of 10 px) and `BAND_WAIT` of `pack.ts`.
const LEVEL: f32 = 60.;
const BAND_WAIT: usize = 12;

/// How many lanes a wall of this width holds.
pub fn lanes(width: f32) -> usize {
    if width < 440. {
        1
    } else if width < 700. {
        2
    } else if width < 940. {
        3
    } else if width < 1500. {
        4
    } else {
        5
    }
}

/// `packWall` in pixels: each piece (`span` lanes, `0` for a band across
/// the wall; its height) where the wall is lowest, the nearest the start on
/// a tie. Returns each piece's lane and top, and the wall's height.
pub fn pack(items: &[(usize, f32)], cols: usize) -> (Vec<(usize, f32)>, f32) {
    let mut heights = vec![0f32; cols];
    let mut spots = vec![(0usize, 0f32); items.len()];
    let spread = |h: &[f32]| {
        h.iter().cloned().fold(f32::MIN, f32::max) - h.iter().cloned().fold(f32::MAX, f32::min)
    };
    // room left over a wide piece by the lower of its lanes: (lane, top, height)
    let mut holes: Vec<(usize, f32, f32)> = vec![];
    let mut place = |i: usize, heights: &mut Vec<f32>, spots: &mut Vec<(usize, f32)>| {
        let (span, h) = items[i];
        let span = if span == 0 { cols } else { span.clamp(1, cols) };
        // a small piece fills such a hole first: a giant decoration in the
        // second row left an empty square beside the first
        if span == 1
            && let Some(hole) = holes.iter_mut().find(|hole| hole.2 >= h)
        {
            spots[i] = (hole.0, hole.1);
            hole.1 += h + GAP;
            hole.2 -= h + GAP;
            return;
        }
        let top = |c: usize, heights: &Vec<f32>| {
            heights[c..c + span].iter().cloned().fold(0f32, f32::max)
        };
        let mut col = 0;
        let mut row = f32::INFINITY;
        for c in 0..=(cols - span) {
            let here = top(c, heights);
            if here < row {
                row = here;
                col = c;
            }
        }
        // the gap under every piece but the first in its lane
        let at = if row > 0. { row + GAP } else { 0. };
        for (c, k) in heights.iter_mut().enumerate().skip(col).take(span) {
            let from = if *k > 0. { *k + GAP } else { 0. };
            if at - GAP > from {
                holes.push((c, from, at - GAP - from));
            }
            *k = at + h;
        }
        spots[i] = (col, at);
    };
    let mut waiting: Vec<(usize, usize)> = vec![];
    for (i, (span, _)) in items.iter().enumerate() {
        let band = *span == 0 || *span >= cols;
        if band {
            if spread(&heights) <= LEVEL {
                place(i, &mut heights, &mut spots);
            } else {
                waiting.push((i, 0));
            }
            continue;
        }
        place(i, &mut heights, &mut spots);
        for w in waiting.iter_mut() {
            w.1 += 1;
        }
        let level = spread(&heights) <= LEVEL;
        let (go, stay): (Vec<_>, Vec<_>) = waiting.iter().partition(|w| level || w.1 >= BAND_WAIT);
        waiting = stay;
        for (b, _) in go {
            place(b, &mut heights, &mut spots);
        }
    }
    for (b, _) in waiting {
        place(b, &mut heights, &mut spots);
    }
    let total = heights.iter().cloned().fold(0f32, f32::max);
    (spots, total)
}

/// Between a set's nameplate and its card
const SET_GAP: f32 = 10.;

/// How tall a whole set is drawn in this width: the nameplate, then the card
/// with the room of its frame
fn set_art(width: f32) -> f32 {
    (width * 84. / 448.).max(48.) + SET_GAP + width * 510. / 400.
}

/// `captionBase`: 4 / 12 / 8 round the name (13/20) and the maker (12/16).
fn caption_height(maker: bool) -> f32 {
    4. + 20. + if maker { 16. } else { 0. } + 8.
}

/// The text on the art ground (`--z-designs-on-art`, `--z-designs-on-art-muted`).
/// Text over a design's own art (a nameplate): always light.
pub(super) fn on_art() -> gpui::Hsla {
    tok::hex(0xf7f8fc)
}
/// Text on the tile's ground (the theme's card surface): the theme's text.
fn on_ground() -> gpui::Hsla {
    tok::fg_primary()
}
fn on_ground_muted() -> gpui::Hsla {
    tok::fg_muted()
}

impl Page {
    /// The wall's own width: the pages' column.
    pub(super) fn wall_width(&self) -> f32 {
        let g = self.geo;
        let w = g.content - 2. * g.pad - if g.side { g.look + 32. } else { 0. };
        w.max(120.)
    }

    /// A tile's span (lanes, 0 for a band) and height, at this lane width.
    fn tile_size(&self, tile: &Tile, lane: f32, lanes: usize) -> (usize, f32) {
        let art = |inner: f32| 12. + inner + 4.;
        match tile {
            Tile::Paint => (0, 292.),
            Tile::Mood { .. } => (1, 272.),
            Tile::Open => (1, art(88.) + caption_height(false)),
            Tile::Type { .. } => (1, art(36.) + caption_height(false)),
            Tile::Ink { .. } => (1, art(24.) + caption_height(false)),
            Tile::Look { .. } => (1, art(LOOK_CARD) + caption_height(true)),
            Tile::Set { .. } => (1, set_art(lane - 24.) + 24. + caption_height(true)),
            Tile::Community { item, big, .. } => match s(item, "kind") {
                "Nameplate" => (
                    1,
                    12. + ((lane - 24.) * 84. / 448.).max(48.) + caption_height(true),
                ),
                "Effect" => (1, lane * 8. / 5. + caption_height(true)),
                "Frame" => (
                    1,
                    12. + (lane - 24.) * 510. / 400. + 12. + caption_height(true),
                ),
                _ => {
                    let two = *big && lanes >= 3;
                    let size: f32 = if *big { 208. } else { 96. };
                    (
                        if two { 2 } else { 1 },
                        art(size * 1.5) + caption_height(true),
                    )
                }
            },
        }
    }

    /// `Wall` with `ShowMore` under it.
    pub(super) fn render_wall(
        &mut self,
        tiles: Vec<Tile>,
        favourites: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let total = tiles.len();
        let shown = self.shown.min(total);
        let width = self.wall_width();
        let lanes = lanes(width);
        let lane = (width - (lanes as f32 - 1.) * GAP) / lanes as f32;
        let tiles: Vec<Tile> = tiles.into_iter().take(shown).collect();
        let sizes: Vec<(usize, f32)> = tiles
            .iter()
            .map(|t| self.tile_size(t, lane, lanes))
            .collect();
        let (spots, height) = pack(&sizes, lanes);
        let rtl = crate::ui::is_rtl();
        let mut grid = div().relative().w_full().h(px(height));
        for (i, tile) in tiles.into_iter().enumerate() {
            let (span, h) = sizes[i];
            let (col, top) = spots[i];
            let span = if span == 0 { lanes } else { span };
            let w = lane * span as f32 + GAP * (span as f32 - 1.);
            let x = col as f32 * (lane + GAP);
            let piece = div()
                .absolute()
                .top(px(top))
                .w(px(w))
                .h(px(h))
                .when(!rtl, |d| d.left(px(x)))
                .when(rtl, |d| d.right(px(x)));
            grid = grid.child(piece.child(self.tile(i, tile, w, h, cx)));
        }
        let sets = !favourites && matches!(data::view_of(&self.path(cx)), View::Wall(Filter::Sets));
        let (loading, more) = if sets {
            (self.sets.loading, self.sets.more)
        } else if favourites {
            (self.favourites.loading, self.favourites.more)
        } else {
            (self.wall.loading, self.wall.more)
        };
        let state = if total == 0 {
            "none"
        } else if shown < total {
            "more"
        } else if loading {
            "loading"
        } else if more {
            "more"
        } else if total > data::PAGE_TILES {
            "end"
        } else {
            "none"
        };
        v_flex()
            .w_full()
            .child(grid)
            .children(self.render_more(state, cx))
            .into_any_element()
    }

    /// `DesignTile` (and `PaintBand`, `MoodTile`), `w` x `h`.
    fn tile(&self, index: usize, tile: Tile, w: f32, h: f32, cx: &mut Context<Self>) -> AnyElement {
        let me = cx.entity().downgrade();
        let style = self.style();
        let (_, my_name) = self.wearer(cx);
        let rtl = crate::ui::is_rtl();
        let id = SharedString::from(format!("designs-tile-{index}"));
        match tile {
            Tile::Paint => return self.paint_band(index, cx),
            Tile::Mood { id: mood } => return self.mood_tile(index, mood, cx),
            _ => {}
        }
        // what a tap puts on, its name, its caption and where that leads
        let (wear, name, maker, link): (
            Value,
            String,
            Option<String>,
            Option<Result<Value, String>>,
        ) = match &tile {
            Tile::Community { item, maker, .. } => (
                data::wear_of(item),
                s(item, "name").to_owned(),
                Some(maker.clone()),
                Some(Ok(item.clone())),
            ),
            Tile::Set { set, maker } => (
                data::wear_of_set(set),
                s(set, "name").to_owned(),
                Some(maker.clone()),
                // its caption shows its pieces, one by one
                Some(Err(s(set, "name").to_owned())),
            ),
            Tile::Look { id } => (
                data::look_style(id).unwrap_or_default(),
                data::look_text(id).0,
                Some(t("The Zrzur team").into_owned()),
                Some(Err(format!("look-{id}"))),
            ),
            Tile::Type { font } => (
                json!({ "name_font": font }),
                data::font_label(font),
                None,
                None,
            ),
            Tile::Ink { colours } => (
                json!({ "name_colour": colours.iter().map(|c| data::hex(*c)).collect::<Vec<_>>() }),
                if colours.len() == 1 {
                    t("Colour")
                } else {
                    t("Gradient")
                }
                .into_owned(),
                None,
                None,
            ),
            Tile::Open => (
                Value::Null,
                t("Your design could be here").into_owned(),
                None,
                None,
            ),
            Tile::Paint | Tile::Mood { .. } => unreachable!(),
        };
        let pressed = !wear.is_null() && data::is_on(&style, &wear);
        let kind = tile.kind();
        // the tile's art: as tall as the tile less its caption
        let cap_h = caption_height(maker.is_some());
        let art_h = h - cap_h;
        let inner_w = w - 24.;
        let worn: Value = {
            // the style as it would be with this on (a look keeps the rest)
            let mut v = style.clone();
            if let (Tile::Set { .. }, Some(o)) = (&tile, v.as_object_mut()) {
                // a set shows its own pieces, not what you wear beside them
                for field in ["decoration", "nameplate"] {
                    o.remove(field);
                    o.remove(&format!("{field}_file"));
                }
            }
            if let (Some(o), Some(add)) = (v.as_object_mut(), wear.as_object()) {
                for (k, val) in add {
                    o.insert(k.clone(), val.clone());
                }
            }
            v
        };
        // a design plays while the pointer rests on its tile, whatever it is
        // (only effects did)
        let moving = self.playing == Some(index) && crate::ui::profile::looks::motion(cx);
        let picture: AnyElement = match &tile {
            Tile::Community { item, big, .. } => match s(item, "kind") {
                "Nameplate" => self.plate_row(&wear, inner_w, moving, cx),
                "Effect" => {
                    // `EffectStage`: the card's shape, the still until it plays
                    // it plays while the pointer rests on the tile (`playing`)
                    let still = self.file_url(item, cx);
                    let play = moving.then(|| still.clone()).flatten().map(|u| {
                        crate::ui::profile::looks::effect_layer(
                            format!("{u}/original"),
                            0.,
                            self.film.clone(),
                        )
                    });
                    div()
                        .relative()
                        .size_full()
                        .children(still.map(|u| {
                            img(fit_shown(&u, inner_w, art_h))
                                .size_full()
                                .object_fit(ObjectFit::Cover)
                        }))
                        .children(play)
                        .into_any_element()
                }
                "Frame" => {
                    // the card and the room its frame needs round it
                    let fh = inner_w * 510. / 400.;
                    let url = self.file_url(item, cx);
                    div()
                        .relative()
                        .w(px(inner_w))
                        .h(px(fh))
                        .child(
                            div()
                                .absolute()
                                .top(px(fh * 70. / 510.))
                                .bottom(px(fh * 40. / 510.))
                                .left(px(inner_w * 30. / 400.))
                                .right(px(inner_w * 30. / 400.))
                                .rounded(px(14.))
                                .bg(tok::box_bg())
                                .child(
                                    v_flex()
                                        .items_center()
                                        .pt(px(24.))
                                        .gap(px(8.))
                                        .child(self.worn_avatar_in(&worn, 64., true, moving, cx))
                                        .child(self.styled_name(&worn, 16., cx)),
                                ),
                        )
                        .children(url.map(|u| {
                            crate::ui::profile::worn::frame_art(&u, inner_w, fh, moving)
                                .absolute()
                                .inset_0()
                                .size_full()
                        }))
                        .into_any_element()
                }
                _ => {
                    let size: f32 = if *big { 208. } else { 96. };
                    // `DecoRoom`: the picture and the art round it
                    div()
                        .size(px((size * 1.5f32).min(inner_w)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(self.worn_avatar_in(&wear, size, false, moving, cx))
                        .into_any_element()
                }
            },
            Tile::Set { set, .. } => self.set_card(set, &worn, inner_w, moving, cx),
            Tile::Look { id } => match data::look(id) {
                Some(l) => {
                    let (avatar, _) = self.wearer(cx);
                    let p = crate::ui::colors(cx);
                    div()
                        .w(px(inner_w))
                        .h(px(LOOK_CARD))
                        .child(super::style_card(
                            l.1,
                            l.3.first().copied().unwrap_or(0xffffff),
                            super::font_weight(l.2),
                            avatar,
                            my_name.clone(),
                            &p,
                        ))
                        .into_any_element()
                }
                None => div().into_any_element(),
            },
            // `OpenRing`: a frame nobody wears yet
            Tile::Open => div()
                .size(px(88.))
                .rounded_full()
                .border_2()
                .border_dashed()
                .border_color(tok::border_strong())
                .into_any_element(),
            Tile::Type { .. } => kit::auto_dir(&my_name)
                .max_w_full()
                .truncate()
                .text_size(px(28.))
                .line_height(px(36.))
                .font_weight(super::font_weight(s(&wear, "name_font")))
                .text_color(on_ground())
                .into_any_element(),
            Tile::Ink { colours } => {
                // never cut: a long name gets smaller until it fits
                let size = (inner_w / (my_name.chars().count().max(1) as f32 * 0.62)).min(16.);
                let look = crate::ui::profile::name_style::NameLook::of_value(
                    &json!({ "name_colour": colours.iter().map(|c| data::hex(*c)).collect::<Vec<_>>() }),
                );
                crate::ui::profile::name_style::styled_name(
                    my_name.clone(),
                    look,
                    size,
                    24.,
                    FontWeight::NORMAL,
                    on_ground(),
                )
                .into_any_element()
            }
            Tile::Paint | Tile::Mood { .. } => unreachable!(),
        };
        let kind_pad = match kind {
            "effect" => (0., 0.),
            "plate" => (12., 0.),
            "card" => (12., 12.),
            _ => (12., 4.),
        };
        let top_start = matches!(kind, "look" | "card");
        let tap_me = me.clone();
        let tap_wear = wear.clone();
        let tap_name = name.clone();
        let fly = kind != "card";
        let hover_me = me.clone();
        let hover_wear = wear.clone();
        let art = div()
            .id(id)
            .w_full()
            .h(px(art_h))
            .flex_none()
            .overflow_hidden()
            .flex()
            .flex_col()
            .items_center()
            .when(!top_start, |d| d.justify_center())
            .when(kind == "effect", |d| d.items_stretch())
            .pt(px(kind_pad.0))
            .pb(px(kind_pad.1))
            .when(kind != "effect", |d| d.px(px(12.)))
            .when(!wear.is_null(), |d| d.cursor_pointer())
            // no tooltip: it covered the very design that starts to play, and
            // the caption and the panel beside the wall say the same
            .on_hover(move |on: &bool, _, cx| {
                let _ = hover_me.update(cx, |v, cx| {
                    if *on {
                        v.rest_on(index, hover_wear.clone(), cx)
                    } else {
                        v.rest_off(index, cx)
                    }
                });
            })
            .on_click(move |ev, _, cx| {
                if tap_wear.is_null() {
                    return;
                }
                let _ = tap_me.update(cx, |v, _| v.start_play(index));
                // a whole framed profile is too big to fly to you
                if fly {
                    try_on::tapped_at(ev.position());
                }
                let _ = tap_me.update(cx, |v, cx| {
                    v.try_on_toggle(tap_wear.clone(), Some(tap_name.clone()), cx)
                });
            })
            .child(picture);
        // `Caption`: a link where the design has a page of its own
        let body = v_flex()
            .w_full()
            .h(px(cap_h))
            .flex_none()
            .px(px(12.))
            .pt(px(4.))
            .pb(px(8.))
            .child(
                kit::auto_dir(&name)
                    .w_full()
                    .truncate()
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(link.is_some(), |d| {
                        d.group_hover(SharedString::from(format!("designs-cap-{index}")), |s| {
                            s.underline()
                        })
                    }),
            )
            .children(maker.map(|m| {
                let by = kit::plain(&crate::ui::tf("by <0>{0}</0>", &[crate::ui::arg(m)]));
                kit::auto_dir(&by)
                    .w_full()
                    .truncate()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(on_ground_muted())
            }));
        let caption: AnyElement = match link {
            Some(target) => {
                let me = me.clone();
                let state = self.state.clone();
                let may_erase = self.may_erase();
                let pieces = matches!(tile, Tile::Set { .. });
                div()
                    .id(SharedString::from(format!("designs-cap-{index}")))
                    .group(SharedString::from(format!("designs-cap-{index}")))
                    .w_full()
                    .cursor_pointer()
                    .on_click(move |_, window, cx| match &target {
                        Ok(item) => super::open_design_dialog(
                            window,
                            cx,
                            &state,
                            me.clone(),
                            item.clone(),
                            may_erase,
                        ),
                        Err(name) if pieces => {
                            let _ = me.update(cx, |v, cx| v.search_for(name, window, cx));
                        }
                        Err(slug) => {
                            let _ = me.update(cx, |v, cx| v.go(slug, cx));
                        }
                    })
                    .child(body)
                    .into_any_element()
            }
            None => body.into_any_element(),
        };
        v_flex()
            .relative()
            .size_full()
            .overflow_hidden()
            .rounded(px(14.))
            .bg(super::art_ground())
            .border_1()
            .border_color(tok::card_border())
            .text_color(on_ground())
            .child(art)
            .child(caption)
            // the outline says it is on you; the label says it in words
            .when(pressed, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(14.))
                        .border_2()
                        .border_color(tok::focus()),
                )
                .child(
                    hrow()
                        .absolute()
                        .top(px(8.))
                        .when(!rtl, |d| d.left(px(8.)).pl(px(6.)).pr(px(8.)))
                        .when(rtl, |d| d.right(px(8.)).pr(px(6.)).pl(px(8.)))
                        .py(px(2.))
                        .gap(px(4.))
                        .items_center()
                        .rounded_full()
                        .bg(tok::accent())
                        .text_size(px(11.))
                        .line_height(px(18.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(gpui::white())
                        .child(crate::ui::menus::icons::icon("check", 12., gpui::white()))
                        .child(t("You wear this").into_owned()),
                )
            })
            .into_any_element()
    }

    /// `MemberRow`: your row on the style's nameplate (448 x 84), or plain.
    fn plate_row(&self, style: &Value, width: f32, moving: bool, cx: &App) -> AnyElement {
        let plate = self.style_file(style, "nameplate", cx);
        let (_, name) = self.wearer(cx);
        let rtl = crate::ui::is_rtl();
        let h = if plate.is_some() {
            width * 84. / 448.
        } else {
            48.
        };
        let dot = div()
            .absolute()
            .bottom_0()
            .when(!rtl, |d| d.right_0())
            .when(rtl, |d| d.left_0())
            .size(px(12.))
            .rounded_full()
            .border_2()
            .border_color(tok::bg_page())
            .bg(crate::ui::frame::tok::current().presence_online);
        div()
            .relative()
            .w(px(width))
            .h(px(h))
            .rounded(px(10.))
            .overflow_hidden()
            .children(plate.clone().map(|u| {
                crate::ui::profile::worn::art(&u, width, h, ObjectFit::Cover, moving)
                    .absolute()
                    .inset_0()
                    .size_full()
            }))
            .when(plate.is_some(), |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(10.))
                        .border_1()
                        .border_color(gpui::white().opacity(0.14)),
                )
            })
            .child(
                hrow()
                    .absolute()
                    .inset_0()
                    .px(px(8.))
                    .gap(px(12.))
                    .items_center()
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            .size(px(36.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(self.worn_avatar_in(style, 32., false, moving, cx))
                            .child(dot),
                    )
                    .child(
                        kit::auto_dir(&name)
                            .min_w_0()
                            .truncate()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if plate.is_some() {
                                on_art()
                            } else {
                                tok::fg_secondary()
                            }),
                    ),
            )
            .into_any_element()
    }

    /// A whole set on you: its nameplate as a member list shows it, and the
    /// card in its frame with the decoration and the effect.
    fn set_card(
        &self,
        set: &Value,
        worn: &Value,
        width: f32,
        moving: bool,
        cx: &App,
    ) -> AnyElement {
        let of = |kind: &str| {
            data::designs_of(set)
                .find(|d| s(d, "kind") == kind)
                .and_then(|d| self.file_url(d, cx))
        };
        let fh = width * 510. / 400.;
        let (cw, ch) = (width * 340. / 400., fh * 400. / 510.);
        let effect = of("Effect").map(|url| {
            let play = moving.then(|| {
                crate::ui::profile::looks::effect_layer(
                    format!("{url}/original"),
                    14.,
                    self.film.clone(),
                )
            });
            div()
                .absolute()
                .inset_0()
                .rounded(px(14.))
                .overflow_hidden()
                // still until the pointer rests on it, as the effects' tiles
                .when(play.is_none(), |d| {
                    d.child(
                        img(fit_shown(&url, cw, ch))
                            .size_full()
                            .object_fit(ObjectFit::Cover),
                    )
                })
                .children(play)
        });
        let card = div()
            .absolute()
            .top(px(fh * 70. / 510.))
            .left(px(width * 30. / 400.))
            .w(px(cw))
            .h(px(ch))
            .rounded(px(14.))
            .bg(tok::bg_page())
            .border_1()
            .border_color(tok::card_border())
            .child(
                v_flex()
                    .items_center()
                    .pt(px(ch * 0.2))
                    .px(px(12.))
                    .gap(px(18.))
                    .child(self.worn_avatar_in(worn, 76., false, moving, cx))
                    .child(self.styled_name(worn, 18., cx)),
            )
            .children(effect);
        v_flex()
            .w(px(width))
            .gap(px(SET_GAP))
            .child(self.plate_row(worn, width, moving, cx))
            .child(
                div()
                    .relative()
                    .w(px(width))
                    .h(px(fh))
                    .child(card)
                    .children(of("Frame").map(|u| {
                        crate::ui::profile::worn::frame_art(&u, width, fh, moving)
                            .absolute()
                            .inset_0()
                            .size_full()
                    })),
            )
            .into_any_element()
    }

    /// `PaintBand`: every profile colour at once, stripes the wall's width.
    fn paint_band(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let style = self.style();
        let narrow = crate::ui::screens::width() <= 899.;
        let mut band = hrow()
            .id(SharedString::from(format!("designs-tile-{index}")))
            .size_full()
            .rounded(px(14.))
            .overflow_hidden();
        if narrow {
            band = band.overflow_x_scroll();
        }
        for (stripe_n, (pid, colours)) in data::THEME_PRESETS.iter().enumerate() {
            let wear = json!({ "theme": [data::hex(colours[0]), data::hex(colours[1])] });
            // a stripe resting under the pointer shows its colours on you
            let (hover_me, hover_wear, rest_n) =
                (cx.entity().downgrade(), wear.clone(), 100_000 + stripe_n);
            let on = data::is_on(&style, &wear);
            let me = cx.entity().downgrade();
            let group = SharedString::from(format!("designs-paint-{pid}"));
            let label = data::theme_label(pid);
            let tap_label = label.clone();
            let stripe = div()
                .id(group.clone())
                .group(group.clone())
                .relative()
                .h_full()
                .min_w_0()
                .cursor_pointer()
                .bg(linear_gradient2(colours[0], colours[1]))
                .map(|d| match (narrow, on) {
                    (true, true) => d.flex_none().w(px(136.)),
                    (true, false) => d.flex_none().w(px(72.)),
                    (false, true) => d.flex_basis(px(0.)).flex_shrink_1().flex_grow(3.),
                    (false, false) => d
                        .flex_basis(px(0.))
                        .flex_shrink_1()
                        .flex_grow(1.)
                        .hover(|s| s.flex_grow(3.)),
                })
                .on_hover(move |on: &bool, _, cx| {
                    let _ = hover_me.update(cx, |v, cx| {
                        if *on {
                            v.rest_on(rest_n, hover_wear.clone(), cx)
                        } else {
                            v.rest_off(rest_n, cx)
                        }
                    });
                })
                .on_click(move |ev, _, cx| {
                    try_on::tapped_at(ev.position());
                    let _ = me.update(cx, |v, cx| {
                        v.try_on_toggle(wear.clone(), Some(tap_label.clone()), cx)
                    });
                })
                // the name on a solid plate at the foot of the stripe
                .child(
                    div()
                        .absolute()
                        .bottom(px(8.))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .max_w_full()
                                .truncate()
                                .px(px(8.))
                                .py(px(2.))
                                .rounded(px(6.))
                                .bg(super::art_ground())
                                .text_color(on_ground())
                                .text_size(px(12.))
                                .line_height(px(20.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .when(!on, |d| {
                                    d.opacity(0.).group_hover(group.clone(), |s| s.opacity(1.))
                                })
                                .child(label),
                        ),
                );
            band = band.child(stripe);
        }
        band.into_any_element()
    }

    /// `MoodTile`: real cards thrown on a table, and the mood's name.
    fn mood_tile(&self, index: usize, mood: String, cx: &mut Context<Self>) -> AnyElement {
        let me = cx.entity().downgrade();
        let (name, line) = data::vibe_text(&mood);
        let looks: Vec<_> = data::VIBES
            .iter()
            .find(|v| v.0 == mood)
            .map(|v| v.1.iter().take(3).filter_map(|l| data::look(l)).collect())
            .unwrap_or_default();
        let group = SharedString::from(format!("designs-mood-tile-{index}"));
        // the fanned cards: the colours only, no face; the first two turn
        // apart further on hover (GPUI has no rotation: they part sideways)
        let mut deck = div()
            .absolute()
            .top(px(-12.))
            .left_0()
            .right_0()
            .h_full()
            .flex()
            .justify_center();
        let mut cards = div().relative().w(px(140.)).h_full();
        for (i, l) in looks.into_iter().enumerate() {
            let shift = match i {
                0 => -14.,
                1 => 14.,
                _ => 0.,
            };
            let card = div()
                .absolute()
                .top(px(28. + if i == 2 { 0. } else { 8. }))
                .left(px(shift))
                .w(px(140.))
                .h(px(120.))
                .rounded(px(12.))
                .overflow_hidden()
                .bg(tok::box_bg())
                .border_1()
                .border_color(tok::border_subtle())
                .child(div().h(px(64.)).bg(linear_gradient2(l.1[0], l.1[1])))
                .child(
                    v_flex()
                        .p(px(12.))
                        .pt(px(14.))
                        .gap(px(6.))
                        .child(
                            div()
                                .h(px(8.))
                                .w(px(72.))
                                .rounded(px(4.))
                                .bg(tok::hex(l.3.first().copied().unwrap_or(0xffffff))),
                        )
                        .child(
                            div()
                                .h(px(6.))
                                .w(px(48.))
                                .rounded(px(3.))
                                .bg(tok::fg_muted().opacity(0.4)),
                        ),
                )
                .when(i < 2, |d| {
                    d.group_hover(group.clone(), move |s| s.left(px(shift * 2.)))
                });
            cards = cards.child(card);
        }
        deck = deck.child(cards);
        let m = mood.clone();
        v_flex()
            .id(SharedString::from(format!("designs-tile-{index}")))
            .group(group.clone())
            .relative()
            .size_full()
            .justify_end()
            .items_on_start()
            .overflow_hidden()
            .p(px(20.))
            .rounded(px(14.))
            .bg(tok::bg_raised())
            .cursor_pointer()
            .tooltip(crate::ui::kit::tooltip::tooltip(crate::ui::tf(
                "{0} collection",
                &[crate::ui::arg(name.clone())],
            )))
            .on_click(move |_, _, cx| {
                let _ = me.update(cx, |v, cx| {
                    v.mood = Some(m.clone());
                    v.shown = data::PAGE_TILES;
                    v.go("", cx);
                    cx.notify();
                });
            })
            .child(deck)
            .child(
                kit::start(div())
                    .relative()
                    .text_size(px(28.))
                    .line_height(px(34.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(tok::fg_primary())
                    .child(name),
            )
            .child(
                kit::start(div())
                    .relative()
                    .max_w_full()
                    .mt(px(8.))
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(tok::fg_secondary())
                    .child(line),
            )
            .into_any_element()
    }
}

/// The height of a look's card in its tile.
const LOOK_CARD: f32 = 150.;

fn linear_gradient2(a: u32, b: u32) -> gpui::Background {
    gpui::linear_gradient(
        180.,
        gpui::linear_color_stop(tok::hex(a), 0.),
        gpui::linear_color_stop(tok::hex(b), 1.),
    )
}

/// `WallHolders`: the wall's own shapes, empty, while it is on its way.
pub fn holders(width: f32) -> AnyElement {
    let lanes = lanes(width);
    let lane = (width - (lanes as f32 - 1.) * GAP) / lanes as f32;
    // big 6x40, s 3x20, wide 6x10 (rows of 10 px less the gap)
    let shapes: Vec<(usize, f32)> = ["big", "s", "s", "wide", "s", "s", "wide", "s"]
        .iter()
        .map(|s| match *s {
            "big" => (if lanes >= 3 { 2 } else { 1 }, 392.),
            "wide" => (if lanes >= 3 { 2 } else { 1 }, 92.),
            _ => (1, 192.),
        })
        .collect();
    let (spots, height) = pack(&shapes, lanes);
    let rtl = crate::ui::is_rtl();
    let mut grid = div().relative().w_full().h(px(height));
    for (i, (span, h)) in shapes.into_iter().enumerate() {
        let (col, top) = spots[i];
        let w = lane * span as f32 + GAP * (span as f32 - 1.);
        let x = col as f32 * (lane + GAP);
        // `skeletonPulse 1.4s` on the designs surface
        let holder = div()
            .absolute()
            .top(px(top))
            .w(px(w))
            .h(px(h))
            .when(!rtl, |d| d.left(px(x)))
            .when(rtl, |d| d.right(px(x)))
            .rounded(px(14.))
            .bg(tok::box_bg());
        grid = grid.child(crate::ui::kit::skeleton::pulse_with(
            holder,
            SharedString::from(format!("designs-holder-{i}")),
            1400,
            0.55,
        ));
    }
    grid.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lowest_first_and_bands_wait() {
        // a wide piece over uneven lanes: the next small one fills the hole
        let (spots, h) = pack(
            &[
                (1, 200.),
                (1, 100.),
                (1, 200.),
                (2, 300.),
                (1, 80.),
                (1, 80.),
            ],
            3,
        );
        assert_eq!(spots[3], (0, 200. + GAP));
        assert_eq!(spots[4], (1, 100. + GAP));
        // the next one no longer fits there
        assert_eq!(spots[5], (2, 200. + GAP));
        assert_eq!(h, 500. + GAP);
        let (spots, h) = pack(&[(1, 100.), (1, 50.), (1, 50.), (0, 30.)], 2);
        assert_eq!(spots[0], (0, 0.));
        assert_eq!(spots[1], (1, 0.));
        assert_eq!(spots[2], (1, 58.));
        // the band goes in once the lanes are level enough
        assert_eq!(spots[3].1, 116.);
        assert_eq!(h, 146.);
        assert_eq!(lanes(439.), 1);
        assert_eq!(lanes(940.), 4);
    }
}

/// `ShowMore`'s own button (ShowMore.tsx `Foot & button`): a dark panel with
/// a soft pink-red glow from its lower edge and the flock's dots in the
/// reading end's top corner, fading out. Radial gradients and a mask are an
/// SVG picture here, kept for the theme's colours.
fn glow_svg(accent: gpui::Hsla, ground: gpui::Hsla, hover: bool, rtl: bool) -> String {
    let hex = |c: gpui::Hsla| {
        let c = c.to_rgb();
        format!(
            "#{:02x}{:02x}{:02x}",
            (c.r * 255.).round() as u8,
            (c.g * 255.).round() as u8,
            (c.b * 255.).round() as u8
        )
    };
    let (a, g) = (hex(accent), hex(ground));
    // ellipse 75% 90% at 50% 125% (hover: 80% 100% at 50% 120%)
    let (cy, rx, ry, strength, end) = if hover {
        (48., 134.4, 40., 0.38, 0.74)
    } else {
        (50., 126., 36., 0.26, 0.72)
    };
    let corner = if rtl { 0. } else { 168. };
    let dots = if hover { 0.85 } else { 0.55 };
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="336" height="80" viewBox="0 0 168 40" preserveAspectRatio="none">
<defs>
<radialGradient id="g" gradientUnits="userSpaceOnUse" cx="84" cy="{cy}" r="{rx}" gradientTransform="translate(84 {cy}) scale(1 {sy}) translate(-84 -{cy})">
<stop offset="0" stop-color="{a}" stop-opacity="{strength}"/><stop offset="{end}" stop-color="{a}" stop-opacity="0"/></radialGradient>
<pattern id="p" width="7" height="7" patternUnits="userSpaceOnUse"><circle cx="3.5" cy="3.5" r="1.1" fill="{a}" fill-opacity="0.7"/></pattern>
<radialGradient id="m" gradientUnits="userSpaceOnUse" cx="{corner}" cy="0" r="75.6" gradientTransform="translate({corner} 0) scale(1 0.4497) translate(-{corner} 0)">
<stop offset="0" stop-color="#fff"/><stop offset="0.75" stop-color="#fff" stop-opacity="0"/></radialGradient>
<mask id="k"><rect width="168" height="40" fill="url(#m)"/></mask>
</defs>
<rect width="168" height="40" fill="{g}"/>
<rect width="168" height="40" fill="url(#g)"/>
<rect width="168" height="40" fill="url(#p)" mask="url(#k)" opacity="{dots}"/>
</svg>"##,
        sy = ry / rx
    )
}

fn glow_picture(hover: bool) -> std::sync::Arc<gpui::Image> {
    let t = crate::ui::frame::tok::current();
    let (accent, ground, rtl) = (t.accent, t.bg_nav, crate::ui::is_rtl());
    let key = format!("{accent:?}{ground:?}{rtl}{hover}");
    thread_local! {
        static CACHE: std::cell::RefCell<Vec<(String, std::sync::Arc<gpui::Image>)>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if let Some((_, p)) = c.iter().find(|(k, _)| *k == key) {
            return p.clone();
        }
        let p = std::sync::Arc::new(gpui::Image::from_bytes(
            gpui::ImageFormat::Svg,
            glow_svg(accent, ground, hover, rtl).into_bytes(),
        ));
        if c.len() >= 4 {
            c.remove(0);
        }
        c.push((key, p.clone()));
        p
    })
}

/// `ShowMore` `Foot`: 24 above, 8 below; the button at least 168 wide, 40 high
pub(super) fn show_more(
    state: &str,
    on: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> Option<AnyElement> {
    use gpui::{StyledImage as _, img};
    let foot = || {
        div()
            .w_full()
            .flex()
            .justify_center()
            .pt(px(24.))
            .pb(px(8.))
    };
    match state {
        "more" | "loading" => {
            let loading = state == "loading";
            let accent = tok::accent();
            let label: AnyElement = if loading {
                hrow()
                    .gap(px(8.))
                    .items_center()
                    .child(crate::ui::kit::presence::flock_dots(
                        "designs-more-dots",
                        true,
                        tok::fg_primary(),
                    ))
                    .child(t("Loading…").into_owned())
                    .into_any_element()
            } else {
                t("Show more").into_owned().into_any_element()
            };
            let button = div()
                .id("designs-more")
                .group("designs-more")
                .relative()
                .overflow_hidden()
                .min_w(px(168.))
                .h(px(40.))
                .px(px(18.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(crate::ui::kit::shape::button()))
                .border_1()
                .border_color(accent.opacity(0.38))
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_primary())
                .when(loading, |d| d.opacity(0.75))
                .when(!loading, |d| {
                    d.cursor_pointer()
                        .hover(|d| d.border_color(accent.opacity(0.65)))
                        .on_click(on)
                })
                .child(
                    img(glow_picture(false))
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(gpui::ObjectFit::Fill),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .opacity(0.)
                        .when(!loading, |d| {
                            d.group_hover("designs-more", |d| d.opacity(1.))
                        })
                        .child(
                            img(glow_picture(true))
                                .size_full()
                                .object_fit(gpui::ObjectFit::Fill),
                        ),
                )
                .child(div().relative().child(label));
            Some(foot().child(button).into_any_element())
        }
        "end" => Some(
            foot()
                .child(
                    div()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .text_color(tok::fg_muted())
                        .child(t("That's everything for now.").into_owned()),
                )
                .into_any_element(),
        ),
        _ => None,
    }
}
