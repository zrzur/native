//! Port of `components/client/billing.ts` and `components/client/billingShown.ts`.
//!
//! Zrzur Plus, feathers (server supercharges, "Wings"), gifts and Discover promotion, served by
//! the Zrzur API under `/billing`. Payments happen on the payment provider's hosted checkout
//! page; the app never sees card details. Whether something was paid is always asked from the
//! Zrzur API, never taken from the return address. When the server reports billing as
//! unavailable, nothing is shown and no perks apply; when checkout is locked the store shows
//! that instead of a pay button.
//!
//! The web's signals (`plans`, `overview`, `entitlements`) become [`BillingState`]; the answers
//! are kept as JSON (the SDK's `BillingPlans`, `BillingOverview`, `Entitlements` shapes).
//! Routes in `zrzur-core/src/routes.rs`: `billing_plans`, `billing_create_order`,
//! `billing_pay_order`, `billing_promotion`; the others are built in [`api`].

use serde_json::{Value, json};

use super::teams::{group_digits, parse_iso_ms, separators};
use super::wire::{ApiRequest, Method, enc, num, str_of, truthy};

/// Badge bit the server sets while Plus is active and not hidden
pub const PLUS_BADGE: u32 = 2048;

/// Voice bitrate of calls without a supercharge level (bits per second)
pub const BASE_VOICE_BITRATE: f64 = 64_000.0;

/// Still waiting for the payer or the provider
pub fn order_open(status: &str) -> bool {
    matches!(
        status,
        "Created" | "Pending" | "RequiresAction" | "Processing"
    )
}

/// A fresh idempotency key, one per purchase attempt: a v4 UUID without dashes made from 16
/// random bytes the app supplies (`crypto.randomUUID().replace(/-/g, "")`)
pub fn new_order_key(mut random: [u8; 16]) -> String {
    random[6] = (random[6] & 0x0f) | 0x40;
    random[8] = (random[8] & 0x3f) | 0x80;
    random.iter().map(|b| format!("{b:02x}")).collect()
}

/// Hosts the app may send a buyer to (the provider's own pages)
pub const PROVIDER_HOSTS: &[&str] = &[
    "checkout.stripe.com",
    "billing.stripe.com",
    "invoice.stripe.com",
    "pay.stripe.com",
    // PayPal's checkout, subscription approval and automatic-payments pages
    "www.paypal.com",
    "www.sandbox.paypal.com",
];

/// Payment providers this app knows how to offer (`PaymentMethod`)
pub const KNOWN_METHODS: &[&str] = &["stripe", "paypal"];

/// Ways a buyer can pay right now, preferred first. Empty for simulated payments or when
/// purchases are closed. `plans`: the plans answer (`providers`, or older `provider`).
pub fn payment_methods(plans: Option<&Value>) -> Vec<String> {
    let names: Vec<&str> = match plans
        .and_then(|p| p.get("providers"))
        .filter(|v| !v.is_null())
    {
        Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).collect(),
        Some(_) => Vec::new(),
        None => plans
            .and_then(|p| str_of(p.get("provider")))
            .filter(|p| !p.is_empty())
            .into_iter()
            .collect(),
    };
    names
        .into_iter()
        .filter(|n| KNOWN_METHODS.contains(n))
        .map(Into::into)
        .collect()
}

/// The host of an absolute `https:` address as the WHATWG URL parser reads it; `None` for any
/// other scheme or an address that does not parse
fn https_host(url: &str) -> Option<String> {
    let cleaned: String = url
        .trim_matches(|c: char| c <= ' ')
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .collect();
    let colon = cleaned.find(':')?;
    if !cleaned[..colon].eq_ignore_ascii_case("https") {
        return None;
    }
    let rest = cleaned[colon + 1..].trim_start_matches(['/', '\\']);
    let authority_end = rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = if host_port.starts_with('[') {
        host_port.split_inclusive(']').next().unwrap_or(host_port)
    } else {
        host_port.split(':').next().unwrap_or(host_port)
    };
    if host.is_empty() || host.contains(['%', ' ', '<', '>', '^', '|']) {
        return None;
    }
    Some(host.to_ascii_lowercase())
}

/// Whether an address from the API is a provider page the app may open. Anything else is
/// refused, so a tampered answer can't send buyers elsewhere.
pub fn is_provider_url(url: Option<&str>) -> bool {
    url.filter(|u| !u.is_empty())
        .and_then(https_host)
        .is_some_and(|host| PROVIDER_HOSTS.contains(&host.as_str()))
}

/// `openProviderPage`: the address to open outside the app, or the web's error
/// (`{"type":"BadCheckout"}`) when it is not a provider page
pub fn provider_page(url: &str) -> Result<&str, Value> {
    if is_provider_url(Some(url)) {
        Ok(url)
    } else {
        Err(json!({ "type": "BadCheckout" }))
    }
}

// ------------------------------------------------------------------ purchase

/// `POST /billing/orders` (core: `billing_create_order`): one order per way of paying, so trying
/// PayPal after closing the card page starts a PayPal order instead of finding the card one
pub fn create_order(
    product: &Value,
    key: &str,
    provider: Option<&str>,
    start_now_consent: bool,
) -> ApiRequest {
    let key = match provider {
        Some(provider) if !provider.is_empty() => format!("{key}-{provider}"),
        _ => key.to_string(),
    };
    let mut body = json!({ "product": product, "idempotency_key": key });
    if let Some(provider) = provider.filter(|p| !p.is_empty()) {
        body["provider"] = json!(provider);
    }
    if start_now_consent {
        body["start_now_consent"] = json!(true);
    }
    ApiRequest::new(Method::Post, "/billing/orders", Some(body))
}

