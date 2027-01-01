//! Server settings, Apps: whether our own activities and those of bots may
//! be opened in this server's voice rooms (each off until someone says so),
//! and which of the bots' may not.

use std::collections::HashMap;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, Entity, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window,
    div, px,
};
use gpui_component::v_flex;
use gpui_kit_assets::IconName as L;
use zrzur_core::models::Channel;
use zrzur_core::room_app::{self, RoomAppCard, ServerRoomApps};
use zrzur_i18n::t;

use super::{call, made_by};
use crate::state::AppState;
use crate::ui::avatar;
use crate::ui::colors;
use crate::ui::kit::hrow;
use crate::ui::people;
use crate::ui::settings::parts::{self, row};

/// The host has our own activities
fn has_own(s: &AppState) -> bool {
    #[cfg(debug_assertions)]
    if super::dev::on() {
        return true;
    }
    s.config
        .as_ref()
        .is_some_and(|c| c.feature("room_activities"))
}

/// There is something to switch
pub fn offered(s: &AppState) -> bool {
    has_own(s) || super::offered(s)
}

pub struct ServerActivities {
    state: Entity<AppState>,
    server: String,
    /// Those that can be started here, by bot; `None`: not asked yet
    apps: Option<HashMap<String, RoomAppCard>>,
    asked: bool,
    busy: bool,
    error: Option<String>,
    /// Debug builds with made-up data: what was switched
    fake: Option<ServerRoomApps>,
}

/// The rows: what can be started, by name, and what was blocked before
fn listed(
    apps: &HashMap<String, RoomAppCard>,
    blocked: &[String],
    name_of: impl Fn(&str) -> String,
) -> Vec<(String, String, String, bool)> {
    let mut out: Vec<_> = apps
        .values()
        .map(|a| {
            (
                a.app_id.clone(),
                a.name.clone(),
                a.developer.clone(),
                !blocked.contains(&a.app_id),
            )
        })
        .collect();
    out.extend(
        blocked
            .iter()
            .filter(|b| !apps.contains_key(*b))
            .map(|b| (b.clone(), name_of(b), String::new(), false)),
    );
    out.sort_by_key(|x| (x.1.to_lowercase(), x.0.clone()));
    out
}

