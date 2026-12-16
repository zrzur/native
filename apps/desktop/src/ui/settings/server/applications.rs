//! Applications, ported from the web's `pages.tsx` `ApplicationsPage`,
//! `applications/ApplicationsSettings.tsx` and `applications/RoleChips.tsx`
//! (+ `src/interface/applications/{store,applicationApi}.ts`, whose native
//! port is `ui/pages/applications.rs`): the switch for the whole server,
//! who reviews and where decisions are written, then the server's forms.
//! Each form opens in its own page ([`super::applications_form`]). The
//! switch saves at once; the reviewers and log channel join the save bar.

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
    px,
};
use gpui_component::{Icon, v_flex};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_i18n::t;

use super::joining::{channel_label, edit_server, saved, text_channels};
use super::layout::{self, Need, SaveBar, anchor, bits, have, missing, navigate, page_stack};
use crate::state::AppState;
use crate::ui::colors;
use crate::ui::pages::applications as apps;
use crate::ui::settings::parts::{self, Variant, hrow, row, text};

/// `ServerApplications`: the switch, the reviewer roles, the log channel.
#[derive(Clone, PartialEq, Default)]
pub(super) struct AppSettings {
    pub enabled: bool,
    pub reviewer_roles: Vec<String>,
    pub log_channel: Option<String>,
}

/// A list of strings from JSON (anything else left out).
pub(super) fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// `settingsOf`: whatever parts the server sent.
pub(super) fn stored_settings(s: &AppState, server: &str) -> AppSettings {
    let v = s
        .store
        .servers
        .get(server)
        .and_then(|sv| sv.applications.as_ref())
        .and_then(|x| serde_json::to_value(x).ok())
        .unwrap_or(Value::Null);
    AppSettings {
        enabled: v.get("enabled").and_then(Value::as_bool) == Some(true),
        reviewer_roles: strings(v.get("reviewer_roles")),
        log_channel: v
            .get("log_channel")
            .and_then(Value::as_str)
            .filter(|c| !c.is_empty())
            .map(str::to_owned),
    }
}

/// `saveSettings`: the settings are replaced whole.
fn settings_body(s: &AppSettings) -> Value {
    let mut body = json!({ "enabled": s.enabled, "reviewer_roles": s.reviewer_roles });
    if let Some(c) = &s.log_channel {
        body["log_channel"] = json!(c);
    }
    json!({ "applications": body })
}

/// The questions of a form (its `Field` blocks).
pub(super) fn questions_of(form: &Value) -> Vec<&Value> {
    form.get("components")
        .and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .filter(|b| b.get("type").and_then(Value::as_str) == Some("Field"))
                .collect()
        })
        .unwrap_or_default()
}