/// What a purchase leads to, step by step
#[derive(Clone, Debug, PartialEq)]
pub enum PurchaseStep {
    /// Paid and delivered; refresh billing ([`BillingState::refresh_begin`]) when `refresh`
    Done { order: Value, refresh: bool },
    /// The buyer pays at the provider: open `url` outside the app and follow the order
    /// ([`OrderFollower`])
    Checkout { order: Value, url: String },
    /// The built-in test provider: confirm it with this request, then [`after_test_pay`]
    PayTest(ApiRequest),
    /// The web throws this (`{ type: "OrderCancelled" | "Refunded", failure? }`)
    Failed(Value),
}

/// `purchase`, after `POST /billing/orders` answered `{ order, checkout_url? }`
pub fn purchase_step(answer: &Value) -> PurchaseStep {
    let order = answer.get("order").cloned().unwrap_or(Value::Null);
    let status = str_of(order.get("status")).unwrap_or("");
    let checkout_url = str_of(answer.get("checkout_url"));
    if str_of(order.get("provider")) != Some("test") {
        if status == "Paid" {
            return PurchaseStep::Done {
                order,
                refresh: false,
            };
        }
        if !order_open(status) || !is_provider_url(checkout_url) {
            return PurchaseStep::Failed(json!({ "type": "OrderCancelled" }));
        }
        let url = checkout_url.unwrap_or_default().to_string();
        return PurchaseStep::Checkout { order, url };
    }
    if status == "Pending" {
        let id = str_of(order.get("_id")).unwrap_or("");
        return PurchaseStep::PayTest(api::pay_order(id));
    }
    after_test_pay(order)
}

/// `purchase` with the test provider, once the order is paid (or was not pending)
pub fn after_test_pay(paid: Value) -> PurchaseStep {
    match str_of(paid.get("status")) {
        Some("Refunded") => PurchaseStep::Failed(json!({
            "type": "Refunded",
            "failure": paid.get("failure").cloned().unwrap_or(Value::Null),
        })),
        Some("Cancelled") => PurchaseStep::Failed(json!({ "type": "OrderCancelled" })),
        _ => PurchaseStep::Done {
            order: paid,
            refresh: true,
        },
    }
}

/// What to do after one look at a followed order
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FollowStep {
    /// Ask again after this many ms (`GET /billing/orders/:id?refresh=true`)
    AskAgain(u64),
    /// Stop; refresh billing first when `refresh`
    Stop { refresh: bool },
}

/// `followOrder`: follow an order until it settles, asking the API (which asks the provider)
/// every few seconds. The app keeps the last answer and stops early when the page closes.
#[derive(Clone, Debug, PartialEq)]
pub struct OrderFollower {
    pub id: String,
    started_ms: i64,
    timeout_ms: i64,
    delay_ms: u64,
}

impl OrderFollower {
    /// The web's default timeout is 15 minutes
    pub const DEFAULT_TIMEOUT_MS: i64 = 15 * 60_000;

    pub fn new(id: &str, now_ms: i64, timeout_ms: i64) -> Self {
        Self {
            id: id.into(),
            started_ms: now_ms,
            timeout_ms,
            delay_ms: 2000,
        }
    }

    /// The request to make now, or `None` once the time is up
    pub fn request(&self, now_ms: i64) -> Option<ApiRequest> {
        (now_ms - self.started_ms < self.timeout_ms).then(|| api::order(&self.id, true))
    }

    /// One answer (`OrderCheckout { order, … }`), or `Err` for network trouble (keep asking, a
    /// bit slower)
    pub fn on_answer(&mut self, answer: Result<&Value, ()>) -> FollowStep {
        match answer {
            Ok(checkout) => {
                let order = checkout.get("order").cloned().unwrap_or(Value::Null);
                let status = str_of(order.get("status")).unwrap_or("");
                if !order_open(status) && status != "Paid" {
                    return FollowStep::Stop { refresh: false };
                }
                if status == "Paid" && order.get("fulfilled") != Some(&Value::Bool(false)) {
                    return FollowStep::Stop { refresh: true };
                }
            }
            Err(()) => self.delay_ms = (self.delay_ms * 2).min(15_000),
        }
        let wait = self.delay_ms;
        self.delay_ms = (self.delay_ms + 1000).min(6000);
        FollowStep::AskAgain(wait)
    }
}

fn form_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                let hex = |b: u8| (b as char).to_digit(16);
                match (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                    (Some(h), Some(l)) => {
                        out.push((h * 16 + l) as u8);
                        i += 2;
                    }
                    _ => out.push(b'%'),
                }
            }
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `takeReturnedOrder`: the order id the provider sent the buyer back with
/// (`?billing_order=`), and the address without `billing_order` and `billing_return` (so a
/// reload doesn't show it again). Ids are `{user}-{key}`: anything else is refused.
pub fn take_returned_order(url: &str) -> (Option<String>, Option<String>) {
    let (before_hash, hash) = url
        .split_once('#')
        .map_or((url, None), |(a, b)| (a, Some(b)));
    let Some((base, query)) = before_hash.split_once('?') else {
        return (None, None);
    };
    let mut id = None;
    let mut kept = Vec::new();
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        match form_decode(key).as_str() {
            "billing_order" => {
                if id.is_none() {
                    id = Some(form_decode(value));
                }
            }
            "billing_return" => {}
            _ => kept.push(pair),
        }
    }
    let Some(id) = id.filter(|i| !i.is_empty()) else {
        return (None, None);
    };
    let mut cleaned = base.to_string();
    if !kept.is_empty() {
        cleaned.push('?');
        cleaned.push_str(&kept.join("&"));
    }
    if let Some(hash) = hash {
        cleaned.push('#');
        cleaned.push_str(hash);
    }
    let valid = (1..=128).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    (valid.then_some(id), Some(cleaned))
}

