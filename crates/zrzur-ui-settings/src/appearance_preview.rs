//! (lane setx) `settings/user/appearance/LivePreview.tsx`: a miniature
//! Zrzur window drawn with the current appearance (colours and density),
//! clearly labelled sample data. The web keeps the component without
//! mounting it, so nothing mounts it here either (kept for later). The web's palette prop (previewing
//! a theme before choosing it) is left out: it draws the live tokens.

use gpui::{
    AnyElement, App, Hsla, IntoElement, ParentElement, Styled, div, img, prelude::FluentBuilder,
    px, rgb,
};
use gpui_component::{Icon, v_flex};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use super::parts::hrow;
use zrzur_design::Density;
use zrzur_ui_kit::colors;

fn icon(name: L, size: f32, color: Hsla) -> Icon {
    Icon::new(name).size(px(size)).text_color(color)
}

fn avatar(letter: &str, colour: u32, size: f32) -> AnyElement {
    div()
        .flex_none()
        .size(px(size))
        .rounded_full()
        .bg(rgb(colour))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(10.))
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(rgb(0x101217))
        .child(letter.to_owned())
        .into_any_element()
}

/// `LivePreview` with the live tokens.
pub fn preview(cx: &App) -> AnyElement {
    let p = colors(cx);
    let density = zrzur_ui_kit::theme_settings(cx).density;
    let (row_h, gap) = match density {
        Density::Compact => (20., 6.),
        Density::Spacious => (28., 14.),
        _ => (24., 10.),
    };
    let line = p.border_soft;
    let raised = p.card;
    let (fg, fg2, muted, accent) = (p.fg_primary, p.fg_secondary, p.fg_muted, p.accent);
    let bold = gpui::FontWeight::BOLD;
    let rtl = zrzur_ui_kit::is_rtl();

    // the rail: home, a divider, four servers, add
    let mut rail = v_flex()
        .flex_none()
        .w(px(44.))
        .items_center()
        .gap(px(6.))
        .py(px(8.))
        .bg(p.bg_rail)
        .child(
            div()
                .size(px(28.))
                .rounded(px(10.))
                .bg(accent)
                .flex()
                .items_center()
                .justify_center()
                .child(img("frame/mark-white.svg").size(px(18.))),
        );
    rail = rail.child(div().w(px(16.)).h(px(1.)).bg(line));
    for (i, letter) in ["Z", "G", "A", "S"].iter().enumerate() {
        rail = rail.child(
            div()
                .relative()
                .size(px(28.))
                .rounded(px(10.))
                .bg(raised)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(10.))
                .font_weight(bold)
                .text_color(fg2)
                .child(letter.to_string())
                .when(i == 0, |d| {
                    d.child(
                        div()
                            .absolute()
                            .when(rtl, |d| d.right(px(-8.)))
                            .when(!rtl, |d| d.left(px(-8.)))
                            .top(px(5.))
                            .w(px(3.))
                            .h(px(18.))
                            .rounded(px(2.))
                            .bg(fg),
                    )
                }),
        );
    }
    rail = rail.child(
        div()
            .size(px(28.))
            .rounded(px(10.))
            .border_1()
            .border_color(line)
            .flex()
            .items_center()
            .justify_center()
            .child(icon(L::Plus, 14., muted)),
    );

    // the channel list
    let channel = |name: String, ic: L, selected: bool, unread: bool| {
        hrow()
            .h(px(row_h))
            .items_center()
            .gap(px(5.))
            .px(px(6.))
            .rounded(px(4.))
            .text_color(if selected || unread { fg } else { muted })
            .when(selected, |d| d.bg(p.selected))
            .when(unread, |d| d.font_weight(gpui::FontWeight::SEMIBOLD))
            .child(icon(ic, 14., if selected { fg } else { muted }))
            .child(div().truncate().child(name))
    };
    let category = |name: String| {
        hrow()
            .mt(px(6.))
            .px(px(2.))
            .gap(px(3.))
            .items_center()
            .text_size(px(10.))
            .font_weight(bold)
            .text_color(muted)
            .child(icon(L::ChevronDown, 10., muted))
            .child(name)
    };
    let sidebar = v_flex()
        .flex_none()
        .w(px(150.))
        .min_w_0()
        .bg(p.bg_sidebar)
        .when(rtl, |d| d.border_l_1())
        .when(!rtl, |d| d.border_r_1())
        .border_color(line)
        .child(
            hrow()
                .h(px(34.))
                .px(px(10.))
                .items_center()
                .justify_between()
                .border_b_1()
                .border_color(line)
                .text_size(px(12.))
                .font_weight(bold)
                .child(div().truncate().child(t("Zrzur Lounge").into_owned()))
                .child(icon(L::ChevronDown, 12., muted)),
        )
        .child(
            v_flex()
                .flex_1()
                .gap(px(1.))
                .p(px(6.))
                .child(category(t("TEXT").into_owned()))
                .child(channel(t("general").into_owned(), L::Hash, true, false))
                .child(channel(t("clips").into_owned(), L::Hash, false, true))
                .child(channel("lfg".into(), L::Hash, false, false))
                .child(category(t("VOICE").into_owned()))
                .child(channel(
                    t("Lobby").into_owned(),
                    L::Headphones,
                    false,
                    false,
                )),
        )
        .child(
            hrow()
                .h(px(40.))
                .px(px(8.))
                .gap(px(6.))
                .items_center()
                .bg(p.bg_rail)
                .border_t_1()
                .border_color(line)
                .child(avatar("Y", 0xE089B0, 24.))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .font_weight(bold)
                                .truncate()
                                .child(t("You").into_owned()),
                        )
                        .child(
                            div()
                                .text_size(px(10.))
                                .text_color(muted)
                                .child(t("Online").into_owned()),
                        ),
                )
                .child(
                    hrow()
                        .gap(px(4.))
                        .child(icon(L::Mic, 14., fg2))
                        .child(icon(L::Headphones, 14., fg2))
                        .child(icon(L::Settings, 14., fg2)),
                ),
        );

    // the chat
    let message = |letter: &str, colour: u32, name: &str, time: String, body: AnyElement| {
        hrow()
            .items_start()
            .gap(px(8.))
            .child(avatar(letter, colour, 24.))
            .child(
                v_flex()
                    .min_w_0()
                    .child(
                        hrow()
                            .items_center()
                            .gap(px(4.))
                            .child(div().font_weight(bold).child(name.to_owned()))
                            .child(div().text_size(px(10.)).text_color(muted).child(time)),
                    )
                    .child(body),
            )
    };
    let you = t("You").into_owned();
    let mira = message(
        "M",
        0x3DBFB8,
        "Mira",
        t("Today 19:02").into_owned(),
        div()
            .text_color(fg2)
            .child(t("Anyone up for ranked tonight?").into_owned())
            .into_any_element(),
    );
    let kai = message(
        "K",
        0x8B7CF0,
        "Kai",
        t("Today 19:04").into_owned(),
        v_flex()
            .child(
                hrow()
                    .flex_wrap()
                    .gap(px(3.))
                    .text_color(fg2)
                    .child(t("In!").into_owned())
                    .child(
                        div()
                            .px(px(3.))
                            .rounded(px(3.))
                            .text_color(accent)
                            .bg(accent.opacity(0.18))
                            .child(format!("@{you}")),
                    )
                    .child(t("bring the new strat.").into_owned()),
            )
            .child(
                hrow().child(
                    hrow()
                        .mt(px(4.))
                        .px(px(6.))
                        .py(px(1.))
                        .gap(px(3.))
                        .rounded(px(6.))
                        .text_size(px(10.))
                        .text_color(fg)
                        .bg(accent.opacity(0.16))
                        .border_1()
                        .border_color(accent.opacity(0.5))
                        .child("🔥")
                        .child("3"),
                ),
            )
            .into_any_element(),
    );
    let chat = v_flex()
        .flex_1()
        .min_w_0()
        .bg(p.bg_chat)
        .child(
            hrow()
                .h(px(34.))
                .px(px(12.))
                .items_center()
                .justify_between()
                .border_b_1()
                .border_color(line)
                .font_weight(bold)
                .child(
                    hrow()
                        .gap(px(4.))
                        .items_center()
                        .child(icon(L::Hash, 14., muted))
                        .child(t("general").into_owned()),
                )
                .child(
                    hrow()
                        .gap(px(8.))
                        .child(icon(L::Pin, 14., muted))
                        .child(icon(L::Users, 14., muted))
                        .child(icon(L::Search, 14., muted)),
                ),
        )
        .child(
            v_flex()
                .flex_1()
                .justify_end()
                .gap(px(gap))
                .px(px(12.))
                .py(px(10.))
                .child(mira)
                .child(kai),
        )
        .child(
            hrow()
                .h(px(30.))
                .mx(px(10.))
                .mb(px(10.))
                .px(px(10.))
                .gap(px(8.))
                .items_center()
                .rounded(px(6.))
                .bg(raised)
                .child(icon(L::CirclePlus, 14., muted))
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .text_color(muted)
                        .child(t("Message #general").into_owned()),
                )
                .child(icon(L::FaceSlightlySmiling, 14., muted))
                .child(icon(L::Send, 14., muted)),
        );

    // the members
    let mut members = v_flex()
        .flex_none()
        .w(px(120.))
        .gap(px(4.))
        .px(px(8.))
        .py(px(12.))
        .bg(p.bg_sidebar)
        .when(rtl, |d| d.border_r_1())
        .when(!rtl, |d| d.border_l_1())
        .border_color(line)
        .child(
            div()
                .mb(px(2.))
                .px(px(4.))
                .text_size(px(10.))
                .font_weight(bold)
                .text_color(muted)
                .child(t("ONLINE — 3").into_owned()),
        );
    for (name, colour) in [
        ("Mira".to_owned(), 0x3DBFB8),
        ("Kai".to_owned(), 0x8B7CF0),
        (you.clone(), 0xE089B0),
    ] {
        let letter: String = name.chars().next().map(String::from).unwrap_or_default();
        members = members.child(
            hrow()
                .h(px(row_h))
                .px(px(4.))
                .gap(px(6.))
                .items_center()
                .text_color(fg2)
                .child(avatar(&letter, colour, 18.))
                .child(div().truncate().child(name)),
        );
    }

    hrow()
        .relative()
        .w_full()
        .h(px(268.))
        .items_stretch()
        .rounded(px(10.))
        .overflow_hidden()
        .border_1()
        .border_color(p.float_border)
        .bg(p.bg_app)
        .text_color(fg)
        .text_size(px(11.))
        .line_height(px(15.))
        .child(rail)
        .child(sidebar)
        .child(chat)
        .child(members)
        .child(
            div()
                .absolute()
                .bottom(px(8.))
                .when(rtl, |d| d.left(px(8.)))
                .when(!rtl, |d| d.right(px(8.)))
                .px(px(8.))
                .py(px(2.))
                .rounded_full()
                .text_size(px(10.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(fg2)
                .bg(raised.opacity(0.85))
                .border_1()
                .border_color(line)
                .child(t("Preview · sample data").into_owned()),
        )
        .into_any_element()
}
