//! (lane plus) Wings for a server and for a team, ported from the web's
//! `modal/modals/SuperchargeServer.tsx` and `SuperchargeTeam.tsx`.
//!
//! The web's server page is a full-screen sheet; here it is the app's
//! widest dialog with the same parts in the same order: the hero (server,
//! level, track, tally, give), the levels, the server tag, the comparison
//! table, why give, who gave, the questions, and the give box (payment
//! method, start-now consent, price). Buying opens the provider's page in
//! the browser (see `plus::start_purchase`); no card data is collected.

use crate::ui::side::Side as _;
use gpui::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, FontWeight, Hsla,
    InteractiveElement as _, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement as _, Styled, Window, div, prelude::FluentBuilder, px, relative,
};
use gpui_component::{WindowExt as _, v_flex};
use serde_json::Value;
use zrzur_core::models as v0;
use zrzur_i18n::{t, t_args};
use zrzur_logic::client::server_tags as tags;
use zrzur_logic::client::teams;

use super::frame::{self, Action, ActionVariant, Frame, Size};
use super::plus::{
    self as billing, BillErr, PayChoice, api_err, bill_call, describe, icon, new_order_key,
    pay_picker, settle_key, start_purchase, store_overview, wings,
};
use crate::state::{AppState, SettingsTarget};
use crate::ui::home_kit::n;
use crate::ui::kit::icon::{
    DrawnTone, FeatherTone, drawn_feather_turned, feather_field, feather_icon,
};
use crate::ui::settings::parts::hrow;
use crate::ui::{arg, colors, tf};
use gpui::StyledImage as _;

/// `BASE_VOICE_BITRATE`
const BASE_VOICE_BITRATE: u32 = 64_000;

/// `TAG_SAMPLE_BADGES`: the badges shown on the tag card, a few of each kind
const TAG_SAMPLE_BADGES: [&str; 16] = [
    "crown",
    "flame",
    "bolt",
    "dragon",
    "cat",
    "fox",
    "panda",
    "owl",
    "pizza",
    "donut",
    "coffee",
    "guitar",
    "headphones",
    "planet",
    "rainbow",
    "sun",
];

/// The strip above the page that keeps its top corners round (GPUI clips
/// a scrolling page to a rectangle, never to the dialog's corners).
const LIP: f32 = 16.;

fn plain_feather(size: f32, color: Hsla) -> AnyElement {
    feather_icon(size, FeatherTone::Plain, color, color)
}

/// `nextLevel`: the first level that needs more Wings than `count`.
fn next_level(
    levels: &[v0::SuperchargeLevelInfo],
    count: u32,
) -> Option<&v0::SuperchargeLevelInfo> {
    levels.iter().find(|l| l.supercharges > count)
}

/// `sounds`: older servers don't send the soundboard size.
fn sounds(entry: &v0::SuperchargeLevelInfo) -> u32 {
    if entry.soundboard_sounds > 0 {
        entry.soundboard_sounds
    } else {
        8 * (entry.level + 1)
    }
}

fn stream(res: [u32; 2], fps: u32) -> String {
    format!("{}p{}", res[1], fps)
}

fn kbps(bitrate: u32) -> String {
    format!("{} kbps", (bitrate as f32 / 1000.).round() as u32)
}

/// `ZRZUR_WINGS.gradient` (135deg, #FFE7A3, #FFD66B 55%, #F5C24F) in the
/// two stops GPUI draws; the middle stop falls on the line between them.
fn wings_gradient() -> gpui::Background {
    gpui::linear_gradient(
        135.,
        gpui::linear_color_stop(gpui::rgb(0xFFE7A3), 0.),
        gpui::linear_color_stop(gpui::rgb(0xF5C24F), 1.),
    )
}

/// `--z-wings-deep`: the dark ink on the gold.
fn wings_deep() -> Hsla {
    gpui::rgb(0x241C08).into()
}

/// `--z-wings-light`
fn wings_light() -> Hsla {
    gpui::rgb(0xFFF0C2).into()
}

fn shadow(color: Hsla, y: f32, blur: f32, spread: f32, inset: bool) -> gpui::BoxShadow {
    gpui::BoxShadow {
        color,
        offset: gpui::point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(spread),
        inset,
    }
}

/// The page's own surfaces (`--wp-*` of the web's `layer`), from the theme.
#[derive(Clone)]
struct Wp {
    /// `--wp-ink` (`--z-bg-frame`): the page
    ink: Hsla,
    /// `--wp-surface` (`--z-box-bg`)
    surface: Hsla,
    /// `--wp-surface-hi` (`--z-bg-raised`)
    surface_hi: Hsla,
    /// `--wp-line` (`--z-border-soft`)
    line: Hsla,
    /// `--wp-box-bg` (the menu surface)
    box_bg: Hsla,
    /// `--wp-box-border`
    box_border: Hsla,
    /// `--wp-line-strong`: the gold at 55 %
    line_strong: Hsla,
    /// `--wp-gold-text`: the gold mixed with the text colour, 72 %
    gold_text: Hsla,
}

impl Wp {
    fn of(p: &crate::theme::Palette, cx: &App) -> Self {
        let tk = crate::ui::kit::tokens(cx);
        let gold = wings();
        Wp {
            ink: tk.bg_frame,
            surface: frame::box_bg(),
            surface_hi: tk.bg_raised,
            line: tk.border_soft,
            box_bg: tk.popover_bg.flat(),
            box_border: tk.popover_border,
            line_strong: gold.opacity(0.55),
            gold_text: crate::theme::tokens::mix(gold, p.fg_primary, 0.72),
        }
    }

    /// `--wp-box-shadow`: a light top edge, a deep soft shadow
    fn shadow(&self) -> Vec<gpui::BoxShadow> {
        vec![
            shadow(gpui::white().opacity(0.05), 1., 0., 0., true),
            shadow(gpui::black().opacity(0.6), 18., 40., -12., false),
            shadow(gpui::black().opacity(0.25), 2., 6., 0., false),
        ]
    }

    /// a box of the page: `--wp-box-border`, `--wp-box-bg`, `--wp-box-shadow`
    fn boxed(&self, d: gpui::Div, radius: f32) -> gpui::Div {
        d.rounded(px(radius))
            .border_1()
            .border_color(self.box_border)
            .bg(self.box_bg)
            .shadow(self.shadow())
    }
}

/// `GiveButton`: the gold button, dark ink, 16/800, radius 14; `height`
/// 50 (the hero and the payment window) or 42 (the bar at the bottom).
fn give_button(
    id: impl Into<gpui::ElementId>,
    height: f32,
    disabled: bool,
) -> gpui::Stateful<gpui::Div> {
    let gold = wings();
    hrow()
        .id(id)
        .flex_none()
        .h(px(height))
        .px(px(if height < 50. { 18. } else { 22. }))
        .gap(px(10.))
        .items_center()
        .justify_center()
        .rounded(px(14.))
        .text_size(px(if height < 50. { 15. } else { 16. }))
        .font_weight(FontWeight::EXTRA_BOLD)
        .text_color(wings_deep())
        .bg(wings_gradient())
        .shadow(vec![
            shadow(gold.opacity(0.35), 8., 24., 0., false),
            shadow(gpui::white().opacity(0.35), 1., 0., 0., true),
        ])
        .when(disabled, |d| d.opacity(0.6))
        .when(!disabled, |d| d.cursor_pointer().hover(|d| d.opacity(0.94)))
        // (lane motion) `zShine 4.2s ease-in-out infinite`: a light passes
        // over the gold now and then (under the label; not when disabled)
        // (qa27) the band runs between the corners: GPUI clips to
        // rectangles, so a band over a round corner showed square edges
        .when(!disabled, |d| {
            d.relative().child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(14.))
                    .right(px(14.))
                    .overflow_hidden()
                    .child(shine()),
            )
        })
}

/// `IconFrame::before` (zHalo 4.5 s ease-in-out): a soft gold light
/// behind the server's picture, 40 px past it on every side, breathing
/// between 55 % and full (the web's scale .94-1.06 waits for K29). A 2x
/// pre-rendered radial gradient, as GPUI has none.
fn halo() -> AnyElement {
    use crate::ui::kit::presence::{Curve, keyframes_eased, looping};
    let img = gpui::img("frame/fx/wings-halo.png")
        .absolute()
        .top(px(-40.))
        .left(px(-40.))
        .size(px(140.));
    const STOPS: [(f32, f32); 3] = [(0., 0.55), (0.5, 1.), (1., 0.55)];
    looping(img, "wings-halo", 4500, Curve::Linear, 0.5, |d, t| {
        d.opacity(keyframes_eased(&STOPS, t, Curve::EaseInOut))
    })
}

/// The band of `zShine`: 45 % wide, transparent → white 55 % →
/// transparent (two 2-stop halves), still at 0-55 %, then across; the
/// web's skew is left out (no transform on a div).
fn shine() -> AnyElement {
    use crate::ui::kit::presence::{Curve, keyframes_eased, looping};
    let white = gpui::white().opacity(0.55);
    let clear = gpui::white().opacity(0.);
    let band = div()
        .absolute()
        .top_0()
        .bottom_0()
        .w(relative(0.45))
        .flex()
        .child(div().h_full().w(relative(0.5)).bg(gpui::linear_gradient(
            90.,
            gpui::linear_color_stop(clear, 0.),
            gpui::linear_color_stop(white, 1.),
        )))
        .child(div().h_full().w(relative(0.5)).bg(gpui::linear_gradient(
            90.,
            gpui::linear_color_stop(white, 0.),
            gpui::linear_color_stop(clear, 1.),
        )));
    const STOPS: [(f32, f32); 3] = [(0., -0.585), (0.55, -0.585), (1., 1.035)];
    looping(band, "wings-shine", 4200, Curve::Linear, 0., |d, t| {
        d.left(relative(keyframes_eased(&STOPS, t, Curve::EaseInOut)))
    })
}

