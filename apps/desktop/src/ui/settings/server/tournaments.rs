//! Tournaments, ported from the web's `pages.tsx` `TournamentsPage` and
//! `TournamentsSettings.tsx` (+ `tournaments/serverSettings.ts`): the
//! switch for the whole server and the defaults every new tournament
//! starts from. Turning it off with tournaments still going asks first:
//! they are cancelled.

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{WindowExt as _, v_flex};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_i18n::{t, t_args};

use super::joining::{channel_label, edit_server, saved, text_channels};
use super::layout::{self, Need, anchor, bits, have, missing, navigate, page_stack};
use crate::state::AppState;
use crate::ui::modals::events::MemberPicker;
use crate::ui::settings::parts::{self, Variant, hrow, row, text};
use crate::ui::{api_call, colors};

/// Statuses a tournament is still going in (turning off cancels these)
const GOING: [&str; 3] = ["Registration", "CheckIn", "Running"];
/// The referees a server may name when it sent no limit
const REFEREES_FALLBACK: usize = 20;

/// `ServerTournamentSettings`
#[derive(Clone, PartialEq, Default)]
struct Settings {
    enabled: bool,
    announce_channel: Option<String>,
    participant_role: Option<String>,
    champion_role: Option<String>,
    referees: Vec<String>,
    public_by_default: bool,
}

