//! One app's page in server settings (`apps/bot/<id>`), ported from the
//! web's `settings/server/apps/ServerAppPage.tsx` with `RulesEditor.tsx`,
//! `api.ts` (`serverAppsApi`) and `rules.ts`: who added it and when, what
//! it may do (its permissions, role and scopes), its commands here and the
//! rules of who may use them, and Remove app.

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use std::collections::HashMap;

use gpui::{
    AnyElement, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::{Icon, input::InputState, v_flex};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::apps::{bot_label, medium_date, ts_unix};
use super::layout::{self, anchor, bits, have, page_stack, start};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::home_kit::n;
use crate::ui::settings::parts::{self, Variant, hrow, row, text};
use crate::ui::{arg, colors, tf};

/// Members offered before anyone searches (`MEMBER_PAGE`).
const MEMBER_PAGE: usize = 100;

// ------------------------------------------------------------- rules.ts

/// One rule: a role, member or channel, allowed or denied.
#[derive(Clone, Debug, PartialEq)]
struct Rule {
    id: String,
    /// `Role`, `Member` or `Channel`
    kind: String,
    allow: bool,
}

impl Rule {
    fn json(&self) -> Value {
        json!({ "id": self.id, "type": self.kind, "permission": self.allow })
    }
}

/// `setRule`: add a rule, replacing the one for the same target.
fn set_rule(rules: &[Rule], rule: Rule) -> Vec<Rule> {
    let mut out = rules.to_vec();
    match out
        .iter()
        .position(|r| r.kind == rule.kind && r.id == rule.id)
    {
        Some(i) => out[i] = rule,
        None => out.push(rule),
    }
    out
}

/// `removeRule`
fn remove_rule(rules: &[Rule], kind: &str, id: &str) -> Vec<Rule> {
    rules
        .iter()
        .filter(|r| !(r.kind == kind && r.id == id))
        .cloned()
        .collect()
}

/// `sortRules`: everyone and every channel first, then roles, members, channels.
fn sort_rules(rules: &[Rule], server: &str) -> Vec<Rule> {
    let order = |k: &str| match k {
        "Role" => 1.,
        "Member" => 2.,
        _ => 3.,
    };
    let rank = |r: &Rule| {
        if r.id == server {
            order(&r.kind) / 10.
        } else {
            order(&r.kind)
        }
    };
    let mut out: Vec<(usize, Rule)> = rules.iter().cloned().enumerate().collect();
    out.sort_by(|a, b| {
        rank(&a.1)
            .partial_cmp(&rank(&b.1))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.0.cmp(&b.0))
    });
    out.into_iter().map(|(_, r)| r).collect()
}

