//! (lane plus) Wings for a server and for a team, ported from the web's
//! `modal/modals/SuperchargeServer.tsx` and `SuperchargeTeam.tsx`.
//!
//! The web's server page is a full-screen sheet; here it is the app's
//! widest dialog with the same parts in the same order: the hero (server,
//! level, track, tally, give), the levels, the server tag, the comparison
//! table, why give, who gave, the questions, and the give box (payment
//! method, start-now consent, price). Buying opens the provider's page in
//! the browser (see `plus::start_purchase`); no card data is collected.

use gpui::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, FontWeight, Hsla, InteractiveElement as _,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement as _, Styled, Window, div,
    prelude::FluentBuilder, px, relative,
};
use gpui_component::{WindowExt as _, v_flex};
use serde_json::Value;
use zrzur_core::models as v0;
use zrzur_i18n::{t, t_args};
use zrzur_logic::client::server_tags as tags;
use zrzur_logic::client::teams;

use super::frame::{self, Action, ActionVariant, Frame, Size};
use super::plus::{
    self as billing, BillErr, PayChoice, api_err, bill_call, describe, icon, new_order_key, pay_picker,
    start_purchase, store_overview, wings,
};
use crate::state::{AppState, SettingsTarget};
use crate::ui::home_kit::n;
use crate::ui::kit::icon::{DrawnTone, FeatherTone, drawn_feather, feather_field, feather_icon};
use crate::ui::settings::parts::hrow;
use crate::ui::{arg, colors, tf};

/// `BASE_VOICE_BITRATE`
const BASE_VOICE_BITRATE: u32 = 64_000;

/// `TAG_SAMPLE_BADGES`
const TAG_SAMPLE_BADGES: [&str; 6] = ["crown", "flame", "bolt", "star", "heart", "diamond"];

fn plain_feather(size: f32, color: Hsla) -> AnyElement {
    feather_icon(size, FeatherTone::Plain, color, color)
}

/// `nextLevel`: the first level that needs more Wings than `count`.
fn next_level(levels: &[v0::SuperchargeLevelInfo], count: u32) -> Option<&v0::SuperchargeLevelInfo> {
    levels.iter().find(|l| l.supercharges > count)
}

/// `sounds`: older servers don't send the soundboard size.
fn sounds(entry: &v0::SuperchargeLevelInfo) -> u32 {
    if entry.soundboard_sounds > 0 { entry.soundboard_sounds } else { 8 * (entry.level + 1) }
}

fn stream(res: [u32; 2], fps: u32) -> String {
    format!("{}p{}", res[1], fps)
}

fn kbps(bitrate: u32) -> String {
    format!("{} kbps", (bitrate as f32 / 1000.).round() as u32)
}

/// `GiveButton`: the gold give button (`--z-wings-gradient`).
fn give_button(id: impl Into<gpui::ElementId>, small: bool, disabled: bool) -> gpui::Stateful<gpui::Div> {
    let tk = crate::theme::tokens::Tokens::default();
    let (a, b) = (tk.wings_light, tk.wings_deep);
    hrow()
        .id(id)
        .h(px(if small { 34. } else { 44. }))
        .px(px(if small { 14. } else { 20. }))
        .gap(px(8.))
        .justify_center()
        .rounded_full()
        .text_size(px(if small { 13. } else { 15. }))
        .font_weight(FontWeight::BOLD)
        .text_color(gpui::rgb(0x191B27))
        .bg(gpui::linear_gradient(135., gpui::linear_color_stop(a, 0.), gpui::linear_color_stop(b, 1.)))
        .when(disabled, |d| d.opacity(0.5))
        .when(!disabled, |d| d.cursor_pointer().hover(|d| d.opacity(0.92)))
        // (lane motion) `zShine 4.2s ease-in-out infinite`: a light passes
        // over the gold now and then (under the label; not when disabled)
        .when(!disabled && !small, |d| d.relative().overflow_hidden().child(shine()))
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
        .child(div().h_full().w(relative(0.5)).bg(gpui::linear_gradient(90., gpui::linear_color_stop(clear, 0.), gpui::linear_color_stop(white, 1.))))
        .child(div().h_full().w(relative(0.5)).bg(gpui::linear_gradient(90., gpui::linear_color_stop(white, 0.), gpui::linear_color_stop(clear, 1.))));
    const STOPS: [(f32, f32); 3] = [(0., -0.585), (0.55, -0.585), (1., 1.035)];
    looping(band, "wings-shine", 4200, Curve::Linear, 0., |d, t| d.left(relative(keyframes_eased(&STOPS, t, Curve::EaseInOut))))
}

fn section_head(p: &crate::theme::Palette, title: String, text: Option<String>) -> gpui::Div {
    v_flex()
        .gap(px(4.))
        .child(div().text_size(px(20.)).font_weight(FontWeight::EXTRA_BOLD).text_color(p.fg_primary).child(title))
        .when_some(text, |d, s| d.child(div().text_size(px(14.)).line_height(px(21.)).text_color(p.fg_secondary).child(crate::ui::dir_text::says(s))))
}

fn error_line(p: &crate::theme::Palette, text: String, extra: Option<AnyElement>) -> gpui::Div {
    hrow()
        .w_full()
        .gap(px(8.))
        .px(px(12.))
        .py(px(10.))
        .rounded(px(10.))
        .bg(p.danger.opacity(0.12))
        .text_size(px(13.))
        .text_color(p.fg_primary)
        .child(icon("warning-circle", 16., p.danger))
        .child(div().flex_1().min_w_0().child(crate::ui::dir_text::says(text)))
        .children(extra)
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
    /// the give box (`sheetOpen`)
    sheet: bool,
    /// the open FAQ answers
    faq: [bool; 6],
}

