//! (lane plus) Settings → Zrzur Feather → Feather, ported from the web's
//! `settings/user/subscriptions/PlusPage.tsx`: the offer (price, VAT,
//! year price, buy and gift), what Feather gives next to free, the
//! feathers by how long you have had it, and why Plus exists.

use crate::ui::side::Side as _;
use gpui::{
    AnyElement, App, Context, Entity, FontWeight, Hsla, InteractiveElement as _, IntoElement,
    ParentElement, Render, StatefulInteractiveElement as _, Styled, Window, div, linear_color_stop,
    linear_gradient, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_i18n::{t, t_args};

use super::parts::{hrow, section};
use crate::state::{AppState, SettingsTarget};
use crate::ui::kit::icon::drawn_feather_art;
use crate::ui::modals::plus as billing;
use crate::ui::{arg, colors, tf};

pub struct PlusPage {
    state: Entity<AppState>,
}

impl PlusPage {
    pub fn new(state: Entity<AppState>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        billing::ensure(&state, cx);
        Self { state }
    }
}

/// The tenure steps: months, art, label.
fn tenure() -> [(i64, &'static str, String); 6] {
    [
        (0, "plus", t("First month").into_owned()),
        (3, "plus_3m", t("3 months").into_owned()),
        (6, "plus_6m", t("6 months").into_owned()),
        (12, "plus_12m", t("1 year").into_owned()),
        (24, "plus_24m", t("2 years").into_owned()),
        (36, "plus_36m", t("3 years").into_owned()),
    ]
}

/// `PinkButton`: the main Plus action on the premium gradient.
fn pink_button(
    id: &'static str,
    (a, b): (Hsla, Hsla),
    label: String,
    on: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    hrow()
        .id(id)
        .h(px(38.))
        .px(px(18.))
        .gap(px(8.))
        .justify_center()
        .rounded(px(10.))
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(gpui::white())
        .bg(linear_gradient(
            135.,
            linear_color_stop(a, 0.),
            linear_color_stop(b, 1.),
        ))
        .shadow(vec![gpui::BoxShadow {
            color: billing::premium().opacity(0.28),
            offset: gpui::point(px(0.), px(6.)),
            blur_radius: px(18.),
            spread_radius: px(0.),
            inset: false,
        }])
        .cursor_pointer()
        .hover(|d| d.opacity(0.94))
        .child(label)
        .on_click(move |_, window, cx| on(window, cx))
        .into_any_element()
}

/// `GiftButton`: the same size in a soft pink of the same family.
fn gift_button(
    id: &'static str,
    light: Hsla,
    on: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let c = billing::premium();
    hrow()
        .id(id)
        .h(px(38.))
        .px(px(18.))
        .gap(px(8.))
        .justify_center()
        .rounded(px(10.))
        .border_1()
        .border_color(c.opacity(0.4))
        .bg(c.opacity(0.12))
        .hover(move |d| d.bg(c.opacity(0.2)))
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(light)
        .cursor_pointer()
        .child(billing::icon("gift", 16., light))
        .child(t("Gift Feather to a friend").into_owned())
        .on_click(move |_, window, cx| on(window, cx))
        .into_any_element()
}

impl Render for PlusPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let tk = crate::ui::kit::tokens(cx);
        let premium_text = tk.premium_text;
        let grad = tk.premium_gradient;
        let light = tk.premium_light;
        let Some(plans) = billing::plans(cx) else {
            return v_flex().into_any_element();
        };
        let overview = billing::overview(cx);
        let active = billing::plus_active(cx);
        let cur = plans.currency.clone();
        let price = billing::format_price(plans.plus_price, &cur);
        let state = self.state.clone();

        // months with Plus: -1 without it, 0 without a start date
        let months = match overview
            .as_ref()
            .and_then(|o| o.plus.as_ref())
            .and_then(|s| billing::ts_unix(&s.started_at))
        {
            Some(since) if active => (chrono::Utc::now().timestamp() - since) / (30 * 86_400),
            _ if active => 0,
            _ => -1,
        };
        let steps = tenure();
        let current_step = steps.iter().filter(|s| months >= s.0).map(|s| s.0).last();
        let current_art = steps
            .iter()
            .find(|s| Some(s.0) == current_step)
            .map(|s| s.1)
            .unwrap_or("plus");
        let next_step = steps.iter().find(|s| s.0 > months).map(|s| s.0);

        let mut page = v_flex().w_full().gap(px(24.)).pb(px(32.));

        if let Some(n) = super::plus::test_notice(&p, cx) {
            page = page.child(n);
        }

        // ---------------------------------------------------------- hero
        let top = hrow()
            .gap(px(18.))
            .child(
                div()
                    .flex_none()
                    .child(drawn_feather_art("plus", 64., false)),
            )
            .child(
                v_flex()
                    .child(
                        div()
                            .text_size(px(32.))
                            .line_height(px(37.))
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .text_color(p.fg_primary)
                            .child(t("Zrzur Feather").into_owned()),
                    )
                    .child(
                        div()
                            .mt(px(4.))
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(premium_text)
                            .child(crate::ui::dir_text::says(t(
                                "For the people who keep Zrzur flying.",
                            ))),
                    ),
            );

        let s1 = state.clone();
        let s2 = state.clone();
        let gift = move |window: &mut Window, cx: &mut App| {
            billing::open_gift_plus(window, cx, &s2, None);
        };
        // a column's start is the left: in right-to-left its end is the start
        let mut bottom = v_flex()
            .map(|d| {
                if crate::ui::is_rtl() {
                    d.items_end()
                } else {
                    d.items_start()
                }
            })
            .gap(px(8.));
        if !active {
            let note = |text: String| div().text_size(px(13.)).text_color(p.fg_muted).child(text);
            bottom = bottom
                .child(
                    hrow()
                        .items_baseline()
                        .gap(px(4.))
                        .text_size(px(14.))
                        .text_color(p.fg_secondary)
                        .child(
                            div()
                                .text_size(px(28.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.fg_primary)
                                .child(price.clone()),
                        )
                        .child(t("/month").into_owned()),
                )
                .child(billing::vat_note(&p))
                .child(note(t("Cancel any time").into_owned()))
                .when_some(
                    plans.country.clone().filter(|_| plans.price_percent < 100),
                    |d, country| d.child(note(tf("Price for {0}", &[arg(country)]))),
                )
                .when_some(billing::plus_year(Some(&plans)), |d, (year, saving)| {
                    d.child(
                        hrow()
                            .gap(px(6.))
                            .mt(px(2.))
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.fg_secondary)
                            .child(crate::ui::dir_text::says_line(tf(
                                "or {0} a year",
                                &[arg(billing::format_price(year, &cur))],
                            )))
                            .child(
                                div()
                                    .px(px(7.))
                                    .py(px(1.))
                                    .rounded_full()
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::EXTRA_BOLD)
                                    .text_color(gpui::white())
                                    .bg(billing::premium_fill())
                                    .child(format!("\u{2212}{}%", billing::digits(saving as u64))),
                            ),
                    )
                })
                .child(
                    hrow()
                        .flex_wrap()
                        .gap(px(10.))
                        .mt(px(12.))
                        .child(pink_button(
                            "plus-buy",
                            grad,
                            tf("Get Feather for {0}/month", &[arg(price.clone())]),
                            move |w, cx| {
                                billing::open_plus_checkout(w, cx, &s1);
                            },
                        ))
                        .child(gift_button("plus-gift", light, gift.clone())),
                );
        } else {
            let sub = overview.as_ref().and_then(|o| o.plus.clone());
            let status = match &sub {
                None if overview.as_ref().is_some_and(|o| o.staff) => {
                    t("Comes with your Zrzur Staff badge").into_owned()
                }
                None => String::new(),
                Some(sub) => {
                    let date = super::plus::date(Some(&sub.current_period_end));
                    let key = match sub.source {
                        v0::PlusSource::Gift { .. } => "Gifted Feather, ends on {date}",
                        v0::PlusSource::Grant => "Given by Zrzur, ends on {date}",
                        // a year paid once never renews
                        v0::PlusSource::Prepaid => {
                            "Paid for a year. Ends on {date}, nothing renews."
                        }
                        _ if matches!(
                            sub.status,
                            v0::SubscriptionStatus::PastDue | v0::SubscriptionStatus::Incomplete
                        ) =>
                        {
                            "Your last payment didn't go through. Update your payment method; Feather continues until {date} while the payment is retried."
                        }
                        _ if sub.cancel_at_period_end => "Cancelled, ends on {date}",
                        _ => "Renews on {date}",
                    };
                    t_args(key, &[("date", arg(date))])
                }
            };
            let s3 = state.clone();
            bottom = bottom
                .child(
                    hrow()
                        .flex_wrap()
                        .gap(px(8.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.fg_primary)
                        .child(drawn_feather_art(current_art, 30., false))
                        .child(t("You have Zrzur Feather").into_owned())
                        .child(
                            div()
                                .font_weight(FontWeight::NORMAL)
                                .text_size(px(13.))
                                .text_color(p.fg_muted)
                                .child(status),
                        ),
                )
                .child(
                    hrow()
                        .flex_wrap()
                        .gap(px(10.))
                        .mt(px(12.))
                        .child(pink_button(
                            "plus-manage",
                            grad,
                            t("Manage subscription").into_owned(),
                            move |_, cx| {
                                s3.update(cx, |s, cx| {
                                    s.open_settings(
                                        SettingsTarget::User("subscriptions".into()),
                                        cx,
                                    )
                                });
                            },
                        ))
                        .child(gift_button("plus-gift", light, gift.clone())),
                );
        }
        // InkStroke: one stroke of crimson, thinning out
        let ink = div()
            .w_full()
            .h(px(3.))
            .mt(px(4.))
            .rounded_full()
            .bg(linear_gradient(
                if crate::ui::is_rtl() { 270. } else { 90. },
                linear_color_stop(gpui::rgb(0xFF6B8E), 0.),
                linear_color_stop(
                    Hsla {
                        a: 0.,
                        ..billing::premium_fill()
                    },
                    1.,
                ),
            ));
        page = page.child(
            v_flex()
                .gap(px(18.))
                .pt(px(8.))
                .px(px(4.))
                .child(top)
                .child(bottom)
                .child(ink),
        );

        // ---------------------------------------------------- compare
        let mb = |b: u64| billing::format_megabytes(b);
        let stream =
            |l: &v0::PlanLimits| format!("{}p {} fps", l.video_resolution[1], l.video_framerate);
        let limit = |free: u32, plus: u32, fallback: (u32, u32)| {
            (
                if free > 0 { free } else { fallback.0 },
                if plus > 0 { plus } else { fallback.1 },
            )
        };
        let (fs, ps) = limit(plans.free.servers, plans.plus.servers, (100, 200));
        let (fv, pv) = limit(plans.free.voice_clips, plans.plus.voice_clips, (0, 0));
        let (fr, pr) = limit(plans.free.reminders, plans.plus.reminders, (0, 0));
        let n = |v: u32| billing::digits(v as u64);
        // (icon or "badge", label, free, plus or a check)
        let mut rows: Vec<(&str, String, Option<String>, Option<String>)> = vec![
            (
                "text-aa",
                t("Message length").into_owned(),
                Some(n(plans.free.message_length)),
                Some(n(plans.plus.message_length)),
            ),
            (
                "upload-simple",
                t("Uploads").into_owned(),
                Some(mb(plans.free.attachments)),
                Some(mb(plans.plus.attachments)),
            ),
            (
                "monitor-arrow-up",
                t("Screen share").into_owned(),
                Some(stream(&plans.free)),
                Some(stream(&plans.plus)),
            ),
            (
                "users-three",
                t("Servers you can join").into_owned(),
                Some(n(fs)),
                Some(n(ps)),
            ),
            // own stickers: the server sends these limits per account, the plan table does not
            (
                "sticker",
                t("Your stickers").into_owned(),
                Some(n(
                    crate::ui::settings::server::stickers::USER_STICKERS_FREE as u32
                )),
                Some(n(
                    crate::ui::settings::server::stickers::USER_STICKERS_PLUS as u32
                )),
            ),
        ];
        if pv > 0 {
            rows.push((
                "waveform",
                t("Voice clips a month").into_owned(),
                Some(n(fv)),
                Some(n(pv)),
            ));
        }
        if pr > 0 {
            rows.push((
                "bell-ringing",
                t("Reminders at once").into_owned(),
                Some(n(fr)),
                Some(n(pr)),
            ));
        }
        if plans.hq_lounge {
            rows.push((
                "chats-circle",
                t("The Feather lounge in Zrzur HQ").into_owned(),
                None,
                None,
            ));
        }
        rows.push((
            "feather",
            t("Wings").into_owned(),
            Some(t("Paid").into_owned()),
            Some(tf("{0} included", &[arg(n(plans.plus_free_supercharges))])),
        ));
        rows.push((
            "badge",
            t("Feather badge").into_owned(),
            Some(t("No badge").into_owned()),
            Some(t("Yes, hide it any time").into_owned()),
        ));
        rows.push((
            "shield-check",
            t("Discover review").into_owned(),
            Some(t("Normal queue").into_owned()),
            Some(t("First in line").into_owned()),
        ));

        let border = tk.card_border;
        // a narrow window: narrower values and no pictures, so that the long
        // German words stay whole
        let phone = crate::ui::screens::phone();
        let (free_w, plus_w) = if phone { (96., 100.) } else { (120., 140.) };
        // the wider side is where the names start
        let (side, end) = if phone { (12., 4.) } else { (16., 8.) };
        let (left, right) = if crate::ui::is_rtl() {
            (end, side)
        } else {
            (side, end)
        };
        let cell = |w: f32| {
            div()
                .flex_none()
                .w(px(w))
                .py(px(8.))
                .px(px(if phone { 2. } else { 8. }))
                .text_center()
        };
        let mut table = v_flex()
            .w_full()
            .rounded(px(14.))
            .border_1()
            .border_color(border)
            .bg(tk.card_bg)
            .overflow_hidden();
        table = table.child(
            hrow()
                .min_h(px(40.))
                .pl(px(left))
                .pr(px(right))
                .border_b_1()
                .border_color(border)
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(div().flex_1())
                .child(
                    cell(free_w)
                        .text_color(p.fg_muted)
                        .child(t("Free").into_owned()),
                )
                .child(
                    cell(plus_w)
                        .text_color(premium_text)
                        .child(t("Zrzur Feather").into_owned()),
                ),
        );
        let count = rows.len();
        for (i, (glyph, label, free, plus)) in rows.into_iter().enumerate() {
            let art: AnyElement = if glyph == "badge" {
                drawn_feather_art(current_art, 22., false).into_any_element()
            } else {
                billing::icon(glyph, 20., premium_text)
            };
            table = table.child(
                hrow()
                    .min_h(px(52.))
                    .pl(px(left))
                    .pr(px(right))
                    .when(i + 1 < count, |d| d.border_b_1().border_color(border))
                    .child(
                        hrow()
                            .flex_1()
                            .min_w_0()
                            .gap(px(12.))
                            .text_size(px(if phone { 13. } else { 14. }))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.fg_primary)
                            .when(!phone, |d| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .size(px(24.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(art),
                                )
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .py(px(6.))
                                    .when(crate::ui::is_rtl(), |d| d.text_right())
                                    .child(label),
                            ),
                    )
                    .child(
                        cell(free_w)
                            .text_size(px(if phone { 12. } else { 13. }))
                            .text_color(p.fg_muted)
                            .child(free.unwrap_or_else(|| "\u{2014}".into())),
                    )
                    .child(
                        cell(plus_w)
                            .text_size(px(if phone { 13. } else { 14. }))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.fg_primary)
                            .flex()
                            .justify_center()
                            .child(match plus {
                                Some(s) => {
                                    div().min_w_0().text_center().child(s).into_any_element()
                                }
                                None => billing::icon("check", 18., premium_text),
                            }),
                    ),
            );
        }
        page = page.child(table);

        // ---------------------------------------------------- journey
        let mut row = hrow().w_full().gap(px(8.)).items_start();
        for (m, art, label) in steps.iter() {
            let reached = months >= *m;
            let current = current_step == Some(*m);
            let next = next_step == Some(*m);
            row = row.child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if current { premium_text } else { p.fg_muted })
                    .child(
                        div()
                            .opacity(if reached {
                                1.
                            } else if next {
                                0.55
                            } else {
                                0.35
                            })
                            .child(drawn_feather_art(art, 44., false)),
                    )
                    .child(div().text_center().child(label.clone())),
            );
        }
        page = page.child(
            section(t("Your feather grows with you").into_owned())
                .child(v_flex().px(px(16.)).pt(px(18.)).pb(px(16.)).child(row))
                .render(&p),
        );

        // ---------------------------------------------------- footer
        if !active {
            let s4 = state.clone();
            page = page.child(
                v_flex()
                    .items_on_start()
                    .gap(px(8.))
                    .child(pink_button("plus-buy-2", grad, tf("Get Feather for {0}/month", &[arg(price.clone())]), move |w, cx| {
                        billing::open_plus_checkout(w, cx, &s4);
                    }))
                    .child(div().text_size(px(12.)).text_color(p.fg_muted).child(crate::ui::dir_text::says(tf(
                        "{0} a month, renews automatically until you cancel. Cancel any time in Settings, Subscriptions.",
                        &[arg(price.clone())],
                    ))))
                    .child(
                        hrow()
                            .items_start()
                            .gap(px(8.))
                            .text_size(px(13.))
                            .text_color(p.fg_secondary)
                            .child(div().flex_none().mt(px(2.)).child(billing::icon("gift", 16., premium_text)))
                            .child(div().flex_1().min_w_0().child(crate::ui::dir_text::says(t("Gift Feather to a friend: one payment, straight onto their account, with a note from you. 1 month, 3 months or a year.")))),
                    ),
            );
        }

        // ---------------------------------------------------- story
        let para = |text: String| {
            div()
                .max_w(px(560.))
                .self_on_start()
                .text_size(px(14.))
                .line_height(px(24.))
                .text_color(p.fg_secondary)
                .child(text)
        };
        let item = |glyph: &str, color: Hsla, text: String| {
            hrow()
                .items_start()
                .gap(px(9.))
                .text_size(px(13.))
                .line_height(px(19.))
                .text_color(p.fg_secondary)
                .child(
                    div()
                        .flex_none()
                        .mt(px(1.))
                        .child(billing::icon(glyph, 16., color)),
                )
                .child(div().flex_1().min_w_0().child(text))
        };
        let green = gpui::rgb(0x3FB68B).into();
        let column = |title: String, items: Vec<gpui::Div>| {
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .mb(px(10.))
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.fg_primary)
                        .child(title),
                )
                .child(v_flex().gap(px(9.)).children(items))
        };
        let story = v_flex()
            .gap(px(12.))
            .mt(px(8.))
            .pt(px(22.))
            .px(px(4.))
            .border_t_1()
            .border_color(billing::premium().opacity(0.3))
            .child(
                hrow().gap(px(10.)).child(drawn_feather_art(current_art, 30., false)).child(
                    div()
                        .text_size(px(18.))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(premium_text)
                        .child(t("Why Plus exists").into_owned()),
                ),
            )
            .child(para(
                t("Hi! Zrzur is built by one person: me. I write the code, run the servers and keep everything working, as a volunteer, in my free time.")
                    .into_owned(),
            ))
            .child(para(
                t("So far I have paid for all of it out of my own pocket. Zrzur keeps growing, and every new person means more servers, more storage and more bandwidth. Plus is how Zrzur keeps up with it.")
                    .into_owned(),
            ))
            .child(
                hrow()
                    .items_start()
                    .gap(px(24.))
                    .mt(px(6.))
                    .child(column(
                        t("Where your Plus goes").into_owned(),
                        vec![
                            item("cpu", premium_text, t("Servers for messages, calls and streams").into_owned()),
                            item("cloud", premium_text, t("Storage for the files, pictures and emoji you share").into_owned()),
                            item("code", premium_text, t("Time to build new features and fix bugs").into_owned()),
                            item("shield-check", premium_text, t("Keeping Zrzur safe for everyone").into_owned()),
                        ],
                    ))
                    .child(column(
                        t("What stays free").into_owned(),
                        vec![
                            item("chats-circle", green, t("Chatting with friends and in servers").into_owned()),
                            item("phone", green, t("Voice and video calls").into_owned()),
                            item("house", green, t("Creating and running your own servers").into_owned()),
                        ],
                    )),
            )
            .child(
                hrow()
                    .gap(px(8.))
                    .mt(px(6.))
                    .text_size(px(14.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.fg_primary)
                    .child(billing::icon("heart", 16., billing::premium()))
                    .child(crate::ui::dir_text::says(t("Thank you for helping Zrzur grow."))),
            );
        page = page.child(story);
        page.into_any_element()
    }
}