/// `RoleChips`: roles picked by pressing them. With `max`, no more can be
/// picked once it is reached; with `rank_limit`, roles at or above that
/// rank can't be picked (the server refuses to give a role someone could
/// not give by hand).
#[allow(clippy::too_many_arguments)]
pub(super) fn role_chips(
    p: &crate::theme::Palette,
    s: &AppState,
    id: &str,
    server: &str,
    chosen: &[String],
    max: Option<usize>,
    rank_limit: Option<i64>,
    disabled: bool,
    on_change: Rc<dyn Fn(Vec<String>, &mut Window, &mut App)>,
) -> AnyElement {
    let roles = super::channel::ordered_roles(s, server);
    if roles.is_empty() {
        return layout::start(text(
            t("This server has no roles yet.").into_owned(),
            13.,
            18.,
            FontWeight::NORMAL,
            p.fg_secondary,
        ))
        .into_any_element();
    }
    let full = max.is_some_and(|m| chosen.len() >= m);
    let mut chips = hrow().w_full().flex_wrap().gap(px(8.));
    for (rid, role) in roles {
        let pressed = chosen.contains(&rid);
        let above = rank_limit.is_some_and(|l| role.rank <= l);
        let off = disabled || (!pressed && (full || above));
        let dot = role
            .colour
            .as_deref()
            .and_then(crate::ui::chat::css_colour)
            .unwrap_or(p.fg_muted);
        let (hover, accent) = (p.hover, p.accent);
        let chosen_now: Vec<String> = chosen.to_vec();
        let f = on_change.clone();
        let chip = hrow()
            .id(SharedString::from(format!("{id}-{rid}")))
            .flex_none()
            .items_center()
            .gap(px(6.))
            .min_h(px(34.))
            .px(px(12.))
            .rounded_full()
            .border_1()
            .border_color(if pressed {
                accent
            } else {
                parts::border_subtle()
            })
            .when(pressed, |d| d.bg(accent.opacity(0.16)))
            .text_size(px(14.))
            .text_color(if pressed {
                p.fg_primary
            } else {
                p.fg_secondary
            })
            .when(off, |d| d.opacity(0.6))
            .when(!off, |d| {
                d.cursor_pointer()
                    .when(!pressed, |d| d.hover(move |d| d.bg(hover)))
                    .on_click(move |_, w, cx| {
                        let next = if chosen_now.contains(&rid) {
                            chosen_now.iter().filter(|r| **r != rid).cloned().collect()
                        } else {
                            let mut v = chosen_now.clone();
                            v.push(rid.clone());
                            v
                        };
                        f(next, w, cx)
                    })
            })
            .child(div().flex_none().size(px(10.)).rounded_full().bg(dot))
            .child(role.name.clone());
        chips = chips.child(chip);
    }
    chips.into_any_element()
}

pub struct ApplicationsPage {
    state: Entity<AppState>,
    server: String,
    draft: AppSettings,
    pending: bool,
    error: Option<String>,
}

