//! `elements/BotInvite.tsx`: the card for a bot invite link posted alone in
//! a message (`anchors.tsx`: `/bot/<id>`, `/b/<id>`, `?permissions=<n>`).
//! Avatar 48, the name with the Bot tag, the description (or "Add this bot
//! to a server or group."), and "Add bot", which opens the add-bot dialog.
//! A private or deleted bot says so at once.

use std::collections::HashMap;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Entity, FontWeight, IntoElement, ParentElement, SharedString, Styled, Window,
    div, px,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::is_rtl;
use crate::ui::kit::{Button, ButtonSize};

#[derive(Clone)]
enum Load {
    Loading,
    Ready(Box<v0::PublicBot>),
    Private,
}

/// One request per bot (the web's shared query).
#[derive(Default)]
struct Bots(HashMap<String, Load>);
impl gpui::Global for Bots {}

/// The bot of a message that is nothing but a bot link.
pub fn message_bot_link(content: &str) -> Option<(String, Option<i64>)> {
    let href = content.trim();
    if href.is_empty() || href.contains(char::is_whitespace) {
        return None;
    }
    let url = url::Url::parse(href).ok()?;
    if !matches!(url.scheme(), "https" | "http")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let segments: Vec<&str> = url.path().split('/').filter(|s| !s.is_empty()).collect();
    crate::ui::app_links::bot_link(&url, &segments)
}

fn files_url(state: &AppState, tag: &str, id: &str) -> Option<String> {
    if id.is_empty() {
        return None;
    }
    let base = state.config.as_ref()?.files_url()?;
    Some(format!("{}/{}/{}", base.trim_end_matches('/'), tag, id))
}

/// The card for bot `id`.
pub fn render(
    state: &Entity<AppState>,
    id: &str,
    permissions: Option<i64>,
    _window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    if !cx.has_global::<Bots>() {
        cx.set_global(Bots::default());
    }
    if !cx.global::<Bots>().0.contains_key(id) {
        cx.global_mut::<Bots>()
            .0
            .insert(id.to_owned(), Load::Loading);
        let (bot, key) = (id.to_owned(), id.to_owned());
        super::call(
            state,
            cx,
            move |api| async move { api.public_bot(&bot).await },
            move |r, cx| {
                let load = match r {
                    Ok(b) => Load::Ready(Box::new(b)),
                    Err(_) => Load::Private,
                };
                cx.global_mut::<Bots>().0.insert(key, load);
            },
        );
    }
    let load = cx
        .global::<Bots>()
        .0
        .get(id)
        .cloned()
        .unwrap_or(Load::Loading);
    let p = crate::ui::colors(cx);
    card(state, id, permissions, &load, &p, cx)
}

fn card(
    state: &Entity<AppState>,
    id: &str,
    permissions: Option<i64>,
    load: &Load,
    p: &Palette,
    cx: &App,
) -> AnyElement {
    let rtl = is_rtl();
    let s = state.read(cx);
    let bot = match load {
        Load::Ready(b) => Some(b.as_ref()),
        _ => None,
    };
    let avatar_url = bot
        .and_then(|b| files_url(s, "avatars", &b.avatar))
        .unwrap_or_else(|| {
            format!(
                "{}/users/{}/default_avatar",
                s.api_base.trim_end_matches('/'),
                id
            )
        });
    let name = bot
        .map(|b| b.username.clone())
        .unwrap_or_else(|| t("Bot").into_owned());
    let verified = bot.is_some_and(|b| b.verified);
    let line = match load {
        Load::Private => t("This bot is private or no longer exists.").into_owned(),
        Load::Ready(b) if !b.description.is_empty() => b.description.clone(),
        _ => t("Add this bot to a server or group.").into_owned(),
    };
    // `BotLabel`
    // (lane badges) the shared BotLabel
    let label = crate::ui::profile::bot_label(false, verified, id);
    let (st, bid) = (state.clone(), id.to_owned());
    let add = Button::new(SharedString::from(format!("bot-invite-add:{id}")))
        .label(t("Add bot").into_owned())
        .size(ButtonSize::Sm)
        .disabled(bot.is_none())
        .on_click(move |_, window, cx| {
            crate::ui::modals::bots::open_add_bot(window, cx, &st, &bid, permissions);
        });
    crate::ui::kit::hrow()
        .flex_wrap()
        .items_center()
        .gap(px(12.))
        // the width of every link card (event, gift, bot)
        .w(px(432.))
        .max_w_full()
        .my(px(4.))
        .px(px(16.))
        .py(px(12.))
        .rounded(px(10.))
        .bg(p.boxed)
        .border_1()
        .border_color(p.border_soft)
        .child(crate::ui::avatar::avatar(Some(avatar_url), 48., p, None))
        .child(
            v_flex()
                .flex_1()
                .min_w(px(200.))
                .gap(px(2.))
                .child(
                    crate::ui::kit::hrow()
                        .items_center()
                        .gap(px(6.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.fg_primary)
                        .child(div().min_w_0().truncate().child(name))
                        .child(label),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .text_color(p.fg_muted)
                        .text_ellipsis()
                        .line_clamp(2)
                        .child(line),
                ),
        )
        .child(
            div()
                .flex_shrink_0()
                .when(!rtl, |d| d.ml_auto())
                .when(rtl, |d| d.mr_auto())
                .child(add),
        )
        .into_any_element()
}
