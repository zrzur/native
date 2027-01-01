//! (lane plus) Zrzur Feather (Plus), gifts and Wings (supercharges), ported
//! from `components/modal/modals/`: `PlusCheckout.tsx`,
//! `PaymentMethodPicker.tsx`, `VatNote.tsx`, `BillingCheckoutStatus.tsx`,
//! `GiftPlus.tsx`, `GiftLink.tsx`, `GiftRedeem.tsx`, `MoveSupercharge.tsx`,
//! with their helpers `billingCheckout.ts`, `billingErrors.ts` and the parts
//! of `components/client/billing.ts` / `billingShown.ts` they use.
//!
//! Payments happen on the payment provider's hosted page, opened in the
//! system browser after the same address check as the web
//! (`isProviderUrl`); this app never sees card details. Whether something
//! was paid is always asked from the Zrzur API.

use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, AppContext as _, AsyncApp, ClickEvent, Context, Entity, FontWeight, Hsla,
    InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Task, Window, div, prelude::FluentBuilder,
    px,
};
use gpui_component::{
    WindowExt as _,
    input::{InputEvent, InputState, TextareaState},
    v_flex,
};
use serde::Deserialize;
use zrzur_core::models as v0;
use zrzur_i18n::{t, t_args};

use super::frame::{self, Action, ActionVariant, Frame, Size};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::settings::parts::{self, hrow};
use crate::ui::{arg, colors, tf};

// ================================================================ tokens

use crate::theme::tokens::hex; // (lane infra) one hex helper
/// `--z-premium` (ZRZUR_FEATHER.glow).
pub fn premium() -> Hsla {
    hex(0xF2455A)
}
/// `--z-premium-gradient` start (ZRZUR_FEATHER.solid).
pub fn premium_fill() -> Hsla {
    hex(0xD92654)
}
/// `--z-wings` (ZRZUR_WINGS.solid).
pub fn wings() -> Hsla {
    hex(0xFFD66B)
}
/// `--z-danger` fallback of the web's status lines.
fn danger() -> Hsla {
    hex(0xE5484D)
}

// ============================================================== icons

/// `<Icon name size>` (outline), from the design kit.
pub fn icon(name: &str, size: f32, color: Hsla) -> AnyElement {
    crate::ui::kit::icon(name, size, color)
}

// ======================================================= billing state

/// `components/client/billing.ts`: plans, your overview and entitlements,
/// loaded once and refreshed after a purchase.
#[derive(Default)]
pub struct Billing {
    pub plans: Option<v0::BillingPlans>,
    pub overview: Option<v0::BillingOverview>,
    pub entitlements: Option<v0::Entitlements>,
    /// a load ran (successful or not)
    pub tried: bool,
    loading: bool,
    /// asked for while a load ran: load once more after it (what that one
    /// reads may be older than the purchase that asked)
    again: bool,
    /// whose billing this is
    owner: Option<String>,
}
impl gpui::Global for Billing {}

/// The billing state as loaded so far.
pub fn billing(cx: &App) -> Option<&Billing> {
    cx.try_global::<Billing>()
}

pub fn plans(cx: &App) -> Option<v0::BillingPlans> {
    billing(cx).and_then(|b| b.plans.clone())
}

pub fn overview(cx: &App) -> Option<v0::BillingOverview> {
    billing(cx).and_then(|b| b.overview.clone())
}

/// `billingAvailable`
pub fn billing_available(cx: &App) -> bool {
    billing(cx)
        .and_then(|b| b.plans.as_ref())
        .is_some_and(|p| p.available)
}

/// `perksAvailable`
pub fn perks_available(cx: &App) -> bool {
    billing(cx)
        .and_then(|b| b.plans.as_ref())
        .is_some_and(|p| p.available || p.perks_available)
}

/// `checkoutAvailable`: purchases can start right now.
pub fn checkout_available(cx: &App) -> bool {
    billing(cx)
        .and_then(|b| b.plans.as_ref())
        .is_some_and(|p| p.available && p.checkout_available)
}

/// `plusActive`
pub fn plus_active(cx: &App) -> bool {
    let Some(b) = billing(cx) else { return false };
    let Some(o) = &b.overview else { return false };
    if o.staff {
        return true;
    }
    let Some(plus) = &o.plus else { return false };
    let Some(end) = ts_unix(&plus.current_period_end) else {
        return false;
    };
    if end <= chrono::Utc::now().timestamp() {
        return false;
    }
    billing_available(cx) || (perks_available(cx) && matches!(plus.source, v0::PlusSource::Grant))
}

/// `hasGrantsOnly`: you hold something given by staff while the store is off.
pub fn has_grants_only(cx: &App) -> bool {
    if billing_available(cx) || !perks_available(cx) {
        return false;
    }
    plus_active(cx)
        || overview(cx).is_some_and(|o| {
            o.supercharges
                .iter()
                .any(|s| matches!(s.source, v0::SuperchargeSource::Grant))
        })
}

/// `hasUnplacedGrants`: given Wings not on a server (store off).
pub fn has_unplaced_grants(cx: &App) -> bool {
    perks_available(cx)
        && overview(cx).is_some_and(|o| {
            o.supercharges.iter().any(|s| {
                matches!(s.source, v0::SuperchargeSource::Grant)
                    && s.server_id.is_none()
                    && s.team_id.is_none()
            })
        })
}

/// `levelShown`: a server's level page is worth showing.
pub fn level_shown(level: Option<u32>, cx: &App) -> bool {
    billing_available(cx) || (perks_available(cx) && level.is_some_and(|l| l > 0))
}

/// Whether the settings show the Billing group (`!billingAvailable() &&
/// !hasGrantsOnly()` hides it on the web).
pub fn billing_shown(cx: &App) -> bool {
    billing_available(cx) || has_grants_only(cx)
}

/// The store is open (mirrors [`billing_available`] for code without `cx`,
/// such as the settings tab list).
static STORE_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn store_open() -> bool {
    STORE_OPEN.load(std::sync::atomic::Ordering::Relaxed)
}

