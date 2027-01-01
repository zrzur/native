//! (lane setx) Server settings → Discovery → Verified Server, ported from
//! the web's `settings/server/VerifiedServerApplication.tsx` and
//! `verifiedServer.ts` (`showsVerifiedServer`): for the owner while
//! applications are open, what the mark takes, the checklist the server
//! measured for this server, "Check and apply" (the program dialog with
//! this server chosen) and where its applications stand.

use std::rc::Rc;

use gpui::{
    App, Context, Entity, IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled,
    Window, div, px,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_i18n::t;

use super::layout::{anchor, is_owner};
use crate::state::AppState;
use crate::ui::colors;
use crate::ui::settings::parts::{self, Variant, hrow};
use crate::ui::settings::programs;
use crate::ui::settings::setx_kit::{self as kit, Load, start};

/// Statuses after which the server can be put forward again
const CLOSED: [&str; 3] = ["Withdrawn", "Refused", "Ended"];

/// `showsVerifiedServer`: the owner, while applications are open.
pub fn shows(state: &AppState, server: &str) -> bool {
    let open = state.config.as_ref().is_some_and(|c| {
        c.features
            .get("badge_applications")
            .and_then(Value::as_bool)
            == Some(true)
    });
    open && is_owner(state, server)
}

pub struct VerifiedServer {
    state: Entity<AppState>,
    server: String,
    eligibility: Load,
    applications: Option<Vec<Value>>,
}

impl VerifiedServer {
    pub fn new(state: Entity<AppState>, server: String, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            state,
            server,
            eligibility: Load::Loading,
            applications: None,
        };
        this.changed(cx);
        this
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        let target = self.server.clone();
        kit::load(
            &self.state,
            cx,
            move |api| async move {
                api.badge_eligibility("verified_server", &target, false)
                    .await
            },
            |this: &mut Self, l| this.eligibility = l,
        );
        let server = self.server.clone();
        kit::load(
            &self.state,
            cx,
            |api| async move { api.my_badge_applications().await },
            move |this: &mut Self, l| {
                this.applications = Some(
                    l.value()
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter(|a| {
                            a["program"] == "verified_server" && a["target_id"] == server.as_str()
                        })
                        .cloned()
                        .collect(),
                );
            },
        );
    }

    fn on_change(&self, cx: &mut Context<Self>) -> programs::Changed {
        let me = cx.entity().downgrade();
        Rc::new(move |cx: &mut App| {
            let _ = me.update(cx, |this, cx| this.changed(cx));
        })
    }
}

impl Render for VerifiedServer {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        if !shows(self.state.read(cx), &self.server) {
            return div().into_any_element();
        }
        let earn = crate::ui::pages::badge_data::TEXTS
            .iter()
            .find(|x| x.0 == "server_verified")
            .map(|x| t(x.3).into_owned())
            .unwrap_or_default();
        // what it takes: inside the checklist box under its title, no
        // separate box and no mark beside it (Maher 2026-12-15: one level)
        let mut body = v_flex().w_full().gap(px(16.));
        let apps = self.applications.clone();
        let can_apply = apps
            .as_ref()
            .is_some_and(|apps| !apps.iter().any(|a| !CLOSED.contains(&kit::s(a, "status"))));
        let mut apply = can_apply.then(|| {
            let (st, server, changed) =
                (self.state.clone(), self.server.clone(), self.on_change(cx));
            parts::button(
                &p,
                "apply-verified-server",
                t("Check and apply"),
                Variant::Tonal,
            )
            .on_click(move |_, window, cx| {
                programs::open_program_dialog(
                    &st,
                    "verified_server",
                    None,
                    Some(server.clone()),
                    changed.clone(),
                    window,
                    cx,
                );
            })
            .into_any_element()
        });
        if let Some(e) = self.eligibility.value() {
            body = body.child(programs::checklist_box_with(
                &p,
                t("What the server measured").into_owned(),
                Some(earn.clone()),
                "verified_server",
                e,
                apply.take(),
            ));
        } else {
            body = body.child(
                start(
                    div()
                        .w_full()
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .text_color(p.fg_secondary),
                )
                .child(crate::ui::dir_text::says(earn.clone())),
            );
        }
        if let Some(button) = apply {
            body = body.child(hrow().child(button));
        }
        if let Some(apps) = apps {
            if !apps.is_empty() {
                let changed = self.on_change(cx);
                body = body.child(programs::applications_section(
                    &p,
                    &self.state,
                    &apps,
                    changed,
                    cx,
                ));
            }
        }
        anchor(
            &p,
            "verified-server",
            Some(t("Verified Server").into_owned().into()),
            Some(t("The Zrzur team's check that this is the official server of a real game, company, creator or project.").into_owned().into()),
            None,
            body,
        )
    }
}
