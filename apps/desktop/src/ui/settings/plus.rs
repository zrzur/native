//! (lane plus) Settings → Zrzur Feather → Your subscriptions, ported from
//! the web's `settings/user/subscriptions/Subscriptions.tsx` and
//! `TestModeNotice.tsx`: your Feather, gift links, the payment portal and
//! your Wings (renew, cancel, place, move, take off).
//!
//! `PlusPage.tsx` is in `plus_page.rs`, `BillingHistory.tsx` in
//! `plus_history.rs`.

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FontWeight, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement as _, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::parts::{self, Variant, hrow, row, section};
use crate::state::AppState;
use crate::ui::modals::frame;
use crate::ui::modals::plus::{self as billing, BillErr};
use crate::ui::{arg, colors, tf};

pub struct SubscriptionsPage {
    state: Entity<AppState>,
    pending: bool,
    error: Option<String>,
    gifts: Vec<v0::GiftCode>,
    /// names of the teams your Wings are on (`None`: asked for)
    teams: std::collections::HashMap<String, Option<String>>,
    history: Entity<super::plus_history::BillingHistory>,
    /// the gift link just copied: its button says so
    copied: Option<String>,
}

/// What a running subscription costs a month: what its own order was
/// charged, not today's price (that changes with the country and the price
/// list). `None` when the order is not among those loaded.
fn agreed(orders: &[v0::Order], is_it: impl Fn(&v0::Order) -> bool) -> Option<(u32, String)> {
    let order = orders.iter().find(|o| is_it(o))?;
    let each = (order.amount as f64 / order.quantity.max(1) as f64).round() as u32;
    Some((each, order.currency.clone()))
}

