//! Features, ported from the web's `pages.tsx` `FeaturesPage`:
//! `channels/ChannelExtras.tsx` (+ `systemMessages.ts`, `channelLabel.ts`):
//! the rules channel, where automatic messages go and the channel-list
//! counters; `ThreadFeatures.tsx`: threads and forums on or off; and
//! `EventsLobbySwitches.tsx`: events, tournaments, the lobby,
//! applications and tickets on or off.

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use gpui::{
    App, Context, Entity, IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled,
    Window, prelude::FluentBuilder, px,
};
use gpui_component::{WindowExt as _, v_flex};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_i18n::{t, t_args, t_ctx};

use super::joining::{channel_label, edit_server, error_row, saved, text_channels};
use super::layout::{self, Need, SaveBar, anchor, bits, have, missing, navigate, page_stack};
use crate::state::AppState;
use crate::ui::settings::parts::{self, Variant, hrow, row};
use crate::ui::{api_call, colors};

/// The automatic messages a server can post, by their API key.
const MESSAGE_KEYS: [&str; 4] = ["user_joined", "user_left", "user_kicked", "user_banned"];
/// The channel-list counters, in the web's order.
const STATS: [&str; 4] = ["Members", "Channels", "Roles", "Wings"];
/// Statuses a tournament is still going in (turning off cancels these)
const GOING: [&str; 3] = ["Registration", "CheckIn", "Running"];

/// What the form shows for the server as stored.
#[derive(Clone, PartialEq)]
struct Extras {
    /// The rules channel, "" for none
    rules: String,
    stats: Vec<String>,
    /// Each message's channel, "" for off
    messages: [String; 4],
}

fn stored_extras(s: &AppState, server: &str) -> Extras {
    let sv = s.store.servers.get(server);
    let sm = sv
        .and_then(|v| v.system_messages.as_ref())
        .and_then(|m| serde_json::to_value(m).ok())
        .unwrap_or(Value::Null);
    Extras {
        rules: sv.and_then(|v| v.rules_channel.clone()).unwrap_or_default(),
        stats: sv
            .and_then(|v| v.stats.as_ref())
            .map(|list| list.iter().map(super::joining::name_of).collect())
            .unwrap_or_default(),
        messages: MESSAGE_KEYS.map(|k| {
            sm.get(k)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        }),
    }
}

pub struct FeaturesPage {
    state: Entity<AppState>,
    server: String,
    /// `ChannelExtras`' form: the draft and what it started from
    draft: Extras,
    base: Extras,
    saving: bool,
    error: Option<String>,
    /// `ThreadFeatures`
    threads_pending: bool,
    threads_error: Option<String>,
    /// `EventsLobbySwitches`
    switch_pending: bool,
    switch_error: Option<String>,
}