impl SuperchargeServer {
    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.state.read(cx).api.clone() else { return };
        let id = self.server.clone();
        let api2 = api.clone();
        let id2 = id.clone();
        cx.spawn(async move |this, cx| {
            let info = crate::runtime::run(async move {
                api.billing_server::<v0::ServerSuperchargeInfo>(&id).await
            })
            .await;
            let perks = crate::runtime::run(async move {
                api2.server_perks::<Value>(&id2).await
            })
            .await;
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
            .map(|o| o.supercharges.into_iter().filter(|s| s.server_id.is_none() && s.team_id.is_none()).collect())
            .unwrap_or_default()
    }

    /// `give`: a free one (from Plus) is placed; otherwise one is bought.
    fn give(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pending = true;
        self.error = None;
        cx.notify();
        if let Some(wing) = Self::unplaced(cx).into_iter().next() {
            let body = serde_json::json!({ "server": self.server, "supercharge": wing.id });
            bill_call(
                &self.state.clone(),
                window,
                cx,
                move |api| async move { api.billing_supercharge::<v0::BillingOverview>(&body).await.map_err(api_err) },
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
            return;
        }
        if !self.pay.consent && billing::checkout_available(cx) {
            self.pending = false;
            self.error = Some(describe(&BillErr::kind("ConsentNeeded")));
            cx.notify();
            return;
        }
        let product = v0::OrderProduct::Supercharge { server: self.server.clone(), team: None, quantity: None };
        let provider = self.pay.method(cx);
        start_purchase(&self.state.clone(), window, cx, product, new_order_key(), provider, self.pay.consent, |this: &mut Self, r, window, cx| {
            this.pending = false;
            match r {
                Ok(true) => window.close_dialog(cx),
                Ok(false) => this.load(cx),
                Err(e) => this.error = Some(describe(&e)),
            }
            cx.notify();
        });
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
            sheet: false,
            faq: [false; 6],
        };
        v.load(cx);
        v
    });
    super::dev_view(cx, &view, SuperchargeServer::dev);
    frame::open(window, cx, Size::Xl, false, view.clone());
    view
}