impl SubscriptionsPage {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        if billing::plans(cx).is_none() {
            billing::refresh(&state, cx);
        }
        let history = cx.new(|cx| super::plus_history::BillingHistory::new(state.clone(), cx));
        // the prices below come from your own orders
        cx.observe(&history, |_, _, cx| cx.notify()).detach();
        let mut page = Self {
            copied: None,
            history,
            state,
            pending: false,
            error: None,
            gifts: vec![],
            teams: Default::default(),
        };
        page.load_gifts(window, cx);
        // (lane feathers) `dlg toggle-plus`: press Cancel / Keep Feather
        let me = cx.entity().downgrade();
        crate::ui::modals::set_dev_target(cx, move |cmd, _arg, _window, cx| {
            let Some(view) = me.upgrade() else { return };
            if cmd == "toggle-plus" {
                let cancel = billing::overview(cx)
                    .and_then(|o| o.plus)
                    .is_some_and(|p| p.cancel_at_period_end);
                view.update(cx, |v, cx| {
                    v.edit_plus(serde_json::json!({ "cancel_at_period_end": !cancel }), cx)
                });
            }
        });
        page
    }

    fn load_gifts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let r =
                crate::runtime::run(async move { api.billing_gifts::<Vec<v0::GiftCode>>().await })
                    .await;
            let gifts = match r {
                Ok(Ok(g)) => g,
                _ => vec![],
            };
            let _ = this.update(cx, |v, cx| {
                v.gifts = gifts;
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks once for the name of each team one of your Wings is on.
    fn load_teams(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        let ids: Vec<String> = billing::overview(cx)
            .map(|o| {
                o.supercharges
                    .into_iter()
                    .filter_map(|s| s.team_id)
                    .collect()
            })
            .unwrap_or_default();
        for id in ids {
            if self.teams.contains_key(&id) {
                continue;
            }
            self.teams.insert(id.clone(), None);
            let api = api.clone();
            cx.spawn(async move |this, cx| {
                let asked = id.clone();
                let r = crate::runtime::run(async move { api.team_get(&asked).await }).await;
                let Ok(Ok(team)) = r else { return };
                let name = team
                    .get("name")
                    .or_else(|| team.pointer("/team/name"))
                    .and_then(|n| n.as_str())
                    .map(str::to_owned);
                let _ = this.update(cx, |v, cx| {
                    v.teams.insert(id, name);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// `run`: one call at a time; its error shows above the sections.
    fn run<T: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        call: impl FnOnce(
            zrzur_core::Api,
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<T, zrzur_core::ApiError>> + Send>,
        >,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    ) {
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        self.pending = true;
        self.error = None;
        cx.notify();
        let fut = call(api);
        cx.spawn(async move |this, cx| {
            let r = crate::runtime::run(fut).await;
            let _ = this.update(cx, |v, cx| {
                v.pending = false;
                match r {
                    Ok(Ok(x)) => done(v, x, cx),
                    Ok(Err(e)) => v.error = Some(billing::describe(&BillErr::from_api(&e))),
                    Err(_) => v.error = Some(billing::describe(&BillErr::default())),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn edit_plus(&mut self, body: serde_json::Value, cx: &mut Context<Self>) {
        self.run(
            cx,
            move |api| {
                Box::pin(async move { api.billing_edit_plus::<v0::BillingOverview>(&body).await })
            },
            |_, o, cx| {
                cx.default_global::<billing::Billing>().overview = Some(o);
                cx.refresh_windows();
            },
        );
    }

    fn edit_supercharge(&mut self, id: String, body: serde_json::Value, cx: &mut Context<Self>) {
        self.run(
            cx,
            move |api| {
                Box::pin(async move {
                    api.billing_edit_supercharge::<v0::BillingOverview>(&id, &body)
                        .await
                })
            },
            |_, o, cx| {
                cx.default_global::<billing::Billing>().overview = Some(o);
                cx.refresh_windows();
            },
        );
    }

    fn portal(&mut self, cx: &mut Context<Self>) {
        self.run(
            cx,
            |api| {
                Box::pin(async move {
                    match api.billing_portal::<v0::BillingPortal>().await {
                        Ok(portal) => Ok(Some(portal)),
                        // nobody at the provider yet: never paid
                        Err(e) if BillErr::from_api(&e).is("NotFound") => Ok(None),
                        Err(e) => Err(e),
                    }
                })
            },
            |v, portal, cx| match portal {
                Some(portal) => {
                    if let Err(e) = billing::open_provider_page(cx, &portal.url) {
                        v.error = Some(billing::describe(&e));
                    }
                }
                None => v.error = Some(
                    t("There is nothing to manage yet. This page opens with your first payment.")
                        .into_owned(),
                ),
            },
        );
    }
}

/// A server date as dayjs `LL`.
pub fn date<T: serde::Serialize>(ts: Option<&T>) -> String {
    ts.and_then(billing::ts_unix)
        .map(|u| {
            crate::ui::time::timestamp(u, zrzur_markdown::TimestampStyle::LongDate)
                .trim()
                .to_owned()
        })
        .unwrap_or_default()
}

/// `ErrorLine` / `Notice`: an icon and a line on the box surface.
pub fn notice(
    p: &crate::theme::Palette,
    icon: AnyElement,
    text: String,
    extra: Option<AnyElement>,
) -> gpui::Div {
    hrow()
        .w_full()
        .items_start()
        .gap(px(8.))
        .px(px(12.))
        .py(px(10.))
        .rounded(px(frame::BOX_RADIUS))
        .bg(frame::box_bg())
        .border_1()
        .border_color(frame::box_border())
        .text_size(px(13.))
        .line_height(px(19.))
        .text_color(p.fg_primary)
        .child(div().flex_none().mt(px(2.)).child(icon))
        .child(div().flex_1().min_w_0().child(text))
        .children(extra)
}

/// `TestModeNotice` while `billingNoticeShown()`: test mode or the store
/// not open for purchases yet.
pub fn test_notice(p: &crate::theme::Palette, cx: &App) -> Option<gpui::Div> {
    let plans = billing::plans(cx);
    if !(plans.as_ref().is_some_and(|p| p.test_mode) || !billing::checkout_available(cx)) {
        return None;
    }
    let words = if !billing::checkout_available(cx) {
        t(
            "Purchases aren't open yet. You can look around, but nothing can be bought or charged right now.",
        )
    } else if plans
        .as_ref()
        .is_some_and(|p| !p.provider.is_empty() && p.provider != "test")
    {
        t(
            "Test mode: payments run in the payment provider's test environment. Use its test cards; no real money is charged.",
        )
    } else {
        t(
            "Test mode: purchases are simulated and nothing is charged. No card details are asked for or stored.",
        )
    };
    Some(notice(
        p,
        billing::icon("info", 16., p.warning),
        words.into_owned(),
        None,
    ))
}

impl Render for SubscriptionsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let b = billing::billing(cx);
        let plans = b.and_then(|b| b.plans.clone());
        let tried = b.is_some_and(|b| b.tried);
        let overview = b.and_then(|b| b.overview.clone());
        let store = billing::billing_available(cx);
        let plus_active = billing::plus_active(cx);
        let currency = plans
            .as_ref()
            .map(|p| p.currency.clone())
            .unwrap_or_default();
        // every price here sits in a sentence, so the VAT note follows it
        let price_in = |minor: u32, currency: &str| {
            format!(
                "{} ({})",
                billing::format_price(minor, currency),
                t("incl. VAT")
            )
        };
        let price = |minor: u32| price_in(minor, &currency);
        let orders = self.history.read(cx).orders.clone().unwrap_or_default();
        let pending = self.pending;
        let me = cx.entity().downgrade();
        let state = self.state.clone();
        let display = |id: &str| {
            let s = state.read(cx);
            s.store
                .user(id)
                .map(|_| crate::ui::people::name_in(&s.store, id, None))
        };

        let mut col = v_flex().w_full().gap(px(20.));

        // TestModeNotice
        if let Some(n) = test_notice(&p, cx) {
            col = col.child(n);
        }
        if let Some(e) = self.error.clone() {
            col = col.child(notice(
                &p,
                billing::icon("warning-circle", 16., p.danger).into_any_element(),
                e,
                None,
            ));
        }
        if tried && plans.is_none() {
            let st = self.state.clone();
            col = col.child(notice(
                &p,
                billing::icon("warning-circle", 16., p.danger).into_any_element(),
                t("Subscriptions couldn't be loaded.").into_owned(),
                Some(
                    parts::button(
                        &p,
                        "subs-retry",
                        t("Try again").into_owned(),
                        Variant::Tonal,
                    )
                    .on_click(move |_, _, cx| billing::refresh(&st, cx))
                    .into_any_element(),
                ),
            ));
        }

        let plus_mark = || billing::icon("feather", 20., billing::premium()).into_any_element();
        let badge_row = |hide: bool, me: gpui::WeakEntity<Self>| {
            let me2 = me.clone();
            row("subs-badge", t("Show Feather badge"))
                .icon_el(billing::icon("seal-check", 20., p.fg_secondary))
                .description(t("The Feather badge next to your name on your profile."))
                .on_click(move |_, cx| {
                    let _ = me.update(cx, |v, cx| {
                        v.edit_plus(serde_json::json!({ "hide_badge": !hide }), cx)
                    });
                })
                .control(parts::toggle(
                    &p,
                    "subs-badge-toggle",
                    !hide,
                    move |show, _, cx| {
                        if !pending {
                            let _ = me2.update(cx, |v, cx| {
                                v.edit_plus(serde_json::json!({ "hide_badge": !show }), cx)
                            });
                        }
                    },
                ))
        };

        // Zrzur Feather
        if store || plus_active {
            let mut sec = section(t("Zrzur Feather"));
            let staff = overview.as_ref().is_some_and(|o| o.staff);
            let plus = overview.as_ref().and_then(|o| o.plus.clone());
            let hide = overview.as_ref().is_some_and(|o| o.hide_badge);
            if staff && plus.is_none() {
                sec = sec
                    .row(
                        row("subs-staff", t("Zrzur Feather"))
                            .icon_el(plus_mark())
                            .description(t(
                                "Comes with your Zrzur Staff badge. Free, nothing to pay and nothing renews.",
                            )),
                    )
                    .row(badge_row(hide, me.clone()));
            }
            match plus.filter(|_| plus_active) {
                Some(plus) => {
                    let giver = match &plus.source {
                        v0::PlusSource::Gift { from, .. } => display(from),
                        _ => None,
                    }
                    .unwrap_or_else(|| t("a friend").into_owned());
                    let end = date(Some(&plus.current_period_end));
                    let words = match &plus.source {
                        v0::PlusSource::Gift { .. } => tf(
                            "Gift from {0}. Ends on {1}, nothing renews.",
                            &[arg(giver.clone()), arg(end)],
                        ),
                        v0::PlusSource::Prepaid => {
                            tf("Paid for a year. Ends on {0}, nothing renews.", &[arg(end)])
                        }
                        v0::PlusSource::Grant => {
                            tf("Given by Zrzur. Ends on {0}, nothing renews.", &[arg(end)])
                        }
                        _ if matches!(
                            plus.status,
                            v0::SubscriptionStatus::PastDue | v0::SubscriptionStatus::Incomplete
                        ) =>
                        {
                            tf(
                                "Your last payment didn't go through. Update your payment method; Feather continues until {0} while the payment is retried.",
                                &[arg(end)],
                            )
                        }
                        _ if plus.cancel_at_period_end => {
                            tf("Cancelled. You keep Feather until {0}.", &[arg(end)])
                        }
                        _ => tf(
                            "{0} a month. Renews on {1}.",
                            &[
                                arg(agreed(&orders, |o| {
                                    matches!(o.product, v0::OrderProduct::Plus)
                                        && o.status == v0::OrderStatus::Paid
                                })
                                .map(|(each, c)| price_in(each, &c))
                                .unwrap_or_else(|| {
                                    price(plans.as_ref().map_or(0, |p| p.plus_price))
                                })),
                                arg(end),
                            ],
                        ),
                    };
                    let mut r = row("subs-plus", t("Zrzur Feather"))
                        .icon_el(plus_mark())
                        .description(words);
                    if matches!(plus.source, v0::PlusSource::Purchase) {
                        let cancel = plus.cancel_at_period_end;
                        let me = me.clone();
                        let (label, variant) = if cancel {
                            (t("Keep Feather"), Variant::Filled)
                        } else {
                            (t("Cancel Feather"), Variant::Tonal)
                        };
                        r = r.control(
                            parts::button(&p, "subs-plus-cancel", label.into_owned(), variant)
                                .when(pending, |d| d.opacity(0.5).cursor_default())
                                .when(!pending, |d| {
                                    d.on_click(move |_, _, cx| {
                                        let _ = me.update(cx, |v, cx| {
                                            v.edit_plus(serde_json::json!({ "cancel_at_period_end": !cancel }), cx)
                                        });
                                    })
                                }),
                        );
                    }
                    sec = sec.row(r);
                    if let v0::PlusSource::Gift {
                        note: Some(note), ..
                    } = &plus.source
                        && !note.is_empty()
                    {
                        sec = sec.row(
                            row("subs-note", tf("Note from {0}", &[arg(giver)]))
                                .icon_el(billing::icon("gift", 20., p.fg_secondary))
                                .description(format!("\u{201C}{note}\u{201D}")),
                        );
                    }
                    sec = sec.row(badge_row(hide, me.clone()));
                }
                None if !staff => {
                    let st = self.state.clone();
                    sec = sec.row(
                        row("subs-none", t("You don't have Feather"))
                            .icon_el(plus_mark())
                            .description(tf(
                                "Bigger uploads, longer messages, sharper streams and a free Wing, for {0} a month.",
                                &[arg(price(plans.as_ref().map_or(0, |p| p.plus_price)))],
                            ))
                            .control(
                                parts::button(&p, "subs-see", t("See Feather").into_owned(), Variant::Filled).on_click(
                                    move |_, _, cx| {
                                        st.update(cx, |s, cx| {
                                            s.open_settings(crate::state::SettingsTarget::User("plus".into()), cx)
                                        })
                                    },
                                ),
                            ),
                    );
                }
                None => {}
            }
            if store {
                let st = self.state.clone();
                sec = sec.row(
                    row("subs-gift", t("Gift Feather to a friend"))
                        .icon_el(billing::icon("gift", 20., p.fg_secondary))
                        .description(t("1 month, 3 months or a year, paid once."))
                        .navigational()
                        .on_click(move |window, cx| {
                            billing::open_gift_plus(window, cx, &st, None);
                        }),
                );
            }
            col = col.child(sec.render(&p));
        }

        // Gift links
        if store || !self.gifts.is_empty() {
            let mut sec = section(t("Gift links")).description(t(
                "Feather or Wings, paid once, given by a link. Whoever opens it first redeems it.",
            ));
            if store {
                let st = self.state.clone();
                sec = sec.row(
                    row("subs-gift-link", t("Buy a gift link"))
                        .icon_el(billing::icon("link", 20., p.fg_secondary))
                        .navigational()
                        .on_click(move |window, cx| {
                            billing::open_gift_link(window, cx, &st, false);
                        }),
                );
            }
            for gift in &self.gifts {
                let words = match gift.state {
                    v0::GiftCodeState::Open => t("Waiting to be redeemed").into_owned(),
                    v0::GiftCodeState::Revoked => t("Refunded").into_owned(),
                    v0::GiftCodeState::Redeemed => tf(
                        "Redeemed by {0} on {1}",
                        &[
                            arg(gift
                                .redeemed_by
                                .as_deref()
                                .and_then(display)
                                .unwrap_or_else(|| "…".into())),
                            arg(date(gift.redeemed_at.as_ref())),
                        ],
                    ),
                };
                let mut r = row(
                    SharedString::from(format!("gift-{}", gift.code)),
                    billing::gift_name(&gift.item),
                )
                .icon_el(billing::icon("gift", 20., p.fg_secondary))
                .description(words);
                if matches!(gift.state, v0::GiftCodeState::Open) {
                    let url = gift.url.clone();
                    r = r.control(
                        parts::button(
                            &p,
                            SharedString::from(format!("gift-copy-{}", gift.code)),
                            if self.copied.as_deref() == Some(gift.code.as_str()) {
                                t("Copied")
                            } else {
                                t("Copy link")
                            }
                            .into_owned(),
                            Variant::Tonal,
                        )
                        .on_click({
                            let code = gift.code.clone();
                            cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                                crate::ui::modals::copy(cx, url.clone());
                                this.copied = Some(code.clone());
                                cx.notify();
                            })
                        }),
                    );
                }
                sec = sec.row(r);
            }
            col = col.child(sec.render(&p));
        }

        // Payment
        if plans.as_ref().is_some_and(|p| p.portal_available) {
            let me = me.clone();
            col = col.child(
                section(t("Payment"))
                    .row(
                        row("subs-portal", t("Payment methods and invoices"))
                            .icon_el(billing::icon("currency-circle-dollar", 20., p.fg_secondary))
                            .description(t(
                                "Change your card, download invoices and see past payments on our payment partner's secure page.",
                            ))
                            .control(
                                parts::button(&p, "subs-manage", t("Manage").into_owned(), Variant::Tonal)
                                    .when(pending, |d| d.opacity(0.5).cursor_default())
                                    .when(!pending, |d| {
                                        d.on_click(move |_, _, cx| {
                                            let _ = me.update(cx, |v, cx| v.portal(cx));
                                        })
                                    }),
                            ),
                    )
                    .render(&p),
            );
        }

        // Wings
        self.load_teams(cx);
        let charges = overview
            .as_ref()
            .map(|o| o.supercharges.clone())
            .unwrap_or_default();
        if store || !charges.is_empty() {
            let mut sec = section(t("Wings")).description(t(
                "Each Wing counts towards a server's level. Move them any time; they leave a server with you.",
            ));
            if charges.is_empty() {
                sec = sec.row(
                    row("subs-no-wings", t("No Wings yet"))
                        .icon_el(billing::icon("feather", 20., p.fg_secondary))
                        .description(tf(
                            "Open a server's menu and choose Give Wings. Each one is {0} a month.",
                            &[arg(price(
                                plans.as_ref().map_or(0, |p| p.supercharge_price),
                            ))],
                        )),
                );
            }
            for item in charges {
                let server = {
                    let s = self.state.read(cx);
                    item.server_id
                        .as_ref()
                        .and_then(|id| s.store.servers.get(id))
                        .map(|v| {
                            (
                                v.name.clone(),
                                v.icon
                                    .as_ref()
                                    .and_then(|f| crate::ui::avatar::file_url(s, f)),
                            )
                        })
                };
                let end = date(item.current_period_end.as_ref());
                let words = match item.source {
                    v0::SuperchargeSource::Plus => t("Included with Feather").into_owned(),
                    v0::SuperchargeSource::Gift => {
                        tf("From a gift. Ends on {0}, nothing renews.", &[arg(end)])
                    }
                    v0::SuperchargeSource::Grant => {
                        tf("Given by Zrzur. Ends on {0}, nothing renews.", &[arg(end)])
                    }
                    _ if item.cancel_at_period_end => tf("Cancelled, ends on {0}", &[arg(end)]),
                    _ => tf(
                        "{0} a month. Renews on {1}.",
                        &[
                            arg(agreed(&orders, |o| {
                                item.order_id.as_deref() == Some(o.id.as_str())
                            })
                            .map(|(each, c)| price_in(each, &c))
                            .unwrap_or_else(|| {
                                price(plans.as_ref().map_or(0, |p| p.supercharge_price))
                            })),
                            arg(end),
                        ],
                    ),
                };
                let icon = match &server {
                    Some((name, url)) => crate::ui::frame::server_icon(url.clone(), name, 28.),
                    None => billing::icon("feather", 20., p.fg_secondary).into_any_element(),
                };
                let title = server.as_ref().map(|(n, _)| n.clone()).unwrap_or_else(|| {
                    // a Wing on a team is given too: it said "Not on a server yet"
                    match &item.team_id {
                        Some(id) => self
                            .teams
                            .get(id)
                            .cloned()
                            .flatten()
                            .unwrap_or_else(|| t("A team").into_owned()),
                        None => t("Not on a server yet").into_owned(),
                    }
                });
                let id = item.id.clone();
                let placed = item.server_id.clone();
                let st = self.state.clone();
                let dim = |d: gpui::Stateful<gpui::Div>| {
                    d.when(pending, |d| d.opacity(0.5).cursor_default())
                };
                let (id2, id3, me2, me3) = (id.clone(), id.clone(), me.clone(), me.clone());
                let cancel = item.cancel_at_period_end;
                let actions = hrow()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        dim(parts::button(
                            &p,
                            SharedString::from(format!("wing-move-{id}")),
                            if placed.is_some() || item.team_id.is_some() {
                                t("Move")
                            } else {
                                t("Place")
                            }
                            .into_owned(),
                            Variant::Tonal,
                        ))
                        .when(!pending, |d| {
                            d.on_click(move |_, window, cx| {
                                billing::open_move_supercharge(
                                    window,
                                    cx,
                                    &st,
                                    &id,
                                    placed.clone(),
                                );
                            })
                        }),
                    )
                    .when(item.server_id.is_some() || item.team_id.is_some(), |d| {
                        d.child(
                            dim(parts::button(
                                &p,
                                SharedString::from(format!("wing-off-{id2}")),
                                t("Take off").into_owned(),
                                Variant::Text,
                            ))
                            .when(!pending, |d| {
                                d.on_click(move |_, _, cx| {
                                    let _ = me2.update(cx, |v, cx| {
                                        v.edit_supercharge(
                                            id2.clone(),
                                            serde_json::json!({ "unplace": true }),
                                            cx,
                                        )
                                    });
                                })
                            }),
                        )
                    })
                    .when(
                        matches!(item.source, v0::SuperchargeSource::Purchase),
                        |d| {
                            d.child(
                                dim(parts::button(
                                    &p,
                                    SharedString::from(format!("wing-cancel-{id3}")),
                                    if cancel { t("Keep") } else { t("Cancel") }.into_owned(),
                                    Variant::Text,
                                ))
                                .when(!pending, |d| {
                                    d.on_click(move |_, _, cx| {
                                        let _ = me3.update(cx, |v, cx| {
                                            v.edit_supercharge(
                                            id3.clone(),
                                            serde_json::json!({ "cancel_at_period_end": !cancel }),
                                            cx,
                                        )
                                        });
                                    })
                                }),
                            )
                        },
                    );
                sec = sec.row(
                    row(SharedString::from(format!("wing-{}", item.id)), title)
                        .icon_el(icon)
                        .description(words)
                        .control(actions),
                );
            }
            col = col.child(sec.render(&p));
        }

        // BillingHistory; also while the store is closed once there are
        // payments: invoices and withdrawing stay
        if store || !orders.is_empty() {
            col = col.child(self.history.clone());
        }

        // Refresh
        let st = self.state.clone();
        let me = me.clone();
        let history = self.history.clone();
        let _ = window;
        col.child(
            hrow().w_full().map(crate::ui::kit::justify_row_end).child(
                parts::button(&p, "subs-refresh", String::new(), Variant::Text)
                    .child(billing::icon("arrow-clockwise", 14., p.fg_secondary))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t("Refresh").into_owned()),
                    )
                    .when(pending, |d| d.opacity(0.5).cursor_default())
                    .when(!pending, |d| {
                        d.on_click(move |_, window, cx: &mut App| {
                            billing::refresh(&st, cx);
                            let _ = me.update(cx, |v, cx| v.load_gifts(window, cx));
                            history.update(cx, |h, cx| h.load(cx));
                        })
                    }),
            ),
        )
    }
}

// ========================================================= settings glue

/// `UserSettings.tsx` `list()`: the Billing group after "User settings",
/// shown only while the store is open or you hold given perks.
pub fn with_billing(mut groups: Vec<super::Group>, user: bool, cx: &App) -> Vec<super::Group> {
    if user && billing::billing_shown(cx) {
        let at = groups.len().min(1);
        groups.insert(
            at,
            super::Group {
                title: t("Billing").into_owned(),
                entries: vec![super::entry(
                    "plus",
                    &["subscriptions"],
                    gpui_kit_assets::IconName::Feather,
                    t("Zrzur Feather"),
                )],
            },
        );
    }
    groups
}

/// `UserSettings.tsx` `render()`: Feather and Your subscriptions as tabs
/// while the store is open; with given perks only, just your subscriptions.
pub fn tabs() -> Vec<(&'static str, String)> {
    if billing::store_open() {
        vec![
            ("plus", t("Feather").into_owned()),
            ("subscriptions", t("Your subscriptions").into_owned()),
        ]
    } else {
        vec![]
    }
}

/// The page for `plus` / `subscriptions`.
pub fn page(state: Entity<AppState>, id: &str, window: &mut Window, cx: &mut App) -> gpui::AnyView {
    if id == "plus" && billing::billing_available(cx) {
        cx.new(|cx| super::plus_page::PlusPage::new(state, window, cx))
            .into()
    } else {
        cx.new(|cx| SubscriptionsPage::new(state, window, cx))
            .into()
    }
}