/// `settingsOf`: whatever parts the server sent.
fn settings_of(v: Option<&Value>) -> Settings {
    let v = v.cloned().unwrap_or(Value::Null);
    let opt = |k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    Settings {
        enabled: v.get("enabled").and_then(Value::as_bool) == Some(true),
        announce_channel: opt("announce_channel"),
        participant_role: opt("participant_role"),
        champion_role: opt("champion_role"),
        referees: v
            .get("referees")
            .and_then(Value::as_array)
            .map(|l| {
                l.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
        public_by_default: v.get("public_by_default").and_then(Value::as_bool) == Some(true),
    }
}

/// `saveSettings`' body: the settings are replaced whole.
fn body_of(s: &Settings) -> Value {
    let mut body = json!({
        "enabled": s.enabled,
        "referees": s.referees,
        "public_by_default": s.public_by_default,
    });
    for (k, v) in [
        ("announce_channel", &s.announce_channel),
        ("participant_role", &s.participant_role),
        ("champion_role", &s.champion_role),
    ] {
        if let Some(v) = v {
            body[k] = json!(v);
        }
    }
    json!({ "tournaments": body })
}

fn stored_of(s: &AppState, server: &str) -> Settings {
    let v = s
        .store
        .servers
        .get(server)
        .and_then(|sv| sv.tournaments.as_ref())
        .and_then(|x| serde_json::to_value(x).ok());
    settings_of(v.as_ref())
}

/// `tournamentsAvailable`: this node has tournaments (`[features] tournaments`).
fn available(s: &AppState) -> bool {
    s.config.as_ref().is_some_and(|c| c.feature("tournaments"))
}

pub struct TournamentsPage {
    state: Entity<AppState>,
    server: String,
    draft: Settings,
    dirty: bool,
    pending: bool,
    error: Option<String>,
    /// `limitOf(perks, "tournament_referees").max`
    referees_max: Option<usize>,
    referees: Entity<MemberPicker>,
}

impl TournamentsPage {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let draft = stored_of(state.read(cx), &server);
        let referees = cx.new(|cx| {
            MemberPicker::new(
                window,
                cx,
                &state,
                &server,
                t("Default referees").into_owned(),
                draft.referees.clone(),
                REFEREES_FALLBACK,
                vec![],
            )
        });
        // the picker's choice joins the draft
        cx.observe(&referees, |this: &mut Self, picker, cx| {
            let value = picker.read(cx).value.clone();
            if value != this.draft.referees {
                this.draft.referees = value;
                this.dirty = true;
            }
            cx.notify();
        })
        .detach();
        // take what the server has, unless the defaults are being edited
        cx.observe_in(&state, window, |this: &mut Self, _, window, cx| {
            if !this.dirty {
                let now = stored_of(this.state.read(cx), &this.server);
                if now != this.draft {
                    this.set_draft(now, window, cx);
                }
            }
            cx.notify();
        })
        .detach();
        // debug: `tournaments-switch`, `tournaments-public`, `tournaments-save`, `tournaments-undo`
        cx.subscribe_in(
            &state,
            window,
            |this, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    match cmd.name.as_str() {
                        "tournaments-switch" => this.flip(window, cx),
                        "tournaments-public" => {
                            this.draft.public_by_default = !this.draft.public_by_default;
                            this.dirty = true;
                            cx.notify();
                        }
                        "tournaments-save" => this.save_draft(window, cx),
                        "tournaments-undo" => this.undo(window, cx),
                        _ => {}
                    }
                }
            },
        )
        .detach();
        let mut this = Self {
            state,
            server,
            draft,
            dirty: false,
            pending: false,
            error: None,
            referees_max: None,
            referees,
        };
        this.load_perks(cx);
        this
    }

    /// `serverPerks`: the referees limit (an older server has no route).
    fn load_perks(&mut self, cx: &mut Context<Self>) {
        let server = self.server.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.server_perks::<Value>(&server).await },
            |this: &mut Self, r, cx| {
                if let Ok(v) = r {
                    this.referees_max = v
                        .get("tournament_referees")
                        .and_then(Value::as_u64)
                        .map(|n| n as usize);
                    cx.notify();
                }
            },
        );
    }

    fn set_draft(&mut self, next: Settings, window: &mut Window, cx: &mut Context<Self>) {
        let refs = next.referees.clone();
        self.draft = next;
        self.referees.update(cx, |p, cx| {
            if p.value != refs {
                p.value = refs;
                cx.notify();
            }
        });
        let _ = window;
    }

    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let stored = stored_of(self.state.read(cx), &self.server);
        self.dirty = false;
        self.set_draft(stored, window, cx);
        cx.notify();
    }

    fn save(&mut self, next: Settings, window: &mut Window, cx: &mut Context<Self>) {
        if !have(self.state.read(cx), &self.server, bits::MANAGE_SERVER) || self.pending {
            return;
        }
        self.pending = true;
        self.error = None;
        cx.notify();
        let handle = window.window_handle();
        let server = self.server.clone();
        edit_server(
            &self.state,
            cx,
            &server,
            body_of(&next),
            move |this: &mut Self, r, cx| {
                this.pending = false;
                match r {
                    Ok(()) => {
                        this.dirty = false;
                        this.draft = stored_of(this.state.read(cx), &this.server);
                        saved(handle, cx);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn save_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = self.draft.clone();
        self.save(next, window, cx);
    }

    /// `flip()`: on at once; off at once unless tournaments are still going.
    fn flip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !have(self.state.read(cx), &self.server, bits::MANAGE_SERVER) || self.pending {
            return;
        }
        let mut next = self.draft.clone();
        next.enabled = !self.draft.enabled;
        if next.enabled {
            return self.save(next, window, cx);
        }
        self.pending = true;
        cx.notify();
        let server = self.server.clone();
        let handle = window.window_handle();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.server_tournaments(&server).await },
            move |this: &mut Self, r, cx| {
                this.pending = false;
                // the list could not be read: still ask, the server cancels what runs
                let going = r.ok().map(|v| {
                    v.as_array()
                        .cloned()
                        .or_else(|| v.get("tournaments").and_then(Value::as_array).cloned())
                        .unwrap_or_default()
                        .iter()
                        .filter(|x| {
                            x.get("status")
                                .and_then(Value::as_str)
                                .is_some_and(|s| GOING.contains(&s))
                        })
                        .count()
                });
                cx.notify();
                let page = cx.entity().downgrade();
                // after this update ends: the page is updated again below
                let app: &mut App = cx;
                app.defer(move |cx| {
                let _ = handle.update(cx, |_, window, cx| {
                    if going == Some(0) {
                        let _ = page.update(cx, |this, cx| this.save(next, window, cx));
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
                        let next = next.clone();
                        let _ = page.update(cx, |this, cx| this.save(next, w, cx));
                    });
                });
                });
            },
        );
    }

    /// A labelled select of the defaults (`Field` with its `small` line).
    fn choose(
        &self,
        p: &crate::theme::Palette,
        id: &'static str,
        label: String,
        hint: String,
        none: String,
        options: Vec<(String, String)>,
        current: Option<String>,
        disabled: bool,
        pick: fn(&mut Settings, Option<String>),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shown = current
            .as_ref()
            .and_then(|c| options.iter().find(|o| &o.0 == c).map(|o| o.1.clone()))
            .unwrap_or_else(|| none.clone());
        let page = cx.entity().downgrade();
        let set = std::rc::Rc::new(move |value: Option<String>, cx: &mut App| {
            let _ = page.update(cx, |this, cx| {
                pick(&mut this.draft, value);
                this.dirty = true;
                cx.notify();
            });
        });
        let select = parts::select(p, id, shown, 220., move |mut menu, _, _| {
            let f = set.clone();
            menu = menu.item(
                SelectItem::new(none.clone())
                    .checked(current.is_none())
                    .on_click(move |_, _, cx| f(None, cx)),
            );
            for (oid, name) in options.clone() {
                let f = set.clone();
                let checked = current.as_deref() == Some(oid.as_str());
                menu = menu.item(
                    SelectItem::new(name)
                        .checked(checked)
                        .on_click(move |_, _, cx| f(Some(oid.clone()), cx)),
                );
            }
            menu
        });
        v_flex()
            .flex_1()
            .min_w(px(220.))
            .gap(px(6.))
            .child(layout::start(text(
                label,
                13.,
                18.,
                FontWeight::SEMIBOLD,
                p.fg_primary,
            )))
            .child(div().when(disabled, |d| d.opacity(0.6)).child(select))
            .child(layout::start(text(
                hint,
                12.,
                16.,
                FontWeight::NORMAL,
                p.fg_secondary,
            )))
            .into_any_element()
    }
}