/// Load plans, then your overview if perks can apply (`refreshBilling`).
/// Every window redraws when it is done.
pub fn refresh(state: &Entity<AppState>, cx: &mut App) {
    let (api, me) = {
        let s = state.read(cx);
        (s.api.clone(), s.store.me.clone())
    };
    let b = cx.default_global::<Billing>();
    if b.owner != me {
        // another account signed in: nothing of the last one stays
        let loading = b.loading;
        *b = Billing {
            loading,
            owner: me.clone(),
            ..Billing::default()
        };
        STORE_OPEN.store(false, std::sync::atomic::Ordering::Relaxed);
    }
    if b.loading {
        b.again = true;
        return;
    }
    let Some(api) = api else { return };
    b.loading = true;
    let state = state.clone();
    cx.spawn(async move |cx: &mut AsyncApp| {
        let result = crate::runtime::run(async move {
            let plans: v0::BillingPlans = api.billing_plans_as().await?;
            let overview = if plans.available || plans.perks_available {
                Some(api.billing_overview::<v0::BillingOverview>().await?)
            } else {
                None
            };
            let entitlements = api
                .billing_entitlements::<v0::Entitlements>(None)
                .await
                .ok();
            Ok::<_, zrzur_core::ApiError>((plans, overview, entitlements))
        })
        .await;
        let _ = cx.update(|cx| {
            let b = cx.default_global::<Billing>();
            b.loading = false;
            let again = std::mem::take(&mut b.again);
            if b.owner != me {
                // the account changed meanwhile: this answer is not theirs
                refresh(&state, cx);
                return;
            }
            b.tried = true;
            match result {
                Ok(Ok((p, o, e))) => {
                    STORE_OPEN.store(p.available, std::sync::atomic::Ordering::Relaxed);
                    b.plans = Some(p);
                    b.overview = o;
                    b.entitlements = e;
                }
                other => {
                    if let Ok(Err(e)) = &other {
                        log::warn!(
                            "billing: plans could not be loaded: {}",
                            e.kind().unwrap_or_default()
                        );
                    }
                    // what was read before stays: a lost connection must not
                    // close the store or take someone's Plus away on screen
                }
            }
            if again {
                refresh(&state, cx);
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

/// Loads billing once if it was never loaded.
pub fn ensure(state: &Entity<AppState>, cx: &mut App) {
    if !billing(cx).is_some_and(|b| b.tried || b.loading) {
        refresh(state, cx);
    }
}

/// `storeOverview`
pub(crate) fn store_overview(cx: &mut App, next: v0::BillingOverview) {
    cx.default_global::<Billing>().overview = Some(next);
    cx.refresh_windows();
}

/// Seconds since 1970 of a server timestamp.
pub fn ts_unix<T: serde::Serialize>(ts: &T) -> Option<i64> {
    let s = serde_json::to_value(ts).ok()?;
    chrono::DateTime::parse_from_rfc3339(s.as_str()?)
        .ok()
        .map(|d| d.timestamp())
}

// ------------------------------------------------------------- helpers

/// Hosts the app may send a buyer to (`PROVIDER_HOSTS`).
const PROVIDER_HOSTS: [&str; 6] = [
    "checkout.stripe.com",
    "billing.stripe.com",
    "invoice.stripe.com",
    "pay.stripe.com",
    "www.paypal.com",
    "www.sandbox.paypal.com",
];

/// `isProviderUrl`: https, one of the provider hosts, no user name or port.
pub fn is_provider_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = rest[..end].to_ascii_lowercase();
    !host.contains(['@', ':', '\\']) && PROVIDER_HOSTS.contains(&host.as_str())
}

/// `openProviderPage`: the provider's page in the system browser, or the
/// `BadCheckout` error when the address is not one of theirs.
pub fn open_provider_page(cx: &mut App, url: &str) -> Result<(), BillErr> {
    if !is_provider_url(url) {
        return Err(BillErr::kind("BadCheckout"));
    }
    cx.open_url(url);
    Ok(())
}

/// `orderOpen`: still waiting for the payer or the provider.
pub fn order_open(status: v0::OrderStatus) -> bool {
    use v0::OrderStatus as S;
    matches!(
        status,
        S::Created | S::Pending | S::RequiresAction | S::Processing
    )
}

/// `newOrderKey`: 32 hex characters, new for each purchase attempt.
pub fn new_order_key() -> String {
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let half = |salt: u64| {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(now);
        h.write_u64(n);
        h.write_u64(salt);
        h.finish()
    };
    format!("{:016x}{:016x}", half(1), half(2))
}

/// `paymentMethods`: the ways to pay this app knows, preferred first.
pub fn payment_methods(plans: Option<&v0::BillingPlans>) -> Vec<&'static str> {
    let Some(p) = plans else { return vec![] };
    let names: Vec<&str> = if p.providers.is_empty() {
        if p.provider.is_empty() {
            vec![]
        } else {
            vec![p.provider.as_str()]
        }
    } else {
        p.providers.iter().map(String::as_str).collect()
    };
    names
        .into_iter()
        .filter_map(|n| match n {
            "stripe" => Some("stripe"),
            "paypal" => Some("paypal"),
            _ => None,
        })
        .collect()
}

/// Whether payments go to a real provider (not the built-in test one).
fn real_provider(plans: Option<&v0::BillingPlans>) -> bool {
    plans.is_some_and(|p| !p.provider.is_empty() && p.provider != "test")
}

/// `giftMonthly`: the base monthly prices for gifts.
pub fn gift_monthly(plans: Option<&v0::BillingPlans>) -> (u32, u32) {
    match plans {
        Some(p) => (
            if p.gift_plus_price > 0 {
                p.gift_plus_price
            } else {
                p.plus_price
            },
            if p.gift_supercharge_price > 0 {
                p.gift_supercharge_price
            } else {
                p.supercharge_price
            },
        ),
        None => (0, 0),
    }
}

/// `giftPrice`
pub fn gift_price(item: &v0::GiftItem, plans: Option<&v0::BillingPlans>) -> u32 {
    if plans.is_none() {
        return 0;
    }
    let (plus, wing) = gift_monthly(plans);
    match item {
        v0::GiftItem::Plus { months } => plus * months,
        v0::GiftItem::Wings { count, months } => wing * count * months,
    }
}

/// `plusYear`: the yearly price and its saving in percent.
pub fn plus_year(plans: Option<&v0::BillingPlans>) -> Option<(u32, u32)> {
    let p = plans?;
    let (yearly, monthly) = (p.plus_yearly_price, p.plus_price);
    if yearly == 0 || monthly == 0 || yearly >= monthly * 12 {
        return None;
    }
    Some((
        yearly,
        ((1. - yearly as f64 / (monthly as f64 * 12.)) * 100.).round() as u32,
    ))
}

/// A number in the interface language's digits.
pub fn digits(n: u64) -> String {
    zrzur_i18n::current().format_number(n as i64)
}

/// `formatPrice`: minor units as a price in the interface language, as
/// `Intl.NumberFormat(locale, { style: "currency" })` writes it (USD is
/// `US$` in Arabic, Spanish and Chinese, `$US` in French).
pub fn format_price(minor: u32, currency: &str) -> String {
    zrzur_logic::client::billing::format_price(
        minor as f64,
        currency,
        Some(zrzur_i18n::locale().code()),
    )
}

/// `formatMegabytes`
pub fn format_megabytes(bytes: u64) -> String {
    crate::ui::composer_files::with_unit(format!(
        "{} MB",
        digits(((bytes as f64) / 1_000_000.).round() as u64)
    ))
}

/// A gift's length in words (`1 month`, `3 months`, `1 year`).
pub fn length_words(months: u32) -> String {
    match months {
        12 => t("1 year").into_owned(),
        1 => t("1 month").into_owned(),
        n => tf("{0} months", &[arg(digits(n as u64))]),
    }
}

/// `useGiftName`: "Zrzur Feather, 3 months" or "2 Wings, 1 month".
pub fn gift_name(item: &v0::GiftItem) -> String {
    match item {
        v0::GiftItem::Plus { months } => t_args(
            "Zrzur Feather, {length}",
            &[("length", arg(length_words(*months)))],
        ),
        v0::GiftItem::Wings { count: 1, months } => t_args(
            "1 Wing, {length}",
            &[("length", arg(length_words(*months)))],
        ),
        v0::GiftItem::Wings { count, months } => t_args(
            "{0} Wings, {length}",
            &[
                ("0", arg(digits(*count as u64))),
                ("length", arg(length_words(*months))),
            ],
        ),
    }
}

/// `at` some calendar months on, as the server renews and ends: 23 December
/// and a month is 23 January (it showed 22), 31 January and a month the end
/// of February.
fn months_on(at: chrono::DateTime<chrono::Utc>, months: u32) -> chrono::DateTime<chrono::Utc> {
    at.checked_add_months(chrono::Months::new(months))
        .unwrap_or(at)
}

/// A long date (dayjs `LL`) some calendar months from now.
fn date_in(months: u32) -> String {
    crate::ui::time::timestamp(
        months_on(chrono::Utc::now(), months).timestamp(),
        zrzur_markdown::TimestampStyle::LongDate,
    )
    .trim()
    .to_owned()
}

// ============================================================ errors

/// A billing error as the web passes it around: the server's error object
/// (`{ type, feature, level, error }`) or one the app makes itself.
#[derive(Clone, Debug, Default)]
pub struct BillErr(pub serde_json::Value);

impl BillErr {
    pub fn kind(kind: &str) -> Self {
        Self(serde_json::json!({ "type": kind }))
    }
    pub fn is(&self, kind: &str) -> bool {
        self.0.get("type").and_then(|t| t.as_str()) == Some(kind)
    }
    pub fn from_api(e: &zrzur_core::ApiError) -> Self {
        match e {
            zrzur_core::ApiError::Server { error, .. } => {
                Self(serde_json::to_value(error).unwrap_or_default())
            }
            zrzur_core::ApiError::Status { body, .. } => {
                Self(serde_json::from_str(body).unwrap_or_default())
            }
            _ => Self::default(),
        }
    }
}

/// `useBillingError`: a billing error as a sentence.
pub fn describe(e: &BillErr) -> String {
    let v = &e.0;
    let s = |k: &str| {
        v.get(k)
            .and_then(|x| x.as_str())
            .unwrap_or_default()
            .to_owned()
    };
    let text = |m: &str| t(m).into_owned();
    match s("type").as_str() {
        "FeatureDisabled" if s("feature") == "billing_checkout" => {
            text("Purchases aren't open yet. Nothing was charged.")
        }
        "FeatureDisabled" => text("Purchases aren't available right now."),
        "ProxyError" => text(
            "The payment provider couldn't be reached. Nothing was charged; try again in a moment.",
        ),
        "BadCheckout" => {
            text("The payment page address looked wrong, so it wasn't opened. Try again.")
        }
        "NotFound" => text("That couldn't be found. It may have changed, try again."),
        "InvalidOperation" => text("That can't be done right now."),
        "IsBot" => text("Bots can't have Feather."),
        "UnknownUser" => text("That user couldn't be found."),
        "Blocked" => text("You can't send a gift to this person."),
        "TooManySupercharges" => text("You have as many Wings as one member can hold."),
        "GiftCodeUsed" => text("This gift link was redeemed already, or refunded."),
        "PromotionSlotsFull" => text(
            "Every place is taken and the line is too long right now. Nothing was charged. Try again later.",
        ),
        "NotOnDiscover" => text("This server has to be approved for Discover first."),
        "AgeRequirementNotMet" => text(
            "Purchases are for people aged 16 or older. You can check the month and year of birth you gave in Settings, My account.",
        ),
        "LevelRequired" => match v.get("level").and_then(|x| x.as_u64()) {
            Some(level) => t_args(
                "This server needs Wings level {level} for this.",
                &[("level", arg(digits(level)))],
            ),
            None => text("This server needs a higher Wings level for this."),
        },
        "TeamsDisabled" => text("Teams are off at the moment, so Wings can't go to a team."),
        "FailedValidation" => match s("error").as_str() {
            "start_now_consent" => text("Tick the box to start right away, then try again."),
            "quantity" => text("That's more Wings than one purchase can hold."),
            "note is too long" => text("The gift note is too long. Keep it under 200 characters."),
            _ => text("Something in the purchase wasn't accepted. Check it and try again."),
        },
        "Refunded" => text(
            "Payment went through but this couldn't be delivered any more, so it was refunded.",
        ),
        "ConsentNeeded" => text("Tick the box to start right away, then try again."),
        "OrderCancelled" => text("This purchase was cancelled. Start it again."),
        "MissingPermission" => text("You need the Manage Server permission for this."),
        _ => text("Something went wrong. Try again."),
    }
}

/// Runs an API call off the UI thread and hands the result (or the billing
/// error) back to a dialog view.
pub(crate) fn bill_call<V, T, Fut>(
    state: &Entity<AppState>,
    window: &Window,
    cx: &mut Context<V>,
    call: impl FnOnce(zrzur_core::Api) -> Fut,
    done: impl FnOnce(&mut V, Result<T, BillErr>, &mut Window, &mut Context<V>) + 'static,
) where
    V: 'static,
    T: Send + 'static,
    Fut: std::future::Future<Output = Result<T, BillErr>> + Send + 'static,
{
    // signed out meanwhile: an error, never a button that loads for ever
    let fut = state.read(cx).api.clone().map(call);
    cx.spawn_in(window, async move |this, cx| {
        let result = match fut {
            Some(fut) => crate::runtime::run(fut)
                .await
                .unwrap_or_else(|_| Err(BillErr::default())),
            None => Err(BillErr::default()),
        };
        let _ = this.update_in(cx, |view, window, cx| done(view, result, window, cx));
    })
    .detach();
}

pub(crate) fn api_err(e: zrzur_core::ApiError) -> BillErr {
    BillErr::from_api(&e)
}

// ========================================================== purchase

/// The order fields the windows read (`Order`); the rest is ignored.
#[derive(Clone, Debug, Deserialize)]
pub struct OrderView {
    #[serde(rename = "_id")]
    pub id: String,
    pub status: v0::OrderStatus,
    #[serde(default)]
    pub amount: u32,
    #[serde(default)]
    pub currency: String,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub test: bool,
    /// missing on older servers: counts as delivered (`fulfilled !== false`)
    #[serde(default)]
    pub fulfilled: Option<bool>,
    /// what was bought (`{ type, … }`)
    #[serde(default)]
    pub product: serde_json::Value,
}

/// `OrderCheckout`: an order and its payment page while it is open.
#[derive(Clone, Debug, Deserialize)]
pub struct Checkout {
    pub order: OrderView,
    #[serde(default)]
    pub checkout_url: Option<String>,
}

/// `PurchaseResult`
pub enum Purchase {
    /// paid and delivered (the built-in test provider)
    Done,
    /// the buyer pays at the provider; follow the order
    Checkout(Checkout),
}

/// `purchase` (billing.ts): create the order (the same key finds the same
/// order), then either hand over the provider's page or, with the test
/// provider, confirm it here. Runs on the core runtime.
async fn purchase(
    api: zrzur_core::Api,
    product: v0::OrderProduct,
    key: String,
    provider: Option<&'static str>,
    consent: bool,
) -> Result<Purchase, BillErr> {
    let mut body = serde_json::json!({
        "product": product,
        "idempotency_key": match provider { Some(p) => format!("{key}-{p}"), None => key },
    });
    if let Some(p) = provider {
        body["provider"] = p.into();
    }
    if consent {
        body["start_now_consent"] = true.into();
    }
    let created: Checkout = api.billing_create_order_as(&body).await.map_err(api_err)?;
    let order = &created.order;
    if order.provider != "test" {
        if order.status == v0::OrderStatus::Paid {
            return Ok(Purchase::Done);
        }
        let url_ok = created.checkout_url.as_deref().is_some_and(is_provider_url);
        if !order_open(order.status) || !url_ok {
            return Err(BillErr::kind("OrderCancelled"));
        }
        return Ok(Purchase::Checkout(created));
    }
    let paid = if order.status == v0::OrderStatus::Pending {
        api.billing_pay_order_as::<OrderView>(&order.id)
            .await
            .map_err(api_err)?
    } else {
        created.order.clone()
    };
    match paid.status {
        v0::OrderStatus::Refunded => Err(BillErr::kind("Refunded")),
        v0::OrderStatus::Cancelled => Err(BillErr::kind("OrderCancelled")),
        _ => Ok(Purchase::Done),
    }
}

/// What a finished attempt leaves of its order key. The key lives as long as
/// the attempt: after an answer that never came, the same key finds the same
/// order, so nothing is bought twice. Once it settled (paid, handed to the
/// provider's page, cancelled or refunded) the next attempt is a new order;
/// with the old key a cancelled purchase could never be started again.
pub(crate) fn settle_key(key: &mut String, result: &Result<bool, BillErr>) {
    let settled = match result {
        Ok(_) => true,
        Err(e) => matches!(
            e.0.get("type").and_then(|v| v.as_str()),
            Some("OrderCancelled" | "Refunded")
        ),
    };
    if settled {
        *key = new_order_key();
    }
}

/// `useStartPurchase`: the consent first (EU withdrawal right), then the
/// purchase; a checkout opens the provider's page and the status window.
/// `done` gets `Ok(true)` for a checkout (the calling window closes),
/// `Ok(false)` when the purchase was delivered.
pub(crate) fn start_purchase<V: 'static>(
    state: &Entity<AppState>,
    window: &Window,
    cx: &mut Context<V>,
    product: v0::OrderProduct,
    key: String,
    provider: Option<&'static str>,
    consent: bool,
    done: impl FnOnce(&mut V, Result<bool, BillErr>, &mut Window, &mut Context<V>) + 'static,
) {
    // the callers check the box first and show `ConsentNeeded` themselves
    debug_assert!(consent);
    let st = state.clone();
    bill_call(
        state,
        window,
        cx,
        move |api| purchase(api, product, key, provider, consent),
        move |v, r, window, cx| {
            match r {
                Ok(Purchase::Checkout(c)) => {
                    let url = c.checkout_url.clone().unwrap_or_default();
                    match open_provider_page(cx, &url) {
                        Ok(()) => {
                            // the buying window closes itself first: `close_dialog`
                            // closes the one on top, which must not be the status
                            done(v, Ok(true), window, cx);
                            let id = c.order.id.clone();
                            open_checkout_status(window, cx, &st, &id, Some(c));
                        }
                        Err(e) => done(v, Err(e), window, cx),
                    }
                }
                Ok(Purchase::Done) => {
                    refresh(&st, cx);
                    done(v, Ok(false), window, cx)
                }
                Err(e) => done(v, Err(e), window, cx),
            }
        },
    );
}

// ============================================================ parts

/// `VatNote`: "incl. VAT" under a price (11/14, 500, muted, 2 above).
pub fn vat_note(p: &Palette) -> gpui::Div {
    div()
        .mt(px(2.))
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .line_height(px(14.))
        .text_color(p.fg_muted)
        .child(t("incl. VAT").into_owned())
}

/// `Summary`: the box of lines (gap 8, 14 padding, the app's box).
pub fn summary() -> gpui::Div {
    v_flex()
        .w_full()
        .gap(px(8.))
        .p(px(14.))
        .rounded(px(frame::BOX_RADIUS))
        .bg(frame::box_bg())
        .border_1()
        .border_color(frame::box_border())
        .text_size(px(14.))
}

/// `Line`: a name and a value at the far end; `muted` 400 secondary.
pub fn line(
    p: &Palette,
    muted: bool,
    name: impl IntoElement,
    value: impl IntoElement,
) -> gpui::Div {
    hrow()
        .w_full()
        .justify_between()
        .gap(px(12.))
        .text_color(if muted { p.fg_secondary } else { p.fg_primary })
        .font_weight(if muted {
            FontWeight::NORMAL
        } else {
            FontWeight::SEMIBOLD
        })
        .child(div().min_w_0().child(name))
        .child(value)
}

/// `PriceCell`: a price with "incl. VAT" under it.
pub fn price_cell(p: &Palette, price: String) -> gpui::Div {
    v_flex()
        .items_end()
        .child(div().child(price))
        .child(vat_note(p))
}

/// `Notes`: lines with a premium check (13/19 secondary, gap 6, 12 above).
pub fn notes(p: &Palette, lines: Vec<String>) -> gpui::Div {
    v_flex()
        .w_full()
        .mt(px(12.))
        .gap(px(6.))
        .text_size(px(13.))
        .line_height(px(19.))
        .text_color(p.fg_secondary)
        .children(lines.into_iter().map(|n| {
            hrow()
                .w_full()
                .items_start()
                .gap(px(8.))
                // a small dot: a check stood beside "Purchases aren't open yet" too
                .child(
                    div()
                        .mt(px(7.))
                        .flex_none()
                        .size(px(5.))
                        .rounded_full()
                        .bg(p.fg_muted),
                )
                .child(div().flex_1().min_w_0().child(crate::ui::dir_text::says(n)))
        }))
}

/// `Radio2.Option`: the 16px dot (accent when chosen) and the content.
pub(crate) fn radio_option(
    p: &Palette,
    id: impl Into<gpui::ElementId>,
    checked: bool,
    disabled: bool,
    top: bool,
    content: impl IntoElement,
) -> gpui::Stateful<gpui::Div> {
    let dot = div()
        .flex_none()
        .size(px(16.))
        .rounded_full()
        .border_1()
        .border_color(if checked {
            p.accent
        } else {
            p.fg_muted.opacity(0.7)
        })
        .flex()
        .items_center()
        .justify_center()
        .when(checked, |d| {
            d.child(div().size(px(7.)).rounded_full().bg(p.accent))
        });
    hrow()
        .id(id)
        .gap(px(10.))
        .when(top, |d| d.items_start())
        .when(!top, |d| d.items_center())
        .text_size(px(14.))
        .text_color(p.fg_primary)
        .when(!disabled, |d| d.cursor_pointer())
        .when(disabled, |d| d.opacity(0.5))
        .child(dot.when(top, |d| d.mt(px(2.))))
        .child(content)
}

/// `ChoiceCards`: cards side by side, the chosen one with the accent rim
/// and a filled mark at its top end.
fn choice_cards<V: 'static>(
    p: &Palette,
    id: &str,
    value: &str,
    options: Vec<(String, String, Option<String>)>,
    cx: &mut Context<V>,
    on_change: fn(&mut V, String),
) -> gpui::Div {
    let mut row = hrow().w_full().items_stretch().gap(px(8.));
    let rtl = crate::ui::is_rtl();
    for (i, (v, label, detail)) in options.into_iter().enumerate() {
        let checked = v == value;
        let hover = p.card_hover;
        let mark = div()
            .absolute()
            .top(px(12.))
            .when(rtl, |d| d.left(px(10.)))
            .when(!rtl, |d| d.right(px(10.)))
            .size(px(16.))
            .rounded_full()
            .when(checked, |d| {
                d.bg(p.accent)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(div().size(px(6.)).rounded_full().bg(gpui::white()))
            })
            .when(!checked, |d| {
                d.border_1().border_color(p.fg_primary.opacity(0.28))
            });
        row = row.child(
            v_flex()
                .id(SharedString::from(format!("{id}-{i}")))
                .relative()
                .flex_1()
                .min_w_0()
                .min_h(px(64.))
                .gap(px(2.))
                .px(px(10.))
                .py(px(12.))
                .rounded(px(frame::BOX_RADIUS))
                .border_1()
                .border_color(if checked {
                    p.accent
                } else {
                    frame::box_border()
                })
                .bg(if checked {
                    crate::ui::frame::mix(p.accent, frame::box_bg(), 0.07)
                } else {
                    frame::box_bg()
                })
                .when(!checked, |d| d.hover(move |d| d.bg(hover)))
                .cursor_pointer()
                .text_color(p.fg_primary)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    on_change(this, v.clone());
                    cx.notify();
                }))
                .child(mark)
                // only the name stays clear of the mark
                .child(
                    div()
                        .when(rtl, |d| d.pl(px(20.)))
                        .when(!rtl, |d| d.pr(px(20.)))
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .line_height(px(20.))
                        .child(label),
                )
                .when_some(detail, |d, s| {
                    d.child(
                        div()
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .text_color(p.fg_muted)
                            .child(crate::ui::dir_text::says(s)),
                    )
                }),
        );
    }
    row
}