// ------------------------------------------------------------------ routes

/// `billingApi` (and `withdrawOrder` of billingShown.ts)
pub mod api {
    use super::*;

    /// `GET /billing/entitlements[?server=]`: what you may do right now
    pub fn entitlements(server: Option<&str>) -> ApiRequest {
        let path = match server.filter(|s| !s.is_empty()) {
            Some(server) => format!("/billing/entitlements?server={}", enc(server)),
            None => "/billing/entitlements".into(),
        };
        ApiRequest::new(Method::Get, path, None)
    }

    /// `GET /billing/orders/:id[?refresh=true]` → `OrderCheckout`
    pub fn order(id: &str, refresh: bool) -> ApiRequest {
        let suffix = if refresh { "?refresh=true" } else { "" };
        ApiRequest::new(
            Method::Get,
            format!("/billing/orders/{}{suffix}", enc(id)),
            None,
        )
    }

    /// `POST /billing/orders/:id/pay` (core: `billing_pay_order`; the built-in test provider)
    pub fn pay_order(id: &str) -> ApiRequest {
        ApiRequest::new(Method::Post, format!("/billing/orders/{id}/pay"), None)
    }

    /// `DELETE /billing/orders/:id`
    pub fn cancel_order(id: &str) -> ApiRequest {
        ApiRequest::new(Method::Delete, format!("/billing/orders/{id}"), None)
    }

    /// `POST /billing/orders/:id/withdraw`: withdraw from a purchase within 14 days
    pub fn withdraw_order(id: &str) -> ApiRequest {
        ApiRequest::new(
            Method::Post,
            format!("/billing/orders/{}/withdraw", enc(id)),
            None,
        )
    }

    /// `POST /billing/portal`
    pub fn portal() -> ApiRequest {
        ApiRequest::new(Method::Post, "/billing/portal", None)
    }

    /// `GET /billing/orders`
    pub fn orders() -> ApiRequest {
        ApiRequest::new(Method::Get, "/billing/orders", None)
    }

    /// `GET /billing/plans` (core: `billing_plans`)
    pub fn plans() -> ApiRequest {
        ApiRequest::new(Method::Get, "/billing/plans", None)
    }

    /// `GET /billing/@me`: your Plus and supercharges
    pub fn overview() -> ApiRequest {
        ApiRequest::new(Method::Get, "/billing/@me", None)
    }

    /// `PATCH /billing/plus` `{ hide_badge?, cancel_at_period_end? }`
    pub fn edit_plus(body: Value) -> ApiRequest {
        ApiRequest::new(Method::Patch, "/billing/plus", Some(body))
    }

    /// `POST /billing/supercharges` `{ server? | team?, supercharge? }`
    pub fn supercharge(body: Value) -> ApiRequest {
        ApiRequest::new(Method::Post, "/billing/supercharges", Some(body))
    }

    /// `PATCH /billing/supercharges/:id` `{ cancel_at_period_end?, unplace? }`
    pub fn edit_supercharge(id: &str, body: Value) -> ApiRequest {
        ApiRequest::new(
            Method::Patch,
            format!("/billing/supercharges/{id}"),
            Some(body),
        )
    }

    /// `GET /billing/servers/:id`
    pub fn server(id: &str) -> ApiRequest {
        ApiRequest::new(Method::Get, format!("/billing/servers/{id}"), None)
    }

    /// `GET /billing/discover/bots/:bot` (core: `billing_promotion(true, …)`)
    pub fn bot_promotion(bot: &str) -> ApiRequest {
        ApiRequest::new(Method::Get, format!("/billing/discover/bots/{bot}"), None)
    }

    /// `GET /billing/discover/:server` (core: `billing_promotion(false, …)`)
    pub fn promotion(server: &str) -> ApiRequest {
        ApiRequest::new(Method::Get, format!("/billing/discover/{server}"), None)
    }

    /// `GET /billing/gifts`: gift links you bought (P7-14)
    pub fn gifts() -> ApiRequest {
        ApiRequest::new(Method::Get, "/billing/gifts", None)
    }

    /// `POST /billing/gifts/lookup` `{ code }`: what a gift link gives and
    /// whether it can still be redeemed. The code goes in the body, never
    /// in the path, so no proxy log holds it (K35)
    pub fn gift(code: &str) -> ApiRequest {
        ApiRequest::new(
            Method::Post,
            "/billing/gifts/lookup",
            Some(json!({ "code": code })),
        )
    }

    /// `POST /billing/gifts/redeem` `{ code }` (the code in the body, K35)
    pub fn redeem_gift(code: &str) -> ApiRequest {
        ApiRequest::new(
            Method::Post,
            "/billing/gifts/redeem",
            Some(json!({ "code": code })),
        )
    }
}

// ------------------------------------------------------------------ gifts

/// What a gift link gives (P7-14)
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GiftItem {
    Plus { months: f64 },
    Wings { count: f64, months: f64 },
}

impl GiftItem {
    /// `{ type: "Plus", months }` or `{ type: "Wings", count, months }`
    pub fn read(value: &Value) -> Option<Self> {
        let months = num(value.get("months")).unwrap_or(0.0);
        match str_of(value.get("type"))? {
            "Plus" => Some(Self::Plus { months }),
            "Wings" => Some(Self::Wings {
                count: num(value.get("count")).unwrap_or(0.0),
                months,
            }),
            _ => None,
        }
    }
}

/// `GIFT_CODE`: 16 letters without 0/O/1/I/l (as the server makes them)
pub fn is_gift_code(code: &str) -> bool {
    code.len() == 16
        && code.bytes().all(|b| {
            matches!(b, b'2'..=b'9' | b'A'..=b'H' | b'J' | b'K' | b'M' | b'N' | b'P'..=b'Z'
                | b'a'..=b'h' | b'j' | b'k' | b'm' | b'n' | b'p'..=b'z')
        })
}

