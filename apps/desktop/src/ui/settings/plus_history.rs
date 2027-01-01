//! (lane plus) Settings → Zrzur Feather → Your subscriptions → Billing
//! history, ported from the web's
//! `settings/user/subscriptions/BillingHistory.tsx`: every payment and
//! renewal, newest first, with invoice and receipt links (provider pages
//! only) and the right to withdraw.

use gpui::{
    AnyElement, App, Context, Entity, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement as _, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_i18n::{t, t_args};

use super::parts::{self, Variant, hrow, section};
use crate::state::AppState;
use crate::ui::modals::plus::{self as billing, BillErr};
use crate::ui::{arg, colors, tf};

pub struct BillingHistory {
    state: Entity<AppState>,
    /// `None` until they loaded once
    pub orders: Option<Vec<v0::Order>>,
    /// the last load got no answer: said, never "No payments yet"
    failed: bool,
    /// the order being withdrawn from, after a first press asks to confirm
    confirming: Option<String>,
    busy: bool,
    error: Option<String>,
}

impl BillingHistory {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        let mut me = Self {
            state,
            orders: None,
            failed: false,
            confirming: None,
            busy: false,
            error: None,
        };
        me.load(cx);
        me
    }

    /// `billingApi.orders` (refetched after a purchase or a refresh).
    pub fn load(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let r =
                crate::runtime::run(
                    async move { api.get::<Vec<v0::Order>>("/billing/orders").await },
                )
                .await;
            let _ = this.update(cx, |v, cx| {
                match r {
                    Ok(Ok(o)) => {
                        v.orders = Some(o);
                        v.failed = false;
                    }
                    // what is shown stays
                    _ => v.failed = true,
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// `withdraw`: the first press asks, the second withdraws.
    fn withdraw(&mut self, id: String, cx: &mut Context<Self>) {
        if self.confirming.as_deref() != Some(id.as_str()) {
            self.confirming = Some(id);
            cx.notify();
            return;
        }
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        self.busy = true;
        self.error = None;
        cx.notify();
        let state = self.state.clone();
        cx.spawn(async move |this, cx| {
            let r = crate::runtime::run(async move { api.billing_withdraw_order(&id).await }).await;
            let _ = this.update(cx, |v, cx| {
                v.busy = false;
                match r {
                    Ok(Ok(_)) => {
                        v.confirming = None;
                        billing::refresh(&state, cx);
                        v.load(cx);
                    }
                    Ok(Err(e)) => v.error = Some(billing::describe(&BillErr::from_api(&e))),
                    Err(_) => v.error = Some(billing::describe(&BillErr::default())),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

/// `useTierName`
fn tier_name(kind: &str) -> String {
    match kind {
        "Boost" => t("Promoted").into_owned(),
        "SuperBoost" => t("Spotlight").into_owned(),
        "MegaBoost" => t("Headline").into_owned(),
        "TopRow" => t("Top row").into_owned(),
        other => other.to_owned(),
    }
}

/// `iconOf`: what kind of thing a payment bought.
fn icon_of(product: &v0::OrderProduct) -> &'static str {
    use v0::OrderProduct as P;
    match product {
        P::PlusGift { .. } | P::GiftCode { .. } => "gift",
        P::DiscoverBoost { .. } | P::DiscoverPromoted { .. } => "rocket-launch",
        _ => "feather",
    }
}

/// `what`: a payment in words.
fn what(order: &v0::Order, state: &AppState) -> String {
    use v0::OrderProduct as P;
    let renewal = matches!(order.kind, v0::OrderKind::Renewal);
    let user = |id: &str| crate::ui::people::name_in(&state.store, id, None);
    let server = |id: &str| {
        state
            .store
            .servers
            .get(id)
            .map(|s| s.name.clone())
            .unwrap_or_default()
    };
    let plus_gift = |months: u32| billing::gift_name(&v0::GiftItem::Plus { months });
    match &order.product {
        P::Plus if renewal => t("Zrzur Feather, monthly renewal").into_owned(),
        P::Plus => t("Zrzur Feather, monthly").into_owned(),
        P::PlusYear => t("Zrzur Plus, one year").into_owned(),
        P::PlusGift {
            user: u, months, ..
        } if state.store.user(u).is_some() => t_args(
            "Gift for {name}: {gift}",
            &[("name", arg(user(u))), ("gift", arg(plus_gift(*months)))],
        ),
        P::PlusGift { months, .. } => plus_gift(*months),
        P::Supercharge {
            server: s,
            quantity,
            ..
        } => {
            let name = server(s);
            let count = order.quantity.max(quantity.unwrap_or(1)).max(1);
            // for a team, or a server you left: no name to show
            if name.is_empty() {
                if renewal {
                    t("Wings renewal").into_owned()
                } else {
                    tf(
                        "{0, plural, one {# Wing} other {# Wings}}",
                        &[crate::ui::home_kit::n(count as i64)],
                    )
                }
            } else if renewal {
                t_args("Wings renewal, {name}", &[("name", arg(name))])
            } else if count > 1 {
                t_args(
                    "{count} Wings, {name}",
                    &[
                        ("count", arg(billing::digits(count as u64))),
                        ("name", arg(name)),
                    ],
                )
            } else {
                t_args("Wing, {name}", &[("name", arg(name))])
            }
        }
        P::DiscoverBoost { server: s, kind } => t_args(
            "{tier} on Discover, {name}",
            &[("tier", arg(tier_name(kind))), ("name", arg(server(s)))],
        ),
        P::BotBoost { bot, kind } => t_args(
            "{tier} on Discover, {name}",
            &[("tier", arg(tier_name(kind))), ("name", arg(user(bot)))],
        ),
        P::BotPromoted { bot, .. } => t_args(
            "{0} on Discover, {name}",
            &[("0", arg(tier_name("TopRow"))), ("name", arg(user(bot)))],
        ),
        P::DiscoverPromoted { server: s, .. } => t_args(
            "{0} on Discover, {name}",
            &[("0", arg(tier_name("TopRow"))), ("name", arg(server(s)))],
        ),
        P::GiftCode { item, .. } => t_args(
            "Gift link: {gift}",
            &[("gift", arg(billing::gift_name(item)))],
        ),
    }
}

/// `status`
fn status(order: &v0::Order) -> String {
    use v0::OrderStatus as S;
    match order.status {
        S::Created | S::Pending => t("Waiting for payment"),
        S::RequiresAction => t("Needs your confirmation"),
        S::Processing => t("Being confirmed"),
        S::Paid => t("Payment received"),
        S::Failed if matches!(order.kind, v0::OrderKind::Renewal) => t("Renewal payment failed"),
        S::Failed => t("Payment failed"),
        S::Cancelled => t("Cancelled"),
        S::Refunded => t("Refunded"),
        S::PartiallyRefunded => t("Partly refunded"),
        S::Disputed => t("Disputed"),
    }
    .into_owned()
}

fn date_time<T: serde::Serialize>(ts: &T) -> String {
    billing::ts_unix(ts)
        .map(|u| {
            crate::ui::time::timestamp(u, zrzur_markdown::TimestampStyle::ShortDateTime)
                .trim()
                .to_owned()
        })
        .unwrap_or_default()
}

/// A provider link (`Invoice`, `Receipt`): opens in the browser only after
/// the provider check.
fn link_button(
    p: &crate::theme::Palette,
    id: SharedString,
    glyph: &str,
    label: String,
    url: String,
) -> AnyElement {
    hrow()
        .id(id)
        .h(px(28.))
        .px(px(10.))
        .gap(px(6.))
        .rounded(px(8.))
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.fg_primary)
        .bg(p.fg_primary.opacity(0.06))
        .border_1()
        .border_color(p.fg_primary.opacity(0.08))
        .cursor_pointer()
        .hover({
            let c = p.fg_primary.opacity(0.10);
            move |d| d.bg(c)
        })
        .child(billing::icon(glyph, 14., p.fg_secondary))
        .child(label)
        .on_click(move |_, _, cx: &mut App| {
            let _ = billing::open_provider_page(cx, &url);
        })
        .into_any_element()
}

impl Render for BillingHistory {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let sec = section(t("Billing history").into_owned())
            .description(t("Every payment and renewal. Test payments are marked.").into_owned());
        let empty = |text: String| {
            div()
                .px(px(16.))
                .py(px(14.))
                .text_size(px(13.))
                .text_color(p.fg_muted)
                .child(text)
        };

        let orders = match &self.orders {
            None if self.failed => {
                let again = cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
                    this.failed = false;
                    this.load(cx);
                    cx.notify();
                });
                return sec
                    .child(
                        hrow()
                            .w_full()
                            .justify_between()
                            .child(empty(t("Billing history couldn't be loaded.").into_owned()))
                            .child(
                                div().px(px(16.)).child(
                                    parts::button(
                                        &p,
                                        "history-again",
                                        t("Try again").into_owned(),
                                        Variant::Tonal,
                                    )
                                    .on_click(again),
                                ),
                            ),
                    )
                    .render(&p);
            }
            None => return sec.child(empty(t("Loading…").into_owned())).render(&p),
            Some(o) if o.is_empty() => {
                return sec
                    .child(empty(t("No payments yet.").into_owned()))
                    .render(&p);
            }
            Some(o) => o.clone(),
        };
        let state = self.state.read(cx);
        let premium = billing::premium();
        let mut list = v_flex().w_full();
        let count = orders.len();
        for (i, order) in orders.iter().enumerate() {
            let id = order.id.clone();
            let paid = matches!(order.status, v0::OrderStatus::Paid);
            let bad = matches!(
                order.status,
                v0::OrderStatus::Cancelled | v0::OrderStatus::Failed | v0::OrderStatus::Disputed
            );
            // money that came back is no failure: a calm pill
            let refunded = matches!(
                order.status,
                v0::OrderStatus::Refunded | v0::OrderStatus::PartiallyRefunded
            );
            let (pill_fg, pill_bg) = if refunded {
                (p.fg_secondary, p.fg_primary.opacity(0.08))
            } else if paid {
                (p.success, p.success.opacity(0.14))
            } else if bad {
                (p.danger, p.danger.opacity(0.14))
            } else {
                (p.fg_secondary, p.fg_primary.opacity(0.08))
            };
            let when = date_time(order.paid_at.as_ref().unwrap_or(&order.created_at));
            let invoice = order
                .invoice_url
                .clone()
                .filter(|u| billing::is_provider_url(u));
            let receipt = order
                .receipt_url
                .clone()
                .filter(|u| billing::is_provider_url(u));
            let until = order
                .withdraw_until
                .as_ref()
                .map(|w| super::plus::date(Some(w)));
            let confirming = self.confirming.as_deref() == Some(id.as_str());

            let mut main = v_flex().flex_1().min_w_0().gap(px(8.)).child(
                hrow()
                    .w_full()
                    .items_start()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        v_flex()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.fg_primary)
                                    .truncate()
                                    .child(what(order, state)),
                            )
                            .child(
                                hrow()
                                    .gap(px(6.))
                                    .text_size(px(12.))
                                    .text_color(p.fg_muted)
                                    .child(when)
                                    .when(order.test, |d| {
                                        d.child(
                                            div()
                                                .px(px(6.))
                                                .py(px(1.))
                                                .rounded_full()
                                                .text_size(px(10.))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(p.warning)
                                                .bg(p.warning.opacity(0.14))
                                                .child(t("Test").into_owned()),
                                        )
                                    }),
                            ),
                    )
                    .child(
                        v_flex()
                            .flex_none()
                            .items_end()
                            .gap(px(4.))
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.fg_primary)
                                    .child(billing::format_price(order.amount, &order.currency)),
                            )
                            .child(
                                div()
                                    .px(px(8.))
                                    .py(px(2.))
                                    .rounded_full()
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(pill_fg)
                                    .bg(pill_bg)
                                    .child(
                                        hrow()
                                            .gap(px(4.))
                                            .child(status(order))
                                            // how much came back: a piece of its own, or
                                            // Arabic moves the currency sign to the far end
                                            .when(
                                                matches!(
                                                    order.status,
                                                    v0::OrderStatus::PartiallyRefunded
                                                ) && order.amount_refunded > 0,
                                                |d| {
                                                    d.child("\u{b7}").child(billing::format_price(
                                                        order.amount_refunded,
                                                        &order.currency,
                                                    ))
                                                },
                                            ),
                                    ),
                            ),
                    ),
            );

            // still waiting for the buyer: its window opens the payment page
            // again, or cancels (there was no way forward from here)
            let unpaid = order.provider != "test" && billing::order_open(order.status);
            if invoice.is_some() || receipt.is_some() || until.is_some() || unpaid {
                let mut actions = hrow().w_full().flex_wrap().gap(px(8.));
                if unpaid {
                    let (st, oid) = (self.state.clone(), id.clone());
                    actions = actions.child(
                        parts::button(
                            &p,
                            SharedString::from(format!("finish-{id}")),
                            t("Finish or cancel").into_owned(),
                            Variant::Tonal,
                        )
                        .on_click(move |_, window, cx| {
                            billing::open_checkout_status(window, cx, &st, &oid, None);
                        }),
                    );
                }
                if let Some(u) = invoice {
                    actions = actions.child(link_button(
                        &p,
                        SharedString::from(format!("invoice-{id}")),
                        "file-text",
                        t("Invoice").into_owned(),
                        u,
                    ));
                }
                if let Some(u) = receipt {
                    actions = actions.child(link_button(
                        &p,
                        SharedString::from(format!("receipt-{id}")),
                        "download-simple",
                        t("Receipt").into_owned(),
                        u,
                    ));
                }
                if let Some(until) = until {
                    let busy = self.busy;
                    let oid = id.clone();
                    let label = if confirming {
                        t("Yes, withdraw")
                    } else {
                        t("Withdraw from contract")
                    };
                    actions = actions.child(
                        hrow()
                            .gap(px(6.))
                            // `margin-inline-start: auto`: at the far end of the row
                            .map(|d| {
                                if crate::ui::kit::rtl() {
                                    d.mr_auto()
                                } else {
                                    d.ml_auto()
                                }
                            })
                            .child(div().text_size(px(12.)).text_color(p.fg_muted).child(
                                crate::ui::dir_text::says_line(tf("Until {0}", &[arg(until)])),
                            ))
                            .child(
                                parts::button(
                                    &p,
                                    SharedString::from(format!("withdraw-{id}")),
                                    label.into_owned(),
                                    if confirming {
                                        Variant::Tonal
                                    } else {
                                        Variant::Text
                                    },
                                )
                                .when(busy, |d| d.opacity(0.5).cursor_default())
                                .when(!busy, |d| {
                                    d.on_click(cx.listener(move |this, _, _, cx| {
                                        this.withdraw(oid.clone(), cx)
                                    }))
                                }),
                            ),
                    );
                }
                main = main.child(actions);
                if confirming {
                    main = main.child(
                        div().text_size(px(12.)).text_color(p.fg_secondary).child(crate::ui::dir_text::says(t("Withdraw now? What it bought ends today, and you get back the part you haven't used."))),
                    );
                }
            }

            list = list.child(
                hrow()
                    .w_full()
                    .items_start()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(14.))
                    .when(i + 1 < count, |d| {
                        d.border_b_1().border_color(p.border_soft)
                    })
                    .child(
                        div()
                            .flex_none()
                            .size(px(36.))
                            .flex()
                            .items_center()
                            .justify_center()
                            // bare icon in premium, no tile (Maher 2026-12-15)
                            .child(billing::icon(icon_of(&order.product), 18., premium)),
                    )
                    .child(main),
            );
        }

        let mut sec = sec;
        if let Some(e) = self.error.clone() {
            sec = sec.child(
                div()
                    .px(px(16.))
                    .py(px(14.))
                    .text_size(px(13.))
                    .text_color(p.danger)
                    .child(e),
            );
        }
        sec.child(list).render(&p)
    }
}