/// `usePaymentMethod`: the provider picked and the start-now consent.
#[derive(Default, Clone)]
pub struct PayChoice {
    picked: Option<&'static str>,
    pub consent: bool,
}

impl PayChoice {
    /// The pick, or the preferred provider when the pick is not offered.
    pub fn method(&self, cx: &App) -> Option<&'static str> {
        let methods = payment_methods(plans(cx).as_ref());
        match self.picked {
            Some(m) if methods.contains(&m) => Some(m),
            _ => methods.first().copied(),
        }
    }
}

/// `PaymentMethodPicker`: "Pay with" (card or PayPal) when there is more
/// than one way, and the start-now box while purchases are open.
pub(crate) fn pay_picker<V: 'static>(
    p: &Palette,
    choice: &PayChoice,
    disabled: bool,
    starts_later: bool,
    cx: &mut Context<V>,
    get: fn(&mut V) -> &mut PayChoice,
) -> gpui::Div {
    let methods = payment_methods(plans(cx).as_ref());
    let current = choice.method(cx);
    let mut out = v_flex().w_full();
    if methods.len() > 1 {
        let option = |m: &'static str, name: String, small: String, cx: &mut Context<V>| {
            radio_option(
                p,
                SharedString::from(format!("pay-{m}")),
                current == Some(m),
                disabled,
                true,
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.fg_primary)
                            .child(name),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .line_height(px(18.2))
                            .text_color(p.fg_muted)
                            .child(small),
                    ),
            )
            .when(!disabled, |d| {
                d.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    get(this).picked = Some(m);
                    cx.notify();
                }))
            })
        };
        let card = option(
            "stripe",
            t("Card").into_owned(),
            t("Credit or debit card, on Stripe's secure page.").into_owned(),
            cx,
        );
        // the brand name stays as it is in every language
        let paypal = option(
            "paypal",
            "PayPal".into(),
            t("Your PayPal balance, bank or card, on PayPal's page.").into_owned(),
            cx,
        );
        out = out.child(
            v_flex()
                .w_full()
                .mt(px(16.))
                .gap(px(8.))
                .child(
                    div()
                        .mb(px(8.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.fg_muted)
                        .child(t("Pay with").into_owned()),
                )
                .child(v_flex().gap(px(8.)).child(card).child(paypal)),
        );
    }
    if checkout_available(cx) {
        let checked = choice.consent;
        let me = cx.entity().downgrade();
        let flip = move |v: bool, _: &mut Window, cx: &mut App| {
            let _ = me.update(cx, |this, cx| {
                get(this).consent = v;
                cx.notify();
            });
        };
        let words = if starts_later {
            t(
                "Start as soon as a place frees up, even within 14 days. I know that I can still withdraw within 14 days, and that I then pay only for the time already used.",
            )
        } else {
            t(
                "Start right away. I know that I can still withdraw within 14 days, and that I then pay only for the time already used.",
            )
        };
        let flip2 = std::rc::Rc::new(flip);
        let f = flip2.clone();
        out = out.child(
            hrow()
                .id("start-now-consent")
                .w_full()
                .mt(px(16.))
                .gap(px(10.))
                .items_center()
                .when(disabled, |d| d.opacity(0.5))
                .when(!disabled, |d| {
                    d.cursor_pointer()
                        .on_click(move |_, window, cx| f(!checked, window, cx))
                })
                .child(parts::toggle(
                    p,
                    "consent-switch",
                    checked,
                    move |v, window, cx| {
                        if !disabled {
                            flip2(v, window, cx)
                        }
                    },
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(13.))
                        .line_height(px(18.85))
                        .text_color(p.fg_secondary)
                        .child(crate::ui::dir_text::says(words)),
                ),
        );
    }
    out
}

