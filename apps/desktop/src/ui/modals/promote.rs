//! `PromoteServer.tsx` (`PromoteServerModal`, `PromoteListing`): promote a
//! server or bot on Discover. Boosts that guarantee a place (three tiers),
//! and the paid top row with its numbers. Every tier has a fixed number of
//! places; when one is full, buyers wait in line and start when a place
//! frees up. With its helpers `PaymentMethodPicker.tsx`, `VatNote.tsx`,
//! `billingCheckout.ts`, `billingErrors.ts` and `billing.ts` (`purchase`,
//! `formatPrice`, `newOrderKey`, `isProviderUrl`).

use crate::ui::side::Side as _;
use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, Hsla, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window,
    div, linear_color_stop, linear_gradient, prelude::FluentBuilder, px, relative,
};
use gpui_component::{Icon, WindowExt as _, v_flex};
use gpui_kit_assets::IconName as L;
use serde::Deserialize;
use serde_json::{Value, json};
use zrzur_i18n::{t, t_args};

use super::frame::{self, Size};
use super::plus::new_order_key;
use crate::state::{AppState, SettingsTarget};
use crate::ui::kit::icon::{
    DrawnTone, FeatherTone, drawn_feather_turned, feather_field, feather_icon,
};
use crate::ui::settings::parts::{self, hrow};
use crate::ui::{arg, colors, is_rtl, tf};

// ------------------------------------------------------------- the data

