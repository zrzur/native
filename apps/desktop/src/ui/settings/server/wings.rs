//! The Wings page, ported from the web's `settings/server/WingsSettings.tsx`
//! (`WingsSettings`, `PerksSection`): the server's level and how far the
//! next one is, the perks bought with Wings (turn on or off, their order),
//! and what every level unlocks. Giving Wings opens the Wings window
//! (`modals::plus_wings::open_supercharge_server`); nothing here pays.

use gpui::{
    AnyElement, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
    px,
};
use gpui_component::{Icon, v_flex};
use gpui_kit_assets::IconName as L;
use serde_json::Value;
use zrzur_i18n::t;
use zrzur_logic::client::server_tags::{
    PERK_SERVER_TAG, ServerPerkState, move_perk, not_enough_wings, perk_required, read_perk_state,
};

use super::layout::{page_stack, start};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::home_kit::n;
use crate::ui::kit::icon::{FeatherTone, feather_icon};
use crate::ui::settings::parts::{self, Variant, hrow, row, text};
use crate::ui::{arg, colors, tf};

/// An API error as the server sent it (its type) and in words.
fn error_parts(e: &zrzur_core::ApiError) -> (Value, String) {
    let value = match e {
        zrzur_core::ApiError::Server { error, .. } => {
            serde_json::to_value(&error.error_type).unwrap_or(Value::Null)
        }
        zrzur_core::ApiError::Status { body, .. } => {
            serde_json::from_str(body).unwrap_or(Value::Null)
        }
        _ => Value::Null,
    };
    (value, crate::errors::error_text(e))
}

/// `useServerTagLabels().perk`
fn perk_label(id: &str) -> String {
    if id == PERK_SERVER_TAG {
        t("Server tag").into_owned()
    } else {
        id.to_owned()
    }
}

/// `formatMegabytes`: whole megabytes.
fn megabytes(bytes: u64) -> String {
    // isolated left to right, so "25 MB" stays whole in Arabic
    format!(
        "\u{2066}{}\u{2069}",
        crate::ui::modals::plus::format_megabytes(bytes)
    )
}

/// One change to the server's perks (`run`)
enum PerkChange {
    /// `PUT /servers/:id/perks/:perk`
    On(String),
    /// `DELETE /servers/:id/perks/:perk`
    Off(String),
    /// `PUT /servers/:id/perks` `{ order }`
    Order(Vec<String>),
}

pub struct WingsPage {
    state: Entity<AppState>,
    server: String,
    busy: bool,
    error: Option<(Value, String)>,
}