/// `Label` of the gift windows (12/600 muted, 6 above).
pub(crate) fn small_label(p: &Palette, s: impl Into<SharedString>) -> gpui::Div {
    frame::field_label(p, s).mt(px(8.))
}

/// The gift note field (`Note` textarea: 8 10 padding, radius 8, field
/// colours, accent border when focused).
fn note_field(_p: &Palette, window: &Window, cx: &App, input: &Entity<TextareaState>) -> gpui::Div {
    div()
        .w_full()
        .child(crate::ui::kit::text_field::textarea_field(
            ("ta", (input).entity_id()),
            input,
            crate::ui::kit::text_field::FieldLook::default().text_size(14.),
            window,
            cx,
        ))
}

/// The friends to pick from (`users.filter(Friend, !bot)`, searched by
/// name and user name, sorted by name).
fn friends(state: &AppState, query: &str, keep: Option<&str>) -> Vec<(String, String, String)> {
    let q = query.trim().to_lowercase();
    let mut out: Vec<(String, String, String)> = state
        .store
        .friends()
        .into_iter()
        .filter(|u| u.bot.is_none())
        .map(|u| {
            (
                u.id.clone(),
                crate::ui::people::name_in(&state.store, &u.id, None),
                u.username.clone(),
            )
        })
        .filter(|(id, name, user)| {
            keep == Some(id.as_str())
                || q.is_empty()
                || name.to_lowercase().contains(&q)
                || user.to_lowercase().contains(&q)
        })
        .collect();
    out.sort_by_key(|(_, name, _)| name.to_lowercase());
    out
}

/// `Picker` + `SearchRow`: one box, the search on top.
fn search_box(
    _p: &Palette,
    input: &Entity<InputState>,
    list: impl IntoElement,
    window: &Window,
    cx: &App,
) -> gpui::Div {
    // (lane inputs) the search is the app's one field, over the list's box
    let search = crate::ui::kit::text_field::input_field(
        ("picker-search", input.entity_id()),
        input,
        crate::ui::kit::text_field::FieldLook::default().icon("magnifying-glass"),
        false,
        window,
        cx,
    );
    v_flex().w_full().gap(px(8.)).child(search).child(
        v_flex()
            .w_full()
            .overflow_hidden()
            .rounded(px(frame::BOX_RADIUS))
            .bg(frame::box_bg())
            .border_1()
            .border_color(frame::box_border())
            .child(list),
    )
}

/// The friend's name and user name (`FriendName`).
fn friend_name(p: &Palette, name: String, user: String) -> gpui::Div {
    v_flex()
        .flex_1()
        .min_w_0()
        .text_size(px(14.))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .truncate()
                .child(name),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(p.fg_muted)
                .truncate()
                .child(user),
        )
}

fn empty(p: &Palette, s: String) -> gpui::Div {
    div()
        .p(px(12.))
        .text_size(px(13.))
        .text_color(p.fg_muted)
        .child(crate::ui::dir_text::says(s))
}

fn search_input(window: &mut Window, cx: &mut App, placeholder: String) -> Entity<InputState> {
    cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
}

fn months_options(
    plans: Option<&v0::BillingPlans>,
    price: impl Fn(u32) -> Option<String>,
) -> Vec<(String, String, Option<String>)> {
    let months = plans
        .map(|p| p.gift_months.clone())
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| vec![1, 3, 12]);
    months
        .into_iter()
        .map(|m| (m.to_string(), length_words(m), price(m)))
        .collect()
}

// ======================================================= PlusCheckout

/// Opens "Get Zrzur Feather" (`plus_checkout`).
pub fn open_plus_checkout(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> Entity<PlusCheckout> {
    ensure(state, cx);
    let view = cx.new(|_| PlusCheckout {
        state: state.clone(),
        key: new_order_key(),
        plan: "month",
        pay: PayChoice::default(),
        pending: false,
        error: None,
    });
    frame::open(window, cx, Size::Sm, false, view.clone());
    super::dev_view(cx, &view, PlusCheckout::dev);
    view
}

pub struct PlusCheckout {
    state: Entity<AppState>,
    /// one key per window: retries and double clicks never buy twice
    key: String,
    plan: &'static str,
    pay: PayChoice,
    pending: bool,
    error: Option<String>,
}

impl PlusCheckout {
    /// `year`, `month`, `consent`, `ok`
    pub fn dev(&mut self, cmd: &str, _arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "year" => self.plan = "year",
            "month" => self.plan = "month",
            "consent" => self.pay.consent = !self.pay.consent,
            "ok" => self.confirm(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn year(&self, cx: &App) -> Option<(u32, u32)> {
        if self.plan == "year" {
            plus_year(plans(cx).as_ref())
        } else {
            None
        }
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !checkout_available(cx) || self.pending {
            return;
        }
        if !self.pay.consent {
            self.error = Some(describe(&BillErr::kind("ConsentNeeded")));
            cx.notify();
            return;
        }
        self.pending = true;
        self.error = None;
        cx.notify();
        let product = if self.year(cx).is_some() {
            v0::OrderProduct::PlusYear
        } else {
            v0::OrderProduct::Plus
        };
        // one key per plan: switching plans never finds the other order
        let key = format!("{}-{}", self.key, self.plan);
        let method = self.pay.method(cx);
        let state = self.state.clone();
        start_purchase(
            &state,
            window,
            cx,
            product,
            key,
            method,
            true,
            |this: &mut Self, r, window, cx| {
                this.pending = false;
                settle_key(&mut this.key, &r);
                match r {
                    Ok(_) => window.close_dialog(cx),
                    // one Plus at a time: it said only "That can't be done right now"
                    Err(e) if e.is("InvalidOperation") => {
                        this.error = Some(t("You already have Feather, or another payment for it is still open. Look in Settings, Subscriptions.").into_owned());
                    }
                    Err(e) => this.error = Some(describe(&e)),
                }
                cx.notify();
            },
        );
    }
}

impl Render for PlusCheckout {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(crate::ui::stream_privacy::Private::Details, window);
        let p = colors(cx);
        let plans = plans(cx);
        let currency = plans
            .as_ref()
            .map(|p| p.currency.clone())
            .unwrap_or_default();
        let price = format_price(plans.as_ref().map_or(0, |p| p.plus_price), &currency);
        let yearly = plus_year(plans.as_ref());
        let year_price = format_price(yearly.map_or(0, |y| y.0), &currency);
        let year = self.year(cx);
        let open = checkout_available(cx);
        let real = real_provider(plans.as_ref());
        let pending = self.pending;

        let mut body = v_flex().w_full();
        if let Some((_, saving)) = yearly {
            let month_opt = radio_option(
                &p,
                "plan-month",
                self.plan == "month",
                pending,
                false,
                v_flex()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::BOLD)
                            .child(crate::ui::dir_text::says_line(tf(
                                "{0}/month",
                                &[arg(price.clone())],
                            ))),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(p.fg_muted)
                            .child(crate::ui::dir_text::says(t("Monthly, cancel any time"))),
                    ),
            )
            .when(!pending, |d| {
                d.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.plan = "month";
                    cx.notify();
                }))
            });
            let year_opt = radio_option(
                &p,
                "plan-year",
                self.plan == "year",
                pending,
                false,
                v_flex()
                    .gap(px(2.))
                    .child(
                        hrow()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(14.))
                            .font_weight(FontWeight::BOLD)
                            .child(crate::ui::dir_text::says_line(tf(
                                "{0} a year",
                                &[arg(year_price.clone())],
                            )))
                            .child(
                                div()
                                    .px(px(7.))
                                    .py(px(1.))
                                    .rounded_full()
                                    .bg(premium_fill())
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::EXTRA_BOLD)
                                    .text_color(gpui::white())
                                    .child(format!("\u{2212}{}%", digits(saving as u64))),
                            ),
                    )
                    .child(div().text_size(px(12.)).text_color(p.fg_muted).child(
                        crate::ui::dir_text::says(t("Paid once for a year, nothing renews")),
                    )),
            )
            .when(!pending, |d| {
                d.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.plan = "year";
                    cx.notify();
                }))
            });
            body = body.child(
                v_flex()
                    .mb(px(14.))
                    .gap(px(8.))
                    .child(month_opt)
                    .child(year_opt),
            );
        }

        let mut sum = summary();
        if year.is_some() {
            sum = sum
                .child(line(
                    &p,
                    false,
                    t("Zrzur Plus, one year").into_owned(),
                    price_cell(&p, year_price),
                ))
                .child(line(
                    &p,
                    true,
                    t("Ends on").into_owned(),
                    div().child(date_in(12)),
                ));
        } else {
            sum = sum
                .child(line(
                    &p,
                    false,
                    t("Zrzur Feather, monthly").into_owned(),
                    price_cell(&p, tf("{0}/month", &[arg(price)])),
                ))
                .child(line(
                    &p,
                    true,
                    t("Next renewal").into_owned(),
                    div().child(date_in(1)),
                ));
        }
        if let Some(n) = plans
            .as_ref()
            .map(|p| p.plus_free_supercharges)
            .filter(|n| *n > 0)
        {
            sum = sum.child(line(
                &p,
                true,
                t("Included Wings").into_owned(),
                div().child(digits(n as u64)),
            ));
        }
        body = body.child(sum);
        body = body.child(pay_picker(
            &p,
            &self.pay,
            pending,
            false,
            cx,
            |v: &mut Self| &mut v.pay,
        ));

        let mut lines: Vec<String> = if year.is_some() {
            vec![t("Paid once. Nothing renews and nothing is charged again.").into_owned()]
        } else {
            vec![
                t("Renews automatically every month until you cancel.").into_owned(),
                t("Cancel any time in Settings, Subscriptions. You keep Feather until the end of the month you paid for.").into_owned(),
            ]
        };
        if !open {
            lines.push(
                t("Purchases aren't open yet. Nothing can be bought or charged right now.")
                    .into_owned(),
            );
        } else if real {
            lines.push(t("You pay on our payment partner's secure page. Zrzur never sees your card details.").into_owned());
        }
        if plans.as_ref().is_some_and(|p| p.test_mode) {
            lines.push(if real {
                t("Test mode: use a test card from the payment provider. No real money is charged.")
                    .into_owned()
            } else {
                t("Test mode: nothing is charged and no card details are needed.").into_owned()
            });
        }
        body = body.child(notes(&p, lines));

        let main = if !open {
            t("Not open yet")
        } else if real {
            t("Continue to payment")
        } else {
            t("Start Feather")
        };
        let me = cx.entity().downgrade();
        Frame::new("plus-checkout")
            .title(t("Get Zrzur Feather").into_owned())
            .error(self.error.clone())
            .disabled(pending)
            .child(body)
            .action(Action::cancel())
            .action(
                Action::new(main.into_owned())
                    .loading(pending)
                    .disabled(!open || !self.pay.consent)
                    .on_click(move |window, cx| {
                        let _ = me.update(cx, |v, cx| v.confirm(window, cx));
                    }),
            )
    }
}

// ============================================== BillingCheckoutStatus

/// Opens the status of an order at the payment provider
/// (`billing_checkout_status`). It follows the order from the API.
pub fn open_checkout_status(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    order: &str,
    checkout: Option<Checkout>,
) -> Entity<CheckoutStatus> {
    let view = cx.new(|_| CheckoutStatus {
        state: state.clone(),
        order_id: order.to_owned(),
        checkout,
        error: None,
        cancelling: false,
        gave_up: false,
        missing: false,
        _follow: None,
    });
    view.update(cx, |v, cx| v.follow(window, cx));
    frame::open(window, cx, Size::Sm, false, view.clone());
    super::dev_view(cx, &view, CheckoutStatus::dev);
    view
}

