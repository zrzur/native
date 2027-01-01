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
use crate::ui::colors;
use crate::ui::modals::frame;
use crate::ui::modals::plus::{self, BillErr};
use crate::ui::settings::parts::{self, Variant, hrow};

#[derive(Clone)]
enum Card {
    Loading,
    Missing,
    /// it could not be asked (no network, the server busy): ask again
    Failed,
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
    let own = [
        "zrzur.com",
        "www.zrzur.com",
        "app.zrzur.com",
        "beta.zrzur.com",
    ];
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

/// (lane giftupd) Development builds only: a local stack whose backend
/// predates K35 (no `POST /billing/gifts/lookup|redeem`, 404) is asked on
/// the older paths, so gift links can be tested there. A release build
/// never puts the code in a path.
async fn old_route_fallback(
    api: &zrzur_core::Api,
    code: &str,
    redeem: bool,
    first: Result<v0::GiftCode, zrzur_core::ApiError>,
) -> Result<v0::GiftCode, zrzur_core::ApiError> {
    #[cfg(debug_assertions)]
    if let Err(e) = &first
        && e.status() == Some(404)
        && is_gift_code(code)
    {
        return if redeem {
            api.post(
                &format!("/billing/gifts/{code}/redeem"),
                &serde_json::json!({}),
            )
            .await
        } else {
            api.get(&format!("/billing/gifts/{code}")).await
        };
    }
    let _ = (api, code, redeem);
    first
}

fn fetch(state: &Entity<AppState>, code: &str, cx: &mut App) {
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let code = code.to_owned();
    cx.default_global::<Cards>()
        .by_code
        .entry(code.clone())
        .or_insert(Card::Loading);
    cx.spawn(async move |cx: &mut AsyncApp| {
        let c = code.clone();
        let r = crate::runtime::run(async move {
            old_route_fallback(&api, &c, false, api.billing_gift::<v0::GiftCode>(&c).await).await
        })
        .await;
        let _ = cx.update(|cx| {
            let card = match r {
                Ok(Ok(g)) => Card::Gift(g),
                Ok(Err(e)) if e.status() == Some(404) => Card::Missing,
                // a lost connection must not say the gift doesn't exist
                _ => Card::Failed,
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
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let code = code.to_owned();
    let state = state.clone();
    if !cx.default_global::<Cards>().redeeming.insert(code.clone()) {
        return;
    }
    cx.refresh_windows();
    cx.spawn(async move |cx: &mut AsyncApp| {
        let c = code.clone();
        let r = crate::runtime::run(async move {
            old_route_fallback(
                &api,
                &c,
                true,
                api.billing_redeem_gift::<v0::GiftCode>(&c).await,
            )
            .await
        })
        .await;
        let _ = cx.update(|cx| {
            cx.default_global::<Cards>().redeeming.remove(&code);
            match r {
                Ok(Ok(g)) => {
                    cx.default_global::<Cards>()
                        .by_code
                        .insert(code, Card::Gift(g));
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
pub fn render(
    state: &Entity<AppState>,
    code: &str,
    _window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let card = cx
        .try_global::<Cards>()
        .and_then(|c| c.by_code.get(code).cloned());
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
        // the width of every link card (event, gift, bot)
        .w(px(432.))
        .max_w_full()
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
            .text_ellipsis()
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
        Card::Failed => base
            .child(
                info()
                    .child(name(t("Gift link").into_owned()))
                    .child(line(t("Something went wrong. Try again.").into_owned())),
            )
            .child(again(state, code, cx))
            .into_any_element(),
        Card::Gift(gift) => {
            let me = state.read(cx).store.me.clone();
            let mine = Some(&gift.from) == me.as_ref();
            let from_line =
                matches!(gift.state, v0::GiftCodeState::Open) && Some(&gift.from) != me.as_ref();
            let words = match gift.state {
                v0::GiftCodeState::Revoked => t("This gift was refunded.").into_owned(),
                v0::GiftCodeState::Redeemed
                    if gift.redeemed_by.is_some() && gift.redeemed_by == me =>
                {
                    t("You redeemed this gift.").into_owned()
                }
                v0::GiftCodeState::Redeemed => {
                    t("Someone redeemed this gift already.").into_owned()
                }
                v0::GiftCodeState::Open if Some(&gift.from) == me.as_ref() => {
                    t("Your gift, waiting to be redeemed").into_owned()
                }
                // (lane giftupd) the giver as avatar + name (people::chip), below
                v0::GiftCodeState::Open => String::new(),
            };
            let open = matches!(gift.state, v0::GiftCodeState::Open);
            let note = gift.note.clone().filter(|n| open && !n.is_empty());
            let busy = cx
                .try_global::<Cards>()
                .is_some_and(|c| c.redeeming.contains(code));
            let (st, c) = (state.clone(), code.to_owned());
            base.child(
                div()
                    .flex_none()
                    .w(px(40.))
                    .flex()
                    .justify_center()
                    .child(plus::icon("gift", 28., plus::premium())),
            )
            .child(
                info()
                    .child(name(plus::gift_name(&gift.item)))
                    .when(from_line, |d| {
                        d.child(from_row(state, &gift.from, 13., 18., cx))
                    })
                    .when(!from_line, |d| d.child(line(words)))
                    .when_some(note, |d, n| {
                        d.child(
                            div()
                                .text_size(px(13.))
                                .line_height(px(18.))
                                .text_color(p.fg_secondary)
                                .text_ellipsis()
                                .line_clamp(2)
                                .child(
                                    crate::ui::bidi_text::BidiText::new(
                                        SharedString::from(format!("gift-note-{code}")),
                                        format!("\u{201C}{n}\u{201D}"),
                                    )
                                    .align(crate::ui::side::of_text()),
                                ),
                        )
                    }),
            )
            // your own gift waits for someone else: no Redeem, as in its window
            .when(open && !mine, |d| {
                d.child(
                    div()
                        .flex_none()
                        .when(!crate::ui::is_rtl(), |d| d.ml_auto())
                        .when(crate::ui::is_rtl(), |d| d.mr_auto())
                        .child(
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

/// (lane giftupd) The gift dialog of a gift link opened from its address
/// (`GiftRedeem.tsx`), refined on Maher's word (2026-12-15): one close
/// (the title's X, no extra "Close"), the sender as their avatar and name
/// in one sentence ("A gift from <name>", no quotes), one main action in
/// the footer (Redeem), and the same dialog turns into the redeemed state
/// (no second dialog). Used, refunded, own and missing gifts say so.
pub fn redeem_frame(state: &Entity<AppState>, code: &str, cx: &mut App) -> frame::Frame {
    use crate::ui::dir_text;
    let card = cx
        .try_global::<Cards>()
        .and_then(|c| c.by_code.get(code).cloned());
    let card = match card {
        Some(c) => c,
        None => {
            fetch(state, code, cx);
            Card::Loading
        }
    };
    let p = colors(cx);
    let f = frame::Frame::new("gift-redeem").title(t("Gift").into_owned());
    let sentence = |s: String, color| {
        div()
            .text_size(px(14.))
            .line_height(px(20.))
            .text_color(color)
            .child(dir_text::says(s))
    };
    let mark = || {
        div()
            .flex_none()
            .w(px(40.))
            .flex()
            .justify_center()
            .child(plus::icon("gift", 28., plus::premium()))
    };
    match card {
        Card::Loading => f.child(
            hrow()
                .items_center()
                .gap(px(12.))
                .min_h(px(48.))
                .child(frame::spinner(
                    p.accent,
                    SharedString::from(format!("gift-dlg-load-{code}")),
                ))
                .child(sentence(t("Loading…").into_owned(), p.fg_muted)),
        ),
        Card::Missing => f.child(
            hrow()
                .items_center()
                .gap(px(12.))
                .min_h(px(48.))
                .child(mark())
                .child(sentence(
                    t("This gift link doesn't exist.").into_owned(),
                    p.fg_secondary,
                )),
        ),
        Card::Failed => f
            .child(
                hrow()
                    .items_center()
                    .gap(px(12.))
                    .min_h(px(48.))
                    .child(mark())
                    .child(div().flex_1().min_w_0().child(sentence(
                        t("Something went wrong. Try again.").into_owned(),
                        p.fg_secondary,
                    ))),
            )
            // the window's own button row, as in every dialog
            .action({
                let (st, c) = (state.clone(), code.to_owned());
                frame::Action::new(t("Try again").into_owned())
                    .on_click(move |_, cx| ask_again(&st, &c, cx))
            }),
        Card::Gift(gift) => {
            let me = state.read(cx).store.me.clone();
            let open = matches!(gift.state, v0::GiftCodeState::Open);
            let mine = Some(&gift.from) == me.as_ref();
            let status = match gift.state {
                v0::GiftCodeState::Revoked => Some(t("This gift was refunded.").into_owned()),
                v0::GiftCodeState::Redeemed
                    if gift.redeemed_by.is_some() && gift.redeemed_by == me =>
                {
                    Some(t("You redeemed this gift.").into_owned())
                }
                v0::GiftCodeState::Redeemed => {
                    Some(t("Someone redeemed this gift already.").into_owned())
                }
                v0::GiftCodeState::Open if mine => {
                    Some(t("Your gift, waiting to be redeemed").into_owned())
                }
                v0::GiftCodeState::Open => None,
            };
            let from = from_row(state, &gift.from, 14., 20., cx);
            let note = gift.note.clone().filter(|n| open && !n.trim().is_empty());
            let info = v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(16.))
                        .line_height(px(22.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.fg_primary)
                        .child(dir_text::says(plus::gift_name(&gift.item))),
                )
                // your own gift: no "a gift from" yourself
                .when(!mine, |d| d.child(from))
                .when_some(note, |d, n| {
                    d.child(
                        div()
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .text_color(p.fg_secondary)
                            .text_ellipsis()
                            .line_clamp(3)
                            .child(
                                crate::ui::bidi_text::BidiText::new(
                                    SharedString::from(format!("gift-dlg-note-{code}")),
                                    n,
                                )
                                .align(crate::ui::side::of_text()),
                            ),
                    )
                })
                .when_some(status, |d, s| d.child(sentence(s, p.fg_muted)));
            let body = hrow().items_start().gap(px(12.)).child(mark()).child(info);
            let f = f.child(body);
            if open && !mine {
                let busy = cx
                    .try_global::<Cards>()
                    .is_some_and(|c| c.redeeming.contains(code));
                let (st, c) = (state.clone(), code.to_owned());
                f.action(
                    frame::Action::new(t("Redeem").into_owned())
                        .loading(busy)
                        .disabled(busy)
                        .on_click(move |_, cx| redeem(&st, &c, cx)),
                )
            } else if let Some(wing) = waiting_wing(&gift, me.as_deref(), cx) {
                // Feathers do nothing until they sit on a server: say where next
                let st = state.clone();
                f.action(
                    frame::Action::new(t("Place").into_owned()).on_click(move |window, cx| {
                        plus::open_move_supercharge(window, cx, &st, &wing, None);
                    }),
                )
            } else {
                f
            }
        }
    }
}

/// A Feather of this gift that you redeemed and that is on no server or team.
fn waiting_wing(gift: &v0::GiftCode, me: Option<&str>, cx: &App) -> Option<String> {
    if !matches!(gift.item, v0::GiftItem::Wings { .. })
        || me.is_none()
        || gift.redeemed_by.as_deref() != me
    {
        return None;
    }
    plus::overview(cx)?
        .supercharges
        .iter()
        .find(|s| {
            matches!(s.source, v0::SuperchargeSource::Gift)
                && s.server_id.is_none()
                && s.team_id.is_none()
        })
        .map(|s| s.id.clone())
}

/// "Try again" of a gift that could not be asked for.
fn again(state: &Entity<AppState>, code: &str, cx: &App) -> AnyElement {
    let (st, c) = (state.clone(), code.to_owned());
    parts::button(
        &colors(cx),
        SharedString::from(format!("gift-again-{code}")),
        t("Try again").into_owned(),
        Variant::Tonal,
    )
    .flex_none()
    .on_click(move |_, _, cx| ask_again(&st, &c, cx))
    .into_any_element()
}

fn ask_again(state: &Entity<AppState>, code: &str, cx: &mut App) {
    cx.default_global::<Cards>()
        .by_code
        .insert(code.to_owned(), Card::Loading);
    fetch(state, code, cx);
    cx.refresh_windows();
}

/// (lane giftupd) "A gift from <giver>": the words around `{0}`, the giver
/// as `people::chip` (avatar + name, fetched when unknown, "Loading…"
/// meanwhile, never empty and never an id), in the page's direction.
fn from_row(state: &Entity<AppState>, from: &str, size: f32, line_h: f32, cx: &App) -> gpui::Div {
    use crate::ui::dir_text;
    let p = colors(cx);
    let template = t("A gift from {0}").into_owned();
    let (before, after) = template
        .split_once("{0}")
        .unwrap_or((template.as_str(), ""));
    let (before, after) = (before.trim().to_owned(), after.trim().to_owned());
    hrow()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .text_size(px(size))
        .line_height(px(line_h))
        .text_color(p.fg_secondary)
        .when(!before.is_empty(), |d| {
            d.child(div().flex_none().child(dir_text::says(before)))
        })
        .child(
            div()
                .min_w_0()
                .font_weight(FontWeight::SEMIBOLD)
                .child(crate::ui::people::chip(state, from, None, size + 6., cx)),
        )
        .when(!after.is_empty(), |d| {
            d.child(div().flex_none().child(dir_text::says(after)))
        })
}