fn price_or(plans: Option<&Value>, gift_key: &str, key: &str) -> f64 {
    let gift = plans
        .and_then(|p| p.get(gift_key))
        .filter(|v| truthy(v))
        .and_then(Value::as_f64);
    gift.unwrap_or_else(|| plans.and_then(|p| num(p.get(key))).unwrap_or(0.0))
}

/// Monthly prices for gifts `(plus, supercharge)`: always the base price, never a country's (a
/// gift can be passed on). Older servers: the shown prices.
pub fn gift_monthly(plans: Option<&Value>) -> (f64, f64) {
    (
        price_or(plans, "gift_plus_price", "plus_price"),
        price_or(plans, "gift_supercharge_price", "supercharge_price"),
    )
}

/// What a gift link costs in minor units: months times the monthly price
pub fn gift_price(item: GiftItem, plans: Option<&Value>) -> f64 {
    if plans.is_none() {
        return 0.0;
    }
    let (plus, supercharge) = gift_monthly(plans);
    match item {
        GiftItem::Plus { months } => plus * months,
        GiftItem::Wings { count, months } => supercharge * count * months,
    }
}

// ------------------------------------------------------------------ state

/// What [`BillingState::refresh_plans`] / [`BillingState::refresh_overview`] want next
#[derive(Clone, Debug, PartialEq)]
pub enum RefreshNext {
    /// Make this request and hand its answer to the next step
    Ask(ApiRequest),
    /// Finished
    Done,
}

/// The web's billing signals: plans, your overview, your entitlements
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BillingState {
    plans: Option<Value>,
    overview: Option<Value>,
    entitlements: Option<Value>,
    loading: bool,
}

impl BillingState {
    /// `myEntitlements`: what you may do right now (`None` until loaded, or on older servers)
    pub fn my_entitlements(&self) -> Option<&Value> {
        self.entitlements.as_ref()
    }

    /// `billingPlans`: prices and perks, once loaded
    pub fn billing_plans(&self) -> Option<&Value> {
        self.plans.as_ref()
    }

    /// `billingOverview`: your Plus and supercharges, once loaded
    pub fn billing_overview(&self) -> Option<&Value> {
        self.overview.as_ref()
    }

    fn plan_flag(&self, key: &str) -> bool {
        self.plans
            .as_ref()
            .and_then(|p| p.get(key))
            .is_some_and(truthy)
    }

    /// Whether billing is on for this server (store and perks)
    pub fn billing_available(&self) -> bool {
        self.plan_flag("available")
    }

    /// Whether perks can apply even with the store off (Plus and Feathers given by staff).
    /// Older servers don't send the field; there it follows `available`.
    pub fn perks_available(&self) -> bool {
        self.plan_flag("available") || self.plan_flag("perks_available")
    }

    /// Whether purchases can be started right now (older servers: follows `available`)
    pub fn checkout_available(&self) -> bool {
        if !self.billing_available() {
            return false;
        }
        match self
            .plans
            .as_ref()
            .and_then(|p| p.get("checkout_available"))
        {
            None | Some(Value::Null) => true,
            Some(v) => truthy(v),
        }
    }

    /// Whether you have Plus right now. With the store off only Plus given by staff counts.
    pub fn plus_active(&self, now_ms: i64) -> bool {
        let overview = self.overview.as_ref();
        // with the Zrzur Staff badge: free, in every mode
        if overview.and_then(|o| o.get("staff")).is_some_and(truthy) {
            return true;
        }
        let plus = overview
            .and_then(|o| o.get("plus"))
            .filter(|p| !p.is_null());
        let end = plus
            .and_then(|p| p.get("current_period_end"))
            .filter(|e| truthy(e));
        let Some(end) = end else { return false };
        let end_ms = match end {
            Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
            Value::String(s) => parse_iso_ms(s),
            _ => f64::NAN,
        };
        // `new Date(end).getTime() <= Date.now()`: NaN compares false, so it does not end
        if end_ms <= now_ms as f64 {
            return false;
        }
        let granted = plus
            .and_then(|p| p.get("source"))
            .and_then(|s| str_of(s.get("type")))
            == Some("Grant");
        self.billing_available() || (self.perks_available() && granted)
    }

    /// Plus limits (`plans.plus`) while you have Plus
    pub fn active_plus_limits(&self, now_ms: i64) -> Option<&Value> {
        if !self.plus_active(now_ms) {
            return None;
        }
        self.plans
            .as_ref()
            .and_then(|p| p.get("plus"))
            .filter(|v| !v.is_null())
    }

    /// `storeOverview`: remember a fresh overview returned by a billing call
    pub fn store_overview(&mut self, next: Value) {
        self.overview = Some(next);
    }

    /// `refreshBilling`, start: `GET /billing/plans`, unless a refresh is already running
    pub fn refresh_begin(&mut self) -> Option<ApiRequest> {
        if self.loading {
            return None;
        }
        self.loading = true;
        Some(api::plans())
    }

    fn fail(&mut self) -> RefreshNext {
        // older servers have no billing routes: treat as unavailable
        self.plans = None;
        self.overview = None;
        self.entitlements = None;
        self.loading = false;
        RefreshNext::Done
    }

    /// `refreshBilling`, the plans answer: then your overview if perks can apply, else the
    /// entitlements
    pub fn refresh_plans(&mut self, answer: Result<Value, ()>) -> RefreshNext {
        let Ok(plans) = answer else {
            return self.fail();
        };
        self.plans = Some(plans);
        if self.perks_available() {
            RefreshNext::Ask(api::overview())
        } else {
            self.overview = None;
            RefreshNext::Ask(api::entitlements(None))
        }
    }