impl Render for TournamentsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let s = self.state.read(cx);
        let needs = missing(s, &self.server, Need::ManageServer);
        let can = have(s, &self.server, bits::MANAGE_SERVER);
        if !available(s) {
            let note = parts::note(
                &p,
                t("Tournaments are switched off on this Zrzur server for everyone.").into_owned(),
            );
            return page_stack()
                .child(anchor(&p, "tournaments", None, None, needs, note))
                .into_any_element();
        }
        let channels: Vec<(String, String)> = text_channels(s, &self.server)
            .into_iter()
            .map(|(id, name)| (id, channel_label(&name, false)))
            .collect();
        let roles: Vec<(String, String)> = super::channel::ordered_roles(s, &self.server)
            .into_iter()
            .filter(|(_, r)| r.owner.is_none())
            .map(|(id, r)| (id, r.name))
            .collect();
        let on = self.draft.enabled;
        let pending = self.pending;

        let page = cx.entity().downgrade();
        let switch_page = page.clone();
        let switch = parts::untitled()
            .row(
                row("tournaments-switch-row", t("Tournaments in this server").into_owned())
                    .icon(L::Trophy)
                    .description(t("Run brackets and leagues with registration, check-in, results and a champion. A Tournaments row shows for everyone.").into_owned())
                    .disabled(!can || pending)
                    .on_click(move |w, cx| {
                        let _ = page.update(cx, |this, cx| this.flip(w, cx));
                    })
                    .control(parts::toggle(&p, "tournaments-switch", on, move |_, w, cx| {
                        let _ = switch_page.update(cx, |this, cx| this.flip(w, cx));
                    })),
            )
            .render(&p);

        let mut body = v_flex().w_full().gap(px(32.)).child(switch);

        if on {
            let announce = self.choose(
                &p,
                "tournaments-announce",
                t("Announcement channel").into_owned(),
                t("Registration opening, the start, results and the champion are posted here.")
                    .into_owned(),
                t("No announcements").into_owned(),
                channels,
                self.draft.announce_channel.clone(),
                !can,
                |d, v| d.announce_channel = v,
                cx,
            );
            let participant = self.choose(
                &p,
                "tournaments-participant-role",
                t("Role for participants").into_owned(),
                t("Everyone registered gets it.").into_owned(),
                t("No role").into_owned(),
                roles.clone(),
                self.draft.participant_role.clone(),
                !can,
                |d, v| d.participant_role = v,
                cx,
            );
            let champion = self.choose(
                &p,
                "tournaments-champion-role",
                t("Role for the champion").into_owned(),
                t("The winner gets it when the tournament ends.").into_owned(),
                t("No role").into_owned(),
                roles,
                self.draft.champion_role.clone(),
                !can,
                |d, v| d.champion_role = v,
                cx,
            );
            let fields = hrow()
                .w_full()
                .flex_wrap()
                .items_start()
                .gap(px(16.))
                .px(px(16.))
                .py(px(12.))
                .child(announce)
                .child(participant)
                .child(champion);
            let referees = v_flex()
                .w_full()
                .gap(px(6.))
                .px(px(16.))
                .py(px(12.))
                .child(div().when(!can, |d| d.opacity(0.6)).child(self.referees.clone()))
                .child(layout::start(text(
                    t("Referees settle disputes, set results and can disqualify, always with a reason that is logged.").into_owned(),
                    12.,
                    16.,
                    FontWeight::NORMAL,
                    p.fg_secondary,
                )))
                // `LimitHint {...referees()}` (TournamentsSettings.tsx)
                .children(super::wings_limit_hint(&self.state, &self.server, "tournament_referees", false, cx));
            let public = self.draft.public_by_default;
            let pp = cx.entity().downgrade();
            let pp2 = pp.clone();
            let flip_public = move |cx: &mut App| {
                let _ = pp.update(cx, |this, cx| {
                    this.draft.public_by_default = !this.draft.public_by_default;
                    this.dirty = true;
                    cx.notify();
                });
            };
            let mut defaults = parts::section(t("Defaults for new tournaments").into_owned())
                .description(t("Every new tournament starts with these; organisers can change them for each tournament.").into_owned())
                .child(fields)
                .child(referees)
                .row(
                    row("tournaments-public", t("List new tournaments on Discover").into_owned())
                        .icon(L::Compass)
                        .description(t("Public tournaments show in Discover → Tournaments for everyone on Zrzur, with this server's name. Others are seen only by its members.").into_owned())
                        .disabled(!can)
                        .on_click(move |_, cx| flip_public(cx))
                        .control(parts::toggle(&p, "tournaments-public-toggle", public, move |_, _, cx| {
                            let _ = pp2.update(cx, |this, cx| {
                                this.draft.public_by_default = !this.draft.public_by_default;
                                this.dirty = true;
                                cx.notify();
                            });
                        })),
                );
            if self.dirty {
                let undo = parts::button(
                    &p,
                    "tournaments-undo",
                    t("Undo").into_owned(),
                    Variant::Text,
                )
                .h(px(32.))
                .when(pending, |d| d.opacity(0.5))
                .when(!pending, |d| {
                    d.on_click(cx.listener(|this, _, w, cx| this.undo(w, cx)))
                });
                let save = parts::button(
                    &p,
                    "tournaments-save",
                    t("Save").into_owned(),
                    Variant::Filled,
                )
                .h(px(32.))
                .when(!can || pending, |d| d.opacity(0.5))
                .when(can && !pending, |d| {
                    d.on_click(cx.listener(|this, _, w, cx| this.save_draft(w, cx)))
                });
                defaults = defaults.child(
                    hrow()
                        .w_full()
                        .map(crate::ui::kit::justify_row_end)
                        .gap(px(8.))
                        .px(px(16.))
                        .py(px(12.))
                        .child(undo)
                        .child(save),
                );
            }
            let st = self.state.clone();
            let sv = self.server.clone();
            let organise = parts::section(t("Who organises").into_owned())
                .description(t("Roles with Manage tournaments create, edit, seed and run tournaments. Admins have it already.").into_owned())
                .row(
                    row("tournaments-open-roles", t("Give a role Manage tournaments").into_owned())
                        .icon(L::Shield)
                        .description(t("Opens the roles; turn on Manage tournaments for a role.").into_owned())
                        .navigational()
                        .on_click(move |_, cx| navigate(&st, &sv, "roles", cx)),
                );
            body = body.child(defaults.render(&p)).child(organise.render(&p));
        }
        if let Some(e) = self.error.clone() {
            body = body.child(layout::error_text(&p, e));
        }
        body = body.child(parts::note(
            &p,
            t("Turning tournaments off hides the Tournaments row and cancels tournaments still going; finished ones and trophies stay.").into_owned(),
        ));
        page_stack()
            .child(anchor(&p, "tournaments", None, None, needs, body))
            .into_any_element()
    }
}