impl Render for SuperchargeServer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _ = window;
        let p = colors(cx);
        let tk = crate::ui::kit::tokens(cx);
        let gold = wings();
        let plans = billing::plans(cx);
        let store = billing::billing_available(cx);
        let levels: Vec<v0::SuperchargeLevelInfo> = plans.as_ref().map(|p| p.levels.clone()).unwrap_or_default();
        let (name, icon_url, live, can_manage) = {
            let s = self.state.read(cx);
            let srv = s.store.servers.get(&self.server);
            (
                srv.map(|v| v.name.clone()).unwrap_or_default(),
                srv.and_then(|v| v.icon.as_ref()).and_then(|f| crate::ui::avatar::file_url(s, f)),
                srv.and_then(|v| v.supercharge.clone()),
                zrzur_core::permissions::Perms::new(&s.store)
                    .can_in_server(&self.server, zrzur_core::permissions::Permission::ManageServer),
            )
        };
        let count = live.as_ref().map(|c| c.count).or(self.info.as_ref().map(|i| i.count)).unwrap_or(0);
        let level = live.as_ref().map(|c| c.level).or(self.info.as_ref().map(|i| i.level)).unwrap_or(0);
        let top = levels.last().map(|l| l.supercharges).unwrap_or(1).max(1);
        let perks_used = self.perks.as_ref().map(|p| p.wings.used as u32).unwrap_or(0);
        let level_count = count.saturating_sub(perks_used);
        let next = next_level(&levels, level_count).cloned();
        let unplaced = Self::unplaced(cx);
        let free_wing = unplaced.first().is_some_and(|s| matches!(s.source, v0::SuperchargeSource::Plus));
        let buying = unplaced.is_empty();
        let pending = self.pending;
        let give_off = pending || (unplaced.is_empty() && !store);
        let price = plans.as_ref().map(|p| billing::format_price(p.supercharge_price, &p.currency)).unwrap_or_default();
        let load_failed = self.info_failed || (billing::billing(cx).is_some_and(|b| b.tried) && plans.is_none());

        let mut body = v_flex().w_full().gap(px(32.));

        // -------------------------------------------------------- hero
        let me = cx.entity().downgrade();
        let give_cta = {
            let me = me.clone();
            give_button("wings-cta", false, give_off)
                .child(plain_feather(18., gpui::rgb(0x191B27).into()))
                .child(if unplaced.is_empty() { t("Give a Wing") } else { t("Give your free Wing") }.into_owned())
                .when(!give_off, |d| {
                    d.on_click(move |_, window, cx| {
                        let _ = me.update(cx, |v, cx| v.press_give(window, cx));
                    })
                })
        };
        let st = self.state.clone();
        let plus_cta = (!billing::plus_active(cx) && store).then(|| {
            hrow()
                .id("wings-plus")
                .h(px(44.))
                .px(px(18.))
                .gap(px(8.))
                .rounded_full()
                .border_1()
                .border_color(gold.opacity(0.5))
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(gold)
                .cursor_pointer()
                .hover(move |d| d.bg(gold.opacity(0.1)))
                .child(icon("gift", 16., gold))
                .child(t("Get Plus with a free Wing").into_owned())
                .on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    st.update(cx, |s, cx| s.open_settings(SettingsTarget::User("plus".into()), cx));
                })
        });

        // the track: gold as far as the count reaches, a marker per level
        let fill = (level_count as f32 / top as f32).min(1.);
        let mut track = div().relative().w_full().h(px(96.)).mt(px(8.));
        track = track.child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(44.))
                .h(px(8.))
                .rounded_full()
                .bg(p.fg_primary.opacity(0.1))
                .child(div().h_full().w(relative(fill)).rounded_full().bg(gold)),
        );
        for entry in &levels {
            let reached = level_count >= entry.supercharges;
            let at = entry.supercharges as f32 / top as f32;
            let mut feathers = hrow().gap(px(-12.));
            for _ in 0..entry.level {
                feathers = feathers.child(drawn_feather(DrawnTone::Gold, 28., true));
            }
            track = track.child(
                v_flex()
                    .absolute()
                    .top_0()
                    .left(relative(at))
                    .ml(px(-40.))
                    .w(px(80.))
                    .items_center()
                    .gap(px(18.))
                    .child(div().h(px(28.)).opacity(if reached { 1. } else { 0.35 }).child(feathers))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(if reached { gold } else { p.fg_muted })
                            .child(crate::ui::dir_text::says_line(tf("Level {0}", &[n(entry.level as i64)]))),
                    ),
            );
        }
        let tally = hrow()
            .flex_wrap()
            .gap(px(12.))
            .text_size(px(14.))
            .text_color(p.fg_secondary)
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.fg_primary)
                    .child(crate::ui::dir_text::says(t_args("{feathers, plural, one {# Feather} other {# Feathers}}", &[("feathers", n(count as i64))]))),
            )
            .when(perks_used > 0, |d| {
                d.child(crate::ui::dir_text::says(tf("{0, plural, one {# on server perks} other {# on server perks}}", &[n(perks_used as i64)])))
            })
            .child(match &next {
                Some(nx) => div().child(crate::ui::dir_text::says_line(tf(
                    "{0} more for Level {1}",
                    &[n((nx.supercharges - level_count) as i64), n(nx.level as i64)],
                ))),
                None => div().text_color(gold).font_weight(FontWeight::BOLD).child(crate::ui::dir_text::says(t("Highest level!"))),
            });

        let hero = v_flex()
            .relative()
            .w_full()
            .items_center()
            .gap(px(10.))
            .pt(px(28.))
            .pb(px(20.))
            .px(px(24.))
            .rounded(px(16.))
            .overflow_hidden()
            .bg(gpui::linear_gradient(180., gpui::linear_color_stop(gold.opacity(0.14), 0.), gpui::linear_color_stop(gold.opacity(0.0), 1.)))
            .child(feather_field(DrawnTone::Gold, false).opacity(0.35))
            .child(
                div()
                    .relative()
                    .child(crate::ui::frame::square_avatar(icon_url.clone(), &name, 60.))
                    .when(level > 0, |d| {
                        d.child(
                            hrow()
                                .absolute()
                                .bottom(px(-6.))
                                .right(px(-10.))
                                .gap(px(2.))
                                .px(px(6.))
                                .py(px(1.))
                                .rounded_full()
                                .bg(gold)
                                .text_size(px(12.))
                                .font_weight(FontWeight::EXTRA_BOLD)
                                .text_color(gpui::rgb(0x191B27))
                                .child(plain_feather(14., gpui::rgb(0x191B27).into()))
                                .child(billing::digits(level as u64)),
                        )
                    }),
            )
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(p.fg_secondary).child(name.clone()))
            .child(
                div()
                    .max_w(px(520.))
                    .text_center()
                    .text_size(px(26.))
                    .line_height(px(32.))
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .text_color(p.fg_primary)
                    .child(crate::ui::dir_text::says(t("Give this server Wings, unlock perks for everyone"))),
            )
            .when(level > 0, |d| {
                d.child(
                    div()
                        .text_size(px(14.))
                        .text_color(gold)
                        .child(crate::ui::dir_text::says_line(tf("Level {0} unlocked for everyone here", &[n(level as i64)]))),
                )
            })
            .child(hrow().flex_wrap().justify_center().gap(px(10.)).mt(px(6.)).child(give_cta).children(plus_cta))
            .child(div().w_full().px(px(40.)).child(track))
            .child(tally);
        body = body.child(hero);

        if let Some(e) = self.error.clone() {
            body = body.child(error_line(&p, e, None));
        }
        if load_failed {
            let me = me.clone();
            body = body.child(error_line(
                &p,
                t("Wings for this server couldn't be loaded.").into_owned(),
                Some(
                    div()
                        .id("wings-retry")
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.accent)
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

        // ------------------------------------------------------ levels
        let free_emoji = plans.as_ref().map(|p| p.free_server_emoji).unwrap_or(50);
        let emoji_is_perk = levels.iter().any(|l| l.server_emoji > free_emoji);
        let free_sounds = plans.as_ref().map(|p| p.free_soundboard_sounds).filter(|n| *n > 0).unwrap_or(8);
        let mut free_line = hrow().flex_wrap().gap(px(12.)).text_size(px(13.)).text_color(p.fg_secondary).child(
            div().font_weight(FontWeight::BOLD).text_color(p.fg_primary).child(t("Without Feathers").into_owned()),
        );
        if emoji_is_perk {
            free_line = free_line.child(format!("{} {}", billing::digits(free_emoji as u64), t("Emoji")));
        }
        free_line = free_line.child(format!("{} {}", billing::digits(free_sounds as u64), t("Sounds")));
        if let Some(pl) = &plans {
            free_line = free_line
                .child(billing::format_megabytes(pl.free.attachments))
                .child(stream(pl.free.video_resolution, pl.free.video_framerate));
        }
        let mut cards = hrow().w_full().items_start().gap(px(12.));
        for entry in &levels {
            let unlocked = level >= entry.level;
            let mut perks: Vec<(&str, String, String, bool)> = vec![];
            if emoji_is_perk {
                perks.push(("smiley", billing::digits(entry.server_emoji as u64), t("Emoji").into_owned(), false));
            }
            perks.push(("music-note", billing::digits(sounds(entry) as u64), t("Sounds").into_owned(), false));
            perks.push(("upload-simple", billing::format_megabytes(entry.attachments), t("Uploads").into_owned(), false));
            perks.push(("monitor-arrow-up", stream(entry.video_resolution, entry.video_framerate), t("Screen share").into_owned(), false));
            perks.push(("speaker-high", kbps(entry.voice_bitrate), t("Voice quality").into_owned(), false));
            perks.push((
                "link",
                if entry.vanity_invite { "zrzur.cc".into() } else { "\u{2013}".into() },
                t("Invite link").into_owned(),
                !entry.vanity_invite,
            ));
            let mut feathers = hrow().gap(px(-10.));
            for _ in 0..entry.level {
                feathers = feathers.child(drawn_feather(DrawnTone::Gold, 30., true));
            }
            let mut list = v_flex().gap(px(10.));
            for (glyph, value, label, off) in perks {
                list = list.child(
                    hrow()
                        .gap(px(10.))
                        .text_size(px(13.))
                        .text_color(p.fg_secondary)
                        .when(off, |d| d.opacity(0.45))
                        .child(icon(glyph, 20., if unlocked { gold } else { p.fg_muted }))
                        .child(div().font_weight(FontWeight::BOLD).text_color(p.fg_primary).child(value))
                        .child(label),
                );
            }
            cards = cards.child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(14.))
                    .p(px(16.))
                    .rounded(px(14.))
                    .border_1()
                    .border_color(if unlocked { gold.opacity(0.55) } else { tk.card_border })
                    .bg(tk.card_bg)
                    .child(
                        hrow()
                            .gap(px(10.))
                            .child(feathers)
                            .child(
                                v_flex()
                                    .flex_1()
                                    .child(
                                        div()
                                            .text_size(px(15.))
                                            .font_weight(FontWeight::EXTRA_BOLD)
                                            .text_color(p.fg_primary)
                                            .child(crate::ui::dir_text::says_line(tf("Level {0}", &[n(entry.level as i64)]))),
                                    )
                                    .child(
                                        hrow()
                                            .gap(px(4.))
                                            .text_size(px(12.))
                                            .text_color(gold)
                                            .child(plain_feather(12., gold))
                                            .child(crate::ui::dir_text::says(t_args(
                                                "{feathers, plural, one {# Feather} other {# Feathers}}",
                                                &[("feathers", n(entry.supercharges as i64))],
                                            ))),
                                    ),
                            )
                            .when(!unlocked, |d| {
                                d.child(div().text_size(px(12.)).text_color(p.fg_muted).child(crate::ui::dir_text::says_line(tf(
                                    "{0} more to unlock",
                                    &[n(entry.supercharges.saturating_sub(level_count) as i64)],
                                ))))
                            }),
                    )
                    .child(list),
            );
        }
        body = body.child(
            v_flex()
                .gap(px(14.))
                .child(section_head(
                    &p,
                    t("Levels").into_owned(),
                    Some(t("Every Wing counts. Each level brings more for everyone in the server.").into_owned()),
                ))
                .child(free_line)
                .child(cards),
        );

        // --------------------------------------------------- server tag
        let catalog = self.perks.as_ref().map(|p| p.catalog.clone()).unwrap_or_else(tags::default_perks);
        let tag_wings = catalog.iter().find(|c| c.id == tags::PERK_SERVER_TAG).map(|c| c.wings).unwrap_or(1.);
        let tag_on = self.perks.as_ref().is_some_and(|p| p.active.iter().any(|a| a == tags::PERK_SERVER_TAG));
        let tag_free = self.perks.as_ref().is_some_and(|p| p.wings.free >= tag_wings);
        let can_turn_on = tag_free && can_manage;
        let look = crate::ui::settings::server::server_tag::Look { tag: "ZRZ".into(), badge: "shield".into(), colour: "#e0195f".into() };
        let mut badges = hrow().gap(px(8.));
        for b in TAG_SAMPLE_BADGES {
            badges = badges.child(crate::ui::settings::server::server_tag::badge(b, None, 32.));
        }
        let chip = hrow()
            .gap(px(4.))
            .px(px(8.))
            .py(px(2.))
            .rounded_full()
            .bg(gold.opacity(0.14))
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
            .text_color(gold)
            .child(plain_feather(14., gold))
            .child(if tag_on {
                t("On").into_owned()
            } else if tag_wings > 0. {
                tf("{0, plural, one {# Wing} other {# Wings}}", &[n(tag_wings as i64)])
            } else {
                t("Free").into_owned()
            });
        let tag_button = (self.perks.is_some() && !tag_on).then(|| {
            let me = me.clone();
            let off = if can_turn_on { pending } else { give_off };
            give_button("server-tag-action", true, off)
                .when(!can_turn_on, |d| d.child(plain_feather(16., gpui::rgb(0x191B27).into())))
                .child(if can_turn_on { t("Turn on") } else { t("Give a Wing") }.into_owned())
                .when(!off, |d| {
                    d.on_click(move |_, window, cx| {
                        let _ = me.update(cx, |v, cx| if can_turn_on { v.turn_on_tag(window, cx) } else { v.press_give(window, cx) });
                    })
                })
        });
        body = body.child(
            v_flex()
                .gap(px(14.))
                .child(section_head(
                    &p,
                    t("Server tag").into_owned(),
                    Some(t("Members wear the server's tag after their name, everywhere on Zrzur.").into_owned()),
                ))
                .child(
                    hrow()
                        .w_full()
                        .gap(px(20.))
                        .p(px(18.))
                        .rounded(px(14.))
                        .border_1()
                        .border_color(if tag_on { gold.opacity(0.55) } else { tk.card_border })
                        .bg(tk.card_bg)
                        .child(div().flex_none().p(px(16.)).rounded(px(12.)).bg(p.bg_chat).child(crate::ui::settings::server::server_tag::pill(&p, &look)))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap(px(12.))
                                .child(badges)
                                .child(
                                    hrow()
                                        .flex_wrap()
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

        // ------------------------------------------------------ compare
        let border = tk.card_border;
        let cell = |next_col: bool| {
            div()
                .flex_1()
                .min_w(px(90.))
                .p(px(10.))
                .text_center()
                .text_size(px(13.))
                .when(next_col, |d| d.bg(gold.opacity(0.08)))
        };
        let mut table = v_flex().w_full().rounded(px(14.)).border_1().border_color(border).overflow_hidden();
        let mut head = hrow()
            .border_b_1()
            .border_color(border)
            .text_color(p.fg_primary)
            .child(cell(false).text_color(p.fg_muted).child(t("Perks").into_owned()))
            .child(cell(false).font_weight(FontWeight::BOLD).child(t("Without Wings").into_owned()));
        for entry in &levels {
            let is_next = next.as_ref().is_some_and(|nx| nx.level == entry.level);
            head = head.child(
                cell(is_next)
                    .child(
                        v_flex()
                            .items_center()
                            .gap(px(2.))
                            .when(is_next, |d| {
                                d.child(
                                    div()
                                        .px(px(6.))
                                        .rounded_full()
                                        .bg(gold)
                                        .text_size(px(10.))
                                        .font_weight(FontWeight::EXTRA_BOLD)
                                        .text_color(gpui::rgb(0x191B27))
                                        .child(t("Next").into_owned()),
                                )
                            })
                            .child(div().font_weight(FontWeight::BOLD).child(crate::ui::dir_text::says_line(tf("Level {0}", &[n(entry.level as i64)]))))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(p.fg_muted)
                                    .child(crate::ui::dir_text::says(tf("{0, plural, one {# Wing} other {# Wings}}", &[n(entry.supercharges as i64)]))),
                            ),
                    ),
            );
        }
        table = table.child(head);
        let free_attach = plans.as_ref().map(|p| billing::format_megabytes(p.free.attachments)).unwrap_or_else(|| "\u{2013}".into());
        let free_stream =
            plans.as_ref().map(|p| stream(p.free.video_resolution, p.free.video_framerate)).unwrap_or_else(|| "\u{2013}".into());
        type Cell = Box<dyn Fn(&v0::SuperchargeLevelInfo) -> Option<String>>;
        let mut rows: Vec<(String, Option<String>, Cell)> = vec![];
        if emoji_is_perk {
            rows.push((t("Emoji").into_owned(), Some(billing::digits(free_emoji as u64)), Box::new(|e| Some(billing::digits(e.server_emoji as u64)))));
        }
        rows.push((t("Sounds").into_owned(), Some(billing::digits(free_sounds as u64)), Box::new(|e| Some(billing::digits(sounds(e) as u64)))));
        rows.push((t("Uploads").into_owned(), Some(free_attach), Box::new(|e| Some(billing::format_megabytes(e.attachments)))));
        rows.push((t("Screen share").into_owned(), Some(free_stream), Box::new(|e| Some(stream(e.video_resolution, e.video_framerate)))));
        rows.push((t("Voice quality").into_owned(), Some(kbps(BASE_VOICE_BITRATE)), Box::new(|e| Some(kbps(e.voice_bitrate)))));
        // `None`: a check when the level has it, a dash when not
        rows.push((t("Custom invite link").into_owned(), None, Box::new(|e| e.vanity_invite.then(String::new))));
        let count_rows = rows.len();
        for (i, (label, free, of)) in rows.into_iter().enumerate() {
            let dash = || div().text_color(p.fg_muted).child("\u{2013}").into_any_element();
            let mut r = hrow()
                .when(i + 1 < count_rows, |d| d.border_b_1().border_color(border))
                .text_color(p.fg_primary)
                .child(cell(false).font_weight(FontWeight::SEMIBOLD).child(label))
                .child(cell(false).text_color(p.fg_secondary).child(match free {
                    Some(s) => div().child(crate::ui::dir_text::says(s)).into_any_element(),
                    None => dash(),
                }));
            for entry in &levels {
                let is_next = next.as_ref().is_some_and(|nx| nx.level == entry.level);
                let value: AnyElement = match of(entry) {
                    Some(s) if !s.is_empty() => div().child(crate::ui::dir_text::says(s)).into_any_element(),
                    Some(_) => hrow().justify_center().child(icon("check", 18., gold)).into_any_element(),
                    None => dash(),
                };
                r = r.child(cell(is_next).child(value));
            }
            table = table.child(r);
        }
        body = body.child(v_flex().gap(px(14.)).child(section_head(&p, t("Compare levels").into_owned(), None)).child(table));

        // ------------------------------------------------------ reasons
        let reason = |glyph: Option<&str>, text: String| {
            hrow()
                .flex_1()
                .min_w(px(200.))
                .items_start()
                .gap(px(12.))
                .p(px(14.))
                .rounded(px(12.))
                .bg(tk.card_bg)
                .border_1()
                .border_color(border)
                .text_size(px(14.))
                .line_height(px(20.))
                .text_color(p.fg_secondary)
                .child(
                    div()
                        .flex_none()
                        .child(match glyph {
                            Some(g) => icon(g, 26., gold),
                            None => plain_feather(26., gold),
                        }),
                )
                .child(div().flex_1().min_w_0().child(crate::ui::dir_text::says(text)))
        };
        body = body.child(
            v_flex().gap(px(14.)).child(section_head(&p, t("Why give Wings").into_owned(), None)).child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(10.))
                    .child(reason(Some("users-three"), t("Everyone in the server gets the perks, not only you.").into_owned()))
                    .child(reason(None, t("Your name shows on this page among those who gave.").into_owned()))
                    .child(reason(Some("arrows-clockwise"), t("Take a Wing back and give it elsewhere any time.").into_owned()))
                    .child(reason(Some("gift"), t("Zrzur Plus comes with a free Wing.").into_owned())),
            ),
        );

        // ------------------------------------------------------- givers
        if let Some(info) = self.info.as_ref().filter(|i| !i.superchargers.is_empty()) {
            let s = self.state.read(cx);
            let mut people = div().flex().flex_wrap().gap(px(8.));
            for entry in &info.superchargers {
                let known = s.store.user(&entry.user_id).is_some();
                let who = if known { s.store.display_name(&entry.user_id, None) } else { "\u{2026}".into() };
                let uid = entry.user_id.clone();
                let st = self.state.clone();
                people = people.child(
                    hrow()
                        .id(SharedString::from(format!("giver-{}", entry.user_id)))
                        .gap(px(10.))
                        .px(px(10.))
                        .py(px(8.))
                        .rounded(px(12.))
                        .bg(tk.card_bg)
                        .border_1()
                        .border_color(border)
                        .when(known, |d| d.cursor_pointer())
                        .child(crate::ui::avatar::avatar(crate::ui::avatar::user_avatar(s, &entry.user_id, None), 40., &p, None))
                        .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(p.fg_primary).child(who))
                        .child(
                            hrow()
                                .gap(px(3.))
                                .text_size(px(12.))
                                .text_color(gold)
                                .child(plain_feather(12., gold))
                                .child(billing::digits(entry.count as u64)),
                        )
                        .when(known, |d| {
                            d.on_click(move |_, window, cx| {
                                crate::ui::profile::open(window, cx, &st, &uid, None);
                            })
                        }),
                );
            }
            body = body.child(v_flex().gap(px(14.)).child(section_head(&p, t("Gave Wings").into_owned(), None)).child(people));
        }

        // ---------------------------------------------------------- faq
        let qa = [
            ("What is a Wing?", "A Wing is a monthly gift to a server or a team. The more Wings a server has, the higher its level, and everyone in it gets that level's perks."),
            ("How do I give one?", "Press Give a Wing on this page. A free Wing from Zrzur Plus goes here at once; otherwise you buy one for this server."),
            ("Can I give more than one?", "Yes. Every Wing you give counts towards the level."),
            ("Can I take a Wing back?", "Yes. Take it back on this page, then give it to another server or a team."),
            (
                "What is the server tag, and how is it different from levels?",
                "The server's owner turns the tag on in the server's settings. It uses one Wing of its own and every badge comes with it, free; the level counts the other Wings.",
            ),
            (
                "What happens when I cancel?",
                "A bought Wing stays until the end of the month you paid for, then leaves the server. Cancel any time in Settings, Subscriptions.",
            ),
        ];
        let mut faq = v_flex().w_full().rounded(px(14.)).border_1().border_color(border).overflow_hidden();
        for (i, (q, a)) in qa.iter().enumerate() {
            let open = self.faq[i];
            faq = faq.child(
                v_flex()
                    .when(i > 0, |d| d.border_t_1().border_color(border))
                    .child(
                        hrow()
                            .id(SharedString::from(format!("faq-{i}")))
                            .w_full()
                            .justify_between()
                            .px(px(16.))
                            .py(px(14.))
                            .cursor_pointer()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.fg_primary)
                            .child(t(q).into_owned())
                            .child(icon(if open { "minus" } else { "plus" }, 16., p.fg_muted))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.faq[i] = !this.faq[i];
                                cx.notify();
                            })),
                    )
                    .when(open, |d| {
                        d.child(div().px(px(16.)).pb(px(14.)).text_size(px(14.)).line_height(px(21.)).text_color(p.fg_secondary).child(crate::ui::dir_text::says(t(a))))
                    }),
            );
        }
        body = body.child(v_flex().gap(px(14.)).child(section_head(&p, t("Questions about Wings").into_owned(), None)).child(faq));

        // ---------------------------------------------------- give box
        if self.sheet {
            let mut sheet = v_flex()
                .w_full()
                .gap(px(12.))
                .p(px(18.))
                .rounded(px(16.))
                .border_1()
                .border_color(gold.opacity(0.5))
                .bg(tk.card_bg)
                .child(
                    hrow()
                        .gap(px(12.))
                        .child(crate::ui::frame::square_avatar(icon_url.clone(), &name, 44.))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(div().text_size(px(17.)).font_weight(FontWeight::EXTRA_BOLD).text_color(p.fg_primary).child(t("Give a Wing").into_owned()))
                                .child(div().text_size(px(13.)).text_color(p.fg_secondary).child(name.clone())),
                        )
                        .child(
                            div()
                                .id("wings-sheet-close")
                                .p(px(6.))
                                .rounded_full()
                                .cursor_pointer()
                                .hover(|d| d.opacity(0.7))
                                .child(icon("x", 18., p.fg_muted))
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.sheet = false;
                                    cx.notify();
                                })),
                        ),
                );
            if unplaced.is_empty() && !store {
                sheet = sheet.child(div().text_size(px(13.)).text_color(p.fg_secondary).child(crate::ui::dir_text::says(t("Feathers come with Zrzur Plus, which opens soon."))));
            } else {
                if unplaced.is_empty() && billing::checkout_available(cx) {
                    sheet = sheet.child(pay_picker(&p, &self.pay, pending, false, cx, |v: &mut Self| &mut v.pay));
                }
                let checkout_open = billing::checkout_available(cx);
                let blocked = pending || (unplaced.is_empty() && (!checkout_open || plans.is_none() || !self.pay.consent));
                let me = me.clone();
                let mut btn = give_button("wings-give", false, blocked).child(plain_feather(18., gpui::rgb(0x191B27).into()));
                btn = if unplaced.is_empty() {
                    btn.child(t("Give a Wing").into_owned())
                        .child(div().w(px(1.)).h(px(16.)).bg(gpui::rgb(0x191B27)).opacity(0.3))
                        .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(crate::ui::dir_text::says_line(tf("{0}/month", &[arg(price.clone())]))))
                } else {
                    btn.child(if free_wing { t("Give your free Wing") } else { t("Give your Wing") }.into_owned())
                };
                sheet = sheet.child(btn.when(!blocked, |d| {
                    d.on_click(move |_, window, cx| {
                        let _ = me.update(cx, |v, cx| v.give(window, cx));
                    })
                }));
                if buying && plans.is_some() && !checkout_open {
                    sheet = sheet.child(div().text_size(px(13.)).text_color(p.fg_secondary).child(crate::ui::dir_text::says(t("Purchases aren't open yet."))));
                }
                if buying && plans.is_some() {
                    sheet = sheet.child(
                        v_flex()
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
            body = body.child(crate::ui::kit::presence::css_once(sheet, "wings-sheet-pop", 280, crate::ui::kit::presence::Curve::Micro, |d, t| {
                d.opacity(t.clamp(0., 1.)).relative().top(px(6. * (1. - t)))
            }));
        }

        // the sticky bar of the web becomes the dialog's footer action
        let me2 = me.clone();
        Frame::new("supercharge-server")
            .title(tf("Wings for {0}", &[arg(name.clone())]))
            .max_height(820.)
            .child(body)
            .action(Action::close())
            .action(Action::new(t("Give a Wing").into_owned()).loading(pending).disabled(give_off).on_click(move |window, cx| {
                let _ = me2.update(cx, |v, cx| v.press_give(window, cx));
            }))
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
}

