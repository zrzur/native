//! (lane setx) Profile → Badges (`badges`), ported from the web's
//! `settings/user/badges/MyBadges.tsx` with `parts.tsx` (Showcase, Shelf,
//! Grid, Tile, Pill, Meter), `programsApi.ts` (`programOf`,
//! `applicationsOpen`) and `ProgramChecklist.tsx`:
//! your collection, the badges you hold (show / hide on the profile), the
//! creator / beta / bug programs, the badges you can earn and past badges.
//! `GET /badges/@me`, `PATCH /badges/@me/:badge`, `POST /beta/@me/*`.
//!
//! "Report a bug" opens the bug report page (`feedback/report`,
//! [`super::bug_report`]). The staff tools (badge / beta admin, bug queue)
//! are left out like the web's builds without `STAFF_TOOLS_ENABLED`.
//! "Check and apply" opens the program dialog and "Your applications"
//! lists where each stands ([`super::programs`]).

use gpui::{
    AnyElement, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
    px, relative,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_i18n::t;

use super::parts::{self, Variant, card_border, hrow, row, section, text};
use super::setx_kit::{self as kit, Load, start, tx};
use crate::state::{AppState, SettingsTarget};
use crate::theme::Palette;
use crate::ui::colors;
use crate::ui::profile::badges as catalog;

/// (id, tier, retired) of `BADGES` in `catalog.ts`, in its order.
const BADGES: &[(&str, u8, bool)] = &[
    ("founder", 2, false),
    ("staff", 2, false),
    ("developer", 1, false),
    ("platform_moderator", 1, false),
    ("partner", 1, false),
    ("super_creator", 2, false),
    ("content_creator", 1, false),
    ("creator", 1, false),
    ("verified_server_owner", 1, true),
    ("verified_bot_developer", 1, false),
    ("elite_bug_hunter", 2, false),
    ("community_helper", 1, false),
    ("bug_hunter", 1, false),
    ("big_community", 1, false),
    ("community_builder", 0, false),
    ("beta_tester", 0, false),
    ("beta_veteran", 1, false),
    ("plus", 1, false),
    ("early_supporter", 1, false),
    ("early_adopter", 0, false),
    ("three_years", 1, false),
    ("one_year", 0, false),
    ("translator", 0, true),
    ("responsible_disclosure", 1, true),
    ("supporter", 0, true),
    ("reserved_1", 0, true),
    ("reserved_2", 0, true),
];

const SUPER_CREATOR_DAYS: u64 = 180;

fn meta(id: &str) -> Option<(u8, bool)> {
    if let Some(n) = id.strip_prefix("years_").and_then(|n| n.parse::<u8>().ok()) {
        return Some((if n >= 3 { 1 } else { 0 }, false));
    }
    BADGES
        .iter()
        .find(|(b, ..)| *b == id)
        .map(|(_, tier, retired)| (*tier, *retired))
}

fn is_anniversary(id: &str) -> bool {
    id == "one_year" || id == "three_years" || id.starts_with("years_")
}

/// `PROGRAM_BADGE` reversed (`programOf`).
fn program_of(badge: &str) -> Option<&'static str> {
    match badge {
        "partner" => Some("partner"),
        "server_verified" => Some("verified_server"),
        "verified_bot_developer" => Some("verified_bot"),
        "content_creator" => Some("content_creator"),
        _ => None,
    }
}

/// The badge's "how to earn it" line (`useBadgeText().earn`).
fn earn(id: &str) -> String {
    crate::ui::pages::badge_data::TEXTS
        .iter()
        .find(|x| x.0 == id)
        .map(|x| t(x.3).into_owned())
        .unwrap_or_default()
}

fn tier_label(tier: u8) -> Option<String> {
    match tier {
        2 => Some(t("Top tier").into_owned()),
        1 => Some(t("Rare").into_owned()),
        _ => None,
    }
}

/// `BadgeMark` with a state: `locked` (not earned) and `quiet` (hidden or
/// past) are drawn faded.
pub(super) fn mark(id: &str, size: f32, faded: bool) -> AnyElement {
    mark_state(id, size, faded.then_some(catalog::BadgeState::Quiet))
}

/// (lane badges) `BadgeMark` (art only) with its `state`: `locked` and
/// `quiet` drawn as the web's filters (grayscale, brightness, 0.6 opacity).
pub(super) fn mark_state(id: &str, size: f32, state: Option<catalog::BadgeState>) -> AnyElement {
    catalog::badge_mark(id, size, catalog::BadgeMode::Art, state, "settings")
        .unwrap_or_else(|| div().flex_none().size(px(size)).into_any_element())
}