    /// `refreshBilling`, the overview answer: then the entitlements
    pub fn refresh_overview(&mut self, answer: Result<Value, ()>) -> RefreshNext {
        let Ok(overview) = answer else {
            return self.fail();
        };
        self.overview = Some(overview);
        RefreshNext::Ask(api::entitlements(None))
    }

    /// `refreshBilling`, the entitlements answer (older servers don't have the route: `Err`)
    pub fn refresh_entitlements(&mut self, answer: Result<Value, ()>) {
        self.entitlements = answer.ok();
        self.loading = false;
    }

    /// `resetBilling`: forget billing state (on sign out)
    pub fn reset(&mut self) {
        self.plans = None;
        self.overview = None;
        self.entitlements = None;
    }

    fn levels(&self) -> &[Value] {
        match self.plans.as_ref().and_then(|p| p.get("levels")) {
            Some(Value::Array(levels)) => levels,
            _ => &[],
        }
    }

    /// Level perks of a server (`SuperchargeLevel`), or `None` at level 0
    pub fn level_perks(&self, level: Option<f64>) -> Option<&Value> {
        let level = level.filter(|l| *l != 0.0 && !l.is_nan())?;
        self.levels()
            .iter()
            .find(|e| num(e.get("level")) == Some(level))
    }

    /// Voice bitrate for a call in a server at this level
    pub fn voice_bitrate_for(&self, level: Option<f64>) -> f64 {
        self.level_perks(level)
            .and_then(|perks| perks.get("voice_bitrate").filter(|v| !v.is_null()))
            .and_then(Value::as_f64)
            .unwrap_or(BASE_VOICE_BITRATE)
    }

    /// Lowest level that unlocks a custom invite link (`None`: none does)
    pub fn vanity_level(&self) -> Option<&Value> {
        self.levels()
            .iter()
            .find(|e| e.get("vanity_invite").is_some_and(truthy))
    }

    /// Supercharges still needed for the next level (`None` at the top)
    pub fn next_level(&self, count: f64) -> Option<&Value> {
        self.levels()
            .iter()
            .find(|e| num(e.get("supercharges")).is_some_and(|s| s > count))
    }

    // ---- billingShown.ts

    fn supercharges(&self) -> &[Value] {
        match self.overview.as_ref().and_then(|o| o.get("supercharges")) {
            Some(Value::Array(items)) => items,
            _ => &[],
        }
    }

    /// Whether you hold something given by staff while the store is off
    pub fn has_grants_only(&self, now_ms: i64) -> bool {
        if self.billing_available() || !self.perks_available() {
            return false;
        }
        self.plus_active(now_ms)
            || self
                .supercharges()
                .iter()
                .any(|item| str_of(item.get("source")) == Some("Grant"))
    }

    /// Whether you hold given Feathers that aren't on a server (store off)
    pub fn has_unplaced_grants(&self) -> bool {
        self.perks_available()
            && self.supercharges().iter().any(|item| {
                str_of(item.get("source")) == Some("Grant")
                    && !item.get("server_id").is_some_and(truthy)
            })
    }

    /// Whether a server's level page is worth showing: store on, or a level from given Feathers
    pub fn level_shown(&self, level: Option<f64>) -> bool {
        self.billing_available()
            || (self.perks_available() && level.is_some_and(|l| l != 0.0 && !l.is_nan()))
    }

    /// A year of Plus, paid once: `(price, saving %)` (`None` while the server doesn't offer it)
    pub fn plus_year(&self) -> Option<(f64, f64)> {
        let plans = self.plans.as_ref();
        let yearly = plans
            .and_then(|p| num(p.get("plus_yearly_price")))
            .unwrap_or(0.0);
        let monthly = plans.and_then(|p| num(p.get("plus_price"))).unwrap_or(0.0);
        if yearly == 0.0 || monthly == 0.0 || yearly >= monthly * 12.0 {
            return None;
        }
        Some((yearly, ((1.0 - yearly / (monthly * 12.0)) * 100.0).round()))
    }
}

// ------------------------------------------------------------------ formatting

fn currency_symbol(currency: &str, lang: &str) -> String {
    match (currency, lang) {
        ("USD", "en" | "de" | "ru") => "$".into(),
        ("USD", "fr") => "$US".into(),
        ("USD", _) => "US$".into(),
        ("EUR", _) => "€".into(),
        ("GBP", "fr") => "£GB".into(),
        ("GBP", "es") => "GBP".into(),
        ("GBP", "ar") => "UK£".into(),
        ("GBP", _) => "£".into(),
        (other, _) => other.into(),
    }
}

/// Format minor units as a price, e.g. 499 → $4.99. Mirrors `Intl.NumberFormat(locale, {style:
/// "currency"})` for the app's seven languages and USD/EUR/GBP (other currencies show their
/// code); an unknown currency code shape falls back to `4.99`, as the web's catch does.
pub fn format_price(minor: f64, currency: &str, locale: Option<&str>) -> String {
    let currency = if currency.is_empty() { "USD" } else { currency };
    let value = minor / 100.0;
    if currency.len() != 3 || !currency.bytes().all(|b| b.is_ascii_alphabetic()) {
        return format!("{value:.2}");
    }
    let currency = currency.to_ascii_uppercase();
    let lang = locale
        .unwrap_or("en")
        .split(['-', '_'])
        .next()
        .unwrap_or("en");
    let (decimal, group, min_group) = separators(locale);
    let cents = (value.abs() * 100.0).round() as i64;
    let number = format!(
        "{}{decimal}{:02}",
        group_digits(&(cents / 100).to_string(), group, min_group),
        cents % 100
    );
    let sign = if value < 0.0 && cents != 0 { "-" } else { "" };
    let symbol = currency_symbol(&currency, lang);
    match lang {
        "en" | "zh" => {
            let gap = if symbol.chars().all(|c| c.is_ascii_uppercase()) {
                "\u{00A0}"
            } else {
                ""
            };
            format!("{sign}{symbol}{gap}{number}")
        }
        "ar" => format!("\u{200F}{sign}{number}\u{00A0}{symbol}"),
        _ => format!("{sign}{number}\u{00A0}{symbol}"),
    }
}