impl FeaturesPage {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let base = stored_extras(state.read(cx), &server);
        cx.observe(&state, |this: &mut Self, _, cx| {
            this.follow(cx);
            cx.notify();
        })
        .detach();
        // debug: `features-rules <channel id|none>`, `features-stat <Members|…>`,
        // `features-message <key> <channel id|none>`, `features-save`, `features-reset`,
        // `features-threads`, `features-forums`, `features-switch events|lobby|tickets|applications|tournaments`
        cx.subscribe_in(
            &state,
            window,
            |this, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    let arg = cmd.arg.trim().to_owned();
                    let none = |v: &str| {
                        if v == "none" {
                            String::new()
                        } else {
                            v.to_owned()
                        }
                    };
                    match cmd.name.as_str() {
                        "features-rules" => this.set_rules(none(&arg), cx),
                        "features-stat" => this.toggle_stat(&arg, cx),
                        "features-message" => {
                            let mut it = arg.splitn(2, ' ');
                            let key = it.next().unwrap_or_default().to_owned();
                            let value = none(it.next().unwrap_or("none").trim());
                            if let Some(i) = MESSAGE_KEYS.iter().position(|k| *k == key) {
                                this.set_message(i, value, cx);
                            }
                        }
                        "features-save" => this.save(cx),
                        "features-reset" => this.reset(cx),
                        "features-threads" => {
                            let on = this
                                .state
                                .read(cx)
                                .store
                                .servers
                                .get(&this.server)
                                .is_some_and(|v| !v.threads_disabled);
                            this.set_thread("threads_disabled", !on, window, cx)
                        }
                        "features-forums" => {
                            let on = this
                                .state
                                .read(cx)
                                .store
                                .servers
                                .get(&this.server)
                                .is_some_and(|v| !v.forums_disabled);
                            this.set_thread("forums_disabled", !on, window, cx)
                        }
                        "features-switch" => {
                            let on = this.switch_on(&arg, cx);
                            this.set_switch(arg, !on, window, cx)
                        }
                        _ => {}
                    }
                }
            },
        )
        .detach();
        Self {
            state,
            server,
            draft: base.clone(),
            base,
            saving: false,
            error: None,
            threads_pending: false,
            threads_error: None,
            switch_pending: false,
            switch_error: None,
        }
    }

    /// Controls nobody changed follow the server.
    fn follow(&mut self, cx: &App) {
        let now = stored_extras(self.state.read(cx), &self.server);
        if self.draft.rules == self.base.rules {
            self.draft.rules = now.rules.clone();
        }
        if self.draft.stats == self.base.stats {
            self.draft.stats = now.stats.clone();
        }
        for i in 0..4 {
            if self.draft.messages[i] == self.base.messages[i] {
                self.draft.messages[i] = now.messages[i].clone();
            }
        }
        self.base = now;
    }

    fn dirty(&self) -> bool {
        self.draft != self.base
    }

    fn set_rules(&mut self, id: String, cx: &mut Context<Self>) {
        self.draft.rules = id;
        cx.notify();
    }

    fn set_message(&mut self, i: usize, id: String, cx: &mut Context<Self>) {
        self.draft.messages[i] = id;
        cx.notify();
    }

    /// `toggleStat(stat)`
    fn toggle_stat(&mut self, stat: &str, cx: &mut Context<Self>) {
        if !STATS.contains(&stat) {
            return;
        }
        if self.draft.stats.iter().any(|s| s == stat) {
            self.draft.stats.retain(|s| s != stat);
        } else {
            self.draft.stats.push(stat.to_owned());
        }
        cx.notify();
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        self.base = stored_extras(self.state.read(cx), &self.server);
        self.draft = self.base.clone();
        self.error = None;
        cx.notify();
    }

    /// `ChannelExtras` `save()`: only what changed.
    fn save(&mut self, cx: &mut Context<Self>) {
        if self.saving || !self.dirty() {
            return;
        }
        let mut body = json!({});
        let mut remove: Vec<&str> = vec![];
        if self.draft.rules != self.base.rules {
            if self.draft.rules.is_empty() {
                remove.push("RulesChannel");
            } else {
                body["rules_channel"] = json!(self.draft.rules);
            }
        }
        if self.draft.stats != self.base.stats {
            if self.draft.stats.is_empty() {
                remove.push("Stats");
            } else {
                body["stats"] = json!(self.draft.stats);
            }
        }
        if self.draft.messages != self.base.messages {
            // `systemMessagesPatch`: messages turned off leave the object
            let s = self.state.read(cx);
            let mut sm = s
                .store
                .servers
                .get(&self.server)
                .and_then(|v| v.system_messages.as_ref())
                .and_then(|m| serde_json::to_value(m).ok())
                .filter(Value::is_object)
                .unwrap_or(json!({}));
            if let Some(o) = sm.as_object_mut() {
                for (i, key) in MESSAGE_KEYS.iter().enumerate() {
                    if self.draft.messages[i].is_empty() {
                        o.remove(*key);
                    } else {
                        o.insert((*key).to_owned(), json!(self.draft.messages[i]));
                    }
                }
            }
            body["system_messages"] = sm;
        }
        body["remove"] = json!(remove);
        self.saving = true;
        self.error = None;
        cx.notify();
        let server = self.server.clone();
        edit_server(&self.state, cx, &server, body, |this: &mut Self, r, cx| {
            this.saving = false;
            match r {
                Ok(()) => {
                    this.base = stored_extras(this.state.read(cx), &this.server);
                    this.draft = this.base.clone();
                }
                Err(e) => this.error = Some(e),
            }
            cx.notify();
        });
    }

    /// `ThreadFeatures` `change(field, on)`
    fn set_thread(
        &mut self,
        field: &'static str,
        on: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !have(self.state.read(cx), &self.server, bits::MANAGE_SERVER) || self.threads_pending {
            return;
        }
        self.threads_pending = true;
        self.threads_error = None;
        cx.notify();
        let handle = window.window_handle();
        let server = self.server.clone();
        edit_server(
            &self.state,
            cx,
            &server,
            json!({ field: !on }),
            move |this: &mut Self, r, cx| {
                this.threads_pending = false;
                match r {
                    Ok(()) => saved(handle, cx),
                    Err(e) => this.threads_error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn switch_on(&self, which: &str, cx: &App) -> bool {
        let Some(sv) = self.state.read(cx).store.servers.get(&self.server) else {
            return false;
        };
        match which {
            "events" => sv.events_enabled,
            "activities" => zrzur_core::room_activity::enabled_in(&self.server),
            "lobby" => sv.lobby.as_ref().is_some_and(|l| l.enabled),
            "tickets" => sv.tickets.as_ref().is_some_and(|x| x.enabled),
            "applications" => sv.applications.as_ref().is_some_and(|x| x.enabled),
            "tournaments" => sv.tournaments.as_ref().is_some_and(|x| x.enabled),
            _ => false,
        }
    }

    /// The body that switches one feature: the lobby, tickets, applications
    /// and tournaments are stored whole, so everything else is kept.
    fn switch_body(&self, which: &str, on: bool, cx: &App) -> Option<Value> {
        let sv = self.state.read(cx).store.servers.get(&self.server)?;
        let whole = |v: Option<Value>| {
            let mut v = v.filter(Value::is_object).unwrap_or(json!({}));
            v["enabled"] = json!(on);
            v
        };
        Some(match which {
            "events" => json!({ "events_enabled": on }),
            "activities" => json!({ "activities_enabled": on }),
            "lobby" => {
                json!({ "lobby": whole(sv.lobby.as_ref().and_then(|l| serde_json::to_value(l).ok())) })
            }
            "tickets" => {
                let mut v = whole(
                    sv.tickets
                        .as_ref()
                        .and_then(|x| serde_json::to_value(x).ok()),
                );
                if let Some(o) = v.as_object_mut() {
                    o.remove("opened");
                    o.remove("panels");
                }
                json!({ "tickets": v })
            }
            "applications" => {
                let v = whole(
                    sv.applications
                        .as_ref()
                        .and_then(|x| serde_json::to_value(x).ok()),
                );
                let mut body = json!({ "enabled": on, "reviewer_roles": v.get("reviewer_roles").cloned().unwrap_or(json!([])) });
                if let Some(c) = v.get("log_channel").filter(|c| !c.is_null()) {
                    body["log_channel"] = c.clone();
                }
                json!({ "applications": body })
            }
            "tournaments" => {
                json!({ "tournaments": whole(sv.tournaments.as_ref().and_then(|x| serde_json::to_value(x).ok())) })
            }
            _ => return None,
        })
    }

    /// `run(change)`: saves at once, "Saved" or the error.
    fn set_switch(&mut self, which: String, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !have(self.state.read(cx), &self.server, bits::MANAGE_SERVER) || self.switch_pending {
            return;
        }
        // off with tournaments still going asks first: they are cancelled
        if which == "tournaments" && !on {
            return self.ask_tournaments_off(window, cx);
        }
        let Some(body) = self.switch_body(&which, on, cx) else {
            return;
        };
        self.switch_pending = true;
        self.switch_error = None;
        cx.notify();
        let handle = window.window_handle();
        let server = self.server.clone();
        edit_server(
            &self.state,
            cx,
            &server,
            body,
            move |this: &mut Self, r, cx| {
                this.switch_pending = false;
                match r {
                    Ok(()) => saved(handle, cx),
                    Err(e) => this.switch_error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// `setTournaments(false)`: counts the tournaments still going; with
    /// none, off at once, otherwise (or when the list cannot be read) ask.
    fn ask_tournaments_off(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.switch_pending = true;
        cx.notify();
        let server = self.server.clone();
        let handle = window.window_handle();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.server_tournaments(&server).await },
            move |this: &mut Self, r, cx| {
                this.switch_pending = false;
                let going = r.ok().map(|v| {
                    let list = v
                        .as_array()
                        .cloned()
                        .or_else(|| v.get("tournaments").and_then(Value::as_array).cloned())
                        .unwrap_or_default();
                    list.iter()
                        .filter(|x| {
                            x.get("status")
                                .and_then(Value::as_str)
                                .is_some_and(|s| GOING.contains(&s))
                        })
                        .count()
                });
                cx.notify();
                let page = cx.entity().downgrade();
                let _ = handle.update(cx, |_, window, cx| {
                if going == Some(0) {
                    let _ = page.update(cx, |this, cx| this.turn_tournaments_off(window, cx));
                    return;
                }
                let text = match going {
                    Some(n) => t_args(
                        "{0, plural, one {# tournament is still going in this server. It is cancelled and its players are told. This can't be undone.} other {# tournaments are still going in this server. They are cancelled and their players are told. This can't be undone.}}",
                        &[("0", n.into())],
                    ),
                    None => t("Any tournament still going in this server is cancelled. This can't be undone.").into_owned(),
                };
                layout::confirm(window, cx, t("Turn off tournaments?").into_owned(), text, t("Turn off and cancel").into_owned(), true, move |_, w, cx| {
                    w.close_dialog(cx);
                    let _ = page.update(cx, |this, cx| this.turn_tournaments_off(w, cx));
                });
            });
            },
        );
    }

    fn turn_tournaments_off(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(body) = self.switch_body("tournaments", false, cx) else {
            return;
        };
        self.switch_pending = true;
        self.switch_error = None;
        cx.notify();
        let handle = window.window_handle();
        let server = self.server.clone();
        edit_server(
            &self.state,
            cx,
            &server,
            body,
            move |this: &mut Self, r, cx| {
                this.switch_pending = false;
                match r {
                    Ok(()) => saved(handle, cx),
                    Err(e) => this.switch_error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for FeaturesPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let page = cx.entity();
        let s = self.state.read(cx);
        let server = self.server.clone();
        let Some(sv) = s.store.servers.get(&server) else {
            return page_stack();
        };
        let needs = missing(s, &server, Need::ManageServer);
        let can_manage = needs.is_none();
        let channels = text_channels(s, &server);
        let config = s.config.as_ref();
        let feature = |name: &str| config.is_some_and(|c| c.feature(name));
        let wings_shown = sv.supercharge.as_ref().is_some_and(|x| x.level > 0);

        // ------------------------------------------------ Special channels
        let channel_select =
            |id: String,
             value: &str,
             off: String,
             on_pick: std::rc::Rc<dyn Fn(String, &mut App)>| {
                let shown = channels
                    .iter()
                    .find(|c| c.0 == value)
                    .map(|c| channel_label(&c.1, false))
                    .unwrap_or_else(|| off.clone());
                let list = channels.clone();
                let current = value.to_owned();
                parts::select(&p, id, shown, 240., move |mut menu, _, _| {
                    let f = on_pick.clone();
                    menu = menu.item(
                        SelectItem::new(off.clone())
                            .checked(current.is_empty())
                            .on_click(move |_, _, cx| f(String::new(), cx)),
                    );
                    for (cid, name) in list.clone() {
                        let f = on_pick.clone();
                        menu = menu.item(
                            SelectItem::new(channel_label(&name, false))
                                .checked(cid == current)
                                .on_click(move |_, _, cx| f(cid.clone(), cx)),
                        );
                    }
                    menu
                })
            };
        let pr = page.clone();
        let mut special = parts::section(t("Special channels").into_owned())
            .description(t("Where your rules live, and where an automatic message is posted when members join, leave or are removed.").into_owned())
            .row(
                row("features-rules", t("Rules channel").into_owned())
                    .icon(L::BookOpen)
                    .description(t("Pinned at the top of the channel list, with a \"Read the rules\" button in the Lobby.").into_owned())
                    .control(channel_select(
                        "features-rules-s".into(),
                        &self.draft.rules,
                        t("None").into_owned(),
                        std::rc::Rc::new(move |id, cx| pr.update(cx, |this, cx| this.set_rules(id, cx))),
                    )),
            );
        let messages = [
            (L::UserPlus, t("Member joined")),
            (L::UserMinus, t("Member left")),
            (L::LogOut, t("Member kicked")),
            (L::Ban, t("Member banned")),
        ];
        for (i, (icon, title)) in messages.into_iter().enumerate() {
            let pm = page.clone();
            special = special.row(
                row(format!("features-{}", MESSAGE_KEYS[i]), title.into_owned())
                    .icon(icon)
                    .control(channel_select(
                        format!("features-{}-s", MESSAGE_KEYS[i]),
                        &self.draft.messages[i],
                        t("Off").into_owned(),
                        std::rc::Rc::new(move |id, cx| {
                            pm.update(cx, |this, cx| this.set_message(i, id, cx))
                        }),
                    )),
            );
        }

        // ------------------------------------------------ Counters
        let mut counters = parts::section(t("Counters").into_owned())
            .description(t("Live counters at the top of the channel list. They update by themselves and nobody can open them.").into_owned());
        for (stat, icon, label) in [
            ("Members", L::Users, t("Members")),
            ("Channels", L::Hash, t("Channels")),
            ("Roles", L::Shield, t("Roles")),
            ("Wings", L::Feather, t("Wings")),
        ] {
            if stat == "Wings" && !wings_shown {
                continue;
            }
            let on = self.draft.stats.iter().any(|s| s == stat);
            let (pa, pb) = (page.clone(), page.clone());
            counters = counters.row(
                row(format!("features-stat-{stat}"), label.into_owned())
                    .icon(icon)
                    .on_click(move |_, cx| pa.update(cx, |this, cx| this.toggle_stat(stat, cx)))
                    .control(parts::toggle(
                        &p,
                        format!("features-stat-{stat}-t"),
                        on,
                        move |_, _, cx| pb.update(cx, |this, cx| this.toggle_stat(stat, cx)),
                    )),
            );
        }
        let (pr, ps) = (page.clone(), page.clone());
        let bar = SaveBar::new(self.dirty())
            .saving(self.saving)
            .error(self.error.clone())
            .render(
                &p,
                "features",
                move |_, cx| pr.update(cx, |this, cx| this.reset(cx)),
                move |_, cx| ps.update(cx, |this, cx| this.save(cx)),
            );
        let extras = v_flex()
            .w_full()
            .gap(px(32.))
            .child(special.render(&p))
            .child(counters.render(&p));

        // ------------------------------------------------ Threads and forums
        let busy = !can_manage || self.threads_pending;
        let thread_row = |id: &'static str,
                          title: String,
                          description: String,
                          field: &'static str,
                          on: bool| {
            let (pa, pb) = (page.clone(), page.clone());
            row(id, title)
                .description(description)
                .disabled(busy)
                .when(!busy, |r| {
                    r.on_click(move |w, cx| {
                        pa.update(cx, |this, cx| this.set_thread(field, !on, w, cx))
                    })
                })
                .control(parts::toggle(&p, format!("{id}-t"), on, move |v, w, cx| {
                    if !busy {
                        pb.update(cx, |this, cx| this.set_thread(field, v, w, cx))
                    }
                }))
        };
        let mut threads_section = parts::untitled()
            .row(thread_row(
                "features-threads",
                t("Threads").into_owned(),
                t("Side conversations in the text channels of this server.").into_owned(),
                "threads_disabled",
                !sv.threads_disabled,
            ))
            .row(thread_row(
                "features-forums",
                t("Forums").into_owned(),
                t("Channels of posts with a title and tags in this server.").into_owned(),
                "forums_disabled",
                !sv.forums_disabled,
            ));
        if let Some(e) = self.threads_error.clone() {
            threads_section = threads_section.row(error_row("features-threads-error", e));
        }
        let threads = v_flex().w_full().gap(px(16.)).child(threads_section.render(&p)).child(parts::note(
            &p,
            t("When one is off, nobody can add to it, the owner included. Nothing is deleted: everything already there can still be read.").into_owned(),
        ));

        // ------------------------------------------------ Server features
        let busy = !can_manage || self.switch_pending;
        let switch_row = |which: &'static str, icon: L, title: String, description: String| {
            let on = self.switch_on(which, cx);
            let (pa, pb) = (page.clone(), page.clone());
            row(format!("features-{which}"), title)
                .icon(icon)
                .description(description)
                .disabled(busy)
                .when(!busy, |r| {
                    r.on_click(move |w, cx| {
                        pa.update(cx, |this, cx| this.set_switch(which.to_owned(), !on, w, cx))
                    })
                })
                .control(parts::toggle(
                    &p,
                    format!("features-{which}-t"),
                    on,
                    move |v, w, cx| {
                        if !busy {
                            pb.update(cx, |this, cx| this.set_switch(which.to_owned(), v, w, cx))
                        }
                    },
                ))
        };
        let mut switches = parts::untitled();
        if feature("server_events") {
            switches = switches.row(switch_row(
                "events",
                L::Calendar,
                t_ctx("scheduled events", "Events").into_owned(),
                t("Plan game nights and meetups; an Events row shows for everyone.").into_owned(),
            ));
        }
        if feature("room_activities") {
            switches = switches.row(switch_row(
                "activities",
                L::Gamepad2,
                t("Activities").into_owned(),
                t("Watch videos together and play in voice rooms. A button for them shows in the call.").into_owned(),
            ));
        }
        if feature("tournaments") {
            switches = switches.row(switch_row(
                "tournaments",
                L::Trophy,
                t("Tournaments").into_owned(),
                t("Run brackets and leagues with registration, check-in, results and a champion. A Tournaments row shows for everyone.").into_owned(),
            ));
        }
        switches = switches.row(switch_row(
            "lobby",
            L::House,
            t("Lobby").into_owned(),
            t("A welcome page; a Lobby row shows for everyone and the server opens on it.")
                .into_owned(),
        ));
        if feature("applications") {
            switches = switches.row(switch_row(
                "applications",
                L::FileUser,
                t_ctx("server applications", "Applications").into_owned(),
                t("Members fill in your forms to apply, for example to join the staff. Reviewers accept or refuse, and accepting gives roles.").into_owned(),
            ));
        }
        switches = switches.row(switch_row(
            "tickets",
            L::Ticket,
            t("Tickets").into_owned(),
            t("Members open a private channel with your team; Tickets shows in this sidebar to set them up.").into_owned(),
        ));
        // shortcuts to the pages of what is on
        let shortcuts: Vec<(&str, &str, String)> = [
            ("tournaments", "tournaments", t("Set up tournaments")),
            ("applications", "applications", t("Set up applications")),
            ("tickets", "tickets", t("Set up tickets")),
            ("lobby", "lobby", t("Design the lobby")),
        ]
        .into_iter()
        .filter(|(which, _, _)| self.switch_on(which, cx))
        .map(|(w, page, label)| (w, page, label.into_owned()))
        .collect();
        if !shortcuts.is_empty() {
            let mut bar = hrow()
                .w_full()
                .flex_wrap()
                .gap(px(8.))
                .py(px(12.))
                .px(px(16.));
            for (which, target, label) in shortcuts {
                let (st, sid) = (self.state.clone(), server.clone());
                bar = bar.child(
                    parts::button(&p, format!("features-open-{which}"), label, Variant::Tonal)
                        .on_click(move |_, _, cx| navigate(&st, &sid, target, cx)),
                );
            }
            switches = switches.child(bar);
        }
        if let Some(e) = self.switch_error.clone() {
            switches = switches.row(error_row("features-switch-error", e));
        }
        let features = v_flex().w_full().gap(px(16.)).child(switches.render(&p)).child(parts::note(
            &p,
            t("Turning one off hides its row and keeps what you made: planned events, the lobby design, forms and the ticket setup stay saved. Tournaments still going are cancelled.")
                .into_owned(),
        ));

        page_stack()
            .child(anchor(&p, "features", None, None, needs, extras))
            .child(anchor(
                &p,
                "threads",
                Some(t("Threads and forums").into_owned().into()),
                None,
                needs,
                threads,
            ))
            .child(anchor(
                &p,
                "events",
                Some(t("Server features").into_owned().into()),
                None,
                needs,
                features,
            ))
            .children(bar)
    }
}