pub struct CheckoutStatus {
    state: Entity<AppState>,
    order_id: String,
    checkout: Option<Checkout>,
    error: Option<String>,
    cancelling: bool,
    gave_up: bool,
    /// the order is not this account's (back from the payment page signed in
    /// as someone else)
    missing: bool,
    /// the follow loop; dropped (and stopped) with the window
    _follow: Option<Task<()>>,
}

impl CheckoutStatus {
    /// `cancel`, `open`
    pub fn dev(&mut self, cmd: &str, _arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "cancel" => self.cancel(window, cx),
            "open" => self.open_page(cx),
            _ => {}
        }
        cx.notify();
    }

    /// `followOrder`: ask the API every few seconds until the order settles
    /// (15 minutes at most).
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        let id = self.order_id.clone();
        let state = self.state.clone();
        self._follow = Some(cx.spawn_in(window, async move |this, cx| {
            let started = Instant::now();
            let mut delay = 2000u64;
            let mut last: Option<Checkout> = None;
            while started.elapsed() < Duration::from_secs(15 * 60) {
                let (api2, order) = (api.clone(), id.clone());
                match crate::runtime::run(async move {
                    api2.billing_order::<Checkout>(&order, true).await
                })
                .await
                {
                    Ok(Ok(c)) => {
                        let (status, fulfilled) =
                            (c.order.status, c.order.fulfilled != Some(false));
                        last = Some(c.clone());
                        if this
                            .update(cx, |v, cx| {
                                v.checkout = Some(c);
                                cx.notify();
                            })
                            .is_err()
                        {
                            return;
                        }
                        if !order_open(status) && status != v0::OrderStatus::Paid {
                            break;
                        }
                        if status == v0::OrderStatus::Paid && fulfilled {
                            let _ = cx.update(|_, cx| refresh(&state, cx));
                            break;
                        }
                    }
                    // not there for this account: asking on changes nothing
                    Ok(Err(e)) if last.is_none() && BillErr::from_api(&e).is("NotFound") => {
                        let _ = this.update(cx, |v, cx| {
                            v.missing = true;
                            cx.notify();
                        });
                        return;
                    }
                    // network trouble: keep asking, a bit slower
                    _ => delay = (delay * 2).min(15_000),
                }
                cx.background_executor()
                    .timer(Duration::from_millis(delay))
                    .await;
                delay = (delay + 1000).min(6000);
            }
            let _ = this.update(cx, |v, cx| {
                match &last {
                    None => v.error = Some(describe(&BillErr::default())),
                    Some(l) if order_open(l.order.status) => v.gave_up = true,
                    _ => {}
                }
                cx.notify();
            });
        }));
    }

    fn status(&self) -> Option<v0::OrderStatus> {
        self.checkout.as_ref().map(|c| c.order.status)
    }

    fn done(&self) -> bool {
        self.checkout.as_ref().is_some_and(|c| {
            c.order.status == v0::OrderStatus::Paid && c.order.fulfilled != Some(false)
        })
    }

    fn payment_url(&self) -> Option<String> {
        let c = self.checkout.as_ref()?;
        let url = c.checkout_url.clone()?;
        (is_provider_url(&url) && order_open(c.order.status)).then_some(url)
    }

    fn open_page(&mut self, cx: &mut Context<Self>) {
        if let Some(url) = self.payment_url()
            && let Err(e) = open_provider_page(cx, &url)
        {
            self.error = Some(describe(&e));
        }
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancelling = true;
        self.error = None;
        cx.notify();
        let id = self.order_id.clone();
        bill_call(
            &self.state,
            window,
            cx,
            move |api| async move {
                api.billing_cancel_order_as::<OrderView>(&id)
                    .await
                    .map_err(api_err)
            },
            |this: &mut Self, r, _, cx| {
                this.cancelling = false;
                match r {
                    Ok(order) => {
                        this.checkout = Some(Checkout {
                            order,
                            checkout_url: None,
                        })
                    }
                    Err(e) => this.error = Some(describe(&e)),
                }
                cx.notify();
            },
        );
    }
}

impl Render for CheckoutStatus {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(crate::ui::stream_privacy::Private::Details, window);
        use v0::OrderStatus as S;
        let p = colors(cx);
        let status = self.status();
        let done = self.done();
        let title = if self.missing {
            t("Payment")
        } else if done {
            t("Payment complete")
        } else {
            match status {
                Some(S::Paid) => t("Payment received"),
                Some(S::Failed) => t("Payment failed"),
                Some(S::Cancelled) => t("Purchase cancelled"),
                Some(S::Refunded | S::PartiallyRefunded | S::Disputed) => t("Payment updated"),
                _ => t("Waiting for your payment"),
            }
        };
        let row = |icon: AnyElement, words: String| {
            hrow()
                .w_full()
                .items_start()
                .gap(px(10.))
                .child(div().flex_none().mt(px(1.)).child(icon))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(crate::ui::dir_text::says(words)),
                )
        };
        let spin = || frame::spinner(premium(), "pay-spin").into_any_element();
        let ic = |name: &str, c: Hsla| icon(name, 20., c).into_any_element();
        // a gift link has to be found and sent: say where it is
        let gift_link = self.checkout.as_ref().is_some_and(|c| {
            c.order.product.get("type").and_then(|t| t.as_str()) == Some("GiftCode")
        });
        let state_line = if self.missing {
            row(ic("info", p.fg_secondary), t("This payment belongs to another account. Sign in with the account you paid from to see it.").into_owned())
        } else if done && gift_link {
            row(
                status_dot(premium()),
                t("The gift was paid. Its link is under Subscriptions.").into_owned(),
            )
        } else if done {
            row(
                status_dot(premium()),
                t("Thank you! Everything you bought is ready to use.").into_owned(),
            )
        } else {
            match status {
                Some(S::Paid) => row(spin(), t("Your payment was received. Setting things up…").into_owned()),
                Some(S::RequiresAction) => {
                    row(ic("shield-check", p.fg_secondary), t("Your bank needs you to confirm this payment on the payment page.").into_owned())
                }
                Some(S::Processing) => row(spin(), t("The payment is being confirmed. This can take a little while.").into_owned()),
                Some(S::Failed) => row(
                    status_dot(danger()),
                    t("The payment didn't go through, so nothing was bought. You can try again with another payment method.").into_owned(),
                ),
                Some(S::Cancelled) => {
                    row(ic("prohibit", p.fg_secondary), t("This purchase was closed without payment. Nothing was charged.").into_owned())
                }
                Some(S::Refunded | S::PartiallyRefunded) => row(ic("arrow-u-up-left", p.fg_secondary), t("This payment was refunded.").into_owned()),
                Some(S::Disputed) => row(
                    ic("gavel", danger()),
                    t("This payment is disputed with your bank. Contact support if you have questions.").into_owned(),
                ),
                _ => row(
                    spin(),
                    t("Finish paying on the secure payment page that opened. This window updates by itself once the payment is confirmed.")
                        .into_owned(),
                ),
            }
        };
        let order = self.checkout.as_ref().map(|c| c.order.clone());
        let body = v_flex()
            .w_full()
            .gap(px(12.))
            .text_size(px(14.))
            .line_height(px(20.))
            .text_color(p.fg_secondary)
            .when_some(order.clone(), |d, o| {
                d.child(div().text_size(px(22.)).line_height(px(30.)).font_weight(FontWeight::BOLD).text_color(p.fg_primary).child(format_price(o.amount, &o.currency)))
            })
            .child(state_line)
            .when(self.gave_up && status.is_none_or(order_open), |d| {
                d.child(div().text_size(px(12.)).child(crate::ui::dir_text::says(t("Still waiting. If you paid, it will show up in Subscriptions as soon as the payment is confirmed."))))
            })
            .when(order.as_ref().is_some_and(|o| o.test), |d| d.child(div().text_size(px(12.)).child(crate::ui::dir_text::says(t("Test mode: no real money is charged.")))));
        let me = cx.entity().downgrade();
        let mut f = Frame::new("checkout-status")
            .title(title.into_owned())
            .error(self.error.clone())
            .child(body);
        if self.payment_url().is_some() {
            let me2 = me.clone();
            f = f
                .action(
                    Action::new(t("Cancel purchase").into_owned())
                        .variant(ActionVariant::Text)
                        .loading(self.cancelling)
                        .on_click(move |window, cx| {
                            let _ = me.update(cx, |v, cx| v.cancel(window, cx));
                        }),
                )
                .action(
                    Action::new(t("Open payment page").into_owned()).on_click(move |_, cx| {
                        let _ = me2.update(cx, |v, cx| {
                            v.open_page(cx);
                            cx.notify();
                        });
                    }),
                );
        }
        // (lane giftupd) no "Close" beside the title's X (Maher 2026-12-15:
        // one close per dialog); a paid order already refreshed billing
        f
    }
}

// =========================================================== GiftPlus

/// Opens "Gift Feather to a friend" (`gift_plus`), with a friend chosen
/// when given.
pub fn open_gift_plus(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    user: Option<String>,
) -> Entity<GiftPlus> {
    ensure(state, cx);
    let filter = search_input(window, cx, t("Search friends").into_owned());
    let note = cx.new(|cx| {
        TextareaState::new(window, cx)
            .spell_checker(crate::ui::spellcheck::checker())
            .auto_grow(1, 4)
            .placeholder(t("Happy birthday!").into_owned())
    });
    let view = cx.new(|cx| {
        let subs = vec![
            cx.subscribe(&filter, |_: &mut GiftPlus, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify()
                }
            }),
            cx.subscribe(&note, |this: &mut GiftPlus, n, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    // at most 200 characters (`maxLength`)
                    let v = n.read(cx).value().to_string();
                    if v.trim() != this.note_text {
                        this.note_text = v.trim().to_owned();
                        this.key = new_order_key();
                    }
                    cx.notify()
                }
            }),
        ];
        GiftPlus {
            state: state.clone(),
            recipient: user,
            months: "1".into(),
            filter,
            note,
            note_text: String::new(),
            key: new_order_key(),
            pay: PayChoice::default(),
            pending: false,
            error: None,
            sent: false,
            _subs: subs,
        }
    });
    frame::open(window, cx, Size::Md, false, view.clone());
    super::dev_view(cx, &view, GiftPlus::dev);
    view
}

pub struct GiftPlus {
    state: Entity<AppState>,
    recipient: Option<String>,
    months: String,
    filter: Entity<InputState>,
    note: Entity<TextareaState>,
    note_text: String,
    /// one order key per gift: kept while the gift stays the same
    key: String,
    pay: PayChoice,
    pending: bool,
    error: Option<String>,
    sent: bool,
    _subs: Vec<Subscription>,
}

