//! (lane setx) Connections → Connected apps, ported from the web's
//! `settings/user/ConnectedApps.tsx` (`ConnectedApps`, `AppRow`) with
//! `oauthScopes.ts` (`useScopeText`): the apps you let use your account
//! through OAuth2, what each may do, since when, and "Revoke access" that
//! asks once in the row before it acts.

use std::collections::HashSet;

use gpui::{
    Context, Entity, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement,
    Styled, Window, div, px,
};
use gpui_component::v_flex;
use gpui_kit_assets::IconName as L;
use serde_json::Value;
use zrzur_i18n::t;

use super::parts::{self, Variant, hrow, row, section};
use super::setx_kit::{self as kit, Load, tx};
use crate::state::AppState;
use crate::ui::colors;

/// `useScopeText`: what a scope lets an app do, never the scope id.
fn scope_text(scope: &str) -> String {
    match scope {
        "identify" => t("Know your username and avatar"),
        "servers.read" => t("See the names and icons of your servers"),
        "applications.commands" => t("Let its commands be used in the server"),
        "bot.install" => t("Add its bot to a server you manage"),
        _ => t("Other access"),
    }
    .into_owned()
}

pub struct ConnectedAppsPage {
    state: Entity<AppState>,
    apps: Load,
    /// the app whose row asks "Yes, revoke"
    confirming: Option<String>,
    busy: bool,
    /// (app, reason) of a revoke that failed
    error: Option<(String, String)>,
    /// (0067) activities of bots, only where the host has them
    activities: Option<Entity<crate::ui::room_apps::allowed::AllowedActivities>>,
}

impl ConnectedAppsPage {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        let activities = crate::ui::room_apps::offered(state.read(cx)).then(|| {
            gpui::AppContext::new(cx, |_| {
                crate::ui::room_apps::allowed::AllowedActivities::new(state.clone())
            })
        });
        let mut this = Self {
            state,
            apps: Load::Loading,
            confirming: None,
            busy: false,
            error: None,
            activities,
        };
        this.load(cx);
        this
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.apps = Load::Loading;
        kit::load(
            &self.state,
            cx,
            |api| async move { api.oauth_authorized().await },
            |this: &mut Self, l| this.apps = l,
        );
        cx.notify();
    }

    fn revoke(&mut self, id: String, cx: &mut Context<Self>) {
        self.busy = true;
        self.error = None;
        let call_id = id.clone();
        crate::ui::api_call(
            &self.state,
            cx,
            move |api| async move { api.oauth_revoke(&call_id).await },
            move |this: &mut Self, r, cx| {
                this.busy = false;
                match r {
                    Ok(()) => {
                        this.confirming = None;
                        if let Load::Ready(Value::Array(list)) = &mut this.apps {
                            list.retain(|a| a["application"]["_id"].as_str() != Some(id.as_str()));
                        }
                    }
                    Err(e) => this.error = Some((id, e)),
                }
                cx.notify();
            },
        );
        cx.notify();
    }
}

impl Render for ConnectedAppsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let apps = self.apps_list(cx);
        v_flex()
            .w_full()
            .gap(px(24.))
            .child(apps)
            .children(self.activities.clone())
    }
}

