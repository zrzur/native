//! (lane pagesx) `tournaments/DiscoverCard.tsx`: a public tournament on
//! Discover, the same measures as Discover's listing card: the game's cover
//! (or its colours) as the banner with the status on a scrim, the game's
//! art in a ring over its edge, the name, the game and the server as meta,
//! one fact per line (when; how it is played; the prize), and a last row
//! with the places and live commentary (`CommentaryBadge compact`).

use gpui::{
    AnyElement, FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, StyledImage as _, Window, div, img,
    linear_color_stop, linear_gradient, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_i18n::t;

use super::tournaments::{data, labels, parts};
use crate::state::AppState;
use crate::ui::home_kit::{self as kit, hrow, tok};

/// `--banner-h`, `--avatar-ring`
const BANNER_H: f32 = 100.;
const RING: f32 = 60.;

/// `commentaryLive`
fn commentary_live(t: &Value) -> bool {
    let on = t.pointer("/commentary/enabled").and_then(Value::as_bool) == Some(true);
    let channel = data::s(t, "commentary_channel")
        .or_else(|| t.pointer("/commentary/channel").and_then(Value::as_str));
    on && channel.is_some() && data::status(t) == "Running"
}

pub fn discover_card(
    state: &AppState,
    item: &Value,
    server_name: Option<String>,
    on_open: impl Fn(&mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let status = data::status(item).to_owned();
    let game = data::game_name(item);
    let name = data::s(item, "name").unwrap_or_default().to_owned();
    let max = data::n(item, "max_participants");
    let places = match item.get("participant_count").and_then(Value::as_i64) {
        None => zrzur_i18n::t_args(
            "{max, plural, one {# place} other {# places}}",
            &[("max", max.into())],
        ),
        Some(taken) => zrzur_i18n::t_args(
            "{0} of {max, plural, one {# place} other {# places}}",
            &[("0", labels::number(taken).into()), ("max", max.into())],
        ),
    };
    // how it is played, on one line
    let mut how = vec![labels::format(data::s(item, "format").unwrap_or_default())];
    let region = data::s(item, "region").unwrap_or("All");
    if region != "All" {
        how.push(labels::region(region));
    }
    let team = data::n(item, "team_size");
    if team > 1 {
        how.push(crate::ui::tf("Teams of {0}", &[team.into()]));
    }
    let prize = data::s(item, "prize")
        .filter(|p| !p.is_empty())
        .map(str::to_owned);
    let cover = item
        .pointer("/game_ref/cover")
        .and_then(Value::as_str)
        // (privacy lane) https only, through the media proxy
        .filter(|u| u.starts_with("https://"))
        .and_then(|u| crate::ui::avatar::proxy_file(state, u));
    let rtl = crate::ui::is_rtl();

    // `gameBanner`: the game's two colours
    let hue = data::game_hue(&game);
    let banner = div()
        .relative()
        .h(px(BANNER_H))
        .flex_none()
        .overflow_hidden()
        // GPUI clips children to a rectangle: the banner rounds its own top
        .rounded_t(px(crate::ui::kit::shape::card() - 1.))
        .bg(linear_gradient(
            135.,
            linear_color_stop(gpui::hsla(hue / 360., 0.46, 0.32, 1.), 0.),
            linear_color_stop(gpui::hsla(((hue + 24.) % 360.) / 360., 0.42, 0.17, 1.), 1.),
        ))
        .when_some(cover, |d, url| {
            d.child(
                img(url)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .rounded_t(px(crate::ui::kit::shape::card() - 1.))
                    .object_fit(ObjectFit::Cover),
            )
        })
        // a scrim at the top, so the status reads over any art
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded_t(px(crate::ui::kit::shape::card() - 1.))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(gpui::black().opacity(0.45), 0.),
                    linear_color_stop(gpui::transparent_black(), 0.55),
                )),
        )
        .child(
            div()
                .absolute()
                .top(px(8.))
                .when(!rtl, |d| d.right(px(8.)))
                .when(rtl, |d| d.left(px(8.)))
                .child(
                    div()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(gpui::white().opacity(0.28))
                        .bg(gpui::black().opacity(0.25))
                        .text_color(gpui::white())
                        .child(parts::status_chip(
                            &status,
                            labels::status(&status),
                            item.get("in_play").and_then(Value::as_bool),
                        )),
                ),
        );
    // `Ring`: the game's art over the banner's edge
    let ring = div()
        .absolute()
        .top(px(BANNER_H - RING / 2.))
        .when(!rtl, |d| d.left(px(8.)))
        .when(rtl, |d| d.right(px(8.)))
        .p(px(4.))
        .rounded(px(18.))
        .bg(tok::bg_page())
        .child(parts::game_art(state, item, 52., 12.));

    let meta_line = || {
        hrow()
            .flex_wrap()
            .gap_x(px(12.))
            .gap_y(px(4.))
            .text_size(px(12.))
            .line_height(px(16.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(tok::fg_muted())
    };
    let meta = meta_line()
        .child(kit::auto_dir(&game))
        .when_some(server_name, |d, sn| {
            d.child(
                hrow()
                    .items_center()
                    .gap(px(4.))
                    .child(crate::ui::menus::icons::icon(
                        "users-three",
                        14.,
                        tok::icon_muted(),
                    ))
                    .child(sn),
            )
        });
    let fact = |icon: &str, text: String| {
        hrow()
            .items_center()
            .gap(px(4.))
            .min_w_0()
            .max_w_full()
            .child(crate::ui::menus::icons::icon(icon, 14., tok::icon_muted()))
            .child(div().min_w_0().truncate().child(text))
    };
    let facts = v_flex()
        .gap(px(2.))
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(tok::fg_secondary())
        .child(fact(
            "calendar",
            labels::when(data::at(item, "starts_at"), false),
        ))
        .child(fact("bracket", how.join(" · ")))
        .when_some(prize, |d, prize| {
            d.child(
                hrow()
                    .mt(px(2.))
                    .items_center()
                    .gap(px(4.))
                    .min_w_0()
                    .text_color(tok::fg_primary())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(crate::ui::menus::icons::icon(
                        "medal",
                        14.,
                        parts::live_red(),
                    ))
                    .child(div().min_w_0().truncate().child(prize)),
            )
        });
    let footer = hrow()
        .mt_auto()
        .pt(px(10.))
        .mx(px(-12.))
        .px(px(12.))
        .border_t_1()
        .border_color(tok::border_subtle())
        .items_center()
        .justify_between()
        .flex_wrap()
        .gap(px(8.))
        .text_size(px(13.))
        .text_color(tok::fg_secondary())
        .child(
            hrow()
                .items_center()
                .gap(px(6.))
                .child(crate::ui::menus::icons::icon("users", 16., tok::fg_muted()))
                .child(places),
        )
        .when(commentary_live(item), |d| {
            // `CommentaryBadge compact`
            d.child(
                hrow()
                    .items_center()
                    .gap(px(8.))
                    .py(px(2.))
                    .when(!rtl, |d| d.pl(px(8.)).pr(px(2.)))
                    .when(rtl, |d| d.pr(px(8.)).pl(px(2.)))
                    .rounded(px(999.))
                    .border_1()
                    .border_color(tok::card_border())
                    .bg(tok::box_bg())
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(div().size(px(8.)).rounded_full().bg(parts::live_red()))
                    .child(crate::ui::menus::icons::icon(
                        "microphone",
                        16.,
                        tok::fg_secondary(),
                    ))
                    .child(t("Live commentary").into_owned()),
            )
        });
    let body = v_flex()
        .flex_1()
        .min_w_0()
        .gap(px(6.))
        .pt(px(RING / 2. + 8.))
        .px(px(12.))
        .pb(px(10.))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(15.))
                .line_height(px(24.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_primary())
                .child(name),
        )
        .child(meta)
        .child(facts)
        .child(footer);
    v_flex()
        .id(SharedString::from(format!(
            "tournament-card-{}",
            data::id(item)
        )))
        .relative()
        .min_w_0()
        .h_full()
        .overflow_hidden()
        .rounded(px(crate::ui::kit::shape::card()))
        .border_1()
        .border_color(tok::card_border())
        .bg(tok::box_bg())
        .shadow(kit::card_lift())
        .hover(|d| {
            d.bg(tok::card_bg_hover())
                .border_color(tok::border_strong())
        })
        .when(status == "Cancelled", |d| d.opacity(0.7))
        .cursor_pointer()
        .on_click(move |_, window, cx| on_open(window, cx))
        .child(banner)
        .child(ring)
        .child(body)
        .into_any_element()
}