impl GiftPlus {
    /// `pick <user>`, `months <n>`, `consent`, `ok`
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "pick" => self.pick(arg.to_owned()),
            "months" => self.set_months(arg.to_owned()),
            "consent" => self.pay.consent = !self.pay.consent,
            "ok" => self.send(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn pick(&mut self, id: String) {
        if self.recipient.as_deref() != Some(&id) {
            self.recipient = Some(id);
            self.key = new_order_key();
        }
    }

    fn set_months(&mut self, m: String) {
        if self.months != m {
            self.months = m;
            self.key = new_order_key();
        }
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(user) = self.recipient.clone() else {
            return;
        };
        if self.pending || !checkout_available(cx) {
            return;
        }
        if !self.pay.consent {
            self.error = Some(describe(&BillErr::kind("ConsentNeeded")));
            cx.notify();
            return;
        }
        self.pending = true;
        self.error = None;
        cx.notify();
        let note: String = self.note_text.chars().take(200).collect();
        let product = v0::OrderProduct::PlusGift {
            user,
            months: self.months.parse().unwrap_or(1),
            note: (!note.is_empty()).then_some(note),
        };
        let (key, method, state) = (self.key.clone(), self.pay.method(cx), self.state.clone());
        start_purchase(
            &state,
            window,
            cx,
            product,
            key,
            method,
            true,
            |this: &mut Self, r, window, cx| {
                this.pending = false;
                settle_key(&mut this.key, &r);
                match r {
                    Ok(true) => window.close_dialog(cx),
                    Ok(false) => this.sent = true,
                    Err(e) => this.error = Some(describe(&e)),
                }
                cx.notify();
            },
        );
    }
}

impl Render for GiftPlus {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(
            crate::ui::stream_privacy::Private::Conversations,
            window,
        );
        let p = colors(cx);
        let plans = plans(cx);
        let currency = plans
            .as_ref()
            .map(|p| p.currency.clone())
            .unwrap_or_default();
        let (monthly, _) = gift_monthly(plans.as_ref());
        let total = format_price(monthly * self.months.parse::<u32>().unwrap_or(1), &currency);
        let open = checkout_available(cx);
        let me = cx.entity().downgrade();

        let frame_ = Frame::new("gift-plus")
            .title(t("Gift Feather to a friend").into_owned())
            .max_height(810.)
            .description(t("One payment, straight onto their account, with a note from you. If they already have Feather, the time is added on.").into_owned())
            .error(self.error.clone())
            .disabled(self.pending);

        if self.sent {
            let name = self
                .recipient
                .as_deref()
                .map(|id| crate::ui::people::name_in(&self.state.read(cx).store, id, None))
                .unwrap_or_default();
            return frame_.child(
                v_flex()
                    .w_full()
                    .items_center()
                    .gap(px(8.))
                    .py(px(16.))
                    .px(px(8.))
                    .text_color(p.fg_secondary)
                    .child(icon("gift", 28., premium()))
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.fg_primary)
                            .child(t("Gift sent").into_owned()),
                    )
                    .child(div().text_center().child(crate::ui::dir_text::says(tf(
                        "{0} now has Zrzur Feather. They'll see your note in their subscriptions.",
                        &[arg(name)],
                    )))),
            );
            // (lane giftupd) the title's X closes it: no "Done" beside it
        }

        let query = self.filter.read(cx).value().to_string();
        let list = friends(self.state.read(cx), &query, self.recipient.as_deref());
        let accent = p.accent;
        let mut rows = v_flex()
            .id("gift-friends")
            .w_full()
            .gap(px(4.))
            .max_h(px(132.))
            .overflow_y_scroll()
            .p(px(6.));
        if list.is_empty() {
            rows = rows.child(empty(
                &p,
                t("No friends to show. Add someone as a friend first.").into_owned(),
            ));
        }
        for (i, (id, name, user)) in list.into_iter().enumerate() {
            let selected = self.recipient.as_deref() == Some(&id);
            let url = crate::ui::avatar::user_avatar(self.state.read(cx), &id, None);
            let hover = p.fg_primary.opacity(0.04);
            rows = rows
                .when(i > 0, |d| {
                    d.child(
                        div()
                            .mx(px(10.))
                            .h(px(1.))
                            .mt(px(-3.))
                            .mb(px(-2.))
                            .bg(p.fg_primary.opacity(0.06)),
                    )
                })
                .child(
                    hrow()
                        .id(SharedString::from(format!("friend-{id}")))
                        .w_full()
                        .items_center()
                        .gap(px(12.))
                        .min_h(px(48.))
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(if selected {
                            accent
                        } else {
                            gpui::transparent_black()
                        })
                        .when(selected, |d| d.bg(accent.opacity(0.07)))
                        .when(!selected, |d| d.hover(move |d| d.bg(hover)))
                        .cursor_pointer()
                        .text_color(p.fg_primary)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.pick(id.clone());
                            cx.notify();
                        }))
                        .child(crate::ui::avatar::avatar(url, 28., &p, None))
                        // (lane giftupd) selection = the accent border only, no circled check
                        .child(friend_name(&p, name, user)),
                );
        }

        let options = months_options(plans.as_ref(), |m| {
            plans.as_ref().map(|_| format_price(monthly * m, &currency))
        });
        let months = self.months.clone();
        let mut lines = vec![t("Gifts don't renew. Nothing more is charged later.").into_owned()];
        if !open {
            lines.push(
                t("Purchases aren't open yet. Nothing can be bought or charged right now.")
                    .into_owned(),
            );
        }
        if plans.as_ref().is_some_and(|p| p.test_mode) {
            lines.push(t("Test mode: no real money is charged.").into_owned());
        }
        let body = v_flex()
            .w_full()
            .gap(px(8.))
            .child(small_label(&p, t("Who is it for?").into_owned()))
            .child(search_box(&p, &self.filter, rows, window, cx))
            .child(small_label(&p, t("How long?").into_owned()))
            .child(choice_cards(
                &p,
                "gift-months",
                &months,
                options,
                cx,
                |v: &mut Self, m| v.set_months(m),
            ))
            .child(small_label(&p, t("Note (optional)").into_owned()))
            .child(note_field(&p, window, cx, &self.note))
            .child(summary().child(line(
                &p,
                false,
                t("Total, paid once").into_owned(),
                price_cell(&p, total.clone()),
            )))
            .child(pay_picker(
                &p,
                &self.pay,
                self.pending,
                false,
                cx,
                |v: &mut Self| &mut v.pay,
            ))
            .child(notes(&p, lines));
        frame_.child(body).action(Action::cancel()).action(
            Action::new(tf("Send gift for {0}", &[arg(total)]))
                .loading(self.pending)
                .disabled(self.recipient.is_none() || !open || !self.pay.consent)
                .on_click(move |window, cx| {
                    let _ = me.update(cx, |v, cx| v.send(window, cx));
                }),
        )
    }
}

// =========================================================== GiftLink

/// Opens "Buy a gift link" (`gift_link`), Feather or Wings.
pub fn open_gift_link(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    wings: bool,
) -> Entity<GiftLinkBuy> {
    ensure(state, cx);
    let filter = search_input(window, cx, t("Search friends").into_owned());
    let note = cx.new(|cx| {
        TextareaState::new(window, cx)
            .spell_checker(crate::ui::spellcheck::checker())
            .auto_grow(1, 4)
            .placeholder(t("Happy birthday!").into_owned())
    });
    let view = cx.new(|cx| {
        let subs = vec![
            cx.subscribe(&filter, |_: &mut GiftLinkBuy, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify()
                }
            }),
            cx.subscribe(&note, |this: &mut GiftLinkBuy, n, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let v = n.read(cx).value().trim().to_owned();
                    if v != this.note_text {
                        this.note_text = v;
                        this.key = new_order_key();
                    }
                    cx.notify()
                }
            }),
        ];
        GiftLinkBuy {
            state: state.clone(),
            wings,
            months: "1".into(),
            count: 1,
            filter,
            note,
            note_text: String::new(),
            key: new_order_key(),
            pay: PayChoice::default(),
            pending: false,
            error: None,
            gift: None,
            copied: false,
            sent_to: None,
            _subs: subs,
        }
    });
    frame::open(window, cx, Size::Md, false, view.clone());
    super::dev_view(cx, &view, GiftLinkBuy::dev);
    view
}

/// The gift just bought: the newest link still open. By the server's own
/// times, so a computer whose clock is off finds it too, and an older gift
/// bought a moment before is never shown in its place.
fn newest_open(codes: Vec<v0::GiftCode>) -> Option<v0::GiftCode> {
    codes
        .into_iter()
        .filter(|c| matches!(c.state, v0::GiftCodeState::Open))
        .max_by_key(|c| ts_unix(&c.created_at))
}

pub struct GiftLinkBuy {
    state: Entity<AppState>,
    wings: bool,
    months: String,
    count: u32,
    filter: Entity<InputState>,
    note: Entity<TextareaState>,
    note_text: String,
    key: String,
    pay: PayChoice,
    pending: bool,
    error: Option<String>,
    gift: Option<v0::GiftCode>,
    copied: bool,
    sent_to: Option<String>,
    _subs: Vec<Subscription>,
}

impl GiftLinkBuy {
    /// `wings`, `plus`, `more`, `fewer`, `months <n>`, `consent`, `ok`
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "wings" => self.set_kind("Wings".into()),
            "plus" => self.set_kind("Plus".into()),
            "more" => self.step(1, cx),
            "fewer" => self.step(-1, cx),
            "months" => self.set_months(arg.to_owned()),
            "consent" => self.pay.consent = !self.pay.consent,
            "ok" => self.buy(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn max_wings(cx: &App) -> u32 {
        plans(cx)
            .and_then(|p| {
                p.products
                    .iter()
                    .find(|x| x.id == "feather")
                    .map(|x| x.max_quantity)
            })
            .unwrap_or(5)
    }

    fn set_kind(&mut self, kind: String) {
        let wings = kind == "Wings";
        if wings != self.wings {
            self.wings = wings;
            self.key = new_order_key();
        }
    }

    fn set_months(&mut self, m: String) {
        if self.months != m {
            self.months = m;
            self.key = new_order_key();
        }
    }

    fn step(&mut self, d: i32, cx: &App) {
        let n = (self.count as i32 + d).clamp(1, Self::max_wings(cx) as i32) as u32;
        if n != self.count {
            self.count = n;
            self.key = new_order_key();
        }
    }

    fn item(&self) -> v0::GiftItem {
        let months = self.months.parse().unwrap_or(1);
        if self.wings {
            v0::GiftItem::Wings {
                count: self.count,
                months,
            }
        } else {
            v0::GiftItem::Plus { months }
        }
    }

    fn buy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending || !checkout_available(cx) {
            return;
        }
        if !self.pay.consent {
            self.error = Some(describe(&BillErr::kind("ConsentNeeded")));
            cx.notify();
            return;
        }
        self.pending = true;
        self.error = None;
        cx.notify();
        let note: String = self.note_text.chars().take(200).collect();
        let product = v0::OrderProduct::GiftCode {
            item: self.item(),
            note: (!note.is_empty()).then_some(note),
        };
        let (key, method, state) = (self.key.clone(), self.pay.method(cx), self.state.clone());
        start_purchase(
            &state,
            window,
            cx,
            product,
            key,
            method,
            true,
            move |this: &mut Self, r, window, cx| {
                settle_key(&mut this.key, &r);
                match r {
                    // paid at the provider: the link waits under Subscriptions
                    Ok(true) => {
                        this.pending = false;
                        window.close_dialog(cx);
                    }
                    Ok(false) => {
                        let state = this.state.clone();
                        bill_call(
                            &state,
                            window,
                            cx,
                            |api| async move {
                                api.billing_gifts::<Vec<v0::GiftCode>>()
                                    .await
                                    .map_err(api_err)
                            },
                            move |this: &mut Self, r, _, cx| {
                                this.pending = false;
                                let made = r.ok().and_then(newest_open);
                                match made {
                                    Some(g) => this.gift = Some(g),
                                    None => this.error = Some(
                                        t("The gift was paid. Its link is under Subscriptions.")
                                            .into_owned(),
                                    ),
                                }
                                cx.notify();
                            },
                        );
                    }
                    Err(e) => {
                        this.pending = false;
                        this.error = Some(describe(&e));
                    }
                }
                cx.notify();
            },
        );
    }