impl SuperchargeTeam {
    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.state.read(cx).api.clone() else { return };
        let id = self.team_id.clone();
        let api2 = api.clone();
        let id2 = id.clone();
        let need_team = self.team.is_null();
        cx.spawn(async move |this, cx| {
            let team = if need_team {
                crate::runtime::run(async move { api2.team_get(&id2).await }).await.ok().and_then(|r| r.ok())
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
        billing::overview(cx).map(|o| o.supercharges).unwrap_or_default()
    }

    /// `give`: a free Wing, else one of yours from elsewhere, moves here.
    fn give(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mine = Self::mine(cx);
        let wing = mine
            .iter()
            .find(|s| s.server_id.is_none() && s.team_id.is_none())
            .or_else(|| mine.iter().find(|s| (s.server_id.is_some() || s.team_id.is_some()) && s.team_id.as_deref() != Some(&self.team_id)));
        let Some(wing) = wing else { return };
        let body = serde_json::json!({ "team": self.team_id, "supercharge": wing.id });
        self.call(window, cx, move |api| async move { api.billing_supercharge::<v0::BillingOverview>(&body).await.map_err(api_err) });
    }

    fn take_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(wing) = Self::mine(cx).into_iter().find(|s| s.team_id.as_deref() == Some(&self.team_id)) else { return };
        let id = wing.id.clone();
        self.call(window, cx, move |api| async move {
            api.billing_edit_supercharge::<v0::BillingOverview>(&id, &serde_json::json!({ "unplace": true })).await.map_err(api_err)
        });
    }

    fn call<Fut>(&mut self, window: &mut Window, cx: &mut Context<Self>, f: impl FnOnce(zrzur_core::Api) -> Fut)
    where
        Fut: std::future::Future<Output = Result<v0::BillingOverview, BillErr>> + Send + 'static,
    {
        self.pending = true;
        self.error = None;
        cx.notify();
        bill_call(&self.state.clone(), window, cx, f, |this: &mut Self, r, _, cx| {
            this.pending = false;
            match r {
                Ok(o) => {
                    store_overview(cx, o);
                    this.load(cx);
                }
                Err(e) => this.error = Some(describe(&e)),
            }
            cx.notify();
        });
    }

    /// `buy`: none of yours to give; one is bought for this team.
    fn buy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.pay.consent && billing::checkout_available(cx) {
            self.error = Some(describe(&BillErr::kind("ConsentNeeded")));
            cx.notify();
            return;
        }
        self.pending = true;
        self.error = None;
        cx.notify();
        let product = v0::OrderProduct::Supercharge { server: String::new(), team: Some(self.team_id.clone()), quantity: None };
        let provider = self.pay.method(cx);
        start_purchase(&self.state.clone(), window, cx, product, new_order_key(), provider, self.pay.consent, |this: &mut Self, r, window, cx| {
            this.pending = false;
            match r {
                Ok(true) => window.close_dialog(cx),
                Ok(false) => this.load(cx),
                Err(e) => this.error = Some(describe(&e)),
            }
            cx.notify();
        });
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
    out.push(tf("{0, plural, one {# member} other {# members}}", &[n(num(l.members, 10))]));
    out.push(t_args("{cocaptains, plural, one {# co-captain} other {# co-captains}}", &[("cocaptains", n(num(l.cocaptains, 1)))]));
    if on(l.featured) {
        out.push(t("Featured on Discover").into_owned());
    }
    out.join(&t(", "))
}

impl Render for SuperchargeTeam {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let tk = crate::ui::kit::tokens(cx);
        let name = self.team.get("name").and_then(|v| v.as_str()).unwrap_or("").to_owned();
        let perks = self.perks.clone();
        let levels = perks.as_ref().map(|p| p.levels.clone()).unwrap_or_default();
        let count = perks.as_ref().map(|p| p.wings).or_else(|| self.team.get("wings").and_then(|v| v.as_i64())).unwrap_or(0);
        let level = perks.as_ref().map(|p| p.level).or_else(|| self.team.get("level").and_then(|v| v.as_i64())).unwrap_or(0);
        let home = teams::level_from_home(perks.as_ref())
            .then(|| self.team.get("home").and_then(|h| h.get("name")).and_then(|v| v.as_str()).map(str::to_owned))
            .flatten();
        let next = perks.as_ref().and_then(|p| teams::next_team_level(p).map(|l| (l.level, l.wings)));
        let progress = match next {
            Some((_, goal)) if goal > 0 => (count as f32 / goal as f32).min(1.),
            _ => 1.,
        };
        let single = levels.len() < 2;
        let mine = Self::mine(cx);
        let mine_here = mine.iter().filter(|s| s.team_id.as_deref() == Some(&self.team_id)).count();
        let unplaced = mine.iter().filter(|s| s.server_id.is_none() && s.team_id.is_none()).count();
        let elsewhere = mine
            .iter()
            .filter(|s| (s.server_id.is_some() || s.team_id.is_some()) && s.team_id.as_deref() != Some(&self.team_id))
            .count();
        let plans = billing::plans(cx);
        let price = plans.as_ref().map(|p| billing::format_price(p.supercharge_price, &p.currency)).unwrap_or_default();
        let pending = self.pending;
        let colour_allowed = level >= 1;