/// `FeatherFlight`: a few gold feathers rise from the button once a Feather
/// was given; `round` starts them again. Nothing for less motion.
fn feather_flight(round: usize) -> AnyElement {
    use crate::ui::kit::presence::{Curve, css_once};
    // where it ends (x, y), its turn, its delay (ms) and its size
    const FLIGHTS: [(f32, f32, f32, f32, f32); 7] = [
        (-120., -150., -40., 0., 26.),
        (-60., -190., -15., 60., 22.),
        (0., -210., 8., 30., 30.),
        (55., -180., 25., 90., 22.),
        (115., -145., 45., 20., 26.),
        (-25., -130., -60., 140., 18.),
        (35., -125., 70., 120., 18.),
    ];
    const MS: f32 = 1500.;
    const ALL: f32 = MS + 140.;
    let mut sky = div().absolute().top(px(10.)).left_0().right_0().h(px(0.));
    for (i, (x, y, turn, delay, size)) in FLIGHTS.into_iter().enumerate() {
        let feather = div()
            .absolute()
            .left(relative(0.5))
            .size(px(size))
            .child(drawn_feather_turned(DrawnTone::Gold, size, turn, None));
        sky = sky.child(css_once(
            feather,
            ("wing-flight", round * FLIGHTS.len() + i),
            ALL as u64,
            Curve::Linear,
            move |d, t| {
                let at = ((t * ALL - delay) / MS).clamp(0., 1.);
                // the rise slows down at the top; it is there from 12 % to 60 %
                let rise = 1. - (1. - at).powi(3);
                let shown = if at < 0.12 {
                    at / 0.12
                } else if at < 0.6 {
                    1.
                } else {
                    (1. - at) / 0.4
                };
                d.opacity(shown)
                    .ml(px(x * rise - size / 2.))
                    .top(px(y * rise))
            },
        ));
    }
    sky.into_any_element()
}

/// `SectionHead`: centred, h2 30/800 and a line 15/22 in the secondary text.
fn section_head(p: &crate::theme::Palette, title: String, text: Option<String>) -> gpui::Div {
    v_flex()
        .w_full()
        .items_center()
        .gap(px(6.))
        .child(
            div()
                .text_center()
                .text_size(px(30.))
                .line_height(px(38.))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(p.fg_primary)
                .child(crate::ui::dir_text::says(title)),
        )
        .when_some(text, |d, s| {
            d.child(
                div()
                    .max_w(px(560.))
                    .text_center()
                    .text_size(px(15.))
                    .line_height(px(22.))
                    .text_color(p.fg_secondary)
                    .child(crate::ui::dir_text::says(s)),
            )
        })
}

/// `ErrorLine`: an icon and a line in the app's box.
fn error_line(p: &crate::theme::Palette, text: String, extra: Option<AnyElement>) -> gpui::Div {
    hrow()
        .w_full()
        .items_center()
        .gap(px(8.))
        .px(px(12.))
        .py(px(8.))
        .rounded(px(frame::box_radius()))
        .border_1()
        .border_color(frame::box_border())
        .bg(frame::box_bg())
        .text_size(px(13.))
        .text_color(p.fg_primary)
        .child(icon("warning-circle", 16., p.danger))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(crate::ui::dir_text::says(text)),
        )
        .children(extra)
}

/// One, two or three drawn gold feathers fanned a little (`LevelFeathers`,
/// the track's `Marker`): `spread` the overlap, `fan` the outer turns,
/// grey and faint while not reached.
fn feather_fan(
    count: u32,
    size: f32,
    overlap: f32,
    fan: [(f32, f32); 2],
    lit: bool,
    shade: (f32, f32, f32),
) -> gpui::Div {
    // drawn left to right in every language
    let mut row = gpui_component::h_flex().items_end(); // ltr-ok: the fan is drawn left to right
    for i in 0..count {
        let (deg, lift) = match (count, i) {
            (2, 0) => (fan[0].0, 0.),
            (2, _) => (fan[0].1, 0.),
            (3, 0) => (fan[1].0, 0.),
            (3, 1) => (0., -4.),
            (3, _) => (fan[1].1, 0.),
            _ => (0., 0.),
        };
        let pic = drawn_feather_turned(DrawnTone::Gold, size, deg, Some(shade));
        let pic = if lit { pic } else { pic.grayscale(true) };
        row = row.child(
            div()
                .relative()
                .top(px(lift))
                .when(i > 0, |d| d.ml(px(-overlap)))
                .when(!lit, |d| d.opacity(0.55))
                .child(pic),
        );
    }
    row
}

// ============================================================ server

pub struct SuperchargeServer {
    state: Entity<AppState>,
    server: String,
    info: Option<v0::ServerSuperchargeInfo>,
    info_failed: bool,
    perks: Option<tags::ServerPerkState>,
    pending: bool,
    error: Option<String>,
    pay: PayChoice,
    /// one order key per Wing bought (`plus::settle_key`)
    key: String,
    /// how many were given here: each sends feathers up (`celebrate`)
    flight: usize,
    /// the give box (`sheetOpen`)
    sheet: bool,
    /// the open FAQ answers
    faq: [bool; 6],
}