    fn send_to(&mut self, user: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(url) = self.gift.as_ref().map(|g| g.url.clone()) else {
            return;
        };
        // two quick clicks sent the same link twice
        if self.pending || self.sent_to.is_some() {
            return;
        }
        self.pending = true;
        let name = crate::ui::people::name_in(&self.state.read(cx).store, &user, None);
        self.error = None;
        bill_call(
            &self.state.clone(),
            window,
            cx,
            move |api| async move { api.open_dm(&user).await.map_err(api_err) },
            move |this: &mut Self, r, _, cx| {
                this.pending = false;
                match r {
                    Ok(channel) => {
                        let id = channel.id().to_owned();
                        this.state.update(cx, |s, cx| {
                            s.store.channels.insert(id.clone(), channel);
                            s.send_message(&id, &url, vec![], cx);
                        });
                        this.sent_to = Some(name);
                    }
                    Err(e) => this.error = Some(describe(&e)),
                }
                cx.notify();
            },
        );
    }
}

impl Render for GiftLinkBuy {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(crate::ui::stream_privacy::Private::Details, window);
        let p = colors(cx);
        let plans = plans(cx);
        let currency = plans
            .as_ref()
            .map(|p| p.currency.clone())
            .unwrap_or_default();
        let open = checkout_available(cx);
        let me = cx.entity().downgrade();

        if let Some(gift) = self.gift.clone() {
            let query = self.filter.read(cx).value().to_string();
            let list = friends(self.state.read(cx), &query, None);
            let mut rows = v_flex()
                .id("gift-send")
                .w_full()
                .gap(px(2.))
                .max_h(px(208.))
                .overflow_y_scroll()
                .p(px(6.));
            if list.is_empty() {
                rows = rows.child(empty(
                    &p,
                    t("No friends to show. Copy the link and share it yourself.").into_owned(),
                ));
            }
            let sent = self.sent_to.is_some() || self.pending;
            for (id, name, user) in list {
                let url = crate::ui::avatar::user_avatar(self.state.read(cx), &id, None);
                rows = rows.child(
                    hrow()
                        .w_full()
                        .items_center()
                        .gap(px(12.))
                        .min_h(px(44.))
                        .py(px(4.))
                        .rounded(px(8.))
                        .when(crate::ui::is_rtl(), |d| d.pl(px(6.)).pr(px(10.)))
                        .when(!crate::ui::is_rtl(), |d| d.pl(px(10.)).pr(px(6.)))
                        .text_color(p.fg_primary)
                        .child(crate::ui::avatar::avatar(url, 28., &p, None))
                        .child(friend_name(&p, name, user))
                        .child(
                            small_button(
                                &p,
                                SharedString::from(format!("send-{id}")),
                                t("Send").into_owned(),
                                28.,
                            )
                            .when(sent, |d| d.opacity(0.5).cursor_default())
                            .when(!sent, |d| {
                                d.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.send_to(id.clone(), window, cx)
                                }))
                            }),
                        ),
                );
            }
            let copied = self.copied;
            let link_row = hrow()
                .w_full()
                .items_center()
                .gap(px(8.))
                // the same box as an invite's link
                .py(px(4.))
                .when(crate::ui::is_rtl(), |d| d.pr(px(14.)).pl(px(4.)))
                .when(!crate::ui::is_rtl(), |d| d.pl(px(14.)).pr(px(4.)))
                .rounded(px(frame::BOX_RADIUS))
                .border_1()
                .border_color(parts::field_border())
                .bg(p.field)
                // the link reads left to right in every language
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_family(crate::ui::reading::code_font())
                        .text_size(px(13.))
                        .text_color(p.fg_primary)
                        .child(gift.url.clone()),
                )
                .child(
                    small_button(&p, "copy-gift", String::new(), 34.)
                        .gap(px(6.))
                        .px(px(14.))
                        .min_w(px(84.))
                        .rounded(px(frame::BOX_RADIUS - 5.))
                        .child(icon(
                            if copied { "check" } else { "copy" },
                            16.,
                            p.fg_primary,
                        ))
                        .child(if copied { t("Copied") } else { t("Copy") }.into_owned())
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            if let Some(g) = &this.gift {
                                super::copy(cx, g.url.clone());
                            }
                            this.copied = true;
                            cx.notify();
                        })),
                );
            let body = v_flex()
                .w_full()
                .gap(px(8.))
                .child(link_row)
                .child(small_label(&p, t("Send it to a friend").into_owned()))
                .when_some(self.sent_to.clone(), |d, n| {
                    d.child(
                        hrow()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(13.))
                            .text_color(p.fg_secondary)
                            .child(icon("check", 14., p.fg_secondary))
                            .child(crate::ui::dir_text::says_line(tf(
                                "Sent to {0}.",
                                &[arg(n)],
                            ))),
                    )
                })
                .child(search_box(&p, &self.filter, rows, window, cx));
            return Frame::new("gift-link")
                .title(t("Your gift link").into_owned())
                .description(
                    t("Anyone with this link can redeem it once. Send it to the person it is for.")
                        .into_owned(),
                )
                .error(self.error.clone())
                .child(body);
            // (lane giftupd) the title's X closes it: no "Done" beside it
        }

        let item = self.item();
        let total = format_price(gift_price(&item, plans.as_ref()), &currency);
        let (wings, count) = (self.wings, self.count);
        let options = months_options(plans.as_ref(), |m| {
            plans.as_ref().map(|_| {
                let it = if wings {
                    v0::GiftItem::Wings { count, months: m }
                } else {
                    v0::GiftItem::Plus { months: m }
                };
                format_price(gift_price(&it, plans.as_ref()), &currency)
            })
        });
        let kinds = vec![
            (
                "Plus".to_owned(),
                t("Zrzur Feather").into_owned(),
                Some(t("For one person").into_owned()),
            ),
            (
                "Wings".to_owned(),
                t("Wings").into_owned(),
                Some(t("For a server or a team").into_owned()),
            ),
        ];
        let kind = if wings { "Wings" } else { "Plus" };
        let max = Self::max_wings(cx);
        let months = self.months.clone();
        let mut lines = vec![t("Gifts don't renew. Nothing more is charged later.").into_owned()];
        if !open {
            lines.push(
                t("Purchases aren't open yet. Nothing can be bought or charged right now.")
                    .into_owned(),
            );
        }
        if plans.as_ref().is_some_and(|p| p.test_mode) {
            lines.push(t("Test mode: no real money is charged.").into_owned());
        }
        let step = |id: &'static str,
                    glyph: &'static str,
                    disabled: bool,
                    d: i32,
                    cx: &mut Context<Self>| {
            div()
                .id(id)
                .size(px(28.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .child(icon(glyph, 14., p.fg_primary))
                .when(disabled, |e| e.opacity(0.4))
                .when(!disabled, |e| {
                    e.cursor_pointer()
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.step(d, cx);
                            cx.notify();
                        }))
                })
        };
        let body = v_flex()
            .w_full()
            .gap(px(8.))
            .child(small_label(&p, t("What is it?").into_owned()))
            .child(choice_cards(
                &p,
                "gift-kind",
                kind,
                kinds,
                cx,
                |v: &mut Self, k| v.set_kind(k),
            ))
            .when(wings, |d| {
                d.child(small_label(&p, t("How many Feathers?").into_owned()))
                    .child(
                        hrow()
                            .items_center()
                            .gap(px(4.))
                            .p(px(3.))
                            .rounded(px(8.))
                            .border_1()
                            .border_color(parts::field_border())
                            .child(step("wings-fewer", "minus", count <= 1, -1, cx))
                            .child(
                                div()
                                    .min_w(px(28.))
                                    .text_center()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(digits(count as u64)),
                            )
                            .child(step("wings-more", "plus", count >= max, 1, cx)),
                    )
            })
            .child(small_label(&p, t("How long?").into_owned()))
            .child(choice_cards(
                &p,
                "gift-length",
                &months,
                options,
                cx,
                |v: &mut Self, m| v.set_months(m),
            ))
            .child(small_label(&p, t("Note (optional)").into_owned()))
            .child(note_field(&p, window, cx, &self.note))
            .child(summary().child(line(
                &p,
                false,
                t("Total, paid once").into_owned(),
                price_cell(&p, total.clone()),
            )))
            .child(pay_picker(
                &p,
                &self.pay,
                self.pending,
                false,
                cx,
                |v: &mut Self| &mut v.pay,
            ))
            .child(notes(&p, lines));
        Frame::new("gift-link")
            .title(t("Buy a gift link").into_owned())
            .description(
                t("Paid once. You get a link to send; whoever opens it first gets the gift.")
                    .into_owned(),
            )
            .error(self.error.clone())
            .disabled(self.pending)
            .child(body)
            .action(Action::cancel())
            .action(
                Action::new(tf("Buy for {0}", &[arg(total)]))
                    .loading(self.pending)
                    .disabled(!open || !self.pay.consent)
                    .on_click(move |window, cx| {
                        let _ = me.update(cx, |v, cx| v.buy(window, cx));
                    }),
            )
    }
}

/// The small framed buttons of the gift link window (`CopyButton`,
/// `SendButton`: radius 6, field border, 13/600).
fn small_button(
    p: &Palette,
    id: impl Into<gpui::ElementId>,
    label: String,
    h: f32,
) -> gpui::Stateful<gpui::Div> {
    hrow()
        .id(id)
        .flex_none()
        .h(px(h))
        .px(px(12.))
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .border_1()
        .border_color(parts::field_border())
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.fg_primary)
        .cursor_pointer()
        .when(!label.is_empty(), |d| d.child(label))
}

// ========================================================= GiftRedeem

/// A gift link opened from its address (`/gift/<code>`): the gift card in
/// a small window (`gift_redeem`).
pub fn open_gift_redeem(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    code: &str,
) -> Entity<GiftRedeem> {
    // (lane giftupd) one gift dialog: a second open of the same link (a
    // click that reached the chat card's link under it) changes nothing
    if OPEN_GIFT.with(|g| g.borrow().as_deref() == Some(code)) {
        if let Some(v) = OPEN_GIFT_VIEW.with(|v| v.borrow().as_ref().and_then(|w| w.upgrade())) {
            return v;
        }
    }
    let view = cx.new(|cx| {
        // the sender's name and avatar arrive later (people queue)
        cx.observe(state, |_, _, cx| cx.notify()).detach();
        GiftRedeem {
            state: state.clone(),
            code: code.to_owned(),
        }
    });
    OPEN_GIFT.with(|g| *g.borrow_mut() = Some(code.to_owned()));
    OPEN_GIFT_VIEW.with(|v| *v.borrow_mut() = Some(view.downgrade()));
    frame::open(window, cx, Size::Sm, false, view.clone());
    view
}

thread_local! {
    static OPEN_GIFT: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    static OPEN_GIFT_VIEW: std::cell::RefCell<Option<gpui::WeakEntity<GiftRedeem>>> = const { std::cell::RefCell::new(None) };
}