impl WingsPage {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // `onMount`: the plans (levels) and the server's perks
        crate::ui::modals::plus::ensure(&state, cx);
        crate::ui::pages::perks::load_perks(&state, &server, true, cx);
        let cache = crate::ui::pages::perks::perks_cache(cx);
        cx.observe(&cache, |_, _, cx| cx.notify()).detach();
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        // debug: `wings-give`, `perk-toggle <id>`, `perk-up <id>`, `perk-down <id>`
        cx.subscribe_in(
            &state,
            window,
            |this, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    match cmd.name.as_str() {
                        "wings-give" => this.give(window, cx),
                        "perk-toggle" => this.toggle(cmd.arg.clone(), cx),
                        "perk-up" => this.move_perk(cmd.arg.clone(), -1, cx),
                        "perk-down" => this.move_perk(cmd.arg.clone(), 1, cx),
                        _ => {}
                    }
                }
            },
        )
        .detach();
        Self {
            state,
            server,
            busy: false,
            error: None,
        }
    }

    /// `serverPerks(...)` as the perk part reads it.
    fn perks(&self, cx: &mut Context<Self>) -> ServerPerkState {
        let cache = crate::ui::pages::perks::perks_cache(cx);
        let bought = cache
            .read(cx)
            .perks
            .get(&self.server)
            .and_then(|p| p.bought.clone())
            .unwrap_or(Value::Null);
        read_perk_state(&bought)
    }

    /// `give()`: the Wings window (it asks before anything is spent).
    fn give(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.state.clone();
        crate::ui::modals::plus_wings::open_supercharge_server(window, cx, &state, &self.server);
    }

    /// `run(action)`: one call at a time, then the perks again.
    fn run(&mut self, change: PerkChange, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        let server = self.server.clone();
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let r = crate::runtime::run(async move {
                match change {
                    PerkChange::On(perk) => api.server_perk_on(&server, &perk).await,
                    PerkChange::Off(perk) => api.server_perk_off(&server, &perk).await,
                    PerkChange::Order(order) => api.server_perks_order(&server, &order).await,
                }
            })
            .await;
            let r = match r {
                Ok(Ok(_)) => Ok(()),
                Ok(Err(e)) => Err(error_parts(&e)),
                Err(e) => Err((Value::Null, e.to_string())),
            };
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match r {
                    Ok(()) => {
                        crate::ui::pages::perks::load_perks(&this.state, &this.server, true, cx)
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// `toggle(id)`: `PUT` / `DELETE /servers/:id/perks/:perk`.
    fn toggle(&mut self, id: String, cx: &mut Context<Self>) {
        let chosen = self.perks(cx).chosen.contains(&id);
        self.run(
            if chosen {
                PerkChange::Off(id)
            } else {
                PerkChange::On(id)
            },
            cx,
        );
    }

    /// `move(id, by)`: `PUT /servers/:id/perks` `{ order }`.
    fn move_perk(&mut self, id: String, by: i32, cx: &mut Context<Self>) {
        let order = move_perk(&self.perks(cx).chosen, &id, by);
        self.run(PerkChange::Order(order), cx);
    }

    /// `problemText()`
    fn problem(&self) -> Option<String> {
        let (value, words) = self.error.as_ref()?;
        if let Some((needed, free)) = not_enough_wings(value) {
            return Some(if needed == 1. {
                tf(
                    "This needs 1 Wing. The server has {0} free.",
                    &[n(free as i64)],
                )
            } else {
                tf(
                    "This needs {0} Wings. The server has {1} free.",
                    &[n(needed as i64), n(free as i64)],
                )
            });
        }
        if let Some(perk) = perk_required(value) {
            return Some(tf("Turn on {0} first.", &[arg(perk_label(&perk))]));
        }
        Some(words.clone())
    }

    /// `PerksSection`
    fn perks_section(&self, p: &Palette, store_closed: bool, cx: &mut Context<Self>) -> AnyElement {
        let perks = self.perks(cx);
        let chosen = perks.chosen.clone();
        let is_chosen = |id: &str| chosen.iter().any(|c| c == id);
        let is_active = |id: &str| store_closed || perks.active.iter().any(|c| c == id);
        // the chosen ones first, in their order, then the rest as the catalog lists them
        let mut ordered: Vec<_> = chosen
            .iter()
            .filter_map(|id| perks.catalog.iter().find(|x| &x.id == id).cloned())
            .collect();
        ordered.extend(perks.catalog.iter().filter(|x| !is_chosen(&x.id)).cloned());
        let busy = self.busy;
        let mut section = parts::section(t("Perks").into_owned()).description(
            t("Extra perks are bought with Wings apart from the level. When Wings fall, the perks at the top of the list stay on.")
                .into_owned(),
        );
        for perk in ordered {
            let id = perk.id.clone();
            let on = is_chosen(&id);
            let price = if perk.wings > 0. {
                tf(
                    "{0, plural, one {# Wing} other {# Wings}}",
                    &[n(perk.wings as i64)],
                )
            } else {
                t("Free").into_owned()
            };
            let (status, tone) = if is_active(&id) {
                (t("Active").into_owned(), p.success)
            } else if on {
                (t("Inactive: not enough Wings").into_owned(), p.warning)
            } else {
                (t("Off").into_owned(), p.fg_secondary)
            };
            let description = hrow()
                .flex_wrap()
                .items_center()
                .gap(px(4.))
                .text_size(px(14.))
                .text_color(p.fg_secondary)
                .child(price)
                .child("·")
                .child(div().text_color(tone).child(status));
            let place = chosen.iter().position(|c| c == &id);
            let mut controls = hrow().items_center().gap(px(4.));
            if on && !store_closed {
                let first = place == Some(0);
                let last = place == Some(chosen.len().saturating_sub(1));
                let (up, down) = (id.clone(), id.clone());
                controls =
                    controls
                        .child(
                            parts::toolbar_button(
                                p,
                                SharedString::from(format!("perk-up-{id}")),
                                L::ChevronUp,
                                18.,
                            )
                            .tooltip(crate::ui::kit::tooltip::tooltip(t("Move up").into_owned()))
                            .when(busy || first, |d| d.opacity(0.4))
                            .when(!(busy || first), |d| {
                                d.on_click(cx.listener(move |this, _, _, cx| {
                                    this.move_perk(up.clone(), -1, cx)
                                }))
                            }),
                        )
                        .child(
                            parts::toolbar_button(
                                p,
                                SharedString::from(format!("perk-down-{id}")),
                                L::ChevronDown,
                                18.,
                            )
                            .tooltip(crate::ui::kit::tooltip::tooltip(
                                t("Move down").into_owned(),
                            ))
                            .when(busy || last, |d| d.opacity(0.4))
                            .when(!(busy || last), |d| {
                                d.on_click(cx.listener(move |this, _, _, cx| {
                                    this.move_perk(down.clone(), 1, cx)
                                }))
                            }),
                        );
            }
            if !store_closed {
                let tid = id.clone();
                controls = controls.child(
                    parts::row_button(
                        p,
                        SharedString::from(format!("perk-toggle-{id}")),
                        if on { t("Turn off") } else { t("Turn on") }.into_owned(),
                        if on { Variant::Tonal } else { Variant::Filled },
                    )
                    .when(busy, |d| d.opacity(0.5))
                    .when(!busy, |d| {
                        d.on_click(cx.listener(move |this, _, _, cx| this.toggle(tid.clone(), cx)))
                    }),
                );
            }
            section = section.row(
                row(SharedString::from(format!("perk-{id}")), perk_label(&id))
                    .icon(if id == PERK_SERVER_TAG {
                        L::IdCard
                    } else {
                        L::BadgeCheck
                    })
                    .description_el(description)
                    .control(controls),
            );
        }
        if let Some(problem) = self.problem() {
            section = section.child(div().px(px(16.)).pb(px(12.)).child(start(text(
                problem,
                13.,
                18.,
                FontWeight::NORMAL,
                parts::danger(p),
            ))));
        }
        section.render(p)
    }
}

impl Render for WingsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let plans = crate::ui::modals::plus::plans(cx);
        let levels = plans
            .as_ref()
            .map(|pl| pl.levels.clone())
            .unwrap_or_default();
        // the store is closed (Wings not on sale yet): the server treats every
        // server as the top level for tickets, applications and tournaments
        let store_closed = plans.as_ref().is_some_and(|pl| !pl.available);
        let s = self.state.read(cx);
        let sc = s
            .store
            .servers
            .get(&self.server)
            .and_then(|v| v.supercharge.as_ref());
        let placed = sc.map(|x| x.count).unwrap_or(0) as i64;
        let level = sc.map(|x| x.level).unwrap_or(0);
        let used = self.perks(cx).wings.used as i64;
        // the level counts only the Wings the active perks do not use
        let count = (placed - used).max(0);
        let next = levels
            .iter()
            .find(|l| l.supercharges as i64 > count)
            .cloned();

        // ---------------------------------------------------- Progress
        let give = parts::button(&p, "wings-give", "", Variant::Filled)
            .h(px(32.))
            .px(px(12.))
            .gap(px(6.))
            .child(feather_icon(
                16.,
                FeatherTone::Plain,
                gpui::white(),
                p.fg_muted,
            ))
            .child(t("Give Wings").into_owned())
            .on_click(cx.listener(|this, _, window, cx| this.give(window, cx)));
        let title = if level > 0 {
            tf("Level {0}", &[n(level as i64)])
        } else if store_closed {
            t("No Wings yet").into_owned()
        } else {
            t("No level yet").into_owned()
        };
        let description = match &next {
            Some(nx) => tf(
                "{0} Wings · {1} more to level {2}",
                &[
                    n(count),
                    n((nx.supercharges as i64 - count).max(0)),
                    n(nx.level as i64),
                ],
            ),
            None => tf("{0} Wings · highest level reached", &[n(count)]),
        };
        let mut progress = parts::section(t("Progress").into_owned())
            .description(t("Members give the server Wings. More Wings unlock higher levels and their perks for everyone.").into_owned())
            .aside(give);
        if store_closed {
            progress = progress.row(
                row("wings-store-closed", t("Unlocked while Wings aren't on sale").into_owned())
                    .icon(L::LockOpen)
                    .description(
                        t("Wings aren't on sale yet. Until they are, tickets, applications and tournaments work on every server as if it had the highest level.")
                            .into_owned(),
                    ),
            );
        }
        progress = progress.row(
            row("wings-level", title)
                .icon_el(feather_icon(
                    20.,
                    FeatherTone::Plain,
                    p.fg_secondary,
                    p.fg_muted,
                ))
                .description(description),
        );
        if let Some(nx) = &next {
            let share = (count as f32 / nx.supercharges.max(1) as f32).clamp(0., 1.);
            progress = progress.child(
                div()
                    .mx(px(16.))
                    .mb(px(16.))
                    .h(px(6.))
                    .rounded_full()
                    .overflow_hidden()
                    .bg(p.fg_primary.opacity(0.08))
                    .child(
                        div()
                            .h_full()
                            .rounded_full()
                            .w(gpui::relative(share))
                            .bg(crate::ui::modals::plus::wings())
                            .when(crate::ui::is_rtl(), |d| d.ml_auto()),
                    ),
            );
        }

        let perks = self.perks_section(&p, store_closed, cx);
        let mut stack = page_stack().child(progress.render(&p)).child(perks);

        // ---------------------------------------------------- the levels
        for entry in levels {
            let unlocked = level >= entry.level;
            let fg = if unlocked {
                p.fg_primary
            } else {
                p.fg_secondary
            };
            let item = |icon: L, label: String| {
                hrow()
                    .w(px(260.))
                    .items_center()
                    .gap(px(8.))
                    .child(Icon::new(icon).size(px(16.)))
                    .child(div().min_w_0().child(label))
            };
            let stream = format!(
                "\u{2066}{}p{}\u{2069}",
                entry.video_resolution[1], entry.video_framerate
            );
            let mut list = hrow()
                .w_full()
                .flex_wrap()
                .gap_x(px(16.))
                .gap_y(px(12.))
                .p(px(16.))
                .text_size(px(14.))
                .text_color(fg)
                .child(item(
                    L::FaceSlightlySmiling,
                    tf("{0} emoji slots", &[n(entry.server_emoji as i64)]),
                ))
                .child(item(
                    L::Upload,
                    tf(
                        "{0} uploads for everyone",
                        &[arg(megabytes(entry.attachments))],
                    ),
                ))
                .child(item(
                    L::Mic,
                    tf("{0} kbps voice", &[n((entry.voice_bitrate / 1000) as i64)]),
                ))
                .child(item(L::MonitorUp, tf("{0} streams", &[arg(stream)])));
            if entry.vanity_invite {
                list = list.child(item(
                    L::Link,
                    t("Custom invite link zrzur.cc/your-name").into_owned(),
                ));
            }
            let description = if unlocked {
                t("Unlocked").into_owned()
            } else {
                tf("From {0} Wings", &[n(entry.supercharges as i64)])
            };
            stack = stack.child(
                parts::section(tf("Level {0}", &[n(entry.level as i64)]))
                    .description(description)
                    .child(list)
                    .render(&p),
            );
        }
        v_flex().w_full().child(stack)
    }
}