/// Format a byte size in MB, e.g. 25000000 → 25 MB
pub fn format_megabytes(bytes: f64, locale: Option<&str>) -> String {
    let (_, group, min_group) = separators(locale);
    let mb = (bytes / 1_000_000.0).round() as i64;
    let sign = if mb < 0 { "-" } else { "" };
    format!(
        "{sign}{} MB",
        group_digits(&mb.abs().to_string(), group, min_group)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400_000;
    const NOW: i64 = 1_800_000_000_000;

    fn iso(ms: i64) -> String {
        // only the date part matters here: whole days from the epoch
        let days = ms.div_euclid(DAY);
        let (mut y, mut d) = (1970i64, days);
        loop {
            let len = if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 {
                366
            } else {
                365
            };
            if d < len {
                break;
            }
            d -= len;
            y += 1;
        }
        let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
        let months = [
            31,
            if leap { 29 } else { 28 },
            31,
            30,
            31,
            30,
            31,
            31,
            30,
            31,
            30,
            31,
        ];
        let mut m = 0;
        while d >= months[m] {
            d -= months[m];
            m += 1;
        }
        format!("{y:04}-{:02}-{:02}T00:00:00.000Z", m + 1, d + 1)
    }

    fn limits() -> Value {
        json!({ "message_length": 4000, "attachments": 95_000_000, "bots": 10, "video_resolution": [1920, 1080], "video_framerate": 60 })
    }

    fn plans(available: bool, perks: Option<bool>) -> Value {
        let mut p = json!({
            "available": available, "checkout_available": available, "test_mode": false, "currency": "EUR",
            "plus_price": 499, "supercharge_price": 299, "plus_free_supercharges": 1, "free_server_emoji": 50,
            "gift_months": [1, 3, 12], "hq_lounge": false, "free": limits(), "plus": limits(), "levels": [],
        });
        if let Some(perks) = perks {
            p["perks_available"] = json!(perks);
        }
        p
    }

    fn feather(source: &str, server: Option<&str>) -> Value {
        let mut f = json!({
            "_id": format!("{source}-{}", server.unwrap_or("none")), "user_id": "me", "source": source,
            "created_at": iso(NOW - DAY), "current_period_end": iso(NOW + 10 * DAY),
            "cancel_at_period_end": false, "test": false,
        });
        if let Some(server) = server {
            f["server_id"] = json!(server);
        }
        f
    }

    fn grant_plus() -> Value {
        json!({
            "plus": {
                "_id": "me", "started_at": iso(NOW - DAY), "current_period_end": iso(NOW + 10 * DAY),
                "cancel_at_period_end": false, "source": { "type": "Grant" }, "test": true,
                "status": "Active", "provider_managed": false,
            },
            "hide_badge": false,
            "supercharges": [feather("Plus", None)],
        })
    }

    /// `refreshBilling` against a fake server; returns the state and the paths asked
    fn load(
        plan: Value,
        overview: Option<Value>,
        entitlements: Option<Value>,
    ) -> (BillingState, Vec<String>) {
        let mut state = BillingState::default();
        let mut calls = vec![];
        let first = state.refresh_begin().unwrap();
        calls.push(first.path);
        let mut next = state.refresh_plans(Ok(plan));
        loop {
            match next {
                RefreshNext::Done => break,
                RefreshNext::Ask(request) => {
                    calls.push(request.path.clone());
                    if request.path == "/billing/@me" {
                        next = state.refresh_overview(overview.clone().ok_or(()));
                    } else {
                        state.refresh_entitlements(entitlements.clone().ok_or(()));
                        break;
                    }
                }
            }
        }
        (state, calls)
    }

    #[test]
    fn store_off_shows_plus_given_by_staff() {
        let (s, calls) = load(plans(false, Some(true)), Some(grant_plus()), None);
        assert!(calls.contains(&"/billing/@me".to_string()));
        assert!(!s.billing_available());
        assert!(s.perks_available());
        assert!(s.plus_active(NOW));
        assert_eq!(s.active_plus_limits(NOW).unwrap()["message_length"], 4000);
        assert!(s.has_grants_only(NOW));
    }

    #[test]
    fn store_off_never_counts_bought_plus() {
        let mut o = grant_plus();
        o["plus"]["source"] = json!({ "type": "Purchase" });
        let (s, _) = load(plans(false, Some(true)), Some(o), None);
        assert!(!s.plus_active(NOW));
        assert!(s.active_plus_limits(NOW).is_none());
        assert!(!s.has_grants_only(NOW));
    }

    #[test]
    fn store_off_counts_unplaced_given_feathers() {
        let o = json!({ "hide_badge": false, "supercharges": [feather("Grant", None), feather("Grant", Some("server"))] });
        let (s, _) = load(plans(false, Some(true)), Some(o), None);
        assert!(!s.plus_active(NOW));
        assert!(s.has_grants_only(NOW));
        assert!(s.has_unplaced_grants());
    }

    #[test]
    fn level_shown_only_when_given_feathers_raised_it() {
        let (s, _) = load(
            plans(false, Some(true)),
            Some(json!({ "hide_badge": false, "supercharges": [] })),
            None,
        );
        assert!(!s.level_shown(Some(0.0)));
        assert!(!s.level_shown(None));
        assert!(s.level_shown(Some(1.0)));
        assert!(!s.has_grants_only(NOW));
    }

    #[test]
    fn ended_plus_does_not_count() {
        let mut o = grant_plus();
        o["plus"]["current_period_end"] = json!(iso(NOW - DAY));
        let (s, _) = load(plans(false, Some(true)), Some(o), None);
        assert!(!s.plus_active(NOW));
    }

    #[test]
    fn staff_badge_counts_in_every_mode() {
        let o = json!({ "hide_badge": false, "supercharges": [], "staff": true });
        let (s, _) = load(plans(false, Some(true)), Some(o), None);
        assert!(s.plus_active(NOW));
        assert_eq!(s.active_plus_limits(NOW).unwrap()["message_length"], 4000);
        assert!(s.has_grants_only(NOW));
    }

    #[test]
    fn entitlements_loaded_also_with_the_store_off() {
        let e = json!({
            "plus": true, "plus_source": "staff", "message_length": 4000, "attachments": 95e6, "bots": 10,
            "video_resolution": [1920, 1080], "video_framerate": 60, "voice_bitrate": 64000, "server_level": 0,
        });
        let (s, _) = load(
            plans(false, Some(true)),
            Some(json!({ "hide_badge": false, "supercharges": [] })),
            Some(e),
        );
        assert_eq!(s.my_entitlements().unwrap()["plus_source"], "staff");
        assert_eq!(s.my_entitlements().unwrap()["message_length"], 4000);
        let (s, _) = load(
            plans(true, Some(true)),
            Some(json!({ "hide_badge": false, "supercharges": [] })),
            None,
        );
        assert!(s.my_entitlements().is_none());
    }

    #[test]
    fn fully_off_or_older_server_loads_nothing_more() {
        let (s, calls) = load(plans(false, Some(false)), Some(grant_plus()), None);
        assert!(!calls.contains(&"/billing/@me".to_string()));
        assert!(!s.plus_active(NOW));
        assert!(!s.level_shown(Some(2.0)));
        let (s, calls) = load(plans(false, None), Some(grant_plus()), None);
        assert!(!calls.contains(&"/billing/@me".to_string()));
        assert!(!s.perks_available());
    }

    #[test]
    fn store_on_counts_bought_and_given_alike() {
        let mut o = grant_plus();
        o["plus"]["source"] = json!({ "type": "Purchase" });
        let (s, _) = load(plans(true, Some(true)), Some(o), None);
        assert!(s.plus_active(NOW));
        assert!(!s.has_grants_only(NOW));
        assert!(s.level_shown(Some(0.0)));
    }

    #[test]
    fn failed_plans_clear_everything() {
        let mut s = BillingState::default();
        s.refresh_begin();
        assert_eq!(s.refresh_plans(Err(())), RefreshNext::Done);
        assert!(s.billing_plans().is_none());
        assert!(s.refresh_begin().is_some());
    }

    fn gift_plans(extra: Value) -> Value {
        let mut p = json!({ "plus_price": 200, "supercharge_price": 120, "price_percent": 40 });
        for (k, v) in extra.as_object().unwrap() {
            p[k] = v.clone();
        }
        p
    }

    #[test]
    fn gift_codes_go_in_the_body_never_the_path() {
        let code = "abcdefghjkmnpqrs";
        let look = api::gift(code);
        assert_eq!(look.method, Method::Post);
        assert_eq!(look.path, "/billing/gifts/lookup");
        assert_eq!(look.body, Some(json!({ "code": code })));
        let redeem = api::redeem_gift(code);
        assert_eq!(redeem.method, Method::Post);
        assert_eq!(redeem.path, "/billing/gifts/redeem");
        assert_eq!(redeem.body, Some(json!({ "code": code })));
        assert!(!look.path.contains(code) && !redeem.path.contains(code));
    }

    #[test]
    fn gift_prices() {
        let regional = gift_plans(json!({ "gift_plus_price": 499, "gift_supercharge_price": 299 }));
        assert_eq!(gift_monthly(Some(&regional)), (499.0, 299.0));
        assert_eq!(
            gift_price(GiftItem::Plus { months: 3.0 }, Some(&regional)),
            1497.0
        );
        assert_eq!(
            gift_price(
                GiftItem::Wings {
                    count: 2.0,
                    months: 1.0
                },
                Some(&regional)
            ),
            598.0
        );
        let older = gift_plans(json!({}));
        assert_eq!(gift_monthly(Some(&older)), (200.0, 120.0));
        assert_eq!(
            gift_price(GiftItem::Plus { months: 1.0 }, Some(&older)),
            200.0
        );
        assert_eq!(gift_price(GiftItem::Plus { months: 1.0 }, None), 0.0);
        assert!(is_gift_code("abcdefghjkmnpqrs"));
        assert!(!is_gift_code("abcdefghjkmnpqr0"));
    }

    #[test]
    fn payment_methods_offered() {
        assert_eq!(
            payment_methods(Some(&json!({ "providers": ["stripe", "paypal"] }))),
            vec!["stripe", "paypal"]
        );
        assert!(payment_methods(Some(&json!({ "providers": ["test"] }))).is_empty());
        assert!(payment_methods(Some(&json!({ "providers": [] }))).is_empty());
        assert!(payment_methods(None).is_empty());
        assert_eq!(
            payment_methods(Some(&json!({ "provider": "stripe" }))),
            vec!["stripe"]
        );
        assert!(payment_methods(Some(&json!({ "provider": "test" }))).is_empty());
        assert_eq!(
            payment_methods(Some(&json!({ "providers": ["stripe", "mystery"] }))),
            vec!["stripe"]
        );
    }

    #[test]
    fn provider_urls() {
        assert!(is_provider_url(Some(
            "https://checkout.stripe.com/c/pay/cs_1"
        )));
        assert!(is_provider_url(Some(
            "https://www.paypal.com/checkoutnow?token=ORDER1"
        )));
        assert!(is_provider_url(Some(
            "https://www.sandbox.paypal.com/webapps/billing/subscriptions?ba_token=I-1"
        )));
        for url in [
            "http://www.paypal.com/checkoutnow",
            "https://www.paypal.com.evil.example/x",
            "https://paypal.com@evil.example/x",
            "https://evilpaypal.com/x",
            "javascript:alert(1)",
        ] {
            assert!(!is_provider_url(Some(url)), "{url}");
        }
        assert!(provider_page("https://evil.example").is_err());
    }

    #[test]
    fn purchases() {
        let req = create_order(&json!({ "type": "Plus" }), "K", Some("paypal"), true);
        assert_eq!(
            req.body,
            Some(
                json!({ "product": { "type": "Plus" }, "idempotency_key": "K-paypal", "provider": "paypal", "start_now_consent": true })
            )
        );
        assert_eq!(
            create_order(&json!({}), "K", None, false).body,
            Some(json!({ "product": {}, "idempotency_key": "K" }))
        );
        let checkout = purchase_step(&json!({
            "order": { "_id": "O", "provider": "stripe", "status": "Pending" },
            "checkout_url": "https://checkout.stripe.com/x",
        }));
        assert!(
            matches!(checkout, PurchaseStep::Checkout { ref url, .. } if url == "https://checkout.stripe.com/x")
        );
        let bad = purchase_step(
            &json!({ "order": { "provider": "stripe", "status": "Pending" }, "checkout_url": "https://evil" }),
        );
        assert_eq!(
            bad,
            PurchaseStep::Failed(json!({ "type": "OrderCancelled" }))
        );
        let test = purchase_step(
            &json!({ "order": { "_id": "O", "provider": "test", "status": "Pending" } }),
        );
        assert_eq!(test, PurchaseStep::PayTest(api::pay_order("O")));
        assert!(matches!(
            after_test_pay(json!({ "status": "Paid" })),
            PurchaseStep::Done { refresh: true, .. }
        ));
        assert!(matches!(
            after_test_pay(json!({ "status": "Refunded" })),
            PurchaseStep::Failed(_)
        ));
        assert_eq!(new_order_key([0xff; 16]).len(), 32);
        assert_eq!(&new_order_key([0; 16])[12..13], "4");
    }

    #[test]
    fn following_an_order() {
        let mut follow = OrderFollower::new("O", 0, OrderFollower::DEFAULT_TIMEOUT_MS);
        assert_eq!(
            follow.request(0).unwrap().path,
            "/billing/orders/O?refresh=true"
        );
        assert_eq!(
            follow.on_answer(Ok(&json!({ "order": { "status": "Pending" } }))),
            FollowStep::AskAgain(2000)
        );
        assert_eq!(follow.on_answer(Err(())), FollowStep::AskAgain(6000));
        assert_eq!(
            follow.on_answer(Ok(
                &json!({ "order": { "status": "Paid", "fulfilled": false } })
            )),
            FollowStep::AskAgain(6000)
        );
        assert_eq!(
            follow.on_answer(Ok(&json!({ "order": { "status": "Paid" } }))),
            FollowStep::Stop { refresh: true }
        );
        assert_eq!(
            follow.on_answer(Ok(&json!({ "order": { "status": "Cancelled" } }))),
            FollowStep::Stop { refresh: false }
        );
        assert!(follow.request(OrderFollower::DEFAULT_TIMEOUT_MS).is_none());
    }

    #[test]
    fn returned_order() {
        let (id, url) = take_returned_order(
            "https://app.zrzur.com/settings?billing_order=me-abc_1&billing_return=1&x=2#top",
        );
        assert_eq!(id.as_deref(), Some("me-abc_1"));
        assert_eq!(
            url.as_deref(),
            Some("https://app.zrzur.com/settings?x=2#top")
        );
        let (id, url) = take_returned_order("https://app.zrzur.com/?billing_order=%3Cscript%3E");
        assert_eq!(id, None);
        assert_eq!(url.as_deref(), Some("https://app.zrzur.com/"));
        assert_eq!(take_returned_order("https://app.zrzur.com/"), (None, None));
    }

    #[test]
    fn levels_and_plus_year() {
        let mut p = plans(true, None);
        p["levels"] = json!([
            { "level": 1, "supercharges": 2, "voice_bitrate": 96000 },
            { "level": 2, "supercharges": 7, "voice_bitrate": 128000, "vanity_invite": true },
        ]);
        p["plus_yearly_price"] = json!(4990);
        let (s, _) = load(p, Some(json!({})), None);
        assert_eq!(s.voice_bitrate_for(Some(2.0)), 128000.0);
        assert_eq!(s.voice_bitrate_for(None), BASE_VOICE_BITRATE);
        assert_eq!(s.vanity_level().unwrap()["level"], 2);
        assert_eq!(s.next_level(2.0).unwrap()["level"], 2);
        assert!(s.next_level(7.0).is_none());
        assert_eq!(s.plus_year(), Some((4990.0, 17.0)));
    }

    #[test]
    fn formatting() {
        assert_eq!(format_price(499.0, "USD", Some("en")), "$4.99");
        assert_eq!(format_price(499.0, "EUR", Some("de")), "4,99\u{00A0}€");
        assert_eq!(format_price(123456.0, "EUR", Some("en")), "€1,234.56");
        assert_eq!(format_price(499.0, "", Some("en")), "$4.99");
        assert_eq!(format_megabytes(25_000_000.0, Some("en")), "25 MB");
        assert_eq!(format_megabytes(2_500_000_000.0, Some("de")), "2.500 MB");
    }
}