impl ServerActivities {
    pub fn new(state: Entity<AppState>, server: String, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        // debug: `room-app-server on|off|block <bot>` (made-up data only)
        #[cfg(debug_assertions)]
        cx.subscribe(
            &state,
            |this: &mut Self, _, ev: &crate::state::StateEvent, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev
                    && cmd.name == "room-app-server"
                    && super::dev::on()
                {
                    let mut now = this.now();
                    match cmd.arg.trim().split_once(' ') {
                        Some((_, bot)) => now.blocked.push(bot.to_owned()),
                        None => now.enabled = cmd.arg.trim() == "on",
                    }
                    this.fake = Some(now);
                    cx.notify();
                }
            },
        )
        .detach();
        Self {
            state,
            server,
            apps: None,
            asked: false,
            busy: false,
            error: None,
            fake: None,
        }
    }

    fn now(&self) -> ServerRoomApps {
        self.fake
            .clone()
            .unwrap_or_else(|| room_app::of_server(&self.server))
    }

    /// What can be started in one of its voice rooms (the same in each)
    fn load(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.asked = true;
        #[cfg(debug_assertions)]
        if let Some(l) = super::dev::list() {
            self.apps = Some(l.apps.into_iter().map(|a| (a.app_id.clone(), a)).collect());
            return;
        }
        let room = {
            let s = self.state.read(cx);
            s.store.servers.get(&self.server).and_then(|v| {
                v.channels
                    .iter()
                    .find(|c| {
                        matches!(
                            s.store.channels.get(*c),
                            Some(Channel::TextChannel { voice: Some(_), .. })
                        )
                    })
                    .cloned()
            })
        };
        let Some(room) = room else {
            self.apps = Some(HashMap::new());
            return;
        };
        call(
            &self.state.clone(),
            window,
            cx,
            move |api| async move { api.room_apps(&room).await },
            |this: &mut Self, r, _, cx| {
                match r {
                    // one blocked a moment ago is not in the answer: it stays
                    Ok(l) => this
                        .apps
                        .get_or_insert_default()
                        .extend(l.apps.into_iter().map(|a| (a.app_id.clone(), a))),
                    Err((e, _)) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// The switch of our own
    fn set_own(&mut self, on: bool, window: &Window, cx: &mut Context<Self>) {
        #[cfg(debug_assertions)]
        if super::dev::on() {
            return;
        }
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        self.error = None;
        cx.notify();
        let (server, body) = (
            self.server.clone(),
            serde_json::json!({ "activities_enabled": on }),
        );
        call(
            &self.state.clone(),
            window,
            cx,
            // the answer is the server: its switch is read from it
            move |api| async move {
                api.edit_server_as::<serde_json::Value>(&server, &body)
                    .await
            },
            |this: &mut Self, r, _, cx| {
                this.busy = false;
                this.error = r.err().map(|e| e.0);
                cx.notify();
            },
        );
    }

    fn set(
        &mut self,
        enabled: Option<bool>,
        blocked: Option<Vec<String>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(debug_assertions)]
        if super::dev::on() {
            let mut now = self.now();
            now.enabled = enabled.unwrap_or(now.enabled);
            now.blocked = blocked.unwrap_or(now.blocked);
            self.fake = Some(now);
            return cx.notify();
        }
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        self.error = None;
        cx.notify();
        let server = self.server.clone();
        call(
            &self.state.clone(),
            window,
            cx,
            move |api| async move {
                api.set_server_room_apps(&server, enabled, blocked.as_deref())
                    .await
            },
            move |this: &mut Self, r, _, cx| {
                this.busy = false;
                match r {
                    Ok(_) => {
                        // just switched on: now the list can be read
                        if enabled == Some(true) {
                            this.asked = false;
                        }
                    }
                    Err((e, _)) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for ServerActivities {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = self.now();
        if now.enabled && !self.asked {
            self.load(window, cx);
        }
        let p = colors(cx);
        let me = cx.entity().downgrade();
        let (busy, on) = (self.busy, now.enabled);
        let (a, b) = (me.clone(), me.clone());
        let chats = super::in_chats(self.state.read(cx));
        let mut top = parts::untitled();
        if has_own(self.state.read(cx)) {
            let own = zrzur_core::room_activity::enabled_in(&self.server);
            let (a, b) = (me.clone(), me.clone());
            top = top.row(
                row("room-activities-on", t("Activities by Zrzur").into_owned())
                    .icon(L::Gamepad2)
                    .description(if chats { t("Watch videos together and play in voice rooms and text channels. A button for them shows in the call and beside the message box.") } else { t("Watch videos together and play in voice rooms. A button for them shows in the call.") }.into_owned())
                    .disabled(busy)
                    .on_click(move |window, cx| {
                        let _ = a.update(cx, |this, cx| this.set_own(!own, window, cx));
                    })
                    .control(parts::toggle(&p, "room-activities-on-t", own, move |v, window, cx| {
                        let _ = b.update(cx, |this, cx| this.set_own(v, window, cx));
                    })),
            );
        }
        let bots = super::offered(self.state.read(cx));
        if bots {
            top = top.row(
            row("room-apps-on", t("Activities of bots").into_owned())
                .icon(L::Bot)
                .description(if chats { t("Bots can open games and tools in voice rooms and text channels. Everyone is asked before one opens. Off closes what is open.") } else { t("Bots can open games and tools in voice rooms. Everyone is asked before one opens. Off closes what is open.") }.into_owned())
                .disabled(busy)
                .on_click(move |window, cx| {
                    let _ = a.update(cx, |this, cx| this.set(Some(!on), None, window, cx));
                })
                .control(parts::toggle(&p, "room-apps-on-t", on, move |v, window, cx| {
                    let _ = b.update(cx, |this, cx| this.set(Some(v), None, window, cx));
                })),
            );
        }
        if let Some(e) = self.error.clone() {
            top = top.row(row("room-apps-error", e).icon(L::CircleAlert));
        }
        let list = (on && bots).then(|| {
            let mut sec = parts::section(t("Allowed here").into_owned());
            let Some(apps) = &self.apps else {
                return sec
                    .row(row("room-apps-loading", t("Loading…").into_owned()))
                    .render(&p);
            };
            let s = self.state.read(cx);
            let rows = listed(apps, &now.blocked, |b| {
                if s.store.user(b).is_some() {
                    people::name(s, b, None)
                } else {
                    t("Unknown").into_owned()
                }
            });
            if rows.is_empty() {
                sec = sec.row(
                    row(
                        "room-apps-none",
                        t("No activities on this server yet").into_owned(),
                    )
                    .icon(L::Gamepad2),
                );
            }
            for (id, name, developer, allowed) in rows {
                let face = avatar::avatar(avatar::user_avatar(s, &id, None), 24., &p, None);
                let change = {
                    let (me, blocked, id) = (me.clone(), now.blocked.clone(), id.clone());
                    move |allow: bool, window: &mut Window, cx: &mut gpui::App| {
                        let mut next: Vec<String> =
                            blocked.iter().filter(|b| **b != id).cloned().collect();
                        if !allow {
                            next.push(id.clone());
                        }
                        let _ = me.update(cx, |this, cx| this.set(None, Some(next), window, cx));
                    }
                };
                let press = change.clone();
                sec = sec.row(
                    row(SharedString::from(format!("room-apps-{id}")), name)
                        .icon_el(face)
                        .when(!developer.is_empty(), |r| {
                            r.description(made_by(&developer))
                        })
                        .disabled(busy)
                        .on_click(move |window, cx| press(!allowed, window, cx))
                        .control(parts::toggle(
                            &p,
                            SharedString::from(format!("room-apps-{id}-t")),
                            allowed,
                            change,
                        )),
                );
            }
            sec.render(&p)
        });
        v_flex()
            .w_full()
            .gap(px(16.))
            .child(hrow().w_full().child(div().w_full().child(top.render(&p))))
            .children(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blocked_one_stays_in_the_list() {
        let card = |id: &str, name: &str| {
            serde_json::from_value::<RoomAppCard>(
                serde_json::json!({ "app_id": id, "name": name, "developer": "D" }),
            )
            .unwrap()
        };
        let apps = HashMap::from([
            ("a".to_owned(), card("a", "Zebra")),
            ("b".to_owned(), card("b", "ants")),
        ]);
        let got = listed(&apps, &["a".into(), "gone".into()], |_| "Middle".into());
        let got: Vec<_> = got.iter().map(|x| (x.0.as_str(), x.3)).collect();
        assert_eq!(got, [("b", true), ("gone", false), ("a", false)]);
    }
}