impl ConnectedAppsPage {
    fn apps_list(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let p = colors(cx);
        let page = v_flex().w_full().gap(px(15.));
        let list = match &self.apps {
            Load::Loading => return page.child(kit::progress(&p)),
            Load::Failed(e) => {
                let view = cx.entity().downgrade();
                return page.child(kit::failure_box(
                    &p,
                    "apps-retry",
                    format!("{} {e}", t("We could not load your connected apps.")),
                    move |_, cx| {
                        let _ = view.update(cx, |this, cx| this.load(cx));
                    },
                ));
            }
            Load::Ready(v) => v.as_array().cloned().unwrap_or_default(),
        };
        if list.is_empty() {
            return page.child(kit::empty_box(
                &p,
                L::Key,
                t("No apps are connected to your account."),
            ));
        }
        let s = self.state.read(cx);
        let mut sec = section("").description(t(
            "Revoking an app ends its access at once. Bots it added stay in their servers.",
        ));
        for app in &list {
            let a = &app["application"];
            let id = kit::s(a, "_id").to_owned();
            let name = a
                .get("display_name")
                .and_then(Value::as_str)
                .filter(|n| !n.is_empty())
                .unwrap_or(kit::s(a, "username"))
                .to_owned();
            let mut seen = HashSet::new();
            let abilities: Vec<String> = app["scopes"]
                .as_array()
                .map(|sc| {
                    sc.iter()
                        .filter_map(Value::as_str)
                        .map(scope_text)
                        .filter(|x| seen.insert(x.clone()))
                        .collect()
                })
                .unwrap_or_default();
            let since = app
                .get("authorized_at")
                .and_then(kit::ms)
                .map(kit::long_date);
            let confirming = self.confirming.as_deref() == Some(id.as_str());
            let mut details = v_flex().gap(px(4.));
            if confirming {
                details = details.child(div().child(crate::ui::dir_text::says(tx(
                    "<0>{0}</0> loses access to your account at once.",
                    &[&name],
                ))));
            } else {
                details = details.child(div().child(abilities.join(" · ")));
                if let Some(since) = since {
                    details = details.child(div().child(crate::ui::dir_text::says_line(tx(
                        "Connected on {0}",
                        &[&since],
                    ))));
                }
            }
            if let Some((eid, e)) = &self.error
                && *eid == id
            {
                details = details.child(
                    div()
                        .text_color(p.danger)
                        .child(format!("{} {e}", t("Access was not revoked."))),
                );
            }
            let view = cx.entity().downgrade();
            let control = if confirming {
                let (v1, v2, rid) = (view.clone(), view, id.clone());
                hrow()
                    .gap(px(8.))
                    .flex_wrap()
                    .child(
                        parts::button(
                            &p,
                            SharedString::from(format!("apps-cancel-{id}")),
                            t("Cancel"),
                            Variant::Text,
                        )
                        .when_busy(self.busy)
                        .on_click(move |_, _, cx| {
                            let _ = v1.update(cx, |this, cx| {
                                this.confirming = None;
                                this.error = None;
                                cx.notify();
                            });
                        }),
                    )
                    .child(
                        parts::button(
                            &p,
                            SharedString::from(format!("apps-yes-{id}")),
                            t("Yes, revoke"),
                            Variant::Danger,
                        )
                        .when_busy(self.busy)
                        .on_click(move |_, _, cx| {
                            let rid = rid.clone();
                            let _ = v2.update(cx, |this, cx| {
                                if !this.busy {
                                    this.revoke(rid, cx)
                                }
                            });
                        }),
                    )
                    .into_any_element()
            } else {
                let cid = id.clone();
                parts::button(
                    &p,
                    SharedString::from(format!("apps-revoke-{id}")),
                    t("Revoke access"),
                    Variant::Outlined,
                )
                .on_click(move |_, _, cx| {
                    let cid = cid.clone();
                    let _ = view.update(cx, |this, cx| {
                        this.confirming = Some(cid);
                        cx.notify();
                    });
                })
                .into_any_element()
            };
            sec = sec.row(
                row(SharedString::from(format!("app-{id}")), name.clone())
                    .icon_el(kit::avatar_of(
                        s,
                        a.get("avatar").filter(|v| !v.is_null()),
                        &name,
                        36.,
                        &p,
                    ))
                    .description_el(details)
                    .control(control),
            );
        }
        page.child(sec.render(&p))
    }
}

/// `isDisabled` on a button: half strong, no clicks reach the handler's
/// work (the handlers check `busy` too).
trait WhenBusy {
    fn when_busy(self, busy: bool) -> Self;
}

impl WhenBusy for gpui::Stateful<gpui::Div> {
    fn when_busy(self, busy: bool) -> Self {
        if busy { self.opacity(0.5) } else { self }
    }
}