        let headline = if single {
            if level > 0 { t("Team features on") } else { t("Team features off") }.into_owned()
        } else if level > 0 {
            tf("Team level {0}", &[n(level)])
        } else {
            t("No level yet").into_owned()
        };
        let mut sub = tf("{0, plural, one {# Wing} other {# Wings}}", &[n(count)]);
        sub.push_str(" \u{B7} ");
        sub.push_str(&match next {
            Some((lv, goal)) if !single => tf("{0} more to level {1}", &[n((goal - count).max(0)), n(lv)]),
            Some((_, goal)) => tf("{0, plural, one {# more turns them on} other {# more turn them on}}", &[n((goal - count).max(0))]),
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
                hrow()
                    .gap(px(12.))
                    .child(avatar)
                    .child(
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
                            .child(div().text_size(px(13.)).text_color(p.fg_secondary).child(sub)),
                    ),
            )
            .child(
                div()
                    .h(px(6.))
                    .w_full()
                    .rounded_full()
                    .bg(p.fg_primary.opacity(0.08))
                    .overflow_hidden()
                    .child(div().h_full().w(relative(progress)).rounded_full().bg(tk.premium_fill)),
            );

        let hint = |text: String| div().text_size(px(13.)).line_height(px(20.)).text_color(p.fg_secondary).child(crate::ui::dir_text::says(text));
        if unplaced == 0 {
            if billing::billing_available(cx) {
                let checkout_open = billing::checkout_available(cx);
                let blocked = pending || !checkout_open || plans.is_none() || !self.pay.consent;
                let mut buy = v_flex().gap(px(10.)).p(px(14.)).rounded(px(10.)).bg(p.fg_primary.opacity(0.04));
                if checkout_open {
                    buy = buy.child(pay_picker(&p, &self.pay, pending, false, cx, |v: &mut Self| &mut v.pay));
                }
                let me = cx.entity().downgrade();
                buy = buy.child(
                    crate::ui::settings::parts::button(&p, "team-wings-buy", String::new(), crate::ui::settings::parts::Variant::Filled)
                        .justify_center()
                        .gap(px(8.))
                        .child(icon("feather", 16., gpui::white()))
                        .child(t("Buy a Wing for this team").into_owned())
                        .when(plans.is_some(), |d| d.child(div().opacity(0.85).font_weight(FontWeight::MEDIUM).child(crate::ui::dir_text::says_line(tf("{0}/month", &[arg(price.clone())])))))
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
                                        st.update(cx, |s, cx| s.open_settings(SettingsTarget::User("plus".into()), cx));
                                    }),
                            ),
                    );
                }
                body = body.child(buy);
            } else {
                body = body.child(hint(t("Feathers come with Zrzur Plus, which opens soon.").into_owned()));
            }
        }
        if mine_here > 0 {
            let me = cx.entity().downgrade();
            body = body.child(
                hrow()
                    .gap(px(8.))
                    .text_size(px(13.))
                    .child(icon("feather", 16., p.fg_secondary))
                    .child(div().flex_1().text_color(p.fg_primary).child(crate::ui::dir_text::says_line(tf("You gave this team ×{0}", &[n(mine_here as i64)]))))
                    .child(
                        crate::ui::settings::parts::button(&p, "team-take-wing", t("Take one back").into_owned(), crate::ui::settings::parts::Variant::Text)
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
                                    .child(if single { t("Team features").into_owned() } else { tf("Level {0}", &[n(entry.level)]) }),
                            )
                            .child(if unlocked {
                                hrow()
                                    .gap(px(4.))
                                    .text_size(px(12.))
                                    .text_color(p.success)
                                    .child(icon("check", 12., p.success))
                                    .child(t("Unlocked").into_owned())
                            } else {
                                hrow()
                                    .text_size(px(12.))
                                    .text_color(p.fg_muted)
                                    .child(crate::ui::dir_text::says(tf("{0, plural, one {From # Wing} other {From # Wings}}", &[n(entry.wings)])))
                            }),
                    )
                    .child(div().text_size(px(13.)).line_height(px(20.)).text_color(p.fg_secondary).child(perk_shorts(&entry.limits))),
            );
        }
        body = body.child(list);

        let me = cx.entity().downgrade();
        let mut frame = Frame::new("supercharge-team")
            .title(tf("Wings for {0}", &[arg(name)]))
            .error(self.error.clone())
            .child(body)
            .action(Action::new(t("Close").into_owned()).variant(ActionVariant::Text).on_click(|window, cx| window.close_dialog(cx)));
        if unplaced > 0 {
            frame = frame.action(Action::new(t("Give your free Wing").into_owned()).loading(pending).on_click(move |window, cx| {
                let _ = me.update(cx, |v, cx| v.give(window, cx));
            }));
        } else if elsewhere > 0 {
            frame = frame.action(
                Action::new(t("Move wing").into_owned()).variant(ActionVariant::Secondary).loading(pending).on_click(move |window, cx| {
                    let _ = me.update(cx, |v, cx| v.give(window, cx));
                }),
            );
        }
        frame
    }
}

/// `modal supercharge-server <server>`, `modal supercharge-team <team>`.
pub fn dev_open(name: &str, args: &[&str], window: &mut Window, cx: &mut App, state: &Entity<AppState>) -> bool {
    let a = args.first().map(|s| s.to_string()).unwrap_or_default();
    match name {
        "supercharge-server" | "wings-server" => {
            let id = if a.is_empty() { state.read(cx).store.servers.keys().next().cloned().unwrap_or_default() } else { a };
            open_supercharge_server(window, cx, state, &id);
        }
        "supercharge-team" | "wings-team" => {
            open_supercharge_team(window, cx, state, &a, Value::Null);
        }
        _ => return false,
    }
    true
}