/// What is being promoted
#[derive(Clone, Debug)]
pub struct PromoteTarget {
    pub bot: bool,
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Offer {
    kind: String,
    price: i64,
    guarantee: i64,
    capacity: i64,
    taken: i64,
    waiting: i64,
    position: Option<i64>,
    starts_at: Option<String>,
    too_long: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Running {
    kind: String,
    ends_at: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct PromotedStats {
    views: i64,
    clicks: i64,
    joins: i64,
    ends_at: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Length {
    days: i64,
    price: i64,
}

/// `DiscoverPromotionStatus`
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Status {
    available: bool,
    checkout_available: Option<bool>,
    test_mode: bool,
    currency: String,
    days: i64,
    approved: bool,
    member_count: i64,
    min_members: i64,
    boosts: Vec<Offer>,
    boost: Option<Running>,
    promoted: Option<PromotedStats>,
    promoted_price: i64,
    promoted_durations: Vec<Length>,
    promoted_slots: i64,
    promoted_open: i64,
    promoted_waiting: i64,
    promoted_position: Option<i64>,
    promoted_starts_at: Option<String>,
    promoted_too_long: bool,
    max_wait_days: Option<i64>,
    weekly_browsers: i64,
}

/// A chosen purchase waiting for Confirm
#[derive(Clone, Debug)]
struct Pending {
    /// `Boost` / `SuperBoost` / `MegaBoost` / `Promoted`
    kind: String,
    price: i64,
    key: String,
    /// every place is taken: the purchase waits in line
    queued: bool,
    /// when it would start, if later than now
    starts_at: Option<String>,
    /// how long it lasts
    days: i64,
}

const BOOST_KINDS: [&str; 3] = ["Boost", "SuperBoost", "MegaBoost"];

/// `useTierName`: the paid tier is "Promoted", the top row "Top row".
fn tier_name(kind: &str) -> String {
    match kind {
        "Boost" => t("Promoted").into_owned(),
        "SuperBoost" => t("Spotlight").into_owned(),
        "MegaBoost" => t("Headline").into_owned(),
        "Promoted" | "TopRow" => t("Top row").into_owned(),
        other => other.to_owned(),
    }
}

/// a tier wears as many feathers as it is strong
fn feathers(kind: &str) -> usize {
    match kind {
        "SuperBoost" => 2,
        "MegaBoost" => 3,
        _ => 1,
    }
}

/// `isProviderUrl`: only the provider's own pages may open.
fn is_provider_url(url: &str) -> bool {
    const HOSTS: [&str; 6] = [
        "checkout.stripe.com",
        "billing.stripe.com",
        "invoice.stripe.com",
        "pay.stripe.com",
        "www.paypal.com",
        "www.sandbox.paypal.com",
    ];
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    HOSTS.contains(&host)
}

/// `formatPrice`: minor units as `Intl.NumberFormat(locale, { style:
/// "currency" })` writes them (shared with the Feather pages).
fn format_price(minor: i64, currency: &str) -> String {
    zrzur_logic::client::billing::format_price(
        minor as f64,
        currency,
        Some(zrzur_i18n::locale().code()),
    )
}

fn unix_of(iso: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(iso)
        .ok()
        .map(|d| d.timestamp())
}

/// dayjs `LL`: a long date.
fn date(iso: &str) -> String {
    unix_of(iso)
        .map(|u| {
            crate::ui::time::timestamp(u, zrzur_markdown::TimestampStyle::LongDate)
                .trim()
                .to_owned()
        })
        .unwrap_or_default()
}

/// a start date worth showing: later than a minute from now
fn later(iso: Option<&str>) -> Option<String> {
    let iso = iso?;
    let now = chrono::Utc::now().timestamp();
    (unix_of(iso)? > now + 60).then(|| iso.to_owned())
}

fn number(n: i64) -> String {
    zrzur_i18n::current().format_number(n)
}

/// Why a purchase failed: an API error's type (and its fields), or one the
/// app raises itself.
struct Failure {
    kind: Option<String>,
    raw: Value,
    message: String,
}

impl Failure {
    fn of(kind: &str) -> Self {
        Self {
            kind: Some(kind.into()),
            raw: json!({ "type": kind }),
            message: String::new(),
        }
    }
    fn api(e: &zrzur_core::ApiError) -> Self {
        let raw = match e {
            zrzur_core::ApiError::Server { error, .. } => {
                serde_json::to_value(error).unwrap_or(Value::Null)
            }
            _ => Value::Null,
        };
        let kind = raw.get("type").and_then(|v| v.as_str()).map(str::to_owned);
        Self {
            kind,
            raw,
            message: super::error_message(e),
        }
    }
}

/// `useBillingError`: a billing API error as a sentence.
fn describe(f: &Failure, bot: bool) -> String {
    let field = f
        .raw
        .get("error")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    let s = match f.kind.as_deref() {
        Some("FeatureDisabled") => {
            if f.raw.get("feature").and_then(|v| v.as_str()) == Some("billing_checkout") {
                t("Purchases aren't open yet. Nothing was charged.")
            } else {
                t("Purchases aren't available right now.")
            }
        }
        Some("ProxyError") => t(
            "The payment provider couldn't be reached. Nothing was charged; try again in a moment.",
        ),
        Some("BadCheckout") => {
            t("The payment page address looked wrong, so it wasn't opened. Try again.")
        }
        Some("NotFound") => t("That couldn't be found. It may have changed, try again."),
        Some("InvalidOperation") => t("That can't be done right now."),
        Some("IsBot") => t("Bots can't have Feather."),
        Some("UnknownUser") => t("That user couldn't be found."),
        Some("Blocked") => t("You can't send a gift to this person."),
        Some("TooManySupercharges") => t("You have as many Wings as one member can hold."),
        Some("GiftCodeUsed") => t("This gift link was redeemed already, or refunded."),
        Some("PromotionSlotsFull") => t(
            "Every place is taken and the line is too long right now. Nothing was charged. Try again later.",
        ),
        Some("NotOnDiscover") => {
            if bot {
                t("This bot has to be public and listed on Discover first.")
            } else {
                t("This server has to be approved for Discover first.")
            }
        }
        Some("AgeRequirementNotMet") => t(
            "Purchases are for people aged 16 or older. You can check the month and year of birth you gave in Settings, My account.",
        ),
        Some("LevelRequired") => match f.raw.get("level").and_then(|v| v.as_i64()) {
            None => t("This server needs a higher Wings level for this."),
            Some(level) => {
                return t_args(
                    "This server needs Wings level {level} for this.",
                    &[("level", level.into())],
                );
            }
        },
        Some("TeamsDisabled") => t("Teams are off at the moment, so Wings can't go to a team."),
        Some("FailedValidation") => match field {
            "start_now_consent" => t("Tick the box to start right away, then try again."),
            "quantity" => t("That's more Wings than one purchase can hold."),
            "note is too long" => t("The gift note is too long. Keep it under 200 characters."),
            _ => t("Something in the purchase wasn't accepted. Check it and try again."),
        },
        Some("Refunded") => {
            t("Payment went through but this couldn't be delivered any more, so it was refunded.")
        }
        Some("ConsentNeeded") => t("Tick the box to start right away, then try again."),
        Some("OrderCancelled") => t("This purchase was cancelled. Start it again."),
        Some("TooManyBotCreations") if !f.message.is_empty() => return f.message.clone(),
        Some("MissingPermission") => t("You need the Manage Server permission for this."),
        _ => t("Something went wrong. Try again."),
    };
    s.into_owned()
}

// ----------------------------------------------------------- the tokens

use crate::theme::tokens::hex; // (lane infra) one hex helper
/// `--z-premium` (Feather glow)
fn premium() -> Hsla {
    hex(0xF2455A)
}
/// `--z-premium-fill`
fn premium_fill() -> Hsla {
    hex(0xD92654)
}
/// `--z-premium-gradient`: 135deg #D92654 → #AD1A40
fn premium_gradient() -> gpui::Background {
    linear_gradient(
        135.,
        linear_color_stop(hex(0xD92654), 0.),
        linear_color_stop(hex(0xAD1A40), 1.),
    )
}
/// `--z-bg-raised`
fn bg_raised() -> Hsla {
    crate::ui::frame::tok::current().bg_raised
}
/// `--z-bg-floating` / `--z-popover-bg`
fn bg_floating() -> Hsla {
    crate::ui::frame::tok::current().popover_bg.flat()
}
/// `--z-bg-input`
fn bg_input() -> Hsla {
    crate::ui::frame::tok::current().bg_input
}
/// `--z-border-strong` (dark: slate2)
fn border_strong() -> Hsla {
    crate::ui::frame::tok::current().border_strong
}
/// `--z-status-success`
fn success() -> Hsla {
    crate::ui::frame::tok::current().status_success
}

#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Plain,
    Test,
    Warn,
    Ok,
}

/// A sentence of the interface in the interface's direction: wrapped
/// lines keep their order in Arabic (a plain string wrapped its first
/// words onto the last line).
fn say(s: impl AsRef<str>) -> AnyElement {
    crate::ui::dir_text::says(s)
}

/// What a [`notice`] holds: a sentence, or a column of parts.
trait NoticeBody {
    fn into_body(self) -> AnyElement;
}
impl NoticeBody for String {
    fn into_body(self) -> AnyElement {
        say(self)
    }
}
impl NoticeBody for gpui::Div {
    fn into_body(self) -> AnyElement {
        self.into_any_element()
    }
}

/// `Notice`: an icon and a few lines in a box.
fn notice(p: &crate::theme::Palette, tone: Tone, icon: L, body: impl NoticeBody) -> gpui::Div {
    let (bg, border, icon_color) = match tone {
        Tone::Plain => (frame::box_bg(), frame::box_border(), p.fg_muted),
        Tone::Test => (frame::box_bg(), frame::box_border(), p.warning),
        Tone::Warn => (
            parts::rgba(237, 66, 69, 0.09),
            parts::rgba(237, 66, 69, 0.25),
            p.danger,
        ),
        Tone::Ok => (
            parts::rgba(59, 165, 93, 0.10),
            parts::rgba(59, 165, 93, 0.30),
            success(),
        ),
    };
    hrow()
        .items_start()
        .gap(px(10.))
        .px(px(12.))
        .py(px(10.))
        .rounded(px(frame::BOX_RADIUS))
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_size(px(13.))
        .line_height(px(19.))
        .text_color(p.fg_primary)
        .child(div().flex_none().mt(px(2.)).map(|d| {
            // (lane sweep, Maher: status = small dot, no circled check)
            if matches!(icon, L::CircleCheck) {
                d.size(px(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(div().size(px(6.)).rounded_full().bg(icon_color))
            } else {
                d.child(Icon::new(icon).size(px(16.)).text_color(icon_color))
            }
        }))
        .child(div().flex_1().min_w_0().child(body.into_body()))
}

/// `VatNote`: "incl. VAT" under a price.
fn vat(p: &crate::theme::Palette) -> impl IntoElement {
    div()
        .mt(px(2.))
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .line_height(px(14.))
        .text_color(p.fg_muted)
        .child(t("incl. VAT").into_owned())
}

/// `TierPrice` / `PromotedPrice`: 18/700, then "/ N days" 11/500 muted.
fn price_line(p: &crate::theme::Palette, price: String, per: String) -> impl IntoElement {
    hrow()
        .items_end()
        .gap(px(3.))
        .whitespace_nowrap()
        .text_size(px(18.))
        .font_weight(FontWeight::BOLD)
        .text_color(p.fg_primary)
        .child(price)
        .child(
            div()
                .pb(px(2.))
                .text_size(px(11.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.fg_muted)
                .child(per),
        )
}

/// `PromoteButton`: 36 high, the promotion colour, white 14/700.
fn promote_button(
    id: impl Into<gpui::ElementId>,
    label: String,
    disabled: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .h(px(36.))
        .px(px(16.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(10.))
        .text_size(px(14.))
        .font_weight(FontWeight::BOLD)
        .text_color(gpui::white())
        .bg(premium())
        .whitespace_nowrap()
        .when(disabled, |d| d.opacity(0.5))
        .when(!disabled, |d| d.cursor_pointer().hover(|d| d.opacity(0.94)))
        .child(label)
}

/// `LinkButton`: 13/600 in the accent's text colour.
fn link_button(
    p: &crate::theme::Palette,
    id: impl Into<gpui::ElementId>,
    label: String,
    disabled: bool,
) -> gpui::Stateful<gpui::Div> {
    hrow()
        .id(id)
        .items_center()
        .gap(px(2.))
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.accent_text)
        .when(disabled, |d| d.opacity(0.6))
        .when(!disabled, |d| d.cursor_pointer())
        .child(label)
}

fn small(p: &crate::theme::Palette, s: String) -> gpui::Div {
    div()
        .text_size(px(11.))
        .text_color(p.fg_secondary)
        .child(say(s))
}

// ------------------------------------------------------------- the view

/// Promote a server (`{ type: "promote_server", server }`).
pub fn open_promote_server(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    server: &str,
) -> Option<Entity<PromoteServer>> {
    let target = {
        let s = state.read(cx);
        let srv = s.store.servers.get(server)?;
        PromoteTarget {
            bot: false,
            id: srv.id.clone(),
            name: srv.name.clone(),
            icon: srv
                .icon
                .as_ref()
                .and_then(|f| crate::ui::avatar::file_url(s, f)),
        }
    };
    Some(open_promote(window, cx, state, target))
}

/// Promote a bot (`{ type: "promote_bot", target }`).
pub fn open_promote(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    target: PromoteTarget,
) -> Entity<PromoteServer> {
    let view = cx.new(|cx| PromoteServer::new(state.clone(), target, window, cx));
    frame::open(window, cx, Size::Px(660), false, view.clone());
    super::dev_view(cx, &view, PromoteServer::dev);
    view
}

pub struct PromoteServer {
    state: Entity<AppState>,
    target: PromoteTarget,
    status: Option<Status>,
    load_error: Option<String>,
    loading: bool,
    /// `billingPlans()`: providers and whether checkout is open
    providers: Vec<String>,
    checkout_open: bool,
    pending: Option<Pending>,
    busy: bool,
    error: Option<String>,
    /// (tier name, queued)
    done: Option<(String, bool)>,
    picked_days: Option<i64>,
    method: Option<String>,
    consent: bool,
}

impl PromoteServer {
    fn new(
        state: Entity<AppState>,
        target: PromoteTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            state,
            target,
            status: None,
            load_error: None,
            loading: false,
            providers: Vec::new(),
            checkout_open: true,
            pending: None,
            busy: false,
            error: None,
            done: None,
            picked_days: None,
            method: None,
            consent: false,
        };
        this.load(window, cx);
        this.load_plans(window, cx);
        this
    }

    /// Development commands: `buy Boost|SuperBoost|MegaBoost|Promoted`,
    /// `days <n>`, `consent`, `method stripe|paypal`, `confirm`, `cancel`, `retry`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "buy" => {
                if arg == "Promoted" {
                    if let Some(s) = self.status.clone() {
                        let len = self.top_row(&s);
                        self.choose(
                            "Promoted",
                            len.price,
                            self.top_row_full(&s),
                            Some(len.days),
                            s.promoted_starts_at.clone(),
                        );
                    }
                } else if let Some(tier) = self
                    .status
                    .as_ref()
                    .and_then(|s| s.boosts.iter().find(|b| b.kind == arg).cloned())
                {
                    let full = self.full_tier(&tier);
                    self.choose(&tier.kind, tier.price, full, None, tier.starts_at.clone());
                }
            }
            "days" => self.picked_days = arg.parse().ok(),
            "consent" => self.consent = !self.consent,
            "method" => self.method = Some(arg.to_owned()),
            "confirm" => self.confirm(window, cx),
            "cancel" => self.pending = None,
            "retry" => self.load(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        let (bot, id) = (self.target.bot, self.target.id.clone());
        self.loading = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let r = crate::runtime::run(async move { api.billing_promotion(bot, &id).await }).await;
            let _ = this.update(cx, |this, cx| {
                this.loading = false;
                match r {
                    Ok(Ok(v)) => match serde_json::from_value::<Status>(v) {
                        Ok(s) => {
                            this.status = Some(s);
                            this.load_error = None;
                        }
                        Err(_) => {
                            this.load_error = Some(describe(&Failure::of(""), this.target.bot))
                        }
                    },
                    Ok(Err(e)) => {
                        this.load_error = Some(describe(&Failure::api(&e), this.target.bot))
                    }
                    Err(_) => this.load_error = Some(describe(&Failure::of(""), this.target.bot)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn load_plans(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let r = crate::runtime::run(async move { api.billing_plans().await }).await;
            if let Ok(Ok(plans)) = r {
                let _ = this.update(cx, |this, cx| {
                    // `paymentMethods`: the known providers, preferred first
                    let mut names: Vec<String> = plans
                        .get("providers")
                        .and_then(|v| v.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|x| x.as_str().map(str::to_owned))
                                .collect()
                        })
                        .unwrap_or_default();
                    if names.is_empty()
                        && let Some(one) = plans
                            .get("provider")
                            .and_then(|v| v.as_str())
                            .filter(|s| !s.is_empty())
                    {
                        names.push(one.to_owned());
                    }
                    this.providers = names
                        .into_iter()
                        .filter(|n| n == "stripe" || n == "paypal")
                        .collect();
                    this.checkout_open = plans
                        .get("checkout_available")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(true);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    // the web's derived values

    fn can_buy(s: &Status) -> bool {
        s.available && s.checkout_available.unwrap_or(true) && s.approved
    }
    fn in_top_row(s: &Status) -> bool {
        s.promoted.is_some()
    }
    fn full_tier(&self, tier: &Offer) -> bool {
        let s = self.status.as_ref();
        tier.taken >= tier.capacity
            && s.and_then(|s| s.boost.as_ref()).map(|b| b.kind.as_str()) != Some(tier.kind.as_str())
    }
    fn top_row_full(&self, s: &Status) -> bool {
        s.promoted_open == 0 && !Self::in_top_row(s)
    }
    /// can't be bought: no places on sale, or the line is longer than buyers may wait
    fn closed_tier(s: &Status, tier: &Offer) -> bool {
        s.boost.as_ref().map(|b| b.kind.as_str()) != Some(tier.kind.as_str())
            && (tier.capacity == 0 || tier.too_long)
    }
    fn closed_top_row(s: &Status) -> bool {
        !Self::in_top_row(s) && (s.promoted_slots == 0 || s.promoted_too_long)
    }
    fn durations(s: &Status) -> Vec<Length> {
        if s.promoted_durations.is_empty() {
            vec![Length {
                days: s.days,
                price: s.promoted_price,
            }]
        } else {
            s.promoted_durations.clone()
        }
    }
    fn top_row(&self, s: &Status) -> Length {
        let list = Self::durations(s);
        list.iter()
            .find(|o| Some(o.days) == self.picked_days)
            .cloned()
            .unwrap_or_else(|| list.last().cloned().unwrap_or_default())
    }
    fn method(&self) -> Option<String> {
        match &self.method {
            Some(m) if self.providers.contains(m) => Some(m.clone()),
            _ => self.providers.first().cloned(),
        }
    }

    fn choose(
        &mut self,
        kind: &str,
        amount: i64,
        queued: bool,
        days: Option<i64>,
        starts_at: Option<String>,
    ) {
        // the box is ticked for one purchase at a time: a new choice asks again
        self.consent = false;
        let starts = later(starts_at.as_deref());
        let default_days = self.status.as_ref().map(|s| s.days).unwrap_or(0);
        self.pending = Some(Pending {
            kind: kind.to_owned(),
            price: amount,
            key: new_order_key(),
            queued: queued || starts.is_some(),
            days: days.unwrap_or(default_days),
            starts_at: starts,
        });
    }

    /// `confirm` with `useStartPurchase` and `purchase`.
    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(next) = self.pending.clone() else {
            return;
        };
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        self.busy = true;
        self.error = None;
        cx.notify();
        let id = self.target.id.clone();
        let product = match (self.target.bot, next.kind.as_str()) {
            (true, "Promoted") => json!({ "type": "BotPromoted", "bot": id, "days": next.days }),
            (true, kind) => json!({ "type": "BotBoost", "bot": id, "kind": kind }),
            (false, "Promoted") => {
                json!({ "type": "DiscoverPromoted", "server": id, "days": next.days })
            }
            (false, kind) => json!({ "type": "DiscoverBoost", "server": id, "kind": kind }),
        };
        let provider = self.method();
        let consent = self.consent;
        let (bot, target) = (self.target.bot, self.target.id.clone());
        cx.spawn_in(window, async move |this, cx| {
            enum Outcome {
                Done(Option<Status>),
                Checkout(super::plus::Checkout),
            }
            let work = async move {
                // EU law: the service starts at once only on the buyer's
                // express request (the server checks it too)
                if !consent {
                    return Err(Failure::of("ConsentNeeded"));
                }
                let key = match &provider {
                    Some(p) => format!("{}-{p}", next.key),
                    None => next.key.clone(),
                };
                let mut body = json!({ "product": product, "idempotency_key": key, "start_now_consent": true });
                if let Some(p) = &provider {
                    body["provider"] = json!(p);
                }
                let created = api.billing_create_order(body).await.map_err(|e| Failure::api(&e))?;
                let order = created.get("order").cloned().unwrap_or(Value::Null);
                let status = order
                    .get("status")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_owned();
                if order.get("provider").and_then(|v| v.as_str()) != Some("test") {
                    if status == "Paid" {
                        // delivered; read the offer again below
                    } else {
                        let url = created
                            .get("checkout_url")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .to_owned();
                        let open = matches!(status.as_str(), "Created" | "Pending" | "RequiresAction" | "Processing");
                        if !open || !is_provider_url(&url) {
                            return Err(Failure::of("OrderCancelled"));
                        }
                        let checkout = serde_json::from_value(created).map_err(|_| Failure::of(""))?;
                        return Ok(Outcome::Checkout(checkout));
                    }
                } else {
                    let paid = if status == "Pending" {
                        let oid = order.get("_id").and_then(|v| v.as_str()).unwrap_or_default().to_owned();
                        api.billing_pay_order(&oid).await.map_err(|e| Failure::api(&e))?
                    } else {
                        order
                    };
                    match paid.get("status").and_then(|v| v.as_str()) {
                        Some("Refunded") => return Err(Failure::of("Refunded")),
                        Some("Cancelled") => return Err(Failure::of("OrderCancelled")),
                        _ => {}
                    }
                }
                let fresh = api
                    .billing_promotion(bot, &target)
                    .await
                    .ok()
                    .and_then(|v| serde_json::from_value(v).ok());
                Ok(Outcome::Done(fresh))
            };
            let r = crate::runtime::run(work).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match r {
                    Ok(Ok(Outcome::Checkout(checkout))) => {
                        // the payment page opens outside the app; the status
                        // window follows the order (this one closes first)
                        cx.open_url(checkout.checkout_url.as_deref().unwrap_or_default());
                        window.close_dialog(cx);
                        let (state, id) = (this.state.clone(), checkout.order.id.clone());
                        super::plus::open_checkout_status(window, cx, &state, &id, Some(checkout));
                        return;
                    }
                    Ok(Ok(Outcome::Done(fresh))) => {
                        if let Some(fresh) = fresh {
                            this.status = Some(fresh);
                        }
                        let kind = this.pending.as_ref().map(|p| (tier_name(&p.kind), p.queued));
                        this.done = kind;
                        this.pending = None;
                    }
                    Ok(Err(f)) => {
                        // cancelled or refunded: the next try is a new order
                        if matches!(f.kind.as_deref(), Some("OrderCancelled" | "Refunded"))
                            && let Some(next) = this.pending.as_mut()
                        {
                            next.key = new_order_key();
                        }
                        this.error = Some(describe(&f, this.target.bot));
                    }
                    Err(_) => this.error = Some(describe(&Failure::of(""), this.target.bot)),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for PromoteServer {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let bot = self.target.bot;

        // ---- hero
        let close_hover = p.fg_primary;
        // the web clips the hero to the dialog's rounded corners; GPUI clips
        // only to rectangles, so the hero rounds its own top corners and stays
        // above the scrolling body (it scrolled away with square corners)
        let top_radius = crate::ui::kit::shape::inner_of(frame::dialog_radius(), 1.);
        let hero = v_flex()
            .flex_none()
            .relative()
            .overflow_hidden()
            .rounded_t(px(top_radius))
            .items_center()
            .gap(px(6.))
            .pt(px(30.))
            .px(px(24.))
            .pb(px(24.))
            .text_color(p.fg_primary)
            // dark, lit from above by a little of the promotion colour
            .bg(linear_gradient(
                180.,
                linear_color_stop(bg_raised().blend(premium().opacity(0.12)), 0.),
                linear_color_stop(bg_floating(), 1.),
            ))
            .border_b_1()
            .border_color(p.border_soft)
            // `<FeatherField />`: Zrzur's drawn white feathers drifting behind
            .child(feather_field(DrawnTone::White, false))
            .child(
                div()
                    .id("promote-close")
                    .absolute()
                    .top(px(12.))
                    .when(is_rtl(), |d| d.left(px(12.)))
                    .when(!is_rtl(), |d| d.right(px(12.)))
                    .size(px(32.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .text_color(p.fg_secondary)
                    .hover(move |d| d.bg(close_hover.opacity(0.08)).text_color(close_hover))
                    .on_click(|_, window, cx| window.close_dialog(cx))
                    .child(Icon::new(L::X).size(px(18.))),
            )
            // `HeroIcon`: the server (rounded square) or bot (circle) on its
            // own, no ring or frame, lifted by a soft shadow. The picture is
            // clipped to its own corners (a rounded box round an image left
            // the image square).
            .child({
                let radius = if bot {
                    24.
                } else {
                    f32::from(crate::ui::frame::server_radius(48.))
                };
                let pic = if bot {
                    crate::ui::frame::round_icon(self.target.icon.clone(), &self.target.name, 48.)
                } else {
                    crate::ui::frame::server_icon_on(
                        self.target.icon.clone(),
                        &self.target.name,
                        48.,
                        p.field,
                    )
                };
                div()
                    .flex_none()
                    .size(px(48.))
                    .rounded(px(radius))
                    .shadow(vec![gpui::BoxShadow {
                        color: gpui::black().opacity(0.45),
                        offset: gpui::point(px(0.), px(10.)),
                        blur_radius: px(22.),
                        spread_radius: px(0.),
                        inset: false,
                    }])
                    .child(pic)
            })
            .child(
                div()
                    .mt(px(8.))
                    .text_size(px(22.))
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .line_height(px(28.))
                    .child(
                        if bot {
                            t("Promote your bot")
                        } else {
                            t("Promote your server")
                        }
                        .into_owned(),
                    ),
            );

        let title = if bot {
            t("Promote your bot")
        } else {
            t("Promote your server")
        }
        .into_owned();
        let max_h = (f32::from(_window.viewport_size().height) - 96.)
            .min(640.)
            .max(160.);
        let frame = |body: gpui::Div| {
            v_flex()
                .id("promote")
                .role(gpui::Role::Dialog)
                .aria_label(title.clone())
                .relative()
                .w_full()
                .max_h(px(max_h))
                .text_color(p.fg_primary)
                .when(is_rtl(), |d| d.text_right())
                .child(hero)
                .child(
                    div()
                        .id("promote-body")
                        .flex_shrink(1.)
                        .min_h_0()
                        .overflow_y_scroll()
                        .text_size(px(15.))
                        .line_height(px(24.))
                        .child(body),
                )
        };

        let Some(s) = self.status.clone() else {
            // loading, or the offer could not be read
            let body = v_flex()
                .items_center()
                .p(px(24.))
                .text_color(p.fg_muted)
                .map(|d| match &self.load_error {
                    None => d.child(t("Loading…").into_owned()),
                    Some(e) => d.child(div().child(say(e))).child(
                        div()
                            .id("promote-retry")
                            .mt(px(12.))
                            .px(px(14.))
                            .py(px(6.))
                            .rounded(px(8.))
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.fg_primary)
                            .bg(frame::box_bg())
                            .border_1()
                            .border_color(frame::box_border())
                            .when(self.loading, |d| d.opacity(0.6))
                            .when(!self.loading, |d| d.cursor_pointer())
                            .on_click(cx.listener(|this, _, window, cx| {
                                if !this.loading {
                                    this.load(window, cx)
                                }
                            }))
                            .child(t("Try again").into_owned()),
                    ),
                });
            return frame(body);
        };

        let busy = self.busy;
        let can_buy = Self::can_buy(&s);
        let price = |minor: i64| format_price(minor, &s.currency);
        let mut body = v_flex().gap(px(12.)).pt(px(18.)).px(px(20.)).pb(px(22.));

        if let Some(e) = &self.error {
            body = body.child(notice(&p, Tone::Warn, L::CircleAlert, e.clone()));
        }
        if s.available && s.checkout_available == Some(false) {
            body = body.child(notice(
                &p,
                Tone::Test,
                L::Info,
                t("Purchases aren't open yet. Nothing can be bought or charged right now.")
                    .into_owned(),
            ));
        }
        if s.test_mode {
            body = body.child(notice(
                &p,
                Tone::Test,
                L::Info,
                t("Test mode: no real money is charged. Card details are only ever entered on the payment provider's own page.")
                    .into_owned(),
            ));
        }
        if !s.approved {
            let text = if bot {
                t("This bot isn't on Discover yet. Make it public and submit it from its settings. Moderators review every bot before it can be promoted.")
            } else {
                t("This server isn't on Discover yet. Submit it in Server settings, Discover. Moderators review every server before it can be promoted.")
            }
            .into_owned();
            let state = self.state.clone();
            let id = self.target.id.clone();
            body = body.child(notice(
                &p,
                Tone::Warn,
                L::TriangleAlert,
                v_flex()
                    .items_start()
                    .gap(px(6.))
                    .child(div().child(say(text)))
                    .when(!bot, |d| {
                        d.child(
                            link_button(
                                &p,
                                "promote-open-settings",
                                t("Open server settings").into_owned(),
                                false,
                            )
                            .on_click(move |_, window, cx| {
                                window.close_dialog(cx);
                                let server = id.clone();
                                if state.read(cx).store.servers.contains_key(&server) {
                                    state.update(cx, |s, cx| {
                                        s.open_settings(
                                            SettingsTarget::Server {
                                                server,
                                                page: "overview".into(),
                                            },
                                            cx,
                                        )
                                    });
                                }
                            })
                            .child(
                                Icon::new(if is_rtl() {
                                    L::ChevronLeft
                                } else {
                                    L::ChevronRight
                                })
                                .size(px(14.)),
                            ),
                        )
                    }),
            ));
        }
        if s.approved && !bot && s.boost.is_none() && s.member_count < s.min_members {
            body = body.child(notice(
                &p,
                Tone::Plain,
                L::Users,
                tf(
                    "Servers need {0} members to be listed. A promotion lists you right away.",
                    &[arg(s.min_members.to_string())],
                ),
            ));
        }
        if let Some((name, queued)) = &self.done {
            let text = if *queued {
                tf(
                    "Paid. You're in line for {0} and start automatically when a place frees up.",
                    &[arg(name.clone())],
                )
            } else {
                tf(
                    "{0} is on. It may take a moment to show.",
                    &[arg(name.clone())],
                )
            };
            body = body.child(notice(&p, Tone::Ok, L::CircleCheck, text));
        }

        // ---- the boosts
        body = body.child(
            hrow()
                .items_center()
                .gap(px(10.))
                .mt(px(4.))
                .child(feather_icon(20., FeatherTone::Plain, premium(), p.fg_muted))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.fg_primary)
                        .child(t("Promote").into_owned()),
                ),
        );
        let mut tiers = hrow().items_stretch().gap(px(10.));
        for tier in s.boosts.clone() {
            let active = s.boost.as_ref().map(|b| b.kind.as_str()) == Some(tier.kind.as_str());
            let popular = tier.kind == "SuperBoost";
            let left = (tier.capacity - tier.taken).max(0);
            let closed = Self::closed_tier(&s, &tier);
            let full = self.full_tier(&tier);
            let places = if let Some(pos) = tier.position {
                tf("You're #{0} in line", &[arg(pos.to_string())])
            } else if closed {
                t("Full · the line is too long right now").into_owned()
            } else if full {
                tf("Full · {0} waiting", &[arg(tier.waiting.to_string())])
            } else {
                tf(
                    "{0} of {1} places left",
                    &[arg(left.to_string()), arg(tier.capacity.to_string())],
                )
            };
            let starts = (!closed && !active)
                .then(|| later(tier.starts_at.as_deref()))
                .flatten();
            let fill = (tier.taken as f32 / tier.capacity.max(1) as f32).min(1.);
            let buy_off = !can_buy || busy || closed;
            let buy_label = if active {
                tf("Add {0} days", &[arg(s.days.to_string())])
            } else if closed {
                t("Not available now").into_owned()
            } else if full {
                t("Join the line").into_owned()
            } else {
                t("Get it").into_owned()
            };
            let known = BOOST_KINDS.contains(&tier.kind.as_str());
            let t2 = tier.clone();
            let head = v_flex()
                .items_on_start()
                .gap(px(2.))
                .pt(px(16.))
                .px(px(14.))
                .pb(px(14.))
                .border_b_1()
                .border_color(p.border_soft)
                .text_color(p.fg_primary)
                .child({
                    // `Fan`: one, two or three of Zrzur's drawn crimson
                    // feathers, fanned a little, drawn left to right always
                    let count = feathers(&tier.kind);
                    let drawn =
                        h_row_ltr()
                            .items_end()
                            .h(px(36.))
                            .children((0..count).map(move |i| {
                                let (deg, lift) = match (count, i) {
                                    (2, 0) => (-10., 0.),
                                    (2, _) => (8., 0.),
                                    (3, 0) => (-16., 0.),
                                    (3, 1) => (0., -4.),
                                    (3, _) => (14., 0.),
                                    _ => (0., 0.),
                                };
                                div().mx(px(-3.)).relative().top(px(lift)).child(
                                    drawn_feather_turned(
                                        DrawnTone::Crimson,
                                        30.,
                                        deg,
                                        Some((3., 6., 0.45)),
                                    ),
                                )
                            }));
                    // the pill across from the feathers: beside the name it
                    // was cut in the longer languages
                    hrow()
                        .w_full()
                        .items_start()
                        .justify_between()
                        .mb(px(10.))
                        .child(drawn)
                        .when(popular, |d| {
                            d.child(
                                div()
                                    .flex_none()
                                    .px(px(8.))
                                    .py(px(2.))
                                    .rounded(px(6.))
                                    .text_size(px(11.))
                                    .line_height(px(16.))
                                    .font_weight(FontWeight::EXTRA_BOLD)
                                    .text_color(premium())
                                    .bg(premium().opacity(0.14))
                                    .whitespace_nowrap()
                                    .child(t("Recommended").into_owned()),
                            )
                        })
                })
                .child(
                    hrow()
                        .w_full()
                        .h(px(20.))
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.fg_secondary)
                        .child(tier_name(&tier.kind)),
                )
                .child(
                    div()
                        .text_size(px(22.))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .line_height(px(28.))
                        .child(crate::ui::dir_text::says_line(tf(
                            "Top {0}",
                            &[arg(tier.guarantee.to_string())],
                        ))),
                );
            let tier_body = v_flex()
                .flex_1()
                .gap(px(10.))
                .p(px(14.))
                .child(
                    v_flex()
                        .gap(px(4.))
                        .child(
                            div()
                                .from_start()
                                .h(px(4.))
                                .rounded_full()
                                .bg(bg_input())
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(fill))
                                        .rounded_full()
                                        .bg(premium_gradient()),
                                ),
                        )
                        .child(small(&p, places))
                        .when_some(starts, |d, iso| {
                            d.child(small(&p, tf("Starts about {0}", &[arg(date(&iso))])))
                        }),
                )
                .child(
                    hrow()
                        .mt_auto()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(
                            v_flex()
                                .child(price_line(
                                    &p,
                                    price(tier.price),
                                    tf("/ {0} days", &[arg(s.days.to_string())]),
                                ))
                                .child(vat(&p)),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("promote-buy-{}", tier.kind)))
                                .h(px(34.))
                                .px(px(14.))
                                .flex()
                                .items_center()
                                .rounded(px(10.))
                                .text_size(px(13.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(gpui::white())
                                .bg(premium_gradient())
                                .whitespace_nowrap()
                                .when(buy_off, |d| d.opacity(0.45))
                                .when(!buy_off, |d| d.cursor_pointer().hover(|d| d.opacity(0.95)))
                                .when(!buy_off && known, |d| {
                                    d.on_click(cx.listener(move |this, _, _, cx| {
                                        let full = this.full_tier(&t2);
                                        this.choose(
                                            &t2.kind,
                                            t2.price,
                                            full,
                                            None,
                                            t2.starts_at.clone(),
                                        );
                                        cx.notify();
                                    }))
                                })
                                .child(buy_label),
                        ),
                )
                .when(active, |d| {
                    let ends = s
                        .boost
                        .as_ref()
                        .map(|b| date(&b.ends_at))
                        .unwrap_or_default();
                    d.child(div().text_size(px(12.)).text_color(p.fg_muted).child(
                        crate::ui::dir_text::says_line(tf("Running until {0}", &[arg(ends)])),
                    ))
                });
            tiers = tiers.child(
                v_flex()
                    .id(SharedString::from(format!("promote-tier-{}", tier.kind)))
                    .flex_1()
                    .flex_basis(px(0.))
                    .min_w(px(170.))
                    .overflow_hidden()
                    .rounded(px(14.))
                    .bg(frame::box_bg())
                    .border_1()
                    .border_color(if active {
                        premium()
                    } else if popular {
                        premium().opacity(0.55)
                    } else {
                        p.border_soft
                    })
                    .when(!active && !popular, |d| {
                        let edge = p.fg_primary.opacity(0.16);
                        d.hover(move |d| d.border_color(edge))
                    })
                    .when(active, |d| d.border_2())
                    .child(head)
                    .child(tier_body),
            );
        }
        body = body.child(tiers);

        // ---- the top row
        let in_top = Self::in_top_row(&s);
        let closed_top = Self::closed_top_row(&s);
        let top_full = self.top_row_full(&s);
        let top = self.top_row(&s);
        let durations = Self::durations(&s);
        let mut slots = hrow()
            .items_center()
            .gap(px(4.))
            .text_size(px(12.))
            .text_color(p.fg_secondary);
        for i in 0..s.promoted_slots.max(0) {
            let open = i >= s.promoted_slots - s.promoted_open;
            slots = slots.child(div().size(px(10.)).rounded(px(3.)).bg(if open {
                premium()
            } else {
                border_strong()
            }));
        }
        slots = slots.child(
            div()
                .when(is_rtl(), |d| d.mr(px(6.)))
                .when(!is_rtl(), |d| d.ml(px(6.)))
                .whitespace_nowrap()
                .child(crate::ui::dir_text::says_line(tf(
                    "{0} of {1} open",
                    &[
                        arg(s.promoted_open.to_string()),
                        arg(s.promoted_slots.to_string()),
                    ],
                ))),
        );
        let mut section = v_flex()
            .gap(px(12.))
            .p(px(16.))
            .rounded(px(frame::BOX_RADIUS))
            .bg(frame::box_bg())
            .border_1()
            .border_color(if in_top {
                premium()
            } else {
                frame::box_border()
            })
            .when(in_top, |d| d.border_2())
            .child(
                hrow()
                    .flex_wrap()
                    .items_start()
                    .justify_between()
                    .gap(px(10.))
                    .child(
                        hrow()
                            .items_center()
                            .gap(px(10.))
                            .mt(px(4.))
                            .child(Icon::new(L::Megaphone).size(px(18.)).text_color(premium()))
                            .child(
                                div()
                                    .text_size(px(16.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.fg_primary)
                                    .child(t("Top row").into_owned()),
                            ),
                    )
                    .child(slots),
            );
        if s.weekly_browsers >= 10 {
            section = section.child(
                hrow()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(13.))
                    .text_color(p.fg_secondary)
                    .child(Icon::new(L::Users).size(px(14.)).text_color(premium()))
                    .child(crate::ui::dir_text::says_line(tf(
                        "~{0} people browsed Discover this week",
                        &[arg(number(s.weekly_browsers))],
                    ))),
            );
        }
        if let Some(stats) = &s.promoted {
            let stat = |value: i64, label: String| {
                v_flex()
                    .flex_1()
                    .items_center()
                    .p(px(10.))
                    .rounded(px(frame::BOX_RADIUS))
                    .bg(frame::box_bg())
                    .border_1()
                    .border_color(frame::box_border())
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.fg_primary)
                            .child(number(value)),
                    )
                    .child(div().text_size(px(12.)).text_color(p.fg_muted).child(label))
            };
            section = section
                .child(
                    hrow()
                        .gap(px(8.))
                        .child(stat(stats.views, t("Views").into_owned()))
                        .child(stat(stats.clicks, t("Clicks").into_owned()))
                        .child(stat(
                            stats.joins,
                            if bot { t("Adds") } else { t("Joins") }.into_owned(),
                        )),
                )
                .child(div().text_size(px(12.)).text_color(p.fg_muted).child(
                    crate::ui::dir_text::says_line(tf(
                        "In the top row until {0}",
                        &[arg(date(&stats.ends_at))],
                    )),
                ));
        }
        // the footer: where the line stands, the length, the price, the button
        let line_note = if let Some(pos) = s.promoted_position {
            Some(tf("You're #{0} in line", &[arg(pos.to_string())]))
        } else if closed_top {
            Some(t("Full · the line is too long right now").into_owned())
        } else if top_full {
            Some(tf(
                "Full · {0} waiting",
                &[arg(s.promoted_waiting.to_string())],
            ))
        } else {
            None
        };
        let top_starts = (!closed_top && !in_top)
            .then(|| later(s.promoted_starts_at.as_deref()))
            .flatten();
        let top_off = !can_buy || busy || closed_top;
        let top_label = if in_top {
            tf("Add {0} days", &[arg(top.days.to_string())])
        } else if closed_top {
            t("Not available now").into_owned()
        } else if top_full {
            t("Join the line").into_owned()
        } else {
            t("Promote now").into_owned()
        };
        let mut footer = hrow()
            .flex_wrap()
            .items_center()
            .map(crate::ui::kit::justify_row_end)
            .gap(px(12.));
        if line_note.is_some() || top_starts.is_some() {
            footer = footer.child(
                v_flex()
                    .flex_1()
                    .text_size(px(12.))
                    .text_color(p.fg_secondary)
                    .when_some(line_note, |d, n| d.child(n))
                    .when_some(top_starts, |d, iso| {
                        d.child(crate::ui::dir_text::says_line(tf(
                            "Starts about {0}",
                            &[arg(date(&iso))],
                        )))
                    }),
            );
        }
        if durations.len() > 1 {
            let mut lengths = hrow().gap(px(6.));
            for option in durations {
                let on = top.days == option.days;
                let days = option.days;
                lengths = lengths.child(
                    div()
                        .id(SharedString::from(format!("promote-days-{days}")))
                        .px(px(12.))
                        .py(px(4.))
                        .rounded_full()
                        .border_1()
                        .border_color(if on {
                            gpui::transparent_black()
                        } else {
                            parts::border_subtle()
                        })
                        .text_size(px(13.))
                        .text_color(if on { gpui::white() } else { p.fg_primary })
                        .when(on, |d| {
                            d.bg(premium_fill()).font_weight(FontWeight::SEMIBOLD)
                        })
                        .when(!busy, |d| d.cursor_pointer())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.busy {
                                this.picked_days = Some(days);
                                cx.notify();
                            }
                        }))
                        .child(crate::ui::dir_text::says(t_args(
                            "{days, plural, one {# day} other {# days}}",
                            &[("days", days.into())],
                        ))),
                );
            }
            footer = footer.child(lengths);
        }
        let (top_price, top_days, top_full2, starts_iso) =
            (top.price, top.days, top_full, s.promoted_starts_at.clone());
        footer = footer
            .child(
                v_flex()
                    .child(price_line(
                        &p,
                        price(top.price),
                        tf("/ {0} days", &[arg(top.days.to_string())]),
                    ))
                    .child(vat(&p)),
            )
            .child(
                promote_button("promote-top-row", top_label, top_off).when(!top_off, |d| {
                    d.on_click(cx.listener(move |this, _, _, cx| {
                        this.choose(
                            "Promoted",
                            top_price,
                            top_full2,
                            Some(top_days),
                            starts_iso.clone(),
                        );
                        cx.notify();
                    }))
                }),
            );
        section = section.child(footer);
        body = body.child(section);

        body = body.child(
            div().text_size(px(12.)).line_height(px(18.)).text_color(p.fg_muted).child(say(
                t("Paid listings follow the same rules as everyone else. One that's locked, renamed to something blocked, or removed for breaking the rules stops showing, with no refund."),
            )),
        );

        // ---- the confirm bar
        if let Some(pending) = self.pending.clone() {
            body = body.child(self.confirm_bar(&p, &pending, &s, cx));
        }

        frame(body)
    }
}

/// A row that never mirrors (the feather fan is drawn left to right).
fn h_row_ltr() -> gpui::Div {
    gpui_component::h_flex() // ltr-ok: the feather fan is drawn left to right
}

impl PromoteServer {
    fn confirm_bar(
        &self,
        p: &crate::theme::Palette,
        pending: &Pending,
        s: &Status,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let busy = self.busy;
        let price = format_price(pending.price, &s.currency);
        let name = tier_name(&pending.kind);
        let mut text = v_flex().flex_1().min_w(px(220.));
        if pending.queued {
            let mut line = tf(
                "{0} is full. Pay {1} now and start automatically when a place frees up.",
                &[arg(name.clone()), arg(price.clone())],
            );
            if let Some(iso) = &pending.starts_at {
                line.push(' ');
                line.push_str(&tf("Expected start: about {0}.", &[arg(date(iso))]));
            }
            line.push(' ');
            line.push_str(&tf(
                "If it hasn't started within {0} days, you get all your money back automatically.",
                &[arg(s.max_wait_days.unwrap_or(14).to_string())],
            ));
            text = text.child(div().child(say(line)));
        } else {
            text = text.child(div().child(crate::ui::dir_text::says_line(tf(
                "{0} for {1} days: {2}, paid once.",
                &[arg(name), arg(pending.days.to_string()), arg(price)],
            ))));
        }
        text = text.child(vat(p));

        // `PaymentMethodPicker`
        let methods = self.providers.clone();
        let method = self.method();
        let picker = v_flex()
            .w_full()
            .when(methods.len() > 1, |d| {
                let mut list = v_flex().mt(px(16.)).gap(px(8.)).child(
                    div()
                        .mb(px(8.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.fg_muted)
                        .child(t("Pay with").into_owned()),
                );
                for m in &methods {
                    let on = method.as_deref() == Some(m.as_str());
                    let (title, line) = if m == "paypal" {
                        ("PayPal".to_owned(), t("Your PayPal balance, bank or card, on PayPal's page.").into_owned())
                    } else {
                        (t("Card").into_owned(), t("Credit or debit card, on Stripe's secure page.").into_owned())
                    };
                    let id = m.clone();
                    list = list.child(
                        hrow()
                            .id(SharedString::from(format!("promote-method-{m}")))
                            .items_start()
                            .gap(px(10.))
                            .when(!busy, |d| d.cursor_pointer())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.busy {
                                    this.method = Some(id.clone());
                                    cx.notify();
                                }
                            }))
                            .child(
                                div()
                                    .flex_none()
                                    .mt(px(1.))
                                    .size(px(18.))
                                    .rounded_full()
                                    .border_2()
                                    .border_color(if on { p.accent } else { parts::field_border_hover() })
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .when(on, |d| d.child(div().size(px(8.)).rounded_full().bg(p.accent))),
                            )
                            .child(
                                v_flex()
                                    .gap(px(2.))
                                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(p.fg_primary).child(title))
                                    .child(div().text_size(px(13.)).line_height(relative(1.4)).text_color(p.fg_muted).child(say(line))),
                            ),
                    );
                }
                d.child(list)
            })
            .when(self.checkout_open, |d| {
                let label = if pending.queued {
                    t("Start as soon as a place frees up, even within 14 days. I know that I can still withdraw within 14 days, and that I then pay only for the time already used.")
                } else {
                    t("Start right away. I know that I can still withdraw within 14 days, and that I then pay only for the time already used.")
                }
                .into_owned();
                let consent = self.consent;
                let view = cx.entity();
                d.child(
                    hrow()
                        .id("promote-consent")
                        .mt(px(16.))
                        .items_start()
                        .gap(px(10.))
                        .when(busy, |d| d.opacity(0.5))
                        .when(!busy, |d| d.cursor_pointer())
                        .on_click(cx.listener(|this, _, _, cx| {
                            if !this.busy {
                                this.consent = !this.consent;
                                cx.notify();
                            }
                        }))
                        .child(parts::toggle(p, "promote-consent-switch", consent, move |v, _, cx| {
                            view.update(cx, |this, cx| {
                                if !this.busy {
                                    this.consent = v;
                                    cx.notify();
                                }
                            })
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(13.))
                                .line_height(relative(1.45))
                                .text_color(p.fg_secondary)
                                .child(say(label)),
                        ),
                )
            });

        hrow()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .px(px(14.))
            .py(px(12.))
            .rounded(px(12.))
            .bg(bg_floating())
            .border_1()
            .border_color(frame::border())
            .shadow(frame::lift())
            .text_size(px(14.))
            .text_color(p.fg_primary)
            .child(text)
            .child(picker)
            .child(
                hrow()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        link_button(p, "promote-cancel", t("Cancel").into_owned(), busy).on_click(
                            cx.listener(|this, _, _, cx| {
                                if !this.busy {
                                    this.pending = None;
                                    cx.notify();
                                }
                            }),
                        ),
                    )
                    .child(
                        promote_button("promote-confirm", t("Confirm").into_owned(), busy)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if !this.busy {
                                    this.confirm(window, cx)
                                }
                            })),
                    ),
            )
            .into_any_element()
    }
}

/// Development command `modal promote <server|@>` (`@` = the server on screen).
pub fn dev_open(
    name: &str,
    args: &[&str],
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> bool {
    if name != "promote" {
        return false;
    }
    let server = match args.first().copied() {
        None | Some("@") => state.read(cx).current_server().map(str::to_owned),
        Some(id) => Some(id.to_owned()),
    };
    if let Some(server) = server {
        open_promote_server(window, cx, state, &server);
    }
    true
}