/// `Pill` of `parts.tsx`: 20 high, 11/700; tier and tone colours.
fn pill(
    p: &Palette,
    label: impl Into<SharedString>,
    tier: Option<u8>,
    tone: Option<&str>,
) -> AnyElement {
    let (bg, fg): (gpui::Hsla, gpui::Hsla) = match (tier, tone) {
        (Some(2), _) => (gpui::rgba(0xE8B04A2E).into(), gpui::rgb(0xF0C46A).into()),
        (Some(1), _) | (_, Some("accent")) => (p.accent.opacity(0.18), p.accent_text),
        (_, Some("warn")) => (gpui::rgba(0xF5C45133).into(), p.fg_primary),
        _ => (p.bg_input, p.fg_secondary),
    };
    div()
        .flex_none()
        .h(px(20.))
        .px(px(8.))
        .flex()
        .items_center()
        .rounded(px(999.))
        .bg(bg)
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .text_color(fg)
        .whitespace_nowrap()
        .child(label.into())
        .into_any_element()
}

struct Shown {
    id: String,
    grant: Option<Value>,
}

pub struct MyBadgesPage {
    state: Entity<AppState>,
    data: Load,
    busy: bool,
    error: Option<String>,
    /// `programsApi.mine` (empty when it fails)
    applications: Vec<Value>,
}

impl MyBadgesPage {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            state,
            data: Load::Loading,
            busy: false,
            error: None,
            applications: vec![],
        };
        this.refetch(cx);
        this
    }

    fn refetch(&mut self, cx: &mut Context<Self>) {
        kit::load(
            &self.state,
            cx,
            |api| async move { api.my_badge_applications().await },
            |this: &mut Self, l| {
                this.applications = l
                    .value()
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
            },
        );
        kit::load(
            &self.state,
            cx,
            |api| async move { api.badges_mine().await },
            |this: &mut Self, l| {
                // keep the page on a failed refetch (`run` shows the error)
                if this.data.value().is_none() || matches!(l, Load::Ready(_)) {
                    this.data = l;
                }
            },
        );
    }

    /// `run`: one action, then a refetch; its error above the page.
    fn run<Fut>(&mut self, call: impl FnOnce(zrzur_core::Api) -> Fut, cx: &mut Context<Self>)
    where
        Fut: std::future::Future<Output = Result<Value, zrzur_core::ApiError>> + Send + 'static,
    {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        crate::ui::api_call(&self.state, cx, call, |this: &mut Self, r, cx| {
            this.busy = false;
            if let Err(e) = r {
                this.error = Some(e);
            }
            this.refetch(cx);
            cx.notify();
        });
        cx.notify();
    }

    fn held(&self, data: &Value, cx: &gpui::App) -> Vec<Shown> {
        let now = chrono::Utc::now().timestamp_millis();
        let holds = |g: &Value| {
            g["revoked_at"].is_null() && kit::ms(&g["expires_at"]).is_none_or(|e| e > now)
        };
        let mut shown: Vec<Shown> = data["badges"]
            .as_array()
            .map(|l| {
                l.iter()
                    .filter(|g| {
                        holds(g)
                            && !is_anniversary(kit::s(g, "badge"))
                            && meta(kit::s(g, "badge")).is_some()
                    })
                    .map(|g| Shown {
                        id: kit::s(g, "badge").to_owned(),
                        grant: Some(g.clone()),
                    })
                    .collect()
            })
            .unwrap_or_default();
        if data["plus"].as_bool() == Some(true) {
            shown.push(Shown {
                id: "plus".into(),
                grant: None,
            });
        }
        // early adopter and the anniversary come from the account's bits
        let s = self.state.read(cx);
        if let Some(me) = s.store.me() {
            for id in catalog::badge_ids(me) {
                if (id == "early_adopter" || is_anniversary(&id))
                    && !shown.iter().any(|x| x.id == id)
                {
                    shown.push(Shown { id, grant: None });
                }
            }
        }
        let prio = |id: &str| {
            BADGES
                .iter()
                .position(|(b, ..)| *b == id)
                .unwrap_or(BADGES.len())
        };
        shown.sort_by_key(|x| prio(&x.id));
        shown
    }
}