fn rules_of(v: &Value) -> Vec<Rule> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|r| {
                    Some(Rule {
                        id: r.get("id")?.as_str()?.to_owned(),
                        kind: r.get("type")?.as_str()?.to_owned(),
                        allow: r
                            .get("permission")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `localized(name, localizations, locale)`
fn localized(name: &str, l: Option<&Value>) -> String {
    let code = zrzur_i18n::locale().code();
    l.and_then(|m| {
        m.get(code)
            .or_else(|| m.get(code.split('-').next().unwrap_or(code)))
    })
    .and_then(Value::as_str)
    .map(str::to_owned)
    .unwrap_or_else(|| name.to_owned())
}

/// A command of the app here.
#[derive(Clone)]
struct Command {
    id: String,
    name: String,
    description: String,
    slash: bool,
    server_only: bool,
}

/// `RulesEditor`'s own state (one per scope).
struct Editor {
    rules: Vec<Rule>,
    saving: bool,
    error: Option<String>,
    kind: String,
    target: Option<(String, String)>,
    allow: bool,
}

impl Editor {
    fn new(rules: Vec<Rule>) -> Self {
        Self {
            rules,
            saving: false,
            error: None,
            kind: "Role".into(),
            target: None,
            allow: true,
        }
    }
}

// ------------------------------------------------------------- the page

pub struct ServerAppPage {
    state: Entity<AppState>,
    server: String,
    app: String,
    loaded: bool,
    load_error: bool,
    /// `installs.find(...)`: the installation, as sent
    install: Option<Value>,
    commands: Vec<Command>,
    /// the user, when the store has none
    user: Option<Value>,
    /// `None` loading, `Some(Err)` failed
    rules: Option<Result<(), String>>,
    /// scope ("" the whole app, else a command id) → its editor
    editors: HashMap<String, Editor>,
    open: Option<String>,
    search: Entity<InputState>,
    members: Vec<(String, String)>,
    members_loading: bool,
    member_seq: u64,
}

impl ServerAppPage {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        app: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("Search members").into_owned()));
        cx.observe(&search, |this: &mut Self, input, cx| {
            let term = input.read(cx).value().trim().to_owned();
            this.load_members(term, cx);
        })
        .detach();
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        // debug: `app-open <command>`, `app-remove`, `app-rule-kind Role|Member|Channel`,
        // `app-rule-target <id>`, `app-rule-add`, `app-rule-del <type> <id>`
        cx.subscribe_in(
            &state,
            window,
            |this, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    match cmd.name.as_str() {
                        "app-open" => {
                            this.open = Some(cmd.arg.clone());
                            cx.notify();
                        }
                        "app-remove" => this.ask_remove(window, cx),
                        "app-rule-kind" => this.set_kind(String::new(), cmd.arg.clone(), cx),
                        "app-rule-target" => {
                            if let Some(e) = this.editors.get_mut("") {
                                e.target = Some((cmd.arg.clone(), cmd.arg.clone()));
                            }
                            cx.notify();
                        }
                        "app-rule-add" => this.add(String::new(), cx),
                        "app-rule-del" => {
                            let mut it = cmd.arg.split_whitespace();
                            if let (Some(k), Some(id)) = (it.next(), it.next()) {
                                let rules = this
                                    .editors
                                    .get("")
                                    .map(|e| remove_rule(&e.rules, k, id))
                                    .unwrap_or_default();
                                this.save(String::new(), rules, cx);
                            }
                        }
                        _ => {}
                    }
                }
            },
        )
        .detach();
        let mut this = Self {
            state,
            server,
            app,
            loaded: false,
            load_error: false,
            install: None,
            commands: vec![],
            user: None,
            rules: None,
            editors: HashMap::new(),
            open: None,
            search,
            members: vec![],
            members_loading: false,
            member_seq: 0,
        };
        this.load(cx);
        this.load_rules(cx);
        this
    }

    /// The installation and the commands (`data`).
    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        let server = self.server.clone();
        let app = self.app.clone();
        let known = self.state.read(cx).store.user(&app).is_some();
        cx.spawn(async move |this, cx| {
            let r = crate::runtime::run(async move {
                let installs = api.server_apps::<Value>(&server).await?;
                let commands = api.app_commands_as::<Value>(&server, &app).await?;
                let user = if known {
                    None
                } else {
                    api.user_as::<Value>(&app).await.ok()
                };
                Ok::<_, zrzur_core::ApiError>((installs, commands, user))
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.loaded = true;
                match r {
                    Ok(Ok((installs, commands, user))) => {
                        let app = this.app.clone();
                        this.install = installs.as_array().and_then(|a| {
                            a.iter()
                                .find(|e| {
                                    e.get("application")
                                        .and_then(|x| x.get("_id"))
                                        .and_then(Value::as_str)
                                        == Some(app.as_str())
                                })
                                .cloned()
                        });
                        let mut list: Vec<Command> = commands
                            .as_array()
                            .map(|a| {
                                a.iter()
                                    .filter_map(|c| {
                                        let name = c.get("name")?.as_str()?.to_owned();
                                        Some(Command {
                                            id: c.get("_id")?.as_str()?.to_owned(),
                                            description: localized(
                                                c.get("description")
                                                    .and_then(Value::as_str)
                                                    .unwrap_or_default(),
                                                c.get("description_localizations"),
                                            ),
                                            slash: c
                                                .get("type")
                                                .and_then(Value::as_str)
                                                .unwrap_or("ChatInput")
                                                == "ChatInput",
                                            server_only: c
                                                .get("server_id")
                                                .is_some_and(|v| !v.is_null()),
                                            name: localized(&name, c.get("name_localizations")),
                                        })
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        list.sort_by(|a, b| {
                            a.name.cmp(&b.name).then(a.server_only.cmp(&b.server_only))
                        });
                        this.commands = list;
                        this.user = user;
                    }
                    _ => this.load_error = true,
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// `rules`: on their own; a failure is shown, never read as "no rules".
    fn load_rules(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        let (server, app) = (self.server.clone(), self.app.clone());
        self.rules = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let r =
                crate::runtime::run(
                    async move { api.app_permissions_as::<Value>(&server, &app).await },
                )
                .await;
            let _ = this.update(cx, |this, cx| {
                match r {
                    Ok(Ok(v)) => {
                        this.editors.clear();
                        for entry in v.as_array().cloned().unwrap_or_default() {
                            let scope = entry
                                .get("command_id")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_owned();
                            this.editors.insert(
                                scope,
                                Editor::new(rules_of(
                                    entry.get("permissions").unwrap_or(&Value::Null),
                                )),
                            );
                        }
                        this.rules = Some(Ok(()));
                    }
                    Ok(Err(e)) => this.rules = Some(Err(crate::errors::error_text(&e))),
                    Err(e) => this.rules = Some(Err(e.to_string())),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The members the "Which one" menu offers (a first page, or a search).
    fn load_members(&mut self, term: String, cx: &mut Context<Self>) {
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        self.member_seq += 1;
        let seq = self.member_seq;
        self.members_loading = true;
        for e in self.editors.values_mut() {
            if e.kind == "Member" {
                e.target = None;
            }
        }
        cx.notify();
        let server = self.server.clone();
        cx.spawn(async move |this, cx| {
            let r = crate::runtime::run(async move {
                if term.chars().count() >= 2 {
                    api.query_members_as::<Value>(&server, &term).await
                } else {
                    api.members_page::<Value>(&server, MEMBER_PAGE as u32, None)
                        .await
                }
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                if seq != this.member_seq {
                    return;
                }
                this.members_loading = false;
                let v = match r {
                    Ok(Ok(v)) => v,
                    _ => Value::Null,
                };
                let users: HashMap<String, &Value> = v
                    .get("users")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|u| Some((u.get("_id")?.as_str()?.to_owned(), u)))
                            .collect()
                    })
                    .unwrap_or_default();
                this.members = v
                    .get("members")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|m| {
                                let id = m.get("_id")?.get("user")?.as_str()?.to_owned();
                                let user = users.get(&id);
                                if user.is_some_and(|u| u.get("bot").is_some_and(|b| !b.is_null()))
                                {
                                    return None;
                                }
                                let name = m
                                    .get("nickname")
                                    .and_then(Value::as_str)
                                    .or_else(|| {
                                        user.and_then(|u| u.get("display_name"))
                                            .and_then(Value::as_str)
                                    })
                                    .or_else(|| {
                                        user.and_then(|u| u.get("username")).and_then(Value::as_str)
                                    })
                                    .unwrap_or(id.as_str())
                                    .to_owned();
                                Some((id, name))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                cx.notify();
            });
        })
        .detach();
    }

    fn set_kind(&mut self, scope: String, kind: String, cx: &mut Context<Self>) {
        let editor = self
            .editors
            .entry(scope)
            .or_insert_with(|| Editor::new(vec![]));
        editor.kind = kind.clone();
        editor.target = None;
        cx.notify();
        if kind == "Member" {
            self.load_members(String::new(), cx);
        }
    }

    /// `save(next)`: the whole list at once; a failure puts it back.
    fn save(&mut self, scope: String, next: Vec<Rule>, cx: &mut Context<Self>) {
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        let editor = self
            .editors
            .entry(scope.clone())
            .or_insert_with(|| Editor::new(vec![]));
        if editor.saving {
            return;
        }
        let before = std::mem::replace(&mut editor.rules, next.clone());
        editor.saving = true;
        editor.error = None;
        cx.notify();
        let (server, app) = (self.server.clone(), self.app.clone());
        let command = (!scope.is_empty()).then(|| scope.clone());
        let body = json!({ "permissions": next.iter().map(Rule::json).collect::<Vec<_>>() });
        cx.spawn(async move |this, cx| {
            let r = crate::runtime::run(async move {
                api.save_app_permissions(&server, &app, command.as_deref(), body)
                    .await
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(e) = this.editors.get_mut(&scope) {
                    e.saving = false;
                    match r {
                        Ok(Ok(_)) => {}
                        Ok(Err(err)) => {
                            e.rules = before;
                            e.error = Some(crate::errors::error_text(&err));
                        }
                        Err(err) => {
                            e.rules = before;
                            e.error = Some(err.to_string());
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// `add()`
    fn add(&mut self, scope: String, cx: &mut Context<Self>) {
        let Some(e) = self.editors.get(&scope) else {
            return;
        };
        let Some((id, _)) = e.target.clone() else {
            return;
        };
        let next = set_rule(
            &e.rules,
            Rule {
                id,
                kind: e.kind.clone(),
                allow: e.allow,
            },
        );
        if let Some(e) = self.editors.get_mut(&scope) {
            e.target = None;
        }
        self.save(scope, next, cx);
    }

    /// The "Remove this app?" dialog: `DELETE /servers/:id/applications/:app`.
    fn ask_remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (state, server, app) = (self.state.clone(), self.server.clone(), self.app.clone());
        layout::confirm(
            window,
            cx,
            t("Remove this app?").into_owned(),
            t("The bot leaves the server. Its role, its commands here and their rules go too. You can add it again later.")
                .into_owned(),
            t("Remove app").into_owned(),
            true,
            move |dialog, window, cx| {
                let (sv, id) = (server.clone(), app.clone());
                let (back, srv) = (state.clone(), server.clone());
                layout::confirm_call(&state, dialog, window, cx, move |api| async move { api.remove_server_app(&sv, &id).await }, move |cx| {
                    layout::navigate(&back, &srv, "apps", cx)
                });
            },
        );
    }

    // --------------------------------------------------------- names

    fn rule_name(&self, s: &AppState, rule: &Rule) -> String {
        match rule.kind.as_str() {
            "Role" if rule.id == self.server => t("Everyone").into_owned(),
            "Role" => s
                .store
                .servers
                .get(&self.server)
                .and_then(|sv| sv.roles.get(&rule.id))
                .map(|r| r.name.clone())
                .unwrap_or_else(|| t("Deleted role").into_owned()),
            "Channel" if rule.id == self.server => t("Every channel").into_owned(),
            "Channel" => format!(
                "#{}",
                channel_name(s, &rule.id).unwrap_or_else(|| t("deleted channel").into_owned())
            ),
            _ => {
                let picked = self
                    .members
                    .iter()
                    .find(|m| m.0 == rule.id)
                    .map(|m| m.1.clone());
                if s.store.user(&rule.id).is_some() || picked.is_none() {
                    crate::ui::people::name_in(&s.store, &rule.id, Some(&self.server))
                } else {
                    picked.unwrap_or_else(|| rule.id.clone())
                }
            }
        }
    }

    /// What the second menu offers for the chosen kind (`targets`).
    fn targets(&self, s: &AppState, editor: &Editor) -> Vec<(String, String)> {
        let taken: Vec<&str> = editor
            .rules
            .iter()
            .filter(|r| r.kind == editor.kind)
            .map(|r| r.id.as_str())
            .collect();
        let list: Vec<(String, String)> = match editor.kind.as_str() {
            "Role" => std::iter::once((self.server.clone(), t("Everyone").into_owned()))
                .chain(
                    super::channel::ordered_roles(s, &self.server)
                        .into_iter()
                        .map(|(id, r)| (id, r.name)),
                )
                .collect(),
            "Channel" => {
                let ids = s
                    .store
                    .servers
                    .get(&self.server)
                    .map(|sv| sv.channels.clone())
                    .unwrap_or_default();
                std::iter::once((self.server.clone(), t("Every channel").into_owned()))
                    .chain(ids.into_iter().filter_map(|id| {
                        matches!(
                            s.store.channels.get(&id),
                            Some(v0::Channel::TextChannel { .. })
                        )
                        .then(|| channel_name(s, &id).map(|n| (id.clone(), format!("#{n}"))))
                        .flatten()
                    }))
                    .collect()
            }
            _ => self.members.clone(),
        };
        list.into_iter()
            .filter(|(id, _)| !taken.contains(&id.as_str()))
            .collect()
    }

    // --------------------------------------------------------- parts

    /// `RulesEditor`
    fn editor(
        &self,
        p: &Palette,
        scope: &str,
        disabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = self.state.read(cx);
        let empty = Editor::new(vec![]);
        let e = self.editors.get(scope).unwrap_or(&empty);
        let locked = e.saving || disabled;
        let page = cx.entity().downgrade();
        let mut col = v_flex()
            .w_full()
            .min_w_0()
            .gap(px(12.))
            .px(px(16.))
            .py(px(12.));
        let sorted = sort_rules(&e.rules, &self.server);
        if sorted.is_empty() {
            col = col.child(start(text(
                t("No rules: everyone who has the permissions the bot asks for can use it, in every channel.").into_owned(),
                13.,
                20.,
                FontWeight::NORMAL,
                p.fg_muted,
            )));
        } else {
            let mut rows = v_flex().w_full().gap(px(8.));
            for rule in sorted {
                let name = self.rule_name(s, &rule);
                let icon = match rule.kind.as_str() {
                    "Role" => L::Shield,
                    "Channel" => L::Hash,
                    _ => L::User,
                };
                let key = format!("{scope}-{}-{}", rule.kind, rule.id);
                let (pg, pg2, sc, sc2, r1, r2) = (
                    page.clone(),
                    page.clone(),
                    scope.to_owned(),
                    scope.to_owned(),
                    rule.clone(),
                    rule.clone(),
                );
                let all = e.rules.clone();
                let all2 = e.rules.clone();
                rows = rows.child(
                    hrow()
                        .w_full()
                        .min_w_0()
                        .flex_wrap()
                        .items_center()
                        .gap_x(px(12.))
                        .gap_y(px(8.))
                        .child(
                            Icon::new(icon)
                                .size(px(16.))
                                .text_color(parts::icon_muted()),
                        )
                        .child(start(
                            div()
                                .flex_1()
                                .min_w(px(120.))
                                .text_size(px(14.))
                                .text_color(p.fg_primary)
                                .child(name),
                        ))
                        .child(parts::segmented(
                            p,
                            &format!("rule-allow-{key}"),
                            &rule.allow,
                            vec![
                                (true, t("Allow").into_owned().into(), None),
                                (false, t("Deny").into_owned().into(), None),
                            ],
                            move |allow, _, cx| {
                                if locked {
                                    return;
                                }
                                let next = set_rule(
                                    &all,
                                    Rule {
                                        allow,
                                        ..r1.clone()
                                    },
                                );
                                let sc = sc.clone();
                                let _ = pg.update(cx, |this, cx| this.save(sc, next, cx));
                            },
                        ))
                        .child(
                            parts::toolbar_button(
                                p,
                                SharedString::from(format!("rule-remove-{key}")),
                                L::X,
                                16.,
                            )
                            .when(locked, |d| d.opacity(0.4))
                            .when(!locked, |d| {
                                d.on_click(move |_, _, cx| {
                                    let next = remove_rule(&all2, &r2.kind, &r2.id);
                                    let sc = sc2.clone();
                                    let _ = pg2.update(cx, |this, cx| this.save(sc, next, cx));
                                })
                            }),
                        ),
                );
            }
            col = col.child(rows);
        }
        if e.kind == "Member" {
            col = col.child(layout::field(
                p,
                "rule-member-search",
                None,
                &self.search,
                None,
                window,
                cx,
            ));
        }
        // the add line: Rule for · Which one · Allow/Deny · Add rule
        let kind_label = match e.kind.as_str() {
            "Member" => t("A member"),
            "Channel" => t("A channel"),
            _ => t("A role"),
        }
        .into_owned();
        let kind_menu = {
            let (page, scope) = (page.clone(), scope.to_owned());
            move |mut menu: SelectMenu, _: &mut Window, _: &mut gpui::App| {
                for (k, label) in [
                    ("Role", t("A role")),
                    ("Member", t("A member")),
                    ("Channel", t("A channel")),
                ] {
                    let (page, scope) = (page.clone(), scope.clone());
                    menu = menu.item(SelectItem::new(label.into_owned()).on_click(
                        move |_, _, cx| {
                            let _ = page.update(cx, |this, cx| {
                                this.set_kind(scope.clone(), k.to_owned(), cx)
                            });
                        },
                    ));
                }
                menu
            }
        };
        let targets = self.targets(s, e);
        let target_label = e.target.as_ref().map(|t| t.1.clone()).unwrap_or_default();
        let target_menu = {
            let (page, scope) = (page.clone(), scope.to_owned());
            move |mut menu: SelectMenu, _: &mut Window, _: &mut gpui::App| {
                for (id, name) in targets.clone() {
                    let (page, scope) = (page.clone(), scope.clone());
                    menu = menu.item(SelectItem::new(name.clone()).on_click(move |_, _, cx| {
                        let pick = (id.clone(), name.clone());
                        let _ = page.update(cx, |this, cx| {
                            if let Some(e) = this.editors.get_mut(&scope) {
                                e.target = Some(pick);
                            } else {
                                let mut e = Editor::new(vec![]);
                                e.target = Some(pick);
                                this.editors.insert(scope.clone(), e);
                            }
                            cx.notify();
                        });
                    }));
                }
                menu
            }
        };
        let allow_pg = page.clone();
        let allow_sc = scope.to_owned();
        let can_add = e.target.is_some() && !locked;
        let add_pg = page.clone();
        let add_sc = scope.to_owned();
        let label = |s: String| text(s, 13., 20., FontWeight::SEMIBOLD, p.fg_secondary);
        col = col.child(
            hrow()
                .w_full()
                .flex_wrap()
                .items_end()
                .gap(px(8.))
                .child(
                    v_flex()
                        .gap(px(4.))
                        .child(label(t("Rule for").into_owned()))
                        .child(parts::select(
                            p,
                            SharedString::from(format!("rule-kind-{scope}")),
                            kind_label,
                            150.,
                            kind_menu,
                        )),
                )
                .child(
                    v_flex()
                        .gap(px(4.))
                        .child(label(t("Which one").into_owned()))
                        .child(
                            div()
                                .when(e.kind == "Member" && self.members_loading, |d| {
                                    d.opacity(0.5)
                                })
                                .child(parts::select(
                                    p,
                                    SharedString::from(format!("rule-target-{scope}")),
                                    target_label,
                                    220.,
                                    target_menu,
                                )),
                        ),
                )
                .child(parts::segmented(
                    p,
                    &format!("rule-new-allow-{scope}"),
                    &e.allow,
                    vec![
                        (true, t("Allow").into_owned().into(), None),
                        (false, t("Deny").into_owned().into(), None),
                    ],
                    move |allow, _, cx| {
                        let sc = allow_sc.clone();
                        let _ = allow_pg.update(cx, |this, cx| {
                            this.editors
                                .entry(sc)
                                .or_insert_with(|| Editor::new(vec![]))
                                .allow = allow;
                            cx.notify();
                        });
                    },
                ))
                .child(
                    parts::row_button(
                        p,
                        SharedString::from(format!("rule-add-{scope}")),
                        t("Add rule").into_owned(),
                        Variant::Filled,
                    )
                    .when(!can_add, |d| d.opacity(0.5))
                    .when(can_add, |d| {
                        d.on_click(move |_, _, cx| {
                            let sc = add_sc.clone();
                            let _ = add_pg.update(cx, |this, cx| this.add(sc, cx));
                        })
                    }),
                ),
        );
        if let Some(err) = &e.error {
            col = col.child(start(text(
                err.clone(),
                13.,
                20.,
                FontWeight::NORMAL,
                p.error,
            )));
        }
        col.into_any_element()
    }

    /// The card at the top: avatar, name, Bot label, who added it, Remove.
    fn header(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let s = self.state.read(cx);
        let stored = s.store.user(&self.app);
        let fetched = self.user.as_ref();
        let name = stored
            .map(|u| u.display_name.clone().unwrap_or_else(|| u.username.clone()))
            .or_else(|| {
                fetched
                    .and_then(|u| u.get("display_name").or_else(|| u.get("username")))
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| "?".into());
        let official = stored.is_some_and(|u| u.official_bot);
        let verified = stored
            .and_then(|u| u.bot.as_ref())
            .is_some_and(|b| b.verified);
        let pic = crate::ui::avatar::user_avatar(s, &self.app, Some(&self.server));
        let added = match &self.install {
            Some(install) => {
                let date = install
                    .get("installed_at")
                    .and_then(|v| ts_unix(v))
                    .map(medium_date)
                    .unwrap_or_default();
                match install.get("installed_by").and_then(Value::as_str) {
                    Some(by) if s.store.user(by).is_some() => {
                        let who = crate::ui::people::name_in(&s.store, by, Some(&self.server));
                        Some(
                            tf("Added by <0>{0}</0> on {1}", &[arg(who), arg(date)])
                                .replace("<0>", "")
                                .replace("</0>", ""),
                        )
                    }
                    _ => Some(tf("Added on {0}", &[arg(date)])),
                }
            }
            None if s.store.member(&self.server, &self.app).is_some() => {
                Some(t("Added before Zrzur kept a record of who adds apps.").into_owned())
            }
            None => None,
        };
        let manage = have(s, &self.server, bits::MANAGE_SERVER);
        hrow()
            .w_full()
            .min_w_0()
            .flex_wrap()
            .items_center()
            .gap_x(px(16.))
            .gap_y(px(12.))
            .p(px(16.))
            .rounded(px(12.))
            .bg(p.card)
            .border_1()
            .border_color(parts::card_border())
            .child(crate::ui::avatar::avatar(pic, 48., p, None))
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(200.))
                    .gap(px(4.))
                    .child(
                        hrow()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.))
                            .child(text(name, 18., 24., FontWeight::BOLD, p.fg_primary))
                            .child(bot_label(p, official, verified)),
                    )
                    .when_some(added, |d, a| {
                        d.child(start(text(a, 13., 20., FontWeight::NORMAL, p.fg_secondary)))
                    }),
            )
            .when(manage, |d| {
                d.child(
                    parts::button(p, "app-remove", "", Variant::Danger)
                        .h(px(32.))
                        .px(px(12.))
                        .gap(px(6.))
                        .child(Icon::new(L::Trash).size(px(16.)))
                        .child(t("Remove app").into_owned())
                        .on_click(cx.listener(|this, _, window, cx| this.ask_remove(window, cx))),
                )
            })
            .into_any_element()
    }

    /// "What it can do": permissions, its role, its scopes.
    fn access(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let s = self.state.read(cx);
        let asked = self
            .install
            .as_ref()
            .and_then(|i| i.get("permissions"))
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let granted: Vec<String> = crate::ui::modals::bots::asked_groups(asked)
            .into_iter()
            .flat_map(|(_, bits)| {
                bits.into_iter()
                    .map(crate::ui::modals::bots::permission_name)
            })
            .collect();
        let mut sec = parts::untitled();
        sec = if granted.is_empty() {
            sec.row(
                row(
                    "app-no-perms",
                    t("No permissions were given when it was added.").into_owned(),
                )
                .icon(L::Info),
            )
        } else {
            sec.row(
                row("app-perms", t("Permissions").into_owned())
                    .icon(L::Key)
                    .description(granted.join(" · ")),
            )
        };
        let role = super::channel::ordered_roles(s, &self.server)
            .into_iter()
            .find(|(_, r)| r.owner.as_deref() == Some(self.app.as_str()));
        if let Some((id, r)) = role {
            let (state, server) = (self.state.clone(), self.server.clone());
            sec = sec.row(
                row("app-role", tf("Role: {0}", &[arg(r.name)]))
                    .icon(L::Shield)
                    .description(
                        t("Managed by the app. Change what it may do in the role.").into_owned(),
                    )
                    .navigational()
                    .on_click(move |_, cx| {
                        layout::navigate(&state, &server, &format!("roles/{id}"), cx)
                    }),
            );
        }
        let scopes: Vec<String> = self
            .install
            .as_ref()
            .and_then(|i| i.get("scopes"))
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        if !scopes.is_empty() {
            let mut chips = hrow().flex_wrap().gap(px(4.));
            for scope in scopes {
                chips = chips.child(
                    div()
                        .px(px(8.))
                        .rounded_full()
                        .bg(p.field)
                        .text_size(px(12.))
                        .line_height(px(20.))
                        .font_family(crate::ui::reading::code_font())
                        .child(scope),
                );
            }
            sec = sec.row(
                row("app-scopes", t("Scopes").into_owned())
                    .icon(L::ListChecks)
                    .description_el(chips),
            );
        }
        sec.render(p)
    }

    /// "Commands and who can use them"
    fn commands_part(
        &self,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut col = v_flex().w_full().gap(px(24.));
        match &self.rules {
            Some(Err(e)) => {
                let e = e.clone();
                col = col.child(
                    parts::untitled()
                        .row(
                            row(
                                "app-rules-error",
                                t("The rules couldn't be loaded, so they can't be changed now.")
                                    .into_owned(),
                            )
                            .danger(true)
                            .icon(L::CircleAlert)
                            .description(e)
                            .control(
                                parts::row_button(
                                    p,
                                    "app-rules-retry",
                                    t("Try again").into_owned(),
                                    Variant::Tonal,
                                )
                                .on_click(cx.listener(|this, _, _, cx| this.load_rules(cx))),
                            ),
                        )
                        .render(p),
                );
            }
            None => {
                col = col.child(
                    parts::untitled()
                        .row(row("app-rules-loading", t("Loading…").into_owned()))
                        .render(p),
                );
            }
            Some(Ok(())) => {}
        }
        if !(self.loaded && matches!(self.rules, Some(Ok(())))) {
            return col.into_any_element();
        }
        let all = self.editor(p, "", false, window, cx);
        col = col.child(
            parts::section(t("All commands").into_owned())
                .child(all)
                .render(p),
        );
        let mut list = parts::untitled();
        if self.commands.is_empty() {
            list = list.row(
                row(
                    "app-no-commands",
                    t("This app has no commands here.").into_owned(),
                )
                .icon(L::Info),
            );
        } else {
            for c in self.commands.clone() {
                let count = self.editors.get(&c.id).map(|e| e.rules.len()).unwrap_or(0);
                let mut meta = c.description.clone();
                if count > 0 {
                    let rules = tf(
                        "{0, plural, one {# rule} other {# rules}}",
                        &[n(count as i64)],
                    );
                    meta = if meta.is_empty() {
                        rules
                    } else {
                        format!("{meta} · {rules}")
                    };
                }
                let title = format!("{}{}", if c.slash { "/" } else { "" }, c.name);
                let page = cx.entity().downgrade();
                let id = c.id.clone();
                let mut r = row(SharedString::from(format!("app-cmd-{}", c.id)), title)
                    .icon(L::SquareTerminal)
                    .navigational()
                    .on_click(move |_, cx| {
                        let id = id.clone();
                        let _ = page.update(cx, |this, cx| {
                            this.open = if this.open.as_deref() == Some(id.as_str()) {
                                None
                            } else {
                                Some(id)
                            };
                            cx.notify();
                        });
                    });
                if !meta.is_empty() {
                    r = r.description(meta);
                }
                if c.server_only {
                    r = r.secondary(
                        div()
                            .px(px(8.))
                            .rounded_full()
                            .bg(p.field)
                            .text_size(px(12.))
                            .line_height(px(20.))
                            .text_color(p.fg_secondary)
                            .whitespace_nowrap()
                            .child(t("This server only").into_owned()),
                    );
                }
                list = list.row(r);
                if self.open.as_deref() == Some(c.id.as_str()) {
                    let ed = self.editor(p, &c.id, false, window, cx);
                    list = list.child(ed);
                }
            }
        }
        col.child(list.render(p)).into_any_element()
    }
}

/// The name of a server channel.
fn channel_name(s: &AppState, id: &str) -> Option<String> {
    match s.store.channels.get(id)? {
        v0::Channel::TextChannel { name, .. } => Some(name.clone()),
        _ => None,
    }
}

impl Render for ServerAppPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let header = self.header(&p, cx);
        let mut stack = page_stack().child(header);
        if self.load_error {
            stack = stack.child(
                parts::untitled()
                    .row(
                        row("app-load-error", t("Couldn't load this app.").into_owned())
                            .icon(L::CircleAlert),
                    )
                    .render(&p),
            );
        }
        let access = self.access(&p, cx);
        stack = stack.child(anchor(
            &p,
            "access",
            Some(t("What it can do").into_owned().into()),
            Some(
                t("The permissions it was given when it was added, through its own role.")
                    .into_owned()
                    .into(),
            ),
            None,
            access,
        ));
        let commands = self.commands_part(&p, window, cx);
        stack.child(anchor(
            &p,
            "commands",
            Some(t("Commands and who can use them").into_owned().into()),
            Some(
                t("Rules for one command come before the rules for the whole app. A rule for a member beats their roles, a Deny on any of their roles beats an Allow on another, and Everyone counts last.")
                    .into_owned()
                    .into(),
            ),
            None,
            commands,
        ))
    }
}