impl SuperchargeServer {
    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        let id = self.server.clone();
        let api2 = api.clone();
        let id2 = id.clone();
        cx.spawn(async move |this, cx| {
            let info = crate::runtime::run(async move {
                api.billing_server::<v0::ServerSuperchargeInfo>(&id).await
            })
            .await;
            let perks =
                crate::runtime::run(async move { api2.server_perks::<Value>(&id2).await }).await;
            let _ = this.update(cx, |v, cx| {
                match info {
                    Ok(Ok(i)) => {
                        v.info = Some(i);
                        v.info_failed = false;
                    }
                    _ => v.info_failed = true,
                }
                if let Ok(Ok(p)) = perks {
                    v.perks = Some(tags::read_perk_state(&p));
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn unplaced(cx: &App) -> Vec<v0::Supercharge> {
        billing::overview(cx)
            .map(|o| {
                o.supercharges
                    .into_iter()
                    .filter(|s| s.server_id.is_none() && s.team_id.is_none())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// `give`: a free one (from Plus) is placed; otherwise one is bought.
    fn give(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        self.pending = true;
        self.error = None;
        cx.notify();
        if let Some(wing) = Self::unplaced(cx).into_iter().next() {
            let body = serde_json::json!({ "server": self.server, "supercharge": wing.id });
            bill_call(
                &self.state.clone(),
                window,
                cx,
                move |api| async move {
                    api.billing_supercharge::<v0::BillingOverview>(&body)
                        .await
                        .map_err(api_err)
                },
                |this: &mut Self, r, _, cx| {
                    this.pending = false;
                    match r {
                        Ok(o) => {
                            store_overview(cx, o);
                            this.given();
                            this.load(cx);
                        }
                        Err(e) => this.error = Some(describe(&e)),
                    }
                    cx.notify();
                },
            );
            return;
        }
        if !self.pay.consent && billing::checkout_available(cx) {
            self.pending = false;
            self.error = Some(describe(&BillErr::kind("ConsentNeeded")));
            cx.notify();
            return;
        }
        let product = v0::OrderProduct::Supercharge {
            server: self.server.clone(),
            team: None,
            quantity: None,
        };
        let provider = self.pay.method(cx);
        start_purchase(
            &self.state.clone(),
            window,
            cx,
            product,
            self.key.clone(),
            provider,
            self.pay.consent,
            |this: &mut Self, r, window, cx| {
                this.pending = false;
                settle_key(&mut this.key, &r);
                match r {
                    Ok(true) => window.close_dialog(cx),
                    Ok(false) => {
                        this.given();
                        this.load(cx);
                    }
                    Err(e) => this.error = Some(describe(&e)),
                }
                cx.notify();
            },
        );
    }

    /// Given: the box goes (one more needs a new yes), feathers fly up.
    fn given(&mut self) {
        self.sheet = false;
        self.pay.consent = false;
        self.flight += 1;
    }

    /// Yours on this server
    fn mine_here(&self, cx: &App) -> Vec<v0::Supercharge> {
        billing::overview(cx)
            .map(|o| {
                o.supercharges
                    .into_iter()
                    .filter(|s| s.server_id.as_deref() == Some(&self.server))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// `takeBack`: one of yours comes off this server, free to give again.
    fn take_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self
            .mine_here(cx)
            .into_iter()
            .next()
            .map(|s| s.id)
            .filter(|_| !self.pending)
        else {
            return;
        };
        self.pending = true;
        self.error = None;
        cx.notify();
        bill_call(
            &self.state.clone(),
            window,
            cx,
            move |api| async move {
                api.billing_edit_supercharge::<v0::BillingOverview>(
                    &id,
                    &serde_json::json!({ "unplace": true }),
                )
                .await
                .map_err(api_err)
            },
            |this: &mut Self, r, _, cx| {
                this.pending = false;
                match r {
                    Ok(o) => {
                        store_overview(cx, o);
                        this.load(cx);
                    }
                    Err(e) => this.error = Some(describe(&e)),
                }
                cx.notify();
            },
        );
    }

    /// `turnOnTag`: `PUT /servers/:id/perks/server_tag`.
    fn turn_on_tag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pending = true;
        self.error = None;
        cx.notify();
        let id = self.server.clone();
        bill_call(
            &self.state.clone(),
            window,
            cx,
            move |api| async move {
                api.server_perk_on(&id, tags::PERK_SERVER_TAG)
                    .await
                    .map(|_| ())
                    .map_err(api_err)
            },
            |this: &mut Self, r, _, cx| {
                this.pending = false;
                match r {
                    Ok(()) => this.load(cx),
                    Err(e) => this.error = Some(describe(&e)),
                }
                cx.notify();
            },
        );
    }

    /// Give buttons: a free Wing goes at once; otherwise the give box opens.
    fn press_give(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if Self::unplaced(cx).is_empty() {
            self.sheet = true;
            cx.notify();
        } else {
            self.give(window, cx);
        }
    }

    fn dev(&mut self, cmd: &str, _arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "give" => self.press_give(window, cx),
            "sheet" => self.sheet = !self.sheet,
            "consent" => self.pay.consent = !self.pay.consent,
            "faq" => self.faq = [true; 6],
            _ => {}
        }
        cx.notify();
    }
}

/// `supercharge_server`: Wings for a server.
pub fn open_supercharge_server(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    server: &str,
) -> Entity<SuperchargeServer> {
    billing::ensure(state, cx);
    let view = cx.new(|cx| {
        cx.observe(state, |_, _, cx| cx.notify()).detach();
        let mut v = SuperchargeServer {
            state: state.clone(),
            server: server.to_owned(),
            info: None,
            info_failed: false,
            perks: None,
            pending: false,
            error: None,
            pay: PayChoice::default(),
            key: new_order_key(),
            flight: 0,
            sheet: false,
            faq: [false; 6],
        };
        v.load(cx);
        v
    });
    super::dev_view(cx, &view, SuperchargeServer::dev);
    // the web's page over the whole window: here the widest dialog, as tall
    // as the window allows
    frame::open(window, cx, Size::Px(1180), false, view.clone());
    view
}

impl Render for SuperchargeServer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let wp = Wp::of(&p, cx);
        let gold = wings();
        let deep = wings_deep();
        let rtl = crate::ui::is_rtl();
        let plans = billing::plans(cx);
        let store = billing::billing_available(cx);
        let levels: Vec<v0::SuperchargeLevelInfo> =
            plans.as_ref().map(|p| p.levels.clone()).unwrap_or_default();
        let (name, icon_url, live, can_manage) = {
            let s = self.state.read(cx);
            let srv = s.store.servers.get(&self.server);
            (
                srv.map(|v| v.name.clone()).unwrap_or_default(),
                srv.and_then(|v| v.icon.as_ref())
                    .and_then(|f| crate::ui::avatar::file_url(s, f)),
                srv.and_then(|v| v.supercharge.clone()),
                zrzur_core::permissions::Perms::new(&s.store).can_in_server(
                    &self.server,
                    zrzur_core::permissions::Permission::ManageServer,
                ),
            )
        };
        let count = live
            .as_ref()
            .map(|c| c.count)
            .or(self.info.as_ref().map(|i| i.count))
            .unwrap_or(0);
        let level = live
            .as_ref()
            .map(|c| c.level)
            .or(self.info.as_ref().map(|i| i.level))
            .unwrap_or(0);
        let top = levels.last().map(|l| l.supercharges).unwrap_or(1).max(1);
        let perks_used = self
            .perks
            .as_ref()
            .map(|p| p.wings.used as u32)
            .unwrap_or(0);
        let level_count = count.saturating_sub(perks_used);
        let next = next_level(&levels, level_count).cloned();
        let unplaced = Self::unplaced(cx);
        let free_wing = unplaced
            .first()
            .is_some_and(|s| matches!(s.source, v0::SuperchargeSource::Plus));
        let buying = unplaced.is_empty();
        let pending = self.pending;
        let give_off = pending || (unplaced.is_empty() && !store);
        let price = plans
            .as_ref()
            .map(|p| billing::format_price(p.supercharge_price, &p.currency))
            .unwrap_or_default();
        let load_failed =
            self.info_failed || (billing::billing(cx).is_some_and(|b| b.tried) && plans.is_none());
        let me = cx.entity().downgrade();
        let give_label = || {
            if unplaced.is_empty() {
                t("Give a Wing")
            } else {
                t("Give your free Wing")
            }
            .into_owned()
        };

        // ============================================================ hero
        let give_cta = {
            let me = me.clone();
            give_button("server-wings-cta", 50., give_off)
                .child(plain_feather(18., deep))
                .child(give_label())
                .when(!give_off, |d| {
                    d.on_click(move |_, window, cx| {
                        let _ = me.update(cx, |v, cx| v.press_give(window, cx));
                    })
                })
        };
        let st = self.state.clone();
        let plus_cta = (!billing::plus_active(cx) && store).then(|| {
            wp.boxed(hrow(), 14.)
                .id("server-wings-plus")
                .h(px(50.))
                .px(px(22.))
                .gap(px(8.))
                .items_center()
                .text_size(px(15.))
                .font_weight(FontWeight::BOLD)
                .text_color(p.fg_primary)
                .cursor_pointer()
                .hover(|d| d.opacity(0.9))
                .child(icon("gift", 16., gold))
                .child(t("Get Plus with a free Wing").into_owned())
                .on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    st.update(cx, |s, cx| {
                        s.open_settings(SettingsTarget::User("plus".into()), cx)
                    });
                })
        });

        // `Mine`: what you gave here, and taking one back
        let mine_here = self.mine_here(cx).len();
        let take_back = (mine_here > 0).then(|| {
            let me = me.clone();
            hrow()
                .items_center()
                .gap(px(8.))
                .mb(px(20.))
                .text_size(px(14.))
                .text_color(p.fg_primary)
                .child(drawn_feather_turned(DrawnTone::Gold, 20., 0., None))
                .child(crate::ui::dir_text::says_line(tf(
                    "You gave this server \u{d7}{0}",
                    &[n(mine_here as i64)],
                )))
                .child(
                    crate::ui::settings::parts::button(
                        &p,
                        "server-take-wing",
                        t("Take one back").into_owned(),
                        crate::ui::settings::parts::Variant::Text,
                    )
                    .when(pending, |d| d.opacity(0.5).cursor_default())
                    .when(!pending, |d| {
                        d.on_click(move |_, window, cx| {
                            let _ = me.update(cx, |v, cx| v.take_back(window, cx));
                        })
                    }),
                )
        });

        // `Track`: the road to the top level, a groove with the gold in it
        // and each level's feathers standing on its point of the line
        let fill = (level_count as f32 / top as f32).min(1.);
        let mut groove = div()
            .relative()
            .w_full()
            .h(px(8.))
            .rounded_full()
            .bg(p.fg_primary.opacity(0.08))
            .border_1()
            .border_color(p.fg_primary.opacity(0.10))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .when(rtl, |d| d.right_0())
                    .when(!rtl, |d| d.left_0())
                    .w(relative(fill))
                    .rounded_full()
                    .bg(wings_gradient())
                    .shadow(vec![shadow(
                        gpui::rgba(0xFFD66BA6).into(),
                        0.,
                        14.,
                        0.,
                        false,
                    )]),
            );
        for entry in &levels {
            let reached = level_count >= entry.supercharges;
            let at = entry.supercharges as f32 / top as f32;
            let n_f = entry.level.max(1);
            let width = n_f as f32 * 36. - (n_f as f32 - 1.) * 6.;
            let fan = feather_fan(
                entry.level,
                36.,
                6.,
                [(-12., 10.), (-18., 16.)],
                reached,
                (2., 4., 0.45),
            );
            // the level's feathers, centred on the point, standing on the line
            groove = groove.child(
                div()
                    .absolute()
                    .bottom(px(-2.))
                    .w(px(width))
                    .when(rtl, |d| d.right(relative(at)).mr(px(-width / 2.)))
                    .when(!rtl, |d| d.left(relative(at)).ml(px(-width / 2.)))
                    .child(fan),
            );
            groove = groove.child(
                div()
                    .absolute()
                    .top(px(25.))
                    .w(px(120.))
                    .when(rtl, |d| d.right(relative(at)).mr(px(-60.)))
                    .when(!rtl, |d| d.left(relative(at)).ml(px(-60.)))
                    .flex()
                    .justify_center()
                    .whitespace_nowrap()
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(if reached { p.fg_primary } else { p.fg_muted })
                    .child(crate::ui::dir_text::says_line(tf(
                        "Level {0}",
                        &[n(entry.level as i64)],
                    ))),
            );
        }
        let track = div()
            .w_full()
            .max_w(px(720.))
            .mt(px(34.))
            .mb(px(40.))
            .px(px(48.))
            .child(groove);

        // `Tally`: the Feathers, the ones on perks, how far the next level is
        let dot = || div().text_color(p.fg_primary.opacity(0.55)).child("\u{b7}");
        let mut tally = hrow()
            .flex_wrap()
            .justify_center()
            .items_baseline()
            .gap(px(8.))
            .text_size(px(14.))
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .text_color(p.fg_primary)
                    .child(crate::ui::dir_text::says(t_args(
                        "{feathers, plural, one {# Feather} other {# Feathers}}",
                        &[("feathers", n(count as i64))],
                    ))),
            );
        if perks_used > 0 {
            tally = tally
                .child(dot())
                .child(div().text_color(p.fg_primary.opacity(0.75)).child(
                    crate::ui::dir_text::says(tf(
                        "{0, plural, one {# on server perks} other {# on server perks}}",
                        &[n(perks_used as i64)],
                    )),
                ));
        }
        tally =
            tally.child(dot()).child(match &next {
                Some(nx) => div().text_color(p.fg_primary.opacity(0.75)).child(
                    crate::ui::dir_text::says_line(tf(
                        "{0} more for Level {1}",
                        &[
                            n((nx.supercharges - level_count) as i64),
                            n(nx.level as i64),
                        ],
                    )),
                ),
                None => div()
                    .font_weight(FontWeight::BOLD)
                    .text_color(wings_light())
                    .child(crate::ui::dir_text::says(t("Highest level!"))),
            });

        // `Hero`: onyx lit from above by one warm light, Zrzur's gold
        // feathers drifting, a fine horizon where it ends
        let horizon = gpui_component::h_flex() // ltr-ok: a symmetric line
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(1.))
            .child(div().flex_1().h_full().bg(gpui::linear_gradient(
                90.,
                gpui::linear_color_stop(p.fg_primary.opacity(0.), 0.),
                gpui::linear_color_stop(p.fg_primary.opacity(0.16), 1.),
            )))
            .child(div().flex_1().h_full().bg(gpui::linear_gradient(
                90.,
                gpui::linear_color_stop(p.fg_primary.opacity(0.16), 0.),
                gpui::linear_color_stop(p.fg_primary.opacity(0.), 1.),
            )));
        let hero = v_flex()
            .relative()
            .w_full()
            .flex_none()
            .overflow_hidden()
            .items_center()
            .gap(px(6.))
            // 76 at the top in all: the lip above the page holds the rest
            .pt(px(76. - LIP))
            .pb(px(56.))
            .px(px(24.))
            .bg(gpui::linear_gradient(
                180.,
                gpui::linear_color_stop(wp.surface, 0.),
                gpui::linear_color_stop(wp.ink, 1.),
            ))
            // the warm light from above (radial, 12 % gold)
            .child(
                div()
                    .absolute()
                    .top(px(-120.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(
                        gpui::img("frame/fx/wings-halo.png")
                            .size(px(420.))
                            .opacity(0.35),
                    ),
            )
            .child(feather_field(DrawnTone::Gold, false))
            .child(horizon)
            .child(
                div()
                    .relative()
                    .mb(px(8.))
                    .child(halo())
                    .child(
                        div()
                            .rounded(crate::ui::frame::server_radius(60.))
                            .shadow(vec![shadow(
                                gpui::black().opacity(0.4),
                                12.,
                                28.,
                                0.,
                                false,
                            )])
                            .child(crate::ui::frame::server_icon(icon_url.clone(), &name, 60.)),
                    )
                    .when(level > 0, |d| {
                        d.child(
                            hrow()
                                .absolute()
                                .bottom(px(-8.))
                                .when(rtl, |d| d.left(px(-10.)))
                                .when(!rtl, |d| d.right(px(-10.)))
                                .items_center()
                                .gap(px(2.))
                                .pt(px(2.))
                                .pb(px(2.))
                                .pl(px(if rtl { 8. } else { 6. }))
                                .pr(px(if rtl { 6. } else { 8. }))
                                .rounded_full()
                                .bg(wings_gradient())
                                .shadow(vec![shadow(
                                    gpui::black().opacity(0.35),
                                    4.,
                                    12.,
                                    0.,
                                    false,
                                )])
                                .text_size(px(12.))
                                .font_weight(FontWeight::EXTRA_BOLD)
                                .text_color(deep)
                                .child(plain_feather(14., deep))
                                .child(billing::digits(level as u64)),
                        )
                    }),
            )
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.fg_primary.opacity(0.92))
                    .child(crate::ui::dir_text::auto_line(name.clone())),
            )
            .child(
                div()
                    .mt(px(6.))
                    .max_w(px(620.))
                    .text_center()
                    // 52 px needs a wide window: long words broke in two
                    .text_size(px((crate::ui::screens::width() / 11.).clamp(32., 52.)))
                    .line_height(gpui::relative(1.1))
                    .font_weight(FontWeight::BLACK)
                    .text_color(p.fg_primary)
                    .child(crate::ui::dir_text::says(t(
                        "Give this server Wings, unlock perks for everyone",
                    ))),
            )
            .when(level > 0, |d| {
                d.child(
                    div()
                        .text_size(px(14.))
                        .text_color(p.fg_primary.opacity(0.82))
                        .child(crate::ui::dir_text::says_line(tf(
                            "Level {0} unlocked for everyone here",
                            &[n(level as i64)],
                        ))),
                )
            })
            .child(
                hrow()
                    .flex_wrap()
                    .justify_center()
                    .gap(px(10.))
                    .relative()
                    .mt(px(14.))
                    .mb(px(if mine_here > 0 { 6. } else { 26. }))
                    .child(give_cta)
                    .children(plus_cta)
                    .children((self.flight > 0).then(|| feather_flight(self.flight))),
            )
            .children(take_back)
            .child(track)
            .child(tally);

        // ========================================================= content
        let mut content = v_flex()
            .w_full()
            .max_w(px(1120.))
            .mx_auto()
            .gap(px(56.))
            .pt(px(8.))
            .px(px(24.))
            .pb(px(120.));
        if let Some(e) = self.error.clone() {
            content = content.child(error_line(&p, e, None));
        }
        if load_failed {
            let me = me.clone();
            content = content.child(error_line(
                &p,
                t("Wings for this server couldn't be loaded.").into_owned(),
                Some(
                    div()
                        .id("wings-retry")
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(gold)
                        .cursor_pointer()
                        .child(t("Try again").into_owned())
                        .on_click(move |_, _, cx| {
                            let _ = me.update(cx, |v, cx| {
                                v.load(cx);
                                let st = v.state.clone();
                                if billing::plans(cx).is_none() {
                                    billing::refresh(&st, cx);
                                }
                            });
                        })
                        .into_any_element(),
                ),
            ));
        }

        // ---------------------------------------------------------- levels
        let free_emoji = plans.as_ref().map(|p| p.free_server_emoji).unwrap_or(50);
        let emoji_is_perk = levels.iter().any(|l| l.server_emoji > free_emoji);
        let free_sounds = plans
            .as_ref()
            .map(|p| p.free_soundboard_sounds)
            .filter(|n| *n > 0)
            .unwrap_or(8);
        let mut free_line = hrow()
            .w_full()
            .flex_wrap()
            .items_center()
            .gap_x(px(12.))
            .gap_y(px(4.))
            .mt(px(4.))
            .text_size(px(12.))
            .text_color(p.fg_muted)
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.fg_secondary)
                    .child(t("Without Feathers").into_owned()),
            );
        if emoji_is_perk {
            free_line = free_line.child(crate::ui::dir_text::says_line(format!(
                "{} {}",
                billing::digits(free_emoji as u64),
                t("Emoji")
            )));
        }
        free_line = free_line.child(crate::ui::dir_text::says_line(format!(
            "{} {}",
            billing::digits(free_sounds as u64),
            tf(
                "{0, plural, one {Sound} other {Sounds}}",
                &[n(free_sounds as i64)]
            )
        )));
        if let Some(pl) = &plans {
            free_line = free_line
                .child(crate::ui::dir_text::says_line(billing::format_megabytes(
                    pl.free.attachments,
                )))
                .child(crate::ui::dir_text::says_line(stream(
                    pl.free.video_resolution,
                    pl.free.video_framerate,
                )));
        }
        let mut cards = hrow().w_full().items_stretch().gap(px(14.));
        for entry in &levels {
            let unlocked = level >= entry.level;
            let mut perks: Vec<(&str, String, String, bool)> = vec![];
            if emoji_is_perk {
                perks.push((
                    "smiley",
                    billing::digits(entry.server_emoji as u64),
                    t("Emoji").into_owned(),
                    false,
                ));
            }
            perks.push((
                "music-note",
                billing::digits(sounds(entry) as u64),
                tf(
                    "{0, plural, one {Sound} other {Sounds}}",
                    &[n(sounds(entry) as i64)],
                ),
                false,
            ));
            perks.push((
                "upload-simple",
                billing::format_megabytes(entry.attachments),
                t("Uploads").into_owned(),
                false,
            ));
            perks.push((
                "monitor-arrow-up",
                stream(entry.video_resolution, entry.video_framerate),
                t("Screen share").into_owned(),
                false,
            ));
            perks.push((
                "speaker-high",
                kbps(entry.voice_bitrate),
                t("Voice quality").into_owned(),
                false,
            ));
            perks.push((
                "link",
                if entry.vanity_invite {
                    "zrzur.cc".into()
                } else {
                    "\u{2013}".into()
                },
                t("Invite link").into_owned(),
                !entry.vanity_invite,
            ));
            let mut list = v_flex().gap(px(12.)).px(px(20.)).pt(px(4.)).pb(px(22.));
            for (glyph, value, label, off) in perks {
                list = list.child(
                    hrow()
                        .items_center()
                        .gap(px(12.))
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .text_color(p.fg_secondary)
                        .when(off, |d| d.opacity(0.4))
                        .child(div().flex_none().child(icon(glyph, 20., p.fg_secondary)))
                        .child(
                            hrow()
                                .min_w_0()
                                .gap(px(4.))
                                .child(
                                    div()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(p.fg_primary)
                                        .child(crate::ui::dir_text::says_line(value)),
                                )
                                .child(label),
                        ),
                );
            }
            let head = v_flex()
                .items_on_start()
                .gap(px(4.))
                .pt(px(20.))
                .px(px(20.))
                .pb(px(18.))
                .mb(px(14.))
                .border_b_1()
                .border_color(wp.line)
                .child(
                    div()
                        .h(px(40.))
                        .mb(px(12.))
                        .flex()
                        .items_end()
                        .child(feather_fan(
                            entry.level,
                            34.,
                            6.,
                            [(-10., 8.), (-16., 14.)],
                            unlocked,
                            (3., 6., 0.5),
                        )),
                )
                .child(
                    hrow()
                        .w_full()
                        .min_w_0()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(20.))
                                .font_weight(FontWeight::EXTRA_BOLD)
                                .text_color(p.fg_primary)
                                .child(crate::ui::dir_text::says_line(tf(
                                    "Level {0}",
                                    &[n(entry.level as i64)],
                                ))),
                        )
                        .child(
                            hrow()
                                .flex_none()
                                .items_center()
                                .gap(px(5.))
                                .px(px(10.))
                                .py(px(4.))
                                .rounded(px(8.))
                                .bg(wp.surface_hi)
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.fg_secondary)
                                .child(feather_icon(
                                    12.,
                                    FeatherTone::Plain,
                                    p.fg_muted,
                                    p.fg_muted,
                                ))
                                .child(crate::ui::dir_text::says(t_args(
                                    "{feathers, plural, one {# Feather} other {# Feathers}}",
                                    &[("feathers", n(entry.supercharges as i64))],
                                ))),
                        ),
                )
                .when(!unlocked, |d| {
                    d.child(
                        div()
                            .text_size(px(13.))
                            .line_height(px(16.))
                            .text_color(p.fg_muted)
                            .child(crate::ui::dir_text::says_line(tf(
                                "{0} more to unlock",
                                &[n(entry.supercharges.saturating_sub(level_count) as i64)],
                            ))),
                    )
                });
            cards = cards.child(
                wp.boxed(v_flex(), 16.)
                    .flex_1()
                    .flex_basis(px(0.))
                    .min_w_0()
                    .overflow_hidden()
                    .child(head)
                    .child(list),
            );
        }
        content = content.child(
            v_flex()
                .gap(px(20.))
                .child(section_head(
                    &p,
                    t("Levels").into_owned(),
                    Some(
                        t("Every Wing counts. Each level brings more for everyone in the server.")
                            .into_owned(),
                    ),
                ))
                .child(free_line)
                .child(cards),
        );

        // ------------------------------------------------------ server tag
        let catalog = self
            .perks
            .as_ref()
            .map(|p| p.catalog.clone())
            .unwrap_or_else(tags::default_perks);
        let tag_wings = catalog
            .iter()
            .find(|c| c.id == tags::PERK_SERVER_TAG)
            .map(|c| c.wings)
            .unwrap_or(1.);
        let tag_on = self
            .perks
            .as_ref()
            .is_some_and(|p| p.active.iter().any(|a| a == tags::PERK_SERVER_TAG));
        let tag_free = self
            .perks
            .as_ref()
            .is_some_and(|p| p.wings.free >= tag_wings);
        let can_turn_on = tag_free && can_manage;
        let look = crate::ui::settings::server::server_tag::Look {
            tag: "ZRZ".into(),
            badge: "shield".into(),
            colour: "#e0195f".into(),
        };
        // `ServerTag` at twice its size (the web scales the pill by 2)
        let big_tag = gpui_component::h_flex() // ltr-ok: the tag reads left to right, as the pill
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(px(40.))
            .pl(px(8.))
            .pr(px(14.))
            .rounded(px(12.))
            .bg(p.fg_primary.opacity(0.08))
            .text_size(px(24.))
            .line_height(px(24.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.fg_primary)
            .child(crate::ui::settings::server::server_tag::badge(
                &look.badge,
                Some(&look.colour),
                32.,
            ))
            .child(look.tag.clone());
        let badge_row = |names: &[&str]| {
            let mut row = hrow().w_full().justify_between();
            for b in names {
                row = row.child(crate::ui::settings::server::server_tag::badge(b, None, 32.));
            }
            row
        };
        let chip = hrow()
            .flex_none()
            .items_center()
            .gap(px(5.))
            .px(px(10.))
            .py(px(4.))
            .rounded_full()
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
            .map(|d| {
                if tag_on {
                    d.bg(wings_gradient())
                        .text_color(deep)
                        .child(plain_feather(14., deep))
                } else {
                    d.bg(p.fg_primary.opacity(0.06))
                        .border_1()
                        .border_color(wp.line_strong)
                        .text_color(p.fg_primary)
                        .child(plain_feather(14., p.fg_primary))
                }
            })
            .child(if tag_on {
                t("On").into_owned()
            } else if tag_wings > 0. {
                tf(
                    "{0, plural, one {# Wing} other {# Wings}}",
                    &[n(tag_wings as i64)],
                )
            } else {
                t("Free").into_owned()
            });
        let tag_button = (self.perks.is_some() && !tag_on).then(|| {
            let me = me.clone();
            let off = if can_turn_on { pending } else { give_off };
            hrow()
                .id(if can_turn_on {
                    "server-tag-turn-on"
                } else {
                    "server-tag-give"
                })
                .w_full()
                .h(px(40.))
                .items_center()
                .justify_center()
                .gap(px(8.))
                .rounded(px(8.))
                .border_1()
                .border_color(wp.line_strong)
                .bg(gold)
                .text_size(px(14.))
                .font_weight(FontWeight::BOLD)
                .text_color(deep)
                .when(off, |d| d.opacity(0.55))
                .when(!off, |d| d.cursor_pointer().hover(|d| d.opacity(0.94)))
                .when(!can_turn_on, |d| d.child(plain_feather(16., deep)))
                .child(
                    if can_turn_on {
                        t("Turn on")
                    } else {
                        t("Give a Wing")
                    }
                    .into_owned(),
                )
                .when(!off, |d| {
                    d.on_click(move |_, window, cx| {
                        let _ = me.update(cx, |v, cx| {
                            if can_turn_on {
                                v.turn_on_tag(window, cx)
                            } else {
                                v.press_give(window, cx)
                            }
                        });
                    })
                })
        });
        let look_side = div()
            .flex_none()
            .w(relative(0.4))
            .min_w(px(200.))
            .min_h(px(150.))
            .p(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .bg(wp.ink.opacity(0.55))
            .when(rtl, |d| d.border_l_1())
            .when(!rtl, |d| d.border_r_1())
            .border_color(wp.line)
            .child(big_tag);
        content = content.child(
            v_flex()
                .gap(px(20.))
                .child(section_head(
                    &p,
                    t("Server tag").into_owned(),
                    Some(
                        t("Members wear the server's tag after their name, everywhere on Zrzur.")
                            .into_owned(),
                    ),
                ))
                .child(
                    wp.boxed(hrow(), 18.)
                        .w_full()
                        .items_stretch()
                        .overflow_hidden()
                        .child(look_side)
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .justify_center()
                                .gap(px(16.))
                                .px(px(24.))
                                .py(px(22.))
                                .child(
                                    v_flex()
                                        .gap(px(12.))
                                        .child(badge_row(&TAG_SAMPLE_BADGES[..8]))
                                        .child(badge_row(&TAG_SAMPLE_BADGES[8..])),
                                )
                                .child(
                                    hrow()
                                        .flex_wrap()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(10.))
                                        .text_size(px(13.))
                                        .text_color(p.fg_secondary)
                                        .child(crate::ui::dir_text::says_line(tf(
                                            "{0} badges to choose from, all free.",
                                            &[n(tags::server_tag_badges_all().len() as i64)],
                                        )))
                                        .child(chip),
                                )
                                .children(tag_button),
                        ),
                ),
        );

        // --------------------------------------------------------- compare
        let line = wp.line;
        let next_level_no = next.as_ref().map(|nx| nx.level);
        let here = level;
        // one cell; the next level's column wears a gold frame, round at its
        // top and bottom (qa27: one border colour per box in GPUI, so the
        // row line inside the frame is drawn as a child, not the gold border)
        let cell = |next_col: bool, first: bool, last_row: bool, head: bool| {
            div()
                .relative()
                .flex_1()
                .min_w(px(96.))
                .px(px(16.))
                .py(px(14.))
                .when(head, |d| d.pt(px(26.)))
                .flex()
                .flex_col()
                .justify_end()
                .when(!first, |d| d.items_center())
                .when(!last_row && !next_col, |d| {
                    d.border_b_1().border_color(line)
                })
                // the content keeps the other cells' baseline: their 1 px
                // row line, or the frame's 2 px bottom in the last row
                .when(!last_row && next_col, |d| {
                    d.pb(px(15.)).child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .h(px(1.))
                            .bg(line),
                    )
                })
                .when(last_row && next_col, |d| d.pb(px(12.)))
                .when(next_col, |d| {
                    d.border_l_2()
                        .border_r_2()
                        .border_color(gold)
                        .bg(Hsla::from(gpui::rgba(0xFFD66B08)))
                        .when(head, |d| d.border_t_2().rounded_t(px(12.)))
                        .when(last_row, |d| d.border_b_2().rounded_b(px(12.)))
                })
        };
        // rows stretch their cells, so every row line runs straight
        let mut head = hrow()
            .items_stretch()
            .text_size(px(14.))
            .child(
                cell(false, true, false, true)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.fg_secondary)
                    .child(t("Perks").into_owned()),
            )
            .child(
                cell(false, false, false, true).child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(p.fg_primary)
                        .child(crate::ui::dir_text::says_line(
                            t("Without Wings").into_owned(),
                        )),
                ),
            );
        for entry in &levels {
            let is_next = next_level_no == Some(entry.level);
            head = head.child(
                cell(is_next, false, false, true)
                    .relative()
                    .when(is_next, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(px(6.))
                                .left_0()
                                .right_0()
                                .flex()
                                .justify_center()
                                .child(
                                    div()
                                        .px(px(8.))
                                        .py(px(1.))
                                        .rounded_full()
                                        .bg(wings_gradient())
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::EXTRA_BOLD)
                                        .text_color(deep)
                                        .child(t("Next").into_owned()),
                                ),
                        )
                    })
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .text_color(if here == entry.level {
                                wp.gold_text
                            } else {
                                p.fg_primary
                            })
                            .child(crate::ui::dir_text::says_line(tf(
                                "Level {0}",
                                &[n(entry.level as i64)],
                            ))),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.fg_muted)
                            .child(crate::ui::dir_text::says(tf(
                                "{0, plural, one {# Wing} other {# Wings}}",
                                &[n(entry.supercharges as i64)],
                            ))),
                    ),
            );
        }
        let mut table = v_flex().w_full().child(head);
        let free_attach = plans
            .as_ref()
            .map(|p| billing::format_megabytes(p.free.attachments))
            .unwrap_or_else(|| "\u{2013}".into());
        let free_stream = plans
            .as_ref()
            .map(|p| stream(p.free.video_resolution, p.free.video_framerate))
            .unwrap_or_else(|| "\u{2013}".into());
        type Cell = Box<dyn Fn(&v0::SuperchargeLevelInfo) -> Option<String>>;
        let mut rows: Vec<(String, Option<String>, Cell)> = vec![];
        if emoji_is_perk {
            rows.push((
                t("Emoji").into_owned(),
                Some(billing::digits(free_emoji as u64)),
                Box::new(|e| Some(billing::digits(e.server_emoji as u64))),
            ));
        }
        rows.push((
            t("Sounds").into_owned(),
            Some(billing::digits(free_sounds as u64)),
            Box::new(|e| Some(billing::digits(sounds(e) as u64))),
        ));
        rows.push((
            t("Uploads").into_owned(),
            Some(free_attach),
            Box::new(|e| Some(billing::format_megabytes(e.attachments))),
        ));
        rows.push((
            t("Screen share").into_owned(),
            Some(free_stream),
            Box::new(|e| Some(stream(e.video_resolution, e.video_framerate))),
        ));
        rows.push((
            t("Voice quality").into_owned(),
            Some(kbps(BASE_VOICE_BITRATE)),
            Box::new(|e| Some(kbps(e.voice_bitrate))),
        ));
        // `None`: a check when the level has it, a dash when not
        rows.push((
            t("Custom invite link").into_owned(),
            None,
            Box::new(|e| e.vanity_invite.then(String::new)),
        ));
        let count_rows = rows.len();
        for (i, (label, free, of)) in rows.into_iter().enumerate() {
            let last = i + 1 == count_rows;
            let dash = || {
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.fg_muted)
                    .child("\u{2013}")
                    .into_any_element()
            };
            let mut r = hrow()
                .items_stretch()
                .text_size(px(14.))
                .child(
                    cell(false, true, last, false)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.fg_secondary)
                        .child(label),
                )
                .child(
                    cell(false, false, last, false)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.fg_muted)
                        .child(match free {
                            // "25 MB", "128 kbps" read left to right in Arabic too
                            Some(s) => div()
                                .child(crate::ui::dir_text::says_line(s))
                                .into_any_element(),
                            None => dash(),
                        }),
                );
            for entry in &levels {
                let is_next = next_level_no == Some(entry.level);
                let value: AnyElement = match of(entry) {
                    Some(s) if !s.is_empty() => div()
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.fg_primary)
                        .child(crate::ui::dir_text::says_line(s))
                        .into_any_element(),
                    Some(_) => icon("check", 18., p.fg_primary),
                    None => dash(),
                };
                r = r.child(cell(is_next, false, last, false).child(value));
            }
            table = table.child(r);
        }
        content = content.child(
            v_flex()
                .gap(px(20.))
                .child(section_head(&p, t("Compare levels").into_owned(), None))
                .child(
                    div()
                        .w_full()
                        .rounded(px(18.))
                        .border_1()
                        .border_color(wp.line)
                        .bg(wp.box_bg)
                        .shadow(wp.shadow())
                        .overflow_hidden()
                        .child(table),
                ),
        );

        // --------------------------------------------------------- reasons
        let reason = |glyph: Option<&str>, text: String| {
            wp.boxed(v_flex(), 12.)
                .flex_1()
                .flex_basis(px(0.))
                .min_w(px(200.))
                .min_h(px(150.))
                .items_center()
                .justify_center()
                .gap(px(14.))
                .px(px(22.))
                .py(px(26.))
                .text_size(px(14.))
                .line_height(px(20.))
                .text_color(p.fg_secondary)
                // the icon alone, in gold, a little larger: no ring or tile
                .child(match glyph {
                    Some(g) => icon(g, 32., gold),
                    None => plain_feather(32., gold),
                })
                .child(div().text_center().child(crate::ui::dir_text::says(text)))
        };
        content = content.child(
            v_flex()
                .gap(px(20.))
                .child(section_head(&p, t("Why give Wings").into_owned(), None))
                .child(
                    hrow()
                        .w_full()
                        .flex_wrap()
                        .items_stretch()
                        .gap(px(16.))
                        .child(reason(
                            Some("users-three"),
                            t("Everyone in the server gets the perks, not only you.").into_owned(),
                        ))
                        .child(reason(
                            None,
                            t("Your name shows on this page among those who gave.").into_owned(),
                        ))
                        .child(reason(
                            Some("arrows-clockwise"),
                            t("Take a Wing back and give it elsewhere any time.").into_owned(),
                        ))
                        .child(reason(
                            Some("gift"),
                            t("Zrzur Plus comes with a free Wing.").into_owned(),
                        )),
                ),
        );

        // ---------------------------------------------------------- givers
        if let Some(info) = self.info.as_ref().filter(|i| !i.superchargers.is_empty()) {
            let s = self.state.read(cx);
            let mut people = hrow().w_full().flex_wrap().justify_center().gap(px(10.));
            for entry in &info.superchargers {
                let known = s.store.user(&entry.user_id).is_some();
                let who = crate::ui::people::name_in(&s.store, &entry.user_id, None);
                let uid = entry.user_id.clone();
                let st = self.state.clone();
                let hi = wp.surface_hi;
                people = people.child(
                    wp.boxed(hrow(), 12.)
                        .id(SharedString::from(format!("giver-{}", entry.user_id)))
                        .w(px(260.))
                        .items_center()
                        .gap(px(12.))
                        .py(px(10.))
                        .when(rtl, |d| d.pr(px(10.)).pl(px(14.)))
                        .when(!rtl, |d| d.pl(px(10.)).pr(px(14.)))
                        .when(known, |d| d.cursor_pointer().hover(move |d| d.bg(hi)))
                        .child(crate::ui::avatar::avatar(
                            crate::ui::avatar::user_avatar(s, &entry.user_id, None),
                            40.,
                            &p,
                            None,
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(14.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.fg_primary)
                                .child(crate::ui::dir_text::name_one(who)),
                        )
                        .child(
                            hrow()
                                .flex_none()
                                .items_center()
                                .gap(px(4.))
                                .text_size(px(13.))
                                .font_weight(FontWeight::EXTRA_BOLD)
                                .text_color(wp.gold_text)
                                .child(plain_feather(12., wp.gold_text))
                                .child(billing::digits(entry.count as u64)),
                        )
                        .when(known, |d| {
                            d.on_click(move |_, window, cx| {
                                crate::ui::profile::open(window, cx, &st, &uid, None);
                            })
                        }),
                );
            }
            content = content.child(
                v_flex()
                    .gap(px(20.))
                    .child(section_head(&p, t("Gave Wings").into_owned(), None))
                    .child(people),
            );
        }

        // ------------------------------------------------------------- faq
        let qa = [
            (
                "What is a Wing?",
                "A Wing is a monthly gift to a server or a team. The more Wings a server has, the higher its level, and everyone in it gets that level's perks.",
            ),
            (
                "How do I give one?",
                "Press Give a Wing on this page. A free Wing from Zrzur Plus goes here at once; otherwise you buy one for this server.",
            ),
            (
                "Can I give more than one?",
                "Yes. Every Wing you give counts towards the level.",
            ),
            (
                "Can I take a Wing back?",
                "Yes. Take it back on this page, then give it to another server or a team.",
            ),
            (
                "What is the server tag, and how is it different from levels?",
                "The server's owner turns the tag on in the server's settings. It uses one Wing of its own and every badge comes with it, free; the level counts the other Wings.",
            ),
            (
                "What happens when I cancel?",
                "A bought Wing stays until the end of the month you paid for, then leaves the server. Cancel any time in Settings, Subscriptions.",
            ),
        ];
        let mut faq = v_flex().w_full().max_w(px(860.)).mx_auto().gap(px(8.));
        for (i, (q, a)) in qa.iter().enumerate() {
            let open = self.faq[i];
            faq = faq.child(
                v_flex()
                    .rounded(px(14.))
                    .border_1()
                    .border_color(if open { wp.line_strong } else { wp.line })
                    .bg(wp.box_bg)
                    .shadow(wp.shadow())
                    .child(
                        hrow()
                            .id(SharedString::from(format!("faq-{i}")))
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap(px(12.))
                            .px(px(18.))
                            .py(px(14.))
                            .cursor_pointer()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.fg_primary)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(crate::ui::dir_text::says(t(q))),
                            )
                            .child(div().flex_none().child(icon(
                                if open { "caret-up" } else { "caret-down" },
                                16.,
                                p.fg_muted,
                            )))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.faq[i] = !this.faq[i];
                                cx.notify();
                            })),
                    )
                    .when(open, |d| {
                        d.child(
                            div()
                                .px(px(18.))
                                .pb(px(16.))
                                .text_size(px(14.))
                                .line_height(px(22.))
                                .text_color(p.fg_secondary)
                                .child(crate::ui::dir_text::says(t(a))),
                        )
                    }),
            );
        }
        content = content.child(
            v_flex()
                .gap(px(20.))
                .child(section_head(
                    &p,
                    t("Questions about Wings").into_owned(),
                    None,
                ))
                .child(faq),
        );

        // ===================================================== the page
        let radius = frame::dialog_radius();
        let inner = crate::ui::kit::shape::inner_of(radius, 1.);
        let height = (f32::from(window.viewport_size().height) - 80.).max(320.);
        let scroller = div()
            .id("server-wings-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(v_flex().w_full().child(hero).child(content));

        // `Close`: always in reach, above the page as it scrolls
        let close = div()
            .id("server-wings-close")
            .absolute()
            .top(px(16.))
            .when(rtl, |d| d.left(px(16.)))
            .when(!rtl, |d| d.right(px(16.)))
            .size(px(40.))
            .flex()
            .items_center()
            .justify_center()
            // the bare X every window has; a surface only under the pointer
            .rounded(px(12.))
            .cursor_pointer()
            .hover(|d| d.bg(crate::ui::frame::tok::current().fg_primary.opacity(0.06)))
            .on_click(|_, window, cx| window.close_dialog(cx))
            .child(icon("x", 20., p.fg_primary));

        // `Sticky`: the server and the button, always at hand at the bottom
        let sticky_btn = {
            let me = me.clone();
            give_button("server-wings-sticky", 42., give_off)
                .child(plain_feather(16., deep))
                .child(t("Give a Wing").into_owned())
                .when(!give_off, |d| {
                    d.on_click(move |_, window, cx| {
                        let _ = me.update(cx, |v, cx| v.press_give(window, cx));
                    })
                })
        };
        let sticky = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(16.))
            .px(px(12.))
            .flex()
            .justify_center()
            .child(
                wp.boxed(hrow(), 16.)
                    .max_w_full()
                    .items_center()
                    .gap(px(12.))
                    .py(px(8.))
                    .when(rtl, |d| d.pr(px(12.)).pl(px(8.)))
                    .when(!rtl, |d| d.pl(px(12.)).pr(px(8.)))
                    .child(crate::ui::frame::server_icon(icon_url.clone(), &name, 28.))
                    .child(
                        div()
                            .max_w(px(420.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(14.))
                            .font_weight(FontWeight::BOLD)
                            .min_w_0()
                            .text_color(p.fg_primary)
                            .child(crate::ui::dir_text::name_one(&name)),
                    )
                    .child(sticky_btn),
            );

        let mut page = v_flex()
            .id("server-wings-page")
            .role(gpui::Role::Dialog)
            .aria_label(tf(
                "Wings for {0}",
                &[arg(crate::ui::pages::applications::isolate(&name))],
            ))
            .relative()
            .w_full()
            .h(px(height))
            .rounded(px(inner))
            .bg(wp.ink)
            .text_color(p.fg_primary)
            .when(rtl, |d| d.text_right())
            // GPUI clips to rectangles only: a lip in the hero's top colour
            // keeps the page's top corners round while the hero scrolls
            .child(
                div()
                    .flex_none()
                    .h(px(LIP))
                    .rounded_t(px(inner))
                    .bg(wp.surface),
            )
            .child(scroller)
            .child(close)
            .child(sticky);

        // ------------------------------------- the payment window (sheet)
        if self.sheet {
            let mut sheet = v_flex()
                .id("server-wings-checkout")
                .occlude()
                .w(px(480.))
                .max_w_full()
                .max_h_full()
                .overflow_y_scroll()
                .gap(px(14.))
                .p(px(22.))
                .rounded(px(26.))
                .border_1()
                .border_color(gold.opacity(0.45))
                .bg(wp.surface)
                .shadow(vec![shadow(
                    gpui::black().opacity(0.6),
                    40.,
                    90.,
                    0.,
                    false,
                )])
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    hrow()
                        .items_center()
                        .gap(px(12.))
                        .pb(px(14.))
                        .border_b_1()
                        .border_color(wp.line)
                        .child(crate::ui::frame::server_icon(icon_url.clone(), &name, 44.))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(18.))
                                        .font_weight(FontWeight::EXTRA_BOLD)
                                        .text_color(p.fg_primary)
                                        .child(t("Give a Wing").into_owned()),
                                )
                                .child(
                                    div()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .text_size(px(13.))
                                        .text_color(p.fg_muted)
                                        .child(crate::ui::dir_text::name_one(&name)),
                                ),
                        )
                        .child(
                            div()
                                .id("wings-sheet-close")
                                .flex_none()
                                .size(px(34.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(10.))
                                .cursor_pointer()
                                .hover(|d| {
                                    d.bg(crate::ui::frame::tok::current().fg_primary.opacity(0.06))
                                })
                                .child(icon("x", 18., p.fg_secondary))
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.sheet = false;
                                    cx.notify();
                                })),
                        ),
                );
            if let Some(e) = self.error.clone() {
                sheet = sheet.child(error_line(&p, e, None));
            }
            if unplaced.is_empty() && !store {
                // the store is closed: no dead button, no price, one calm line
                sheet = sheet.child(
                    div()
                        .text_center()
                        .text_size(px(12.))
                        .text_color(p.fg_muted)
                        .child(crate::ui::dir_text::says(t(
                            "Feathers come with Zrzur Plus, which opens soon.",
                        ))),
                );
            } else {
                if unplaced.is_empty() && billing::checkout_available(cx) {
                    sheet = sheet.child(pay_picker(
                        &p,
                        &self.pay,
                        pending,
                        false,
                        cx,
                        |v: &mut Self| &mut v.pay,
                    ));
                }
                let checkout_open = billing::checkout_available(cx);
                let blocked = pending
                    || (unplaced.is_empty()
                        && (!checkout_open || plans.is_none() || !self.pay.consent));
                let me = me.clone();
                let mut btn = give_button("wings-give", 50., blocked)
                    .w_full()
                    .child(plain_feather(18., deep));
                btn = if unplaced.is_empty() {
                    btn.child(t("Give a Wing").into_owned())
                        .child(div().w(px(1.)).h(px(20.)).bg(p.fg_primary.opacity(0.45)))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::BOLD)
                                .opacity(0.95)
                                .child(crate::ui::dir_text::says_line(tf(
                                    "{0}/month",
                                    &[arg(price.clone())],
                                ))),
                        )
                } else {
                    btn.child(
                        if free_wing {
                            t("Give your free Wing")
                        } else {
                            t("Give your Wing")
                        }
                        .into_owned(),
                    )
                };
                sheet = sheet.child(btn.when(!blocked, |d| {
                    d.on_click(move |_, window, cx| {
                        let _ = me.update(cx, |v, cx| v.give(window, cx));
                    })
                }));
                if buying && plans.is_some() && !checkout_open {
                    sheet = sheet.child(
                        div()
                            .text_center()
                            .text_size(px(13.))
                            .text_color(p.fg_primary)
                            .child(crate::ui::dir_text::says(t("Purchases aren't open yet."))),
                    );
                }
                if buying && plans.is_some() {
                    sheet = sheet.child(
                        v_flex()
                            .items_center()
                            .text_center()
                            .text_size(px(12.))
                            .text_color(p.fg_muted)
                            .child(crate::ui::dir_text::says(tf(
                                "{0} a month, renews automatically until you cancel. Cancel any time in Settings, Subscriptions.",
                                &[arg(price.clone())],
                            )))
                            .child(billing::vat_note(&p)),
                    );
                }
            }
            // (lane motion) `zPopIn .28s` (0.2, 0.8, 0.2, 1): rises 6 px and fades in (scale .96 waits for K29)
            let sheet = crate::ui::kit::presence::css_once(
                sheet,
                "wings-sheet-pop",
                280,
                crate::ui::kit::presence::Curve::Micro,
                |d, t| d.opacity(t.clamp(0., 1.)).relative().top(px(6. * (1. - t))),
            );
            page = page.child(
                div()
                    .id("server-wings-sheet-layer")
                    .occlude()
                    .absolute()
                    .inset_0()
                    .rounded(px(inner))
                    .bg(Hsla::from(gpui::rgba(0x060402A8)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(px(16.))
                    .py(px(24.))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.sheet = false;
                        cx.notify();
                    }))
                    .child(sheet),
            );
        }
        page
    }
}