impl Render for MyBadgesPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let page = v_flex().w_full().min_w_0().gap(px(32.));
        let empty = |body: AnyElement| {
            v_flex()
                .w_full()
                .items_center()
                .gap(px(10.))
                .px(px(8.))
                .py(px(20.))
                .text_size(px(14.))
                .text_color(p.fg_muted)
                .child(body)
        };
        let data = match self.data.clone() {
            Load::Loading => {
                return page
                    .child(empty(
                        div().child(t("Loading…").into_owned()).into_any_element(),
                    ))
                    .into_any_element();
            }
            Load::Failed(e) => {
                let view = cx.entity().downgrade();
                return page
                    .child(empty(
                        v_flex()
                            .items_center()
                            .gap(px(10.))
                            .child(e)
                            .child(
                                parts::button(&p, "badges-retry", t("Try again"), Variant::Tonal)
                                    .on_click(move |_, _, cx| {
                                        let _ = view.update(cx, |this, cx| this.refetch(cx));
                                    }),
                            )
                            .into_any_element(),
                    ))
                    .into_any_element();
            }
            Load::Ready(v) => v,
        };
        let held = self.held(&data, cx);
        let years = held
            .iter()
            .find(|x| is_anniversary(&x.id))
            .and_then(|x| match x.id.as_str() {
                "one_year" => Some(1),
                "three_years" => Some(3),
                other => other
                    .strip_prefix("years_")
                    .and_then(|n| n.parse::<u32>().ok()),
            });
        let collectable = BADGES
            .iter()
            .filter(|(id, _, retired)| !retired && *id != "founder")
            .count();
        let mut out = page;
        if let Some(e) = &self.error {
            out = out.child(start(div().text_size(px(13.)).text_color(p.danger)).child(e.clone()));
        }

        // `Showcase`
        let fill = (held.len() as f32 / collectable.max(1) as f32).min(1.);
        let mut shelf = hrow().flex_wrap().gap(px(8.));
        for x in &held {
            let (name, _) = catalog::text(&x.id);
            let quiet = x
                .grant
                .as_ref()
                .is_some_and(|g| g["hidden"].as_bool() == Some(true));
            let hover = p.hover;
            shelf = shelf.child(
                v_flex()
                    .id(SharedString::from(format!("shelf-{}", x.id)))
                    .w(px(92.))
                    .items_center()
                    .gap(px(8.))
                    .pt(px(12.))
                    .px(px(2.))
                    .pb(px(10.))
                    .rounded(px(12.))
                    .hover(move |d| d.bg(hover))
                    .child(mark(&x.id, 48., quiet))
                    .child(
                        div()
                            .w_full()
                            .text_center()
                            .text_size(px(12.))
                            .line_height(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.fg_secondary)
                            .child(crate::ui::dir_text::says_wrap(name)),
                    ),
            );
        }
        let showcase = v_flex()
            .w_full()
            .gap(px(18.))
            .p(px(20.))
            .rounded(px(crate::ui::kit::shape::card()))
            .border_1()
            .border_color(card_border())
            .bg(p.card)
            .child(
                hrow()
                    .w_full()
                    .flex_wrap()
                    .items_end()
                    .justify_between()
                    .gap(px(16.))
                    .child(
                        v_flex()
                            .child(start(text(
                                t("Your collection"),
                                16.,
                                22.,
                                FontWeight::BOLD,
                                p.fg_primary,
                            )))
                            .child(start(
                                text(
                                    tx(
                                        "{0} of {1} badges",
                                        &[&held.len().to_string(), &collectable.to_string()],
                                    ),
                                    13.,
                                    18.,
                                    FontWeight::NORMAL,
                                    p.fg_muted,
                                )
                                .mt(px(2.)),
                            )),
                    )
                    .child(
                        div()
                            .w(px(220.))
                            .h(px(6.))
                            .rounded(px(999.))
                            .bg(p.fg_primary.opacity(0.08))
                            .overflow_hidden()
                            .flex()
                            .when(crate::ui::is_rtl(), |d| d.justify_end())
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(fill))
                                    .rounded(px(999.))
                                    .bg(p.accent),
                            ),
                    ),
            )
            .child(if held.is_empty() {
                start(div().text_size(px(14.)).text_color(p.fg_secondary))
                    .child(crate::ui::dir_text::says(t(
                        "No badges yet. Each one below says how to earn it.",
                    )))
                    .into_any_element()
            } else {
                shelf.into_any_element()
            });
        out = out.child(showcase);

        // Your badges
        if !held.is_empty() {
            let mut sec = section(t("Your badges"))
                .description(t("Turn a badge off to hide it from your profile."));
            for x in &held {
                let (name, description) = catalog::text(&x.id);
                let (tier, retired) = meta(&x.id).unwrap_or((0, false));
                let mut title = hrow().flex_wrap().items_center().gap(px(6.));
                if let Some(l) = tier_label(tier) {
                    title = title.child(pill(&p, l, Some(tier), None));
                }
                if retired {
                    title = title.child(pill(&p, t("Historical"), None, None));
                }
                let meta_line = match &x.grant {
                    Some(g) => {
                        let mut l = tx(
                            "Earned {0}",
                            &[&kit::long_date(kit::ms(&g["granted_at"]).unwrap_or(0))],
                        );
                        if let Some(e) = kit::ms(&g["expires_at"]) {
                            l.push_str(&format!(" · {}", tx("Until {0}", &[&kit::long_date(e)])));
                        }
                        l
                    }
                    None => t("Given automatically").into_owned(),
                };
                let mut r = row(SharedString::from(format!("held-{}", x.id)), name)
                    .icon_el(mark(&x.id, 32., false))
                    .title_extra(title)
                    .description_el(
                        v_flex()
                            .child(crate::ui::dir_text::says(&description))
                            .child(
                                div()
                                    .mt(px(2.))
                                    .text_size(px(12.))
                                    .text_color(p.fg_muted)
                                    .child(meta_line),
                            ),
                    );
                if let Some(g) = &x.grant {
                    let hidden = g["hidden"].as_bool() == Some(true);
                    let (id, view) = (x.id.clone(), cx.entity().downgrade());
                    r = r.control(parts::toggle(
                        &p,
                        SharedString::from(format!("held-t-{}", x.id)),
                        !hidden,
                        move |_, _, cx| {
                            let id = id.clone();
                            let _ =
                                view.update(cx, |this, cx| {
                                    this.run(
                                        move |api| async move {
                                            api.badge_set_hidden(&id, !hidden).await
                                        },
                                        cx,
                                    )
                                });
                        },
                    ));
                }
                sec = sec.row(r);
            }
            out = out.child(sec.render(&p));
        }

        // Programs
        let creator = &data["creator"];
        let standing = creator["standing"].as_str();
        let mut creator_title = hrow().items_center().gap(px(6.));
        if let Some(sd) = standing {
            let label = match sd {
                "Active" => t("Active creator"),
                "Suspended" => t("Suspended"),
                _ => t("Revoked"),
            };
            creator_title = creator_title.child(pill(
                &p,
                label,
                None,
                Some(if sd == "Active" { "accent" } else { "warn" }),
            ));
        }
        let creator_line = match standing {
            None => t("Creators make profile designs and decorations. The Zrzur team invites creators; making bots is separate and never needs this.").into_owned(),
            Some(_) => {
                let published = creator["published"].as_u64().unwrap_or(0).to_string();
                let rest = if creator["eligible"].as_bool() == Some(true) {
                    let designs = creator["super_creator_designs"].as_u64().unwrap_or(25).to_string();
                    let days = creator["super_creator_days"].as_u64().filter(|d| *d > 0).unwrap_or(SUPER_CREATOR_DAYS).to_string();
                    tx("Super Creator is chosen by the team after at least {0} approved, published designs and {1} days in the creator program.", &[&designs, &days])
                } else {
                    t("Publish a design to get the Creator badge.").into_owned()
                };
                format!("{} · {rest}", tx("Published designs: {0}", &[&published]))
            }
        };
        let beta = &data["beta"];
        let beta_status = beta["status"].as_str();
        let mut beta_title = hrow().items_center().gap(px(6.));
        if let Some(bs) = beta_status {
            let label = match bs {
                "Requested" => t("Waiting for approval"),
                "Invited" => t("Invited"),
                "Active" => t("Active tester"),
                "Completed" => t("Completed"),
                _ => t("Not in the program"),
            };
            beta_title =
                beta_title.child(pill(&p, label, None, (bs == "Active").then_some("accent")));
        }
        let beta_line = match beta_status {
            Some("Active") => {
                let features: Vec<&str> = beta["features"].as_array().map(|f| f.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
                if features.is_empty() {
                    t("No beta features are open to you right now.").into_owned()
                } else {
                    tx("Beta features you can use: {0}", &[&features.join(", ")])
                }
            }
            Some("Completed") => t("You completed the beta. The team approves Beta Veteran when you sent at least 3 reviewed feedback reports or 1 confirmed bug report during the cycle.").into_owned(),
            Some(_) => t("The team will let you know when you are in.").into_owned(),
            None => t("The beta is closed: ask to join and the team may invite you.").into_owned(),
        };
        let view = cx.entity().downgrade();
        let beta_action = |id: &'static str,
                           label: std::borrow::Cow<'static, str>,
                           variant: Variant,
                           action: &'static str| {
            let view = view.clone();
            parts::button(&p, id, label, variant)
                .when(self.busy, |d| d.opacity(0.5))
                .on_click(move |_, _, cx| {
                    let _ = view.update(cx, |this, cx| {
                        this.run(move |api| async move { api.beta_action(action).await }, cx)
                    });
                })
        };
        let mut beta_controls = hrow().flex_wrap().gap(px(6.));
        if beta_status.is_none() {
            beta_controls = beta_controls.child(beta_action(
                "beta-request",
                t("Ask to join"),
                Variant::Tonal,
                "request",
            ));
        }
        if beta_status == Some("Invited") {
            beta_controls = beta_controls.child(beta_action(
                "beta-accept",
                t("Accept invitation"),
                Variant::Filled,
                "accept",
            ));
        }
        if beta_status == Some("Active") {
            let st = self.state.clone();
            beta_controls = beta_controls.child(
                parts::button(&p, "beta-feedback", t("Send feedback"), Variant::Tonal).on_click(
                    move |_, _, cx| {
                        st.update(cx, |s, cx| {
                            s.open_settings(SettingsTarget::User("feedback".into()), cx)
                        });
                    },
                ),
            );
        }
        if matches!(beta_status, Some("Active" | "Invited" | "Requested")) {
            beta_controls = beta_controls.child(beta_action(
                "beta-leave",
                t("Leave the beta"),
                Variant::Text,
                "leave",
            ));
        }
        let verified = data["bugs"]["verified"].as_u64().unwrap_or(0).to_string();
        let st = self.state.clone();
        let programs = section(t("Programs"))
            .row(row("prog-creator", t("Creator program")).icon_el(mark("creator", 32., false)).title_extra(creator_title).description(creator_line))
            .row(row("prog-beta", t("Beta program")).icon_el(mark("beta_tester", 32., false)).title_extra(beta_title).description(beta_line).control(beta_controls))
            .row(
                row("prog-bugs", t("Bug reports"))
                    .icon_el(mark("bug_hunter", 32., false))
                    .title_extra(pill(&p, tx("Verified: {0}", &[&verified]), None, None))
                    .description(t("Bug Hunter comes with your first verified report. Security reports stay private and never appear on your profile."))
                    .control(parts::button(&p, "prog-bug-report", t("Report a bug"), Variant::Tonal).on_click(move |_, _, cx| {
                        st.update(cx, |s, cx| s.open_settings(SettingsTarget::User("feedback/report".into()), cx));
                    })),
            );
        out = out.child(programs.render(&p));

        // Badges you can earn
        let year_count = years.unwrap_or(0);
        let open = self.state.read(cx).config.as_ref().is_some_and(|c| {
            c.features
                .get("badge_applications")
                .and_then(Value::as_bool)
                == Some(true)
        });
        let earnable: Vec<&(&str, u8, bool)> = BADGES
            .iter()
            .filter(|(id, _, retired)| {
                !retired
                    && *id != "founder"
                    && !held.iter().any(|x| x.id == *id)
                    && !(*id == "one_year" && year_count >= 1)
                    && !(*id == "three_years" && year_count >= 3)
            })
            .collect();
        let mut tiles: Vec<AnyElement> = vec![];
        for (id, tier, _) in earnable {
            let (name, _) = catalog::text(id);
            let mut title = hrow().items_center().gap(px(6.)).min_w_0().child(
                crate::ui::settings::parts::text_one(
                    name,
                    14.,
                    20.,
                    FontWeight::BOLD,
                    p.fg_primary,
                )
                .truncate(),
            );
            if let Some(l) = tier_label(*tier) {
                title = title.child(pill(&p, l, Some(*tier), None));
            }
            let mut body = v_flex().flex_1().min_w_0().gap(px(3.)).child(title).child(
                start(
                    div()
                        .text_size(px(13.))
                        .line_height(px(17.))
                        .text_color(p.fg_secondary),
                )
                .child(crate::ui::dir_text::says(earn(id))),
            );
            if open && program_of(id).is_some() {
                let st = self.state.clone();
                let me = cx.entity().downgrade();
                let program = program_of(id).unwrap_or_default();
                body = body.child(
                    hrow().child(
                        parts::button(
                            &p,
                            SharedString::from(format!("apply-{id}")),
                            t("Check and apply"),
                            Variant::Tonal,
                        )
                        .on_click(move |_, window, cx| {
                            let me = me.clone();
                            let changed: super::programs::Changed =
                                std::rc::Rc::new(move |cx: &mut gpui::App| {
                                    let _ = me.update(cx, |this, cx| this.refetch(cx));
                                });
                            super::programs::open_program_dialog(
                                &st, program, None, None, changed, window, cx,
                            );
                        }),
                    ),
                );
            }
            tiles.push(
                hrow()
                    .flex_1()
                    .min_w(px(250.))
                    .items_start()
                    .gap(px(12.))
                    .p(px(12.))
                    .rounded(px(crate::ui::kit::shape::card()))
                    .border_1()
                    .border_color(card_border())
                    .bg(p.card)
                    .child(mark_state(id, 40., Some(catalog::BadgeState::Locked)))
                    .child(body)
                    .into_any_element(),
            );
        }
        // `repeat(auto-fill, minmax(250px, 1fr))`: empty fillers keep the
        // last row's tiles one column wide instead of stretching them
        for _ in 0..3 {
            tiles.push(div().flex_1().min_w(px(250.)).h(px(0.)).into_any_element());
        }
        let st = self.state.clone();
        let earn_sec = v_flex()
            .gap(px(10.))
            .min_w_0()
            .child(start(
                text(
                    t("Badges you can earn"),
                    12.,
                    16.,
                    FontWeight::SEMIBOLD,
                    p.fg_muted,
                )
                .px(px(2.)),
            ))
            .child(
                hrow().child(
                    parts::button(
                        &p,
                        "badge-guide",
                        t("How every badge is earned"),
                        Variant::Text,
                    )
                    .on_click(move |_, _, cx| {
                        st.update(cx, |s, cx| {
                            s.close_settings(cx);
                            s.navigate(crate::state::Route::Badges, cx);
                        });
                    }),
                ),
            )
            .child(
                hrow()
                    .w_full()
                    .flex_wrap()
                    .items_stretch()
                    .gap(px(10.))
                    .children(tiles),
            );
        out = out.child(earn_sec);
        if !self.applications.is_empty() {
            let me = cx.entity().downgrade();
            let changed: super::programs::Changed = std::rc::Rc::new(move |cx: &mut gpui::App| {
                let _ = me.update(cx, |this, cx| this.refetch(cx));
            });
            let apps = self.applications.clone();
            out = out.child(super::programs::applications_section(
                &p,
                &self.state,
                &apps,
                changed,
                cx,
            ));
        }

        // Past badges
        let now = chrono::Utc::now().timestamp_millis();
        let past: Vec<Value> = data["badges"]
            .as_array()
            .map(|l| {
                l.iter()
                    .filter(|g| {
                        !(g["revoked_at"].is_null()
                            && kit::ms(&g["expires_at"]).is_none_or(|e| e > now))
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        if !past.is_empty() {
            let mut sec = section(t("Past badges"));
            for g in past.iter().filter(|g| meta(kit::s(g, "badge")).is_some()) {
                let id = kit::s(g, "badge");
                let reason = match g["revoke_reason"].as_str() {
                    Some("expired") => t("Expired"),
                    _ if g["revoked_at"].is_null() && !g["expires_at"].is_null() => t("Expired"),
                    Some("no longer eligible") => t("No longer eligible"),
                    _ => t("Removed"),
                };
                let end = kit::ms(&g["revoked_at"])
                    .or(kit::ms(&g["expires_at"]))
                    .map(kit::long_date)
                    .unwrap_or_default();
                sec = sec.row(
                    row(
                        SharedString::from(format!("past-{id}")),
                        catalog::text(id).0,
                    )
                    .icon_el(mark(id, 32., true))
                    .description(tx(
                        "{0} – {1}",
                        &[
                            &kit::long_date(kit::ms(&g["granted_at"]).unwrap_or(0)),
                            &end,
                        ],
                    ))
                    .control(pill(&p, reason, None, None)),
                );
            }
            out = out.child(sec.render(&p));
        }
        out.into_any_element()
    }
}
