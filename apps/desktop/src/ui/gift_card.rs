//! (lane plus) The gift card of a gift link posted in chat
//! (`components/ui/components/features/messaging/elements/GiftLink.tsx`,
//! P7-14): what it gives, from whom, and Redeem. A used or refunded link
//! says so; the buyer sees their own link as waiting.
//!
//! The card's data is cached per code for the whole app (the web's query
//! `["gift", code]`), so a card in a long chat is fetched once.

use std::collections::{HashMap, HashSet};

use gpui::{
    AnyElement, App, AsyncApp, Entity, FontWeight, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use crate::state::AppState;
use crate::ui::modals::frame;
use crate::ui::modals::plus::{self, BillErr};
use crate::ui::settings::parts::{self, Variant, hrow};
use crate::ui::{arg, colors, tf};

#[derive(Clone)]
enum Card {
    Loading,
    Missing,
    Gift(v0::GiftCode),
}

#[derive(Default)]
struct Cards {
    by_code: HashMap<String, Card>,
    redeeming: HashSet<String>,
}
impl gpui::Global for Cards {}

/// `GIFT_CODE`: 16 letters and digits without 0/O/1/I/l.
pub fn is_gift_code(code: &str) -> bool {
    code.len() == 16
        && code.chars().all(|c| matches!(c, '2'..='9' | 'A'..='H' | 'J' | 'K' | 'M' | 'N' | 'P'..='Z' | 'a'..='h' | 'j' | 'k' | 'm' | 'n' | 'p'..='z'))
}

/// The gift code of a message that is nothing but a gift link of the app
/// (`{app}/gift/<code>` or `{app}/i/{host}/gift/<code>`, the web's
/// `parseOwnLink` kind "gift"). The app's own address may be http on a
/// local stack; Zrzur's public hosts only over https.
pub fn code_in_message(content: &str) -> Option<String> {
    let url = content.trim();
    if url.contains(char::is_whitespace) {
        return None;
    }
    let app = crate::ui::modals::app_origin();
    let app_host = app
        .split("://")
        .nth(1)
        .unwrap_or_default()
        .trim_end_matches('/')
        .to_ascii_lowercase();
    let (https, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return None;
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = rest[..end].to_ascii_lowercase();
    if host.contains('@') {
        return None;
    }
    let own = ["zrzur.com", "www.zrzur.com", "app.zrzur.com", "beta.zrzur.com"];
    let ok_host = host == app_host || (https && own.contains(&host.as_str()));
    if !ok_host || rest[end..].contains(['?', '#']) {
        return None;
    }
    let segs: Vec<&str> = rest[end..].split('/').filter(|s| !s.is_empty()).collect();
    if rest.ends_with('/') {
        return None;
    }
    let segs = match segs.as_slice() {
        ["i", prefixed, tail @ ..] if prefixed.eq_ignore_ascii_case(&host) => tail.to_vec(),
        all => all.to_vec(),
    };
    match segs.as_slice() {
        ["gift", code] if is_gift_code(code) => Some((*code).to_owned()),
        _ => None,
    }
}

fn fetch(state: &Entity<AppState>, code: &str, cx: &mut App) {
    let Some(api) = state.read(cx).api.clone() else { return };
    let code = code.to_owned();
    cx.default_global::<Cards>()
        .by_code
        .entry(code.clone())
        .or_insert(Card::Loading);
    cx.spawn(async move |cx: &mut AsyncApp| {
        let path = format!("/billing/gifts/{}", zrzur_core::api::seg(&code));
        let r = crate::runtime::run(async move { api.get::<v0::GiftCode>(&path).await }).await;
        let _ = cx.update(|cx| {
            let card = match r {
                Ok(Ok(g)) => Card::Gift(g),
                _ => Card::Missing,
            };
            cx.default_global::<Cards>().by_code.insert(code, card);
            cx.refresh_windows();
        });
    })
    .detach();
}

/// (lane features, debug builds) the same as pressing "Redeem" on a gift card
#[cfg(debug_assertions)]
pub fn dev_redeem(state: &Entity<AppState>, code: &str, cx: &mut App) {
    redeem(state, code, cx);
}

fn redeem(state: &Entity<AppState>, code: &str, cx: &mut App) {
    let Some(api) = state.read(cx).api.clone() else { return };
    let code = code.to_owned();
    let state = state.clone();
    if !cx.default_global::<Cards>().redeeming.insert(code.clone()) {
        return;
    }
    cx.refresh_windows();
    cx.spawn(async move |cx: &mut AsyncApp| {
        let path = format!("/billing/gifts/{}/redeem", zrzur_core::api::seg(&code));
        let r = crate::runtime::run(async move { api.post::<v0::GiftCode>(&path, &serde_json::json!({})).await }).await;
        let _ = cx.update(|cx| {
            cx.default_global::<Cards>().redeeming.remove(&code);
            match r {
                Ok(Ok(g)) => {
                    cx.default_global::<Cards>().by_code.insert(code, Card::Gift(g));
                    plus::refresh(&state, cx);
                }
                other => {
                    let err = match &other {
                        Ok(Err(e)) => BillErr::from_api(e),
                        _ => BillErr::default(),
                    };
                    state.update(cx, |s, cx| s.show_error(plus::describe(&err), cx));
                    fetch(&state, &code, cx);
                }
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

/// The card for a gift code (`<GiftLink code>`). Fetches it the first time.
pub fn render(state: &Entity<AppState>, code: &str, _window: &mut Window, cx: &mut App) -> AnyElement {
    let card = cx.try_global::<Cards>().and_then(|c| c.by_code.get(code).cloned());
    let card = match card {
        Some(c) => c,
        None => {
            fetch(state, code, cx);
            Card::Loading
        }
    };
    let p = colors(cx);
    let base = hrow()
        .flex_wrap()
        .items_center()
        .gap(px(12.))
        .max_w(px(420.))
        .min_h(px(72.))
        .my(px(4.))
        .px(px(16.))
        .py(px(12.))
        .rounded(px(frame::BOX_RADIUS))
        .bg(frame::box_bg())
        .border_1()
        .border_color(frame::box_border());
    let line = |s: String| {
        div()
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(p.fg_muted)
            .line_clamp(2)
            .child(s)
    };
    let name = |s: String| {
        div()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.fg_primary)
            .child(div().truncate().child(s))
    };
    let info = || v_flex().flex_1().min_w(px(160.)).gap(px(4.));
    match card {
        Card::Loading => base
            .child(frame::spinner(
                p.accent,
                SharedString::from(format!("gift-load-{code}")),
            ))
            .child(line(t("Loading…").into_owned()))
            .into_any_element(),
        Card::Missing => base
            .child(
                info()
                    .child(name(t("Gift link").into_owned()))
                    .child(line(t("This gift link doesn't exist.").into_owned())),
            )
            .into_any_element(),
        Card::Gift(gift) => {
            let (me, giver) = {
                let s = state.read(cx);
                (
                    s.store.me.clone(),
                    s.store
                        .user(&gift.from)
                        .map(|_| s.store.display_name(&gift.from, None))
                        .unwrap_or_default(),
                )
            };
            let words = match gift.state {
                v0::GiftCodeState::Revoked => t("This gift was refunded.").into_owned(),
                v0::GiftCodeState::Redeemed if gift.redeemed_by.is_some() && gift.redeemed_by == me => {
                    t("You redeemed this gift.").into_owned()
                }
                v0::GiftCodeState::Redeemed => t("Someone redeemed this gift already.").into_owned(),
                v0::GiftCodeState::Open if Some(&gift.from) == me.as_ref() => {
                    t("Your gift, waiting to be redeemed").into_owned()
                }
                v0::GiftCodeState::Open => tf("A gift from {0}", &[arg(giver)]),
            };
            let open = matches!(gift.state, v0::GiftCodeState::Open);
            let note = gift.note.clone().filter(|n| open && !n.is_empty());
            let busy = cx.try_global::<Cards>().is_some_and(|c| c.redeeming.contains(code));
            let (st, c) = (state.clone(), code.to_owned());
            base.child(div().flex_none().w(px(40.)).flex().justify_center().child(plus::icon(
                "gift",
                28.,
                plus::premium(),
            )))
            .child(
                info()
                    .child(name(plus::gift_name(&gift.item)))
                    .child(line(words))
                    .when_some(note, |d, n| {
                        d.child(
                            div()
                                .text_size(px(13.))
                                .line_height(px(18.))
                                .text_color(p.fg_secondary)
                                .line_clamp(2)
                                .child(crate::ui::bidi_text::BidiText::new(
                                    SharedString::from(format!("gift-note-{code}")),
                                    format!("\u{201C}{n}\u{201D}"),
                                )),
                        )
                    }),
            )
            .when(open, |d| {
                d.child(
                    div().flex_none().ml_auto().child(
                        parts::button(
                            &p,
                            SharedString::from(format!("gift-redeem-{code}")),
                            t("Redeem").into_owned(),
                            Variant::Filled,
                        )
                        .h(px(36.))
                        .px(px(16.))
                        .when(busy, |b| b.opacity(0.5).cursor_default())
                        .when(!busy, |b| b.on_click(move |_, _, cx| redeem(&st, &c, cx))),
                    ),
                )
            })
            .into_any_element()
        }
    }
}