pub struct GiftRedeem {
    state: Entity<AppState>,
    code: String,
}

impl Render for GiftRedeem {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(crate::ui::stream_privacy::Private::Details, window);
        // (lane giftupd) the dialog's own layout: X only, Redeem in the
        // footer, redeemed in place
        let _ = window;
        crate::ui::gift_card::redeem_frame(&self.state, &self.code, cx)
    }
}

// ==================================================== MoveSupercharge

/// "Give wing" / "Move wing" (`move_supercharge`): put one of your Wings on
/// a server you are in.
pub fn open_move_supercharge(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    supercharge: &str,
    from_server: Option<String>,
) -> Entity<MoveSupercharge> {
    let filter =
        cx.new(|cx| InputState::new(window, cx).placeholder(t("Search servers").into_owned()));
    let view = cx.new(|cx| {
        let sub = cx.subscribe(
            &filter,
            |_: &mut MoveSupercharge, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify()
                }
            },
        );
        MoveSupercharge {
            state: state.clone(),
            supercharge: supercharge.to_owned(),
            from_server,
            target: None,
            filter,
            pending: false,
            error: None,
            _sub: sub,
        }
    });
    frame::open(window, cx, Size::Sm, false, view.clone());
    super::dev_view(cx, &view, MoveSupercharge::dev);
    view
}

pub struct MoveSupercharge {
    state: Entity<AppState>,
    supercharge: String,
    from_server: Option<String>,
    target: Option<String>,
    filter: Entity<InputState>,
    pending: bool,
    error: Option<String>,
    _sub: Subscription,
}

impl MoveSupercharge {
    /// `pick <server>`, `ok`
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "pick" => self.target = Some(arg.to_owned()),
            "ok" => self.give(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn give(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(server) = self.target.clone().filter(|_| !self.pending) else {
            return;
        };
        self.pending = true;
        self.error = None;
        cx.notify();
        let body = serde_json::json!({ "server": server, "supercharge": self.supercharge });
        bill_call(
            &self.state.clone(),
            window,
            cx,
            move |api| async move {
                api.billing_supercharge::<v0::BillingOverview>(&body)
                    .await
                    .map_err(api_err)
            },
            |this: &mut Self, r, window, cx| {
                this.pending = false;
                match r {
                    Ok(o) => {
                        store_overview(cx, o);
                        window.close_dialog(cx);
                    }
                    Err(e) => this.error = Some(describe(&e)),
                }
                cx.notify();
            },
        );
    }
}

impl Render for MoveSupercharge {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(crate::ui::stream_privacy::Private::Details, window);
        let p = colors(cx);
        let q = self.filter.read(cx).value().trim().to_lowercase();
        let mut servers: Vec<(String, String, Option<String>, u32)> = {
            let s = self.state.read(cx);
            s.store
                .servers
                .values()
                .filter(|v| Some(&v.id) != self.from_server.as_ref())
                .filter(|v| q.is_empty() || v.name.to_lowercase().contains(&q))
                .map(|v| {
                    let icon = v
                        .icon
                        .as_ref()
                        .and_then(|f| crate::ui::avatar::file_url(s, f));
                    (
                        v.id.clone(),
                        v.name.clone(),
                        icon,
                        v.supercharge.as_ref().map_or(0, |c| c.level),
                    )
                })
                .collect()
        };
        servers.sort_by_key(|(_, name, _, _)| name.to_lowercase());
        // (lane inputs) the app's one field look
        let search = div()
            .w_full()
            .mb(px(8.))
            .child(crate::ui::kit::text_field::input_field(
                "move-servers-search",
                &self.filter,
                crate::ui::kit::text_field::FieldLook::default().icon("magnifying-glass"),
                false,
                window,
                cx,
            ));
        let mut list = v_flex()
            .id("move-servers")
            .w_full()
            .gap(px(2.))
            .max_h(px(300.))
            .overflow_y_scroll();
        if servers.is_empty() {
            list = list.child(empty(&p, t("No servers to show.").into_owned()));
        }
        let raised = crate::ui::frame::tok::current().bg_raised;
        for (id, name, picture, level) in servers {
            let selected = self.target.as_deref() == Some(&id);
            list = list.child(
                hrow()
                    .id(SharedString::from(format!("srv-{id}")))
                    .w_full()
                    .items_center()
                    .gap(px(10.))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .when(selected, |d| d.bg(wings().opacity(0.14)))
                    .when(!selected, |d| d.hover(move |d| d.bg(raised)))
                    .cursor_pointer()
                    .text_size(px(14.))
                    .text_color(p.fg_primary)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.target = Some(id.clone());
                        cx.notify();
                    }))
                    .child(crate::ui::frame::server_icon(picture, &name, 28.))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .when(level > 0, |d| {
                        d.child(
                            hrow()
                                .items_center()
                                .gap(px(3.))
                                .px(px(6.))
                                .py(px(1.))
                                .rounded_full()
                                .bg(wings().opacity(0.14))
                                .text_size(px(11.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(wings())
                                .child(icon("feather", 12., wings()))
                                .child(digits(level as u64)),
                        )
                    }),
            );
        }
        let me = cx.entity().downgrade();
        Frame::new("move-supercharge")
            .title(
                if self.from_server.is_some() {
                    t("Move wing")
                } else {
                    t("Give wing")
                }
                .into_owned(),
            )
            .description(t("Pick a server you're in.").into_owned())
            .error(self.error.clone())
            .disabled(self.pending)
            .child(v_flex().w_full().child(search).child(list))
            .action(Action::cancel())
            .action(
                Action::new(t("Give").into_owned())
                    .loading(self.pending)
                    .disabled(self.target.is_none())
                    .on_click(move |window, cx| {
                        let _ = me.update(cx, |v, cx| v.give(window, cx));
                    }),
            )
    }
}

// ============================================================ live

/// Your badges when billing was last loaded (the Feather badge comes and
/// goes with Plus).
static LAST_BADGES: std::sync::Mutex<Option<(String, u64)>> = std::sync::Mutex::new(None);

/// `client/index.tsx`: load billing once connected (each Ready), and again
/// when your own badges change (Plus started, ended or was gifted to you).
pub fn on_gateway(e: &zrzur_core::types::EventV1, state: &Entity<AppState>, cx: &mut App) {
    use zrzur_core::types::EventV1;
    let is_ready = matches!(e, EventV1::Ready { .. });
    let mine = match e {
        EventV1::UserUpdate { id, .. } => state.read(cx).store.me.as_deref() == Some(id.as_str()),
        _ => false,
    };
    if !is_ready && !mine {
        return;
    }
    let st = state.read(cx);
    let Some(me) = st.store.me.clone() else {
        return;
    };
    let badges = st.store.users.get(&me).map_or(0, |u| u.badges as u64);
    let mut last = LAST_BADGES.lock().unwrap_or_else(|p| p.into_inner());
    let changed = last.as_ref() != Some(&(me.clone(), badges));
    *last = Some((me, badges));
    drop(last);
    if is_ready || changed {
        refresh(state, cx);
    }
}

// ======================================================== dev commands

/// `modal <name> [args]` for this lane: `plus-checkout`, `gift-plus [user]`,
/// `gift-link [wings]`, `gift-redeem <code>`, `checkout-status <order>`,
/// `move-wing <supercharge> [from-server]`, `billing-refresh`.
pub fn dev_open(
    name: &str,
    args: &[&str],
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> bool {
    let a = args.first().map(|s| s.to_string());
    match name {
        "plus-checkout" => {
            open_plus_checkout(window, cx, state);
        }
        "gift-plus" => {
            open_gift_plus(window, cx, state, a);
        }
        "gift-link" => {
            open_gift_link(window, cx, state, a.as_deref() == Some("wings"));
        }
        "gift-redeem" => {
            open_gift_redeem(window, cx, state, &a.unwrap_or_default());
        }
        "checkout-status" => {
            open_checkout_status(window, cx, state, &a.unwrap_or_default(), None);
        }
        "move-wing" => {
            open_move_supercharge(
                window,
                cx,
                state,
                &a.unwrap_or_default(),
                args.get(1).map(|s| s.to_string()),
            );
        }
        "billing-refresh" => refresh(state, cx),
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_urls() {
        assert!(is_provider_url("https://checkout.stripe.com/c/pay/cs_test"));
        assert!(is_provider_url(
            "https://www.paypal.com/checkoutnow?token=1"
        ));
        assert!(!is_provider_url("http://checkout.stripe.com/x"));
        assert!(!is_provider_url(
            "https://checkout.stripe.com.evil.example/x"
        ));
        assert!(!is_provider_url("https://user@checkout.stripe.com/x"));
        assert!(!is_provider_url("https://checkout.stripe.com:444/x"));
        assert!(!is_provider_url(
            "https://evil.example/https://checkout.stripe.com"
        ));
    }

    #[test]
    fn a_month_is_a_calendar_month() {
        let on = |from: &str, months| {
            months_on(from.parse().unwrap(), months)
                .format("%F")
                .to_string()
        };
        assert_eq!(on("2026-12-23T10:00:00Z", 1), "2027-01-23");
        assert_eq!(on("2027-01-31T10:00:00Z", 1), "2027-02-28");
        assert_eq!(on("2026-12-23T10:00:00Z", 12), "2027-12-23");
    }

    #[test]
    fn a_key_lasts_until_its_order_settled() {
        let first = new_order_key();
        let after = |r: Result<bool, BillErr>| {
            let mut key = first.clone();
            settle_key(&mut key, &r);
            key == first
        };
        // no answer, or refused before an order was made: the same purchase
        assert!(after(Err(BillErr::default())));
        assert!(after(Err(BillErr::kind("ProxyError"))));
        // done with: the next one is a new order
        assert!(!after(Ok(true)));
        assert!(!after(Ok(false)));
        assert!(!after(Err(BillErr::kind("OrderCancelled"))));
        assert!(!after(Err(BillErr::kind("Refunded"))));
    }

    #[test]
    fn the_newest_open_gift_is_the_one_bought() {
        let gift = |code: &str, at: &str, state: &str| {
            serde_json::from_value::<v0::GiftCode>(serde_json::json!({
                "code": code, "item": { "type": "Plus", "months": 1 }, "from": "u", "created_at": at,
                "state": state, "test": true, "url": "https://zrzur.com/gift/x",
            }))
            .expect("a gift")
        };
        let codes = vec![
            gift("old", "2026-12-23T00:00:00Z", "Open"),
            gift("used", "2026-12-23T00:00:09Z", "Redeemed"),
            gift("new", "2026-12-23T00:00:05Z", "Open"),
        ];
        assert_eq!(newest_open(codes).map(|g| g.code), Some("new".to_owned()));
        assert!(newest_open(vec![]).is_none());
    }

    #[test]
    fn order_keys_differ() {
        let (a, b) = (new_order_key(), new_order_key());
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
    }
}

/// (lane sweep) Maher's rule: a status is a small coloured dot, never a
/// circled mark; 20 px wide so the rows stay aligned.
fn status_dot(c: gpui::Hsla) -> gpui::AnyElement {
    use gpui::{IntoElement as _, ParentElement as _, Styled as _};
    gpui::div()
        .flex_none()
        .size(gpui::px(20.))
        .flex()
        .items_center()
        .justify_center()
        .child(gpui::div().size(gpui::px(6.)).rounded_full().bg(c))
        .into_any_element()
}