impl ApplicationsPage {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let draft = stored_settings(state.read(cx), &server);
        // fresh forms each time the page opens
        apps::server_forms(&state, &server, true, cx);
        let store = apps::store(cx);
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        cx.observe(&state, |this: &mut Self, _, cx| {
            if !this.dirty(cx) {
                this.draft = stored_settings(this.state.read(cx), &this.server);
            }
            cx.notify();
        })
        .detach();
        // debug: `applications-switch`, `applications-reviewer <role>`, `applications-log <channel|none>`,
        // `applications-save`, `applications-reset`, `applications-new`
        cx.subscribe_in(
            &state,
            window,
            |this, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    let arg = cmd.arg.trim().to_owned();
                    match cmd.name.as_str() {
                        "applications-switch" => this.flip(window, cx),
                        "applications-reviewer" => {
                            if let Some(i) =
                                this.draft.reviewer_roles.iter().position(|r| *r == arg)
                            {
                                this.draft.reviewer_roles.remove(i);
                            } else {
                                this.draft.reviewer_roles.push(arg);
                            }
                            cx.notify();
                        }
                        "applications-log" => {
                            this.draft.log_channel = (arg != "none").then_some(arg);
                            cx.notify();
                        }
                        "applications-save" => this.save_draft(window, cx),
                        "applications-reset" => this.reset(cx),
                        "applications-new" => navigate(
                            &this.state.clone(),
                            &this.server.clone(),
                            "applications/new",
                            cx,
                        ),
                        _ => {}
                    }
                }
            },
        )
        .detach();
        Self {
            state,
            server,
            draft,
            pending: false,
            error: None,
        }
    }

    fn stored(&self, cx: &App) -> AppSettings {
        stored_settings(self.state.read(cx), &self.server)
    }

    /// Changed, the switch aside (it saves on its own).
    fn dirty(&self, cx: &App) -> bool {
        let mut a = self.draft.clone();
        let mut b = self.stored(cx);
        a.enabled = false;
        b.enabled = false;
        a != b
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        self.draft = self.stored(cx);
        self.error = None;
        cx.notify();
    }

    fn save(&mut self, next: AppSettings, window: &mut Window, cx: &mut Context<Self>) {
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
            settings_body(&next),
            move |this: &mut Self, r, cx| {
                this.pending = false;
                match r {
                    Ok(()) => {
                        this.draft = this.stored(cx);
                        saved(handle, cx);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn save_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut next = self.draft.clone();
        next.enabled = self.stored(cx).enabled;
        self.save(next, window, cx);
    }

    /// The switch saves at once, keeping what is stored.
    fn flip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut next = self.stored(cx);
        next.enabled = !next.enabled;
        self.save(next, window, cx);
    }
}

impl Render for ApplicationsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        // `LimitHint` under the forms (`formLimit()`), its lock to Wings
        let forms_hint = super::wings_limit_hint(&self.state, &self.server, "application_forms", false, cx);
        let s = self.state.read(cx);
        let needs = missing(s, &self.server, Need::ManageServer);
        let can = have(s, &self.server, bits::MANAGE_SERVER);
        if !apps::applications_available(s) {
            let note = parts::note(
                &p,
                t("Applications are not available on this Zrzur server.").into_owned(),
            );
            return page_stack()
                .child(anchor(&p, "applications", None, None, needs, note))
                .into_any_element();
        }
        let stored = self.stored(cx);
        let pending = self.pending;
        let page = cx.entity().downgrade();

        // the switch
        let (p1, p2) = (page.clone(), page.clone());
        let switch = parts::untitled()
            .row(
                row("applications-switch-row", t("Applications in this server").into_owned())
                    .icon(L::Inbox)
                    .description(
                        t("Members fill in your forms to apply, for example to join the staff. Reviewers accept or refuse, and accepting gives roles.")
                            .into_owned(),
                    )
                    .disabled(!can || pending)
                    .on_click(move |w, cx| {
                        let _ = p1.update(cx, |this, cx| this.flip(w, cx));
                    })
                    .control(parts::toggle(&p, "applications-switch", stored.enabled, move |_, w, cx| {
                        let _ = p2.update(cx, |this, cx| this.flip(w, cx));
                    })),
            )
            .render(&p);

        // the reviewers and the log channel
        let s = self.state.read(cx);
        let p3 = page.clone();
        let chips = role_chips(
            &p,
            s,
            "applications-reviewer",
            &self.server,
            &self.draft.reviewer_roles,
            None,
            None,
            !can,
            Rc::new(move |roles, _, cx| {
                let _ = p3.update(cx, |this, cx| {
                    this.draft.reviewer_roles = roles;
                    cx.notify();
                });
            }),
        );
        let channels = text_channels(s, &self.server);
        let current = self.draft.log_channel.clone();
        let shown = current
            .as_ref()
            .and_then(|c| {
                channels
                    .iter()
                    .find(|x| &x.0 == c)
                    .map(|x| channel_label(&x.1, false))
            })
            .unwrap_or_else(|| t("No log channel").into_owned());
        let p4 = page.clone();
        let set_log = Rc::new(move |value: Option<String>, cx: &mut App| {
            let _ = p4.update(cx, |this, cx| {
                this.draft.log_channel = value;
                cx.notify();
            });
        });
        let select = parts::select(
            &p,
            "applications-log",
            shown,
            260.,
            move |mut menu, _, _| {
                let f = set_log.clone();
                menu = menu.item(
                    SelectItem::new(t("No log channel").into_owned())
                        .checked(current.is_none())
                        .on_click(move |_, _, cx| f(None, cx)),
                );
                for (cid, name) in channels.clone() {
                    let f = set_log.clone();
                    let checked = current.as_deref() == Some(cid.as_str());
                    menu = menu.item(
                        SelectItem::new(channel_label(&name, false))
                            .checked(checked)
                            .on_click(move |_, _, cx| f(Some(cid.clone()), cx)),
                    );
                }
                menu
            },
        );
        let reviewers = parts::section(t("Reviewers").into_owned())
            .description(
                t("Members with these roles read and decide applications. People who can manage the server always can. A form can add its own reviewers.")
                    .into_owned(),
            )
            .child(v_flex().w_full().p(px(16.)).gap(px(16.)).child(chips))
            .row(
                row("applications-log-row", t("Log channel").into_owned())
                    .icon(L::RotateCcwClock)
                    .description(t("New applications and every decision are written here.").into_owned())
                    .control(div().when(!can, |d| d.opacity(0.6)).child(select)),
            )
            .render(&p);

        // the forms
        let forms = apps::store(cx)
            .read(cx)
            .forms(&self.server)
            .map(|f| f.forms.clone())
            .unwrap_or_default();
        let s = self.state.read(cx);
        let (st, sv) = (self.state.clone(), self.server.clone());
        let new_form = parts::button(&p, "applications-new-form", "", Variant::Filled)
            .h(px(32.))
            .gap(px(6.))
            .child(Icon::new(L::Plus).size(px(16.)))
            .child(t("New form").into_owned())
            .when(!can, |d| d.opacity(0.5))
            .when(can, |d| {
                d.on_click(move |_, _, cx| navigate(&st, &sv, "applications/new", cx))
            });
        let mut list = parts::section(t("Forms").into_owned())
            .description(
                t("Each form has its questions, the roles it gives and who may apply. Post its panel in a channel so members find the Apply button.")
                    .into_owned(),
            )
            .aside(new_form);
        if forms.is_empty() {
            list = list.row(
                row("applications-no-forms", t("No forms yet").into_owned())
                    .icon(L::FileText)
                    .description(t("Make a form for what people can apply for: staff, a team, a partnership.").into_owned()),
            );
        } else {
            let names = super::joining::server_channels(s, &self.server);
            for form in &forms {
                let fid = apps::s(form, "_id").to_owned();
                let title = apps::s(form, "title").to_owned();
                let count = questions_of(form.get("form").unwrap_or(&Value::Null)).len();
                let mut parts_line = vec![crate::ui::tf(
                    "{0, plural, one {# question} other {# questions}}",
                    &[count.into()],
                )];
                parts_line.push(
                    if form.get("open").and_then(Value::as_bool) == Some(true) {
                        t("Open")
                    } else {
                        t("Closed")
                    }
                    .into_owned(),
                );
                if let Some(ch) = form
                    .get("panel")
                    .and_then(|x| x.get("channel"))
                    .and_then(Value::as_str)
                {
                    let name = names
                        .iter()
                        .find(|c| c.0 == ch)
                        .map(|c| c.1.clone())
                        .unwrap_or_else(|| "…".into());
                    parts_line.push(crate::ui::tf(
                        "Panel in #{0}",
                        &[crate::ui::arg(apps::isolate(&name))],
                    ));
                }
                let (st, sv) = (self.state.clone(), self.server.clone());
                list = list.row(
                    row(
                        SharedString::from(format!("applications-form-{fid}")),
                        title,
                    )
                    .icon(L::FileText)
                    .description(parts_line.join(" · "))
                    .navigational()
                    .on_click(move |_, cx| navigate(&st, &sv, &format!("applications/{fid}"), cx)),
                );
            }
        }
        if let Some(hint) = forms_hint {
            // `<Inside data-compact>`: the hint on its own line in the card
            list = list.child(div().w_full().px(px(16.)).py(px(10.)).child(hint));
        }
        let mut body = v_flex()
            .w_full()
            .gap(px(32.))
            .child(switch)
            .child(reviewers)
            .child(list.render(&p));
        if let Some(e) = self.error.clone() {
            body = body.child(parts::note(&p, e));
        }

        let dirty = can && self.dirty(cx);
        let (p5, p6) = (page.clone(), page);
        let bar = SaveBar::new(dirty)
            .saving(pending)
            .error(self.error.clone())
            .render(
                &p,
                "applications",
                move |_, cx| {
                    let _ = p5.update(cx, |this, cx| this.reset(cx));
                },
                move |w, cx| {
                    let _ = p6.update(cx, |this, cx| this.save_draft(w, cx));
                },
            );
        page_stack()
            .child(anchor(&p, "applications", None, None, needs, body))
            .children(bar)
            .into_any_element()
    }
}
