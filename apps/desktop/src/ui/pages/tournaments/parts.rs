//! (lane pages) `tournaments/parts.tsx`: the small shared pieces of the
//! tournament pages (status chips, the live badge, an empty state, the
//! level lock, errors, a confirm-twice button, boxes and facts).

#[allow(unused_imports)]
use gpui::StyledImage as _;
use gpui::{
    AnyElement, App, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_i18n::{t, t_ctx};

use super::super::super::home_kit::{self as kit, hrow, tok};
use super::super::super::settings::parts::{self as sp, Variant};
use super::data::Fail;
use super::labels::Tone;

/// `--z-live-badge`
pub fn live_red() -> Hsla {
    tok::hex(0xD62C36)
}

/// `--z-gold`
pub fn gold() -> Hsla {
    tok::hex(0xFFD66B)
}

pub fn tone_color(tone: Tone) -> Hsla {
    match tone {
        Tone::Success => tok::success(),
        Tone::Warning => tok::warning(),
        Tone::Danger => tok::danger(),
        Tone::Quiet => tok::fg_muted(),
        Tone::Champion => gold(),
    }
}

/// `LiveBadge`: red, white capitals.
pub fn live_badge(label: impl Into<SharedString>, small: bool) -> gpui::Div {
    let label: SharedString = label.into();
    let label: SharedString = if zrzur_i18n::locale().code() == "ar" {
        label
    } else {
        label.to_uppercase().into()
    };
    div()
        .flex_none()
        .flex()
        .items_center()
        .min_h(px(if small { 16. } else { 20. }))
        .px(px(if small { 5. } else { 7. }))
        .rounded(px(if small { 3. } else { 4. }))
        .bg(live_red())
        .text_color(gpui::white())
        .text_size(px(if small { 10. } else { 11. }))
        .line_height(px(if small { 12. } else { 14. }))
        .font_weight(FontWeight::EXTRA_BOLD)
        .whitespace_nowrap()
        .child(label)
}

/// `Chip`: a faint square tag, the state's mark in its colour.
pub fn chip(icon: Option<&str>, dot: Hsla, fg: Hsla, label: impl Into<SharedString>) -> gpui::Div {
    hrow()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .min_h(px(24.))
        .when(!crate::ui::is_rtl(), |d| d.pl(px(8.)).pr(px(9.)))
        .when(crate::ui::is_rtl(), |d| d.pr(px(8.)).pl(px(9.)))
        .rounded(px(8.))
        .bg(tok::fg_primary().opacity(0.07))
        .text_size(px(12.))
        .line_height(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .whitespace_nowrap()
        .when_some(icon, |d, i| d.child(any_icon(i, 14., dot)))
        .child(label.into())
}

/// (lane tourney) A web icon by name: home_kit's set, or the menus' Hugeicons
/// for the few the tournament pages use beyond it.
pub fn any_icon(name: &str, size: f32, color: Hsla) -> gpui::Img {
    match name {
        "flag" | "hand-waving" | "prohibit" | "star" | "gavel" | "dots-six-vertical" | "trash"
        | "question" => crate::ui::menus::icons::icon(name, size, color),
        _ => kit::icon(name, size, color),
    }
}

pub fn tone_chip(tone: Tone, label: impl Into<SharedString>) -> gpui::Div {
    let icon = match tone {
        Tone::Warning => Some("clock"),
        Tone::Danger => Some("warning-octagon"),
        Tone::Champion => Some("trophy"),
        _ => None,
    };
    let fg = match tone {
        Tone::Danger => tok::danger(),
        Tone::Quiet => tok::fg_muted(),
        _ => tok::fg_primary(),
    };
    let c = chip(icon, tone_color(tone), fg, label);
    if tone == Tone::Champion {
        c.bg(gold().opacity(0.13))
    } else {
        c
    }
}

/// `StatusChip`: a live tournament (with a match in play) is the live
/// badge; the others a chip with the state's icon.
pub fn status_chip(status: &str, label: String, live: Option<bool>) -> AnyElement {
    if status == "Running" && live != Some(false) {
        return live_badge(label, false).into_any_element();
    }
    let icon = match status {
        "Draft" => Some("pencil-simple"),
        "Registration" => Some("user-plus"),
        // no tick shapes in states (owner, 2026-12-08): a raised hand, the finish flag
        "CheckIn" => Some("hand-waving"),
        "Finished" => Some("flag"),
        "Cancelled" => Some("stop"), // (lane detailA) no cross shapes: a stop square
        _ => None,
    };
    let (dot, fg) = match status {
        "Registration" | "CheckIn" => (tok::accent(), tok::fg_primary()),
        "Running" => (tok::fg_muted(), tok::fg_primary()),
        "Finished" => (tok::fg_secondary(), tok::fg_secondary()),
        "Cancelled" => (tok::danger(), tok::danger()),
        _ => (tok::fg_muted(), tok::fg_secondary()),
    };
    let label = if status == "Running" {
        t_ctx("tournament status", "In progress").into_owned()
    } else {
        label
    };
    chip(icon, dot, fg, label).into_any_element()
}

/// `EmptyState`: an icon, the words, a hint, on the page.
pub fn empty_state(
    icon: &str,
    title: impl Into<SharedString>,
    hint: Option<String>,
    action: Option<AnyElement>,
) -> gpui::Div {
    v_flex()
        .items_center()
        .gap(px(8.))
        .py(px(48.))
        .px(px(16.))
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(tok::fg_secondary())
        .child(kit::icon(icon, 40., tok::fg_muted()))
        .child(
            div()
                .text_center()
                .text_size(px(15.))
                .font_weight(FontWeight(650.))
                .text_color(tok::fg_primary())
                .child(crate::ui::dir_text::says(title.into())), // (lane sweep) Arabic full stop at the end
        )
        .when_some(hint, |d, h| {
            d.child(div().text_center().child(crate::ui::dir_text::says(h)))
        })
        .when_some(action, |d, a| d.child(a))
}

/// `Problem`: a line of trouble, in the danger colour.
pub fn problem() -> gpui::Div {
    hrow()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .p(px(12.))
        .rounded(px(12.))
        .bg(tok::danger().opacity(0.08))
        .text_size(px(14.))
        .text_color(tok::fg_primary())
}

/// `Note`
pub fn note(text: impl Into<SharedString>) -> gpui::Div {
    kit::start(div())
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(tok::fg_secondary())
        // (lane pagesx) Arabic: the sentence's own direction (its full stop at the left end)
        .child(crate::ui::dir_text::says(text.into()))
}

/// `Box`: a group, as the groups in Settings.
pub fn boxed() -> gpui::Div {
    v_flex()
        .min_w_0()
        .p(px(20.))
        .gap(px(12.))
        .rounded(px(crate::ui::kit::shape::card()))
        .bg(tok::box_bg())
        .border_1()
        .border_color(tok::card_border())
}

/// `BoxHead`
pub fn box_head(title: impl Into<SharedString>) -> gpui::Div {
    kit::start(div())
        .text_size(px(15.))
        .line_height(px(22.))
        .font_weight(FontWeight(650.))
        .text_color(tok::fg_primary())
        .child(title.into())
}

/// One fact: its term over its value (`Facts`).
pub fn fact(term: impl Into<SharedString>, value: impl IntoElement) -> gpui::Div {
    v_flex()
        .min_w(px(160.))
        .flex_1()
        .gap(px(2.))
        .child(
            div()
                .text_size(px(12.))
                .line_height(px(16.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(tok::fg_muted())
                .child(term.into()),
        )
        .child(
            div()
                .text_size(px(14.))
                .line_height(px(20.))
                .text_color(tok::fg_primary())
                .child(value),
        )
}

/// `LevelLock`: "Level 3", opens the server's Wings settings.
pub fn level_lock(
    state: &gpui::Entity<crate::state::AppState>,
    server: Option<String>,
    level: i64,
) -> AnyElement {
    let st = state.clone();
    hrow()
        .id(SharedString::from(format!("level-lock-{level}")))
        .flex_none()
        .items_center()
        .gap(px(4.))
        .min_h(px(20.))
        .px(px(6.))
        .rounded(px(999.))
        .border_1()
        .border_color(tok::border_subtle())
        .bg(tok::bg_input())
        .text_size(px(11.))
        .line_height(px(16.))
        .font_weight(FontWeight(650.))
        .text_color(tok::fg_secondary())
        .hover(|d| d.text_color(tok::fg_primary()))
        .cursor_pointer()
        .child(gpui_component::Icon::new(gpui_kit_assets::IconName::Lock).size(px(12.)))
        .child(crate::ui::dir_text::says_line(crate::ui::tf(
            "Level {0}",
            &[level.into()],
        )))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            if let Some(server) = server.clone() {
                open_server_settings(&st, &server, "wings", window, cx);
            }
        })
        .into_any_element()
}

/// Server settings at one page (`openModal({ type: "settings", … })`).
pub fn open_server_settings(
    state: &gpui::Entity<crate::state::AppState>,
    server: &str,
    page: &str,
    window: &mut Window,
    cx: &mut App,
) {
    let _ = window;
    let target = crate::state::SettingsTarget::Server {
        server: server.to_owned(),
        page: page.to_owned(),
    };
    state.update(cx, |s, cx| s.open_settings(target, cx));
}

/// `TournamentError`: the error, a level lock when a level is needed, or
/// the "turned off" text.
pub fn error_line(
    state: &gpui::Entity<crate::state::AppState>,
    fail: &Fail,
    server: Option<String>,
) -> AnyElement {
    if fail.disabled() {
        // (lane functest) wraps inside the box (was: one line running past
        // its right edge, cut off by the window)
        return div()
            .flex_1()
            .min_w_0()
            .child(crate::ui::dir_text::says(t("Tournaments are turned off in this server. Someone who can manage the server can turn them on in Server settings → Tournaments.")))
            .into_any_element();
    }
    hrow()
        .flex_wrap()
        .items_center()
        .gap(px(6.))
        .child(fail.text.clone())
        .when_some(fail.level_required(), |d, level| {
            d.child(level_lock(state, server, level))
        })
        .into_any_element()
}

/// `ConfirmButton`: the first press arms it ("Press again to confirm"),
/// the second runs it. `armed` lives in the view.
pub fn confirm_button(
    p: &crate::theme::Palette,
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    armed: bool,
    danger: bool,
    on_press: impl Fn(&mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let variant = if armed || danger {
        Variant::Danger
    } else {
        Variant::Tonal
    };
    let text: SharedString = if armed {
        t("Press again to confirm").into_owned().into()
    } else {
        label.into()
    };
    sp::button(p, id, text, variant).on_click(move |_, window, cx| on_press(window, cx))
}

/// `Tabs` of a page: underlined tabs in a row.
pub fn tab(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    selected: bool,
    badge: Option<usize>,
) -> gpui::Stateful<gpui::Div> {
    let id: SharedString = id.into();
    hrow()
        .id(id)
        .flex_none()
        .h(px(40.))
        .px(px(4.))
        .gap(px(6.))
        .items_center()
        .border_b_2()
        .border_color(if selected {
            tok::accent()
        } else {
            gpui::transparent_black()
        })
        .text_size(px(14.))
        .font_weight(if selected {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(if selected {
            tok::fg_primary()
        } else {
            tok::fg_secondary()
        })
        .hover(|d| d.text_color(tok::fg_primary()))
        .cursor_pointer()
        .whitespace_nowrap()
        .child(label.into())
        .when_some(badge.filter(|n| *n > 0), |d, n| {
            d.child(
                div()
                    .min_w(px(18.))
                    .h(px(18.))
                    .px(px(5.))
                    .rounded(px(999.))
                    .bg(tok::warning())
                    .text_color(gpui::black())
                    .text_size(px(11.))
                    .font_weight(FontWeight::BOLD)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(n.to_string()),
            )
        })
}

/// (lane events) `SubFilters`: one segmented control for filters inside a
/// tab, a quiet track (4 %), the chosen part raised; never like the page tabs.
pub fn sub_filters() -> gpui::Div {
    hrow()
        .flex_none()
        .flex_wrap()
        .gap(px(2.))
        .p(px(3.))
        .rounded(px(crate::ui::kit::shape::button()))
        .bg(tok::fg_primary().opacity(0.04))
}

/// (lane events) One part of [`sub_filters`]: the label and its count.
pub fn sub_filter(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    count: Option<String>,
    on: bool,
) -> gpui::Stateful<gpui::Div> {
    hrow()
        .id(id.into())
        .items_center()
        .gap(px(6.))
        .min_h(px(30.))
        .px(px(12.))
        .rounded(px(8.))
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(if on {
            tok::fg_primary()
        } else {
            tok::fg_secondary()
        })
        .when(on, |d| {
            d.bg(tok::nav_selected()).shadow(vec![gpui::BoxShadow {
                color: gpui::black().opacity(0.25),
                offset: gpui::point(px(0.), px(1.)),
                blur_radius: px(2.),
                spread_radius: px(0.),
                inset: false,
            }])
        })
        .cursor_pointer()
        .hover(|d| d.text_color(tok::fg_primary()))
        .child(label.into())
        .when_some(count, |d, c| {
            d.child(
                div()
                    .text_size(px(12.))
                    .text_color(tok::fg_muted())
                    .child(c),
            )
        })
}

/// A row of [`tab`]s with a quiet line under it.
pub fn tabs() -> gpui::Div {
    hrow()
        .w_full()
        .gap(px(20.))
        .items_end()
        .border_b_1()
        .border_color(tok::border_subtle())
        .overflow_hidden()
}

/// `GameArt`: the game's picture. Without one, the game's short name on a
/// tone of its hue (`art_rule::initials_mark`).
pub fn game_art(
    state: &crate::state::AppState,
    tournament: &serde_json::Value,
    size: f32,
    radius: f32,
) -> AnyElement {
    let pictures = super::data::game_pictures(state, tournament, size >= 48.);
    let frame = div()
        .flex_none()
        .size(px(size))
        .rounded(px(radius))
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center();
    match pictures.into_iter().next() {
        Some(url) => frame
            .child(
                gpui::img(url)
                    .size_full()
                    .rounded(px(radius))
                    .object_fit(gpui::ObjectFit::Cover),
            )
            .into_any_element(),
        // (lane events, Maher 2026-12-15: the controller in an empty frame looked
        // bad) the web's `[data-initials]` mark: the game's hue and short name
        None => {
            super::super::art_rule::initials_mark(&super::data::game_name(tournament), size, radius)
        }
    }
}