// ============================================================== team

pub struct SuperchargeTeam {
    state: Entity<AppState>,
    team_id: String,
    team: Value,
    perks: Option<teams::TeamPerks>,
    pending: bool,
    error: Option<String>,
    pay: PayChoice,
    /// one order key per Wing bought (`plus::settle_key`)
    key: String,
}

impl SuperchargeTeam {
    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        let id = self.team_id.clone();
        let api2 = api.clone();
        let id2 = id.clone();
        let need_team = self.team.is_null();
        cx.spawn(async move |this, cx| {
            let team = if need_team {
                crate::runtime::run(async move { api2.team_get(&id2).await })
                    .await
                    .ok()
                    .and_then(|r| r.ok())
            } else {
                None
            };
            let perks = crate::runtime::run(async move { api.team_perks(&id).await }).await;
            let _ = this.update(cx, |v, cx| {
                if let Some(t) = team {
                    v.team = t;
                }
                v.perks = Some(match perks {
                    Ok(Ok(p)) => teams::read_team_perks(&p),
                    // an older server: what the team itself says
                    _ => teams::read_team_perks(&serde_json::json!({
                        "level": v.team.get("level").cloned().unwrap_or(Value::from(0)),
                        "wings": v.team.get("wings").cloned().unwrap_or(Value::from(0)),
                    })),
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn mine(cx: &App) -> Vec<v0::Supercharge> {
        billing::overview(cx)
            .map(|o| o.supercharges)
            .unwrap_or_default()
    }

    /// `give`: a free Wing, else one of yours from elsewhere, moves here.
    fn give(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mine = Self::mine(cx);
        let wing = mine
            .iter()
            .find(|s| s.server_id.is_none() && s.team_id.is_none())
            .or_else(|| {
                mine.iter().find(|s| {
                    (s.server_id.is_some() || s.team_id.is_some())
                        && s.team_id.as_deref() != Some(&self.team_id)
                })
            });
        let Some(wing) = wing.filter(|_| !self.pending) else {
            return;
        };
        let body = serde_json::json!({ "team": self.team_id, "supercharge": wing.id });
        self.call(window, cx, move |api| async move {
            api.billing_supercharge::<v0::BillingOverview>(&body)
                .await
                .map_err(api_err)
        });
    }

    fn take_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(wing) = Self::mine(cx)
            .into_iter()
            .find(|s| s.team_id.as_deref() == Some(&self.team_id))
            .filter(|_| !self.pending)
        else {
            return;
        };
        let id = wing.id.clone();
        self.call(window, cx, move |api| async move {
            api.billing_edit_supercharge::<v0::BillingOverview>(
                &id,
                &serde_json::json!({ "unplace": true }),
            )
            .await
            .map_err(api_err)
        });
    }

    fn call<Fut>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(zrzur_core::Api) -> Fut,
    ) where
        Fut: std::future::Future<Output = Result<v0::BillingOverview, BillErr>> + Send + 'static,
    {
        self.pending = true;
        self.error = None;
        cx.notify();
        bill_call(
            &self.state.clone(),
            window,
            cx,
            f,
            |this: &mut Self, r, _, cx| {
                this.pending = false;
                match r {
                    Ok(o) => {
                        store_overview(cx, o);
                        this.load(cx);
                    }
                    Err(e) => this.error = Some(describe(&e)),
                }
                cx.notify();
            },
        );
    }

    /// `buy`: none of yours to give; one is bought for this team.
    fn buy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        if !self.pay.consent && billing::checkout_available(cx) {
            self.error = Some(describe(&BillErr::kind("ConsentNeeded")));
            cx.notify();
            return;
        }
        self.pending = true;
        self.error = None;
        cx.notify();
        let product = v0::OrderProduct::Supercharge {
            server: String::new(),
            team: Some(self.team_id.clone()),
            quantity: None,
        };
        let provider = self.pay.method(cx);
        start_purchase(
            &self.state.clone(),
            window,
            cx,
            product,
            self.key.clone(),
            provider,
            self.pay.consent,
            |this: &mut Self, r, window, cx| {
                this.pending = false;
                settle_key(&mut this.key, &r);
                match r {
                    Ok(true) => window.close_dialog(cx),
                    Ok(false) => {
                        this.pay.consent = false;
                        this.load(cx);
                    }
                    Err(e) => this.error = Some(describe(&e)),
                }
                cx.notify();
            },
        );
    }

    fn dev(&mut self, cmd: &str, _arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "give" => self.give(window, cx),
            "buy" => self.buy(window, cx),
            "consent" => self.pay.consent = !self.pay.consent,
            _ => {}
        }
        cx.notify();
    }
}

/// `supercharge_team`: Wings for a team. `team` is the team as the caller
/// has it (JSON), or `Value::Null` to load it.
pub fn open_supercharge_team(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    team_id: &str,
    team: Value,
) -> Entity<SuperchargeTeam> {
    billing::ensure(state, cx);
    let view = cx.new(|cx| {
        cx.observe(state, |_, _, cx| cx.notify()).detach();
        let mut v = SuperchargeTeam {
            state: state.clone(),
            team_id: team_id.to_owned(),
            team,
            perks: None,
            pending: false,
            error: None,
            pay: PayChoice::default(),
            key: new_order_key(),
        };
        v.load(cx);
        v
    });
    super::dev_view(cx, &view, SuperchargeTeam::dev);
    frame::open(window, cx, Size::Md, false, view.clone());
    view
}

/// `useTeamPerkLines` (short): what a level unlocks, the lines that are on.
fn perk_shorts(l: &teams::PartialTeamLimits) -> String {
    use teams::LimitValue as L;
    let on = |v: Option<L>| match v {
        Some(L::Bool(b)) => b,
        Some(L::Num(n)) => n != 0.,
        None => false,
    };
    let num = |v: Option<L>, d: i64| match v {
        Some(L::Num(n)) => n as i64,
        _ => d,
    };
    let mut out = vec![];
    if on(l.banner) {
        out.push(t("Banner").into_owned());
    }
    if on(l.animated_logo) {
        out.push(t("Animated logo").into_owned());
    }
    out.push(tf(
        "{0, plural, one {# member} other {# members}}",
        &[n(num(l.members, 10))],
    ));
    out.push(t_args(
        "{cocaptains, plural, one {# co-captain} other {# co-captains}}",
        &[("cocaptains", n(num(l.cocaptains, 1)))],
    ));
    if on(l.featured) {
        out.push(t("Featured on Discover").into_owned());
    }
    out.join(&t(", "))
}

impl Render for SuperchargeTeam {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let tk = crate::ui::kit::tokens(cx);
        let name = self
            .team
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_owned();
        let perks = self.perks.clone();
        let levels = perks.as_ref().map(|p| p.levels.clone()).unwrap_or_default();
        let count = perks
            .as_ref()
            .map(|p| p.wings)
            .or_else(|| self.team.get("wings").and_then(|v| v.as_i64()))
            .unwrap_or(0);
        let level = perks
            .as_ref()
            .map(|p| p.level)
            .or_else(|| self.team.get("level").and_then(|v| v.as_i64()))
            .unwrap_or(0);
        let home = teams::level_from_home(perks.as_ref())
            .then(|| {
                self.team
                    .get("home")
                    .and_then(|h| h.get("name"))
                    .and_then(|v| v.as_str())
                    .map(str::to_owned)
            })
            .flatten();
        let next = perks
            .as_ref()
            .and_then(|p| teams::next_team_level(p).map(|l| (l.level, l.wings)));
        let progress = match next {
            Some((_, goal)) if goal > 0 => (count as f32 / goal as f32).min(1.),
            _ => 1.,
        };
        let single = levels.len() < 2;
        let mine = Self::mine(cx);
        let mine_here = mine
            .iter()
            .filter(|s| s.team_id.as_deref() == Some(&self.team_id))
            .count();
        let unplaced = mine
            .iter()
            .filter(|s| s.server_id.is_none() && s.team_id.is_none())
            .count();
        let elsewhere = mine
            .iter()
            .filter(|s| {
                (s.server_id.is_some() || s.team_id.is_some())
                    && s.team_id.as_deref() != Some(&self.team_id)
            })
            .count();
        let plans = billing::plans(cx);
        let price = plans
            .as_ref()
            .map(|p| billing::format_price(p.supercharge_price, &p.currency))
            .unwrap_or_default();
        let pending = self.pending;
        let colour_allowed = level >= 1;

        let headline = if single {
            if level > 0 {
                t("Team features on")
            } else {
                t("Team features off")
            }
            .into_owned()
        } else if level > 0 {
            tf("Team level {0}", &[n(level)])
        } else {
            t("No level yet").into_owned()
        };
        let mut sub = tf("{0, plural, one {# Wing} other {# Wings}}", &[n(count)]);
        sub.push_str(" \u{B7} ");
        sub.push_str(&match next {
            Some((lv, goal)) if !single => {
                tf("{0} more to level {1}", &[n((goal - count).max(0)), n(lv)])
            }
            Some((_, goal)) => tf(
                "{0, plural, one {# more turns them on} other {# more turn them on}}",
                &[n((goal - count).max(0))],
            ),
            None if single => t("everything is on").into_owned(),
            None => t("highest level reached").into_owned(),
        });

        let avatar = {
            let s = self.state.read(cx);
            crate::ui::team_page::crest::team_avatar(s, &self.team, 48., Some(colour_allowed))
        };
        let mut body = v_flex()
            .w_full()
            .gap(px(12.))
            .child(
                hrow().gap(px(12.)).child(avatar).child(
                    v_flex()
                        .gap(px(2.))
                        .child(
                            hrow()
                                .text_size(px(15.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.fg_primary)
                                .child(headline)
                                .when_some(home, |d, h| d.child(format!(" \u{B7} {h}"))),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(p.fg_secondary)
                                .child(sub),
                        ),
                ),
            )
            .child(
                div()
                    .from_start()
                    .h(px(6.))
                    .w_full()
                    .rounded_full()
                    .bg(p.fg_primary.opacity(0.08))
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(relative(progress))
                            .rounded_full()
                            .bg(tk.premium_fill),
                    ),
            );

        let hint = |text: String| {
            div()
                .text_size(px(13.))
                .line_height(px(20.))
                .text_color(p.fg_secondary)
                .child(crate::ui::dir_text::says(text))
        };
        if unplaced == 0 {
            if billing::billing_available(cx) {
                let checkout_open = billing::checkout_available(cx);
                let blocked = pending || !checkout_open || plans.is_none() || !self.pay.consent;
                let mut buy = v_flex()
                    .gap(px(10.))
                    .p(px(14.))
                    .rounded(px(10.))
                    .bg(super::frame::box_bg())
                    .border_1()
                    .border_color(super::frame::box_border()); // (lane sweep) real surface
                if checkout_open {
                    buy = buy.child(pay_picker(
                        &p,
                        &self.pay,
                        pending,
                        false,
                        cx,
                        |v: &mut Self| &mut v.pay,
                    ));
                }
                let me = cx.entity().downgrade();
                buy = buy.child(
                    crate::ui::settings::parts::button(
                        &p,
                        "team-wings-buy",
                        String::new(),
                        crate::ui::settings::parts::Variant::Filled,
                    )
                    // the price under the words where both don't fit
                    .h_auto()
                    .min_h(px(32.))
                    .py(px(6.))
                    .flex_wrap()
                    .justify_center()
                    .gap_x(px(8.))
                    .child(icon("feather", 16., gpui::white()))
                    .child(t("Buy a Wing for this team").into_owned())
                    .when(plans.is_some(), |d| {
                        d.child(div().opacity(0.85).font_weight(FontWeight::MEDIUM).child(
                            crate::ui::dir_text::says_line(tf("{0}/month", &[arg(price.clone())])),
                        ))
                    })
                    .when(blocked, |d| d.opacity(0.5).cursor_default())
                    .when(!blocked, |d| {
                        d.on_click(move |_, window, cx| {
                            let _ = me.update(cx, |v, cx| v.buy(window, cx));
                        })
                    }),
                );
                if plans.is_some() && !checkout_open {
                    buy = buy.child(hint(t("Purchases aren't open yet.").into_owned()));
                }
                if plans.is_some() {
                    buy = buy.child(
                        v_flex()
                            .child(hint(tf(
                                "{0} a month, renews automatically until you cancel. Cancel any time in Settings, Subscriptions.",
                                &[arg(price.clone())],
                            )))
                            .child(billing::vat_note(&p)),
                    );
                }
                if !billing::plus_active(cx) {
                    let st = self.state.clone();
                    buy = buy.child(
                        hrow()
                            .flex_wrap()
                            .gap(px(4.))
                            .child(hint(t("Zrzur Plus comes with a free Wing.").into_owned()))
                            .child(
                                div()
                                    .id("team-wings-plus")
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.accent)
                                    .cursor_pointer()
                                    .hover(|d| d.underline())
                                    .child(t("Get Plus").into_owned())
                                    .on_click(move |_, window, cx| {
                                        window.close_dialog(cx);
                                        st.update(cx, |s, cx| {
                                            s.open_settings(SettingsTarget::User("plus".into()), cx)
                                        });
                                    }),
                            ),
                    );
                }
                body = body.child(buy);
            } else {
                body = body.child(hint(
                    t("Feathers come with Zrzur Plus, which opens soon.").into_owned(),
                ));
            }
        }
        if mine_here > 0 {
            let me = cx.entity().downgrade();
            body = body.child(
                hrow()
                    .gap(px(8.))
                    .text_size(px(13.))
                    .child(icon("feather", 16., p.fg_secondary))
                    .child(div().flex_1().text_color(p.fg_primary).child(
                        crate::ui::dir_text::says_line(tf(
                            "You gave this team ×{0}",
                            &[n(mine_here as i64)],
                        )),
                    ))
                    .child(
                        crate::ui::settings::parts::button(
                            &p,
                            "team-take-wing",
                            t("Take one back").into_owned(),
                            crate::ui::settings::parts::Variant::Text,
                        )
                        .when(pending, |d| d.opacity(0.5).cursor_default())
                        .when(!pending, |d| {
                            d.on_click(move |_, window, cx| {
                                let _ = me.update(cx, |v, cx| v.take_back(window, cx));
                            })
                        }),
                    ),
            );
        }
        let mut list = v_flex().gap(px(8.));
        for entry in &levels {
            let unlocked = level >= entry.level;
            list = list.child(
                v_flex()
                    .gap(px(4.))
                    .p(px(12.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(p.fg_primary.opacity(0.16))
                    .child(
                        hrow()
                            .justify_between()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.fg_primary)
                                    .child(if single {
                                        t("Team features").into_owned()
                                    } else {
                                        tf("Level {0}", &[n(entry.level)])
                                    }),
                            )
                            .child(if unlocked {
                                hrow()
                                    .gap(px(4.))
                                    .text_size(px(12.))
                                    .text_color(p.success)
                                    .child(icon("check", 12., p.success))
                                    .child(t("Unlocked").into_owned())
                            } else {
                                hrow().text_size(px(12.)).text_color(p.fg_muted).child(
                                    crate::ui::dir_text::says(tf(
                                        "{0, plural, one {From # Wing} other {From # Wings}}",
                                        &[n(entry.wings)],
                                    )),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .line_height(px(20.))
                            .text_color(p.fg_secondary)
                            .child(perk_shorts(&entry.limits)),
                    ),
            );
        }
        body = body.child(list);

        let me = cx.entity().downgrade();
        let mut frame = Frame::new("supercharge-team")
            .title(tf(
                "Wings for {0}",
                &[arg(crate::ui::pages::applications::isolate(&name))],
            ))
            .error(self.error.clone())
            .child(body)
            .action(
                Action::new(t("Close").into_owned())
                    .variant(ActionVariant::Text)
                    .on_click(|window, cx| window.close_dialog(cx)),
            );
        if unplaced > 0 {
            frame = frame.action(
                Action::new(t("Give your free Wing").into_owned())
                    .loading(pending)
                    .on_click(move |window, cx| {
                        let _ = me.update(cx, |v, cx| v.give(window, cx));
                    }),
            );
        } else if elsewhere > 0 {
            frame = frame.action(
                Action::new(t("Move wing").into_owned())
                    .variant(ActionVariant::Secondary)
                    .loading(pending)
                    .on_click(move |window, cx| {
                        let _ = me.update(cx, |v, cx| v.give(window, cx));
                    }),
            );
        }
        frame
    }
}

/// `modal supercharge-server <server>`, `modal supercharge-team <team>`.
pub fn dev_open(
    name: &str,
    args: &[&str],
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> bool {
    let a = args.first().map(|s| s.to_string()).unwrap_or_default();
    match name {
        "supercharge-server" | "wings-server" => {
            let id = if a.is_empty() {
                state
                    .read(cx)
                    .store
                    .servers
                    .keys()
                    .next()
                    .cloned()
                    .unwrap_or_default()
            } else {
                a
            };
            open_supercharge_server(window, cx, state, &id);
        }
        "supercharge-team" | "wings-team" => {
            open_supercharge_team(window, cx, state, &a, Value::Null);
        }
        _ => return false,
    }
    true
}
