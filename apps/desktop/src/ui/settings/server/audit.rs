//! The audit log, ported from the web's `pages.tsx` `LogPage` and
//! `audit/AuditLog.tsx` (with `auditQuery.ts`): who changed what and when,
//! by day, filtered by person and kind of action, 50 at a time.

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use std::collections::HashMap;

use gpui::{
    Context, Entity, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, v_flex};
use gpui_kit_assets::IconName as L;
use serde_json::Value;
use zrzur_i18n::t;
use zrzur_markdown::TimestampStyle;

use super::apps::{bot_label, text_channel_name, tn};
use super::layout::{anchor, page_stack, start, success};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::settings::parts::{self, hrow, row, text};
use crate::ui::{api_call, colors};

const PAGE: usize = 50;

/// `APPS_ACTIONS`
const APPS_ACTIONS: &[&str] = &["BotAdd", "BotRemove", "CommandPermissionsUpdate"];

/// `GROUPS`: action types in groups, for the filter.
fn group_types(group: &str) -> &'static [&'static str] {
    match group {
        "members" => &[
            "MemberEdit",
            "MemberKick",
            "BanCreate",
            "BanDelete",
            "BotAdd",
            "BotRemove",
            "AutoModAction",
        ],
        "messages" => &[
            "MessageDelete",
            "MessageBulkDelete",
            "MessagePin",
            "MessageUnpin",
        ],
        "channels" => &[
            "ChannelCreate",
            "ChannelEdit",
            "ChannelRolePermissionsEdit",
            "ChannelMemberPermissionsEdit",
            "ChannelDelete",
            "StageEnd",
        ],
        "roles" => &["RoleCreate", "RoleEdit", "RoleDelete", "RolesReorder"],
        "server" => &["ServerEdit"],
        "invites" => &[
            "InviteCreate",
            "InviteDelete",
            "WebhookCreate",
            "WebhookUpdate",
            "WebhookTokenReset",
            "WebhookDelete",
        ],
        "emojis" => &[
            "EmojiCreate",
            "EmojiUpdate",
            "EmojiDelete",
            "SoundboardSoundCreate",
            "SoundboardSoundDelete",
            "StickerCreate",
            "StickerDelete",
        ],
        "apps" => APPS_ACTIONS,
        _ => &[],
    }
}

/// The filter's groups and their names.
fn groups() -> Vec<(&'static str, String)> {
    vec![
        ("", t("All actions").into_owned()),
        ("members", t("Members and bans").into_owned()),
        ("messages", t("Messages").into_owned()),
        ("channels", t("Channels").into_owned()),
        ("roles", t("Roles").into_owned()),
        ("server", t("Server settings").into_owned()),
        ("invites", t("Invites and webhooks").into_owned()),
        ("emojis", t("Emojis").into_owned()),
        ("apps", t("Apps and bots").into_owned()),
    ]
}
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Create,
    Edit,
    Delete,
}

struct Info {
    text: String,
    icon: L,
    kind: Kind,
    /// a bot the entry is about: its avatar replaces the icon
    bot: Option<String>,
}

pub struct AuditLogPage {
    state: Entity<AppState>,
    server: String,
    group: &'static str,
    actor: String,
    entries: Vec<Value>,
    /// Everyone the answers named, in the order they came (`users`).
    users: Vec<(String, Value)>,
    more: bool,
    loading: bool,
    error: bool,
    open: Option<String>,
    /// Answers to an older request are dropped.
    generation: u64,
}

impl AuditLogPage {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        // debug: `audit-group <members|messages|…|all>`, `audit-more`,
        // `audit-refresh`, `audit-open` (the first entry with changes)
        cx.subscribe_in(
            &state,
            window,
            |this, _, ev: &crate::state::StateEvent, _window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    match cmd.name.as_str() {
                        "audit-group" => {
                            let g = groups()
                                .into_iter()
                                .map(|g| g.0)
                                .find(|g| *g == cmd.arg.as_str())
                                .unwrap_or("");
                            this.set_group(g, cx);
                        }
                        "audit-more" => this.load_more(cx),
                        "audit-refresh" => this.load(None, cx),
                        "audit-open" => {
                            let id = this
                                .entries
                                .iter()
                                .find(|e| !changes(&this.namer(cx), e).is_empty())
                                .and_then(|e| e["_id"].as_str())
                                .map(str::to_owned);
                            this.open = id;
                            cx.notify();
                        }
                        _ => {}
                    }
                }
            },
        )
        .detach();
        let mut page = Self {
            state,
            server,
            group: "",
            actor: String::new(),
            entries: vec![],
            users: vec![],
            more: false,
            loading: false,
            error: false,
            open: None,
            generation: 0,
        };
        page.load(None, cx);
        page
    }

    fn set_group(&mut self, group: &'static str, cx: &mut Context<Self>) {
        self.group = group;
        self.load(None, cx);
    }

    fn set_actor(&mut self, actor: String, cx: &mut Context<Self>) {
        self.actor = actor;
        self.load(None, cx);
    }

    fn load_more(&mut self, cx: &mut Context<Self>) {
        if self.loading || !self.more {
            return;
        }
        let last = self
            .entries
            .last()
            .and_then(|e| e["_id"].as_str())
            .map(str::to_owned);
        self.load(last, cx);
    }

    /// `load(before?)`: the first page, or the page before an entry.
    fn load(&mut self, before: Option<String>, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        self.loading = true;
        self.error = false;
        cx.notify();
        let server = self.server.clone();
        let (before2, actor) = (
            before.clone(),
            (!self.actor.is_empty()).then(|| self.actor.clone()),
        );
        let types = group_types(self.group);
        let older = before.is_some();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                api.audit_logs(&server, PAGE, before2.as_deref(), actor.as_deref(), types)
                    .await
            },
            move |this: &mut Self, r, cx| {
                if this.generation != generation {
                    return;
                }
                this.loading = false;
                match r {
                    Ok(v) => {
                        let list = v["audit_logs"].as_array().cloned().unwrap_or_default();
                        for user in v["users"].as_array().into_iter().flatten() {
                            let Some(id) = user["_id"].as_str() else {
                                continue;
                            };
                            match this.users.iter_mut().find(|u| u.0 == id) {
                                Some(u) => u.1 = user.clone(),
                                None => this.users.push((id.to_owned(), user.clone())),
                            }
                        }
                        this.more = list.len() == PAGE;
                        if older {
                            this.entries.extend(list);
                        } else {
                            this.entries = list;
                        }
                    }
                    Err(_) => this.error = true,
                }
                cx.notify();
            },
        );
    }

    fn namer(&self, cx: &Context<Self>) -> Namer {
        let s = self.state.read(cx);
        let mut names = HashMap::new();
        for (id, user) in &self.users {
            let member = s
                .store
                .member(&self.server, id)
                .and_then(|m| m.nickname.clone());
            let known = s
                .store
                .user(id)
                .map(|u| u.display_name.clone().unwrap_or_else(|| u.username.clone()));
            let raw = user["display_name"]
                .as_str()
                .or(user["username"].as_str())
                .map(str::to_owned);
            if let Some(n) = member.or(known).or(raw) {
                names.insert(id.clone(), n);
            }
        }
        let sv = s.store.servers.get(&self.server);
        let roles = sv
            .map(|v| {
                v.roles
                    .iter()
                    .map(|(id, r)| (id.clone(), r.name.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let channels = s
            .store
            .channels
            .iter()
            .filter_map(|(id, c)| text_channel_name(c).map(|n| (id.clone(), n.to_owned())))
            .collect();
        // members and users in the store, for ids the answers did not carry
        let store_names = |id: &str| {
            s.store
                .member(&self.server, id)
                .and_then(|m| m.nickname.clone())
                .or_else(|| {
                    s.store
                        .user(id)
                        .map(|u| u.display_name.clone().unwrap_or_else(|| u.username.clone()))
                })
        };
        let mut extra = HashMap::new();
        for e in &self.entries {
            for key in ["user", "author", "member", "bot"] {
                let id = if key == "user" {
                    e["user"].as_str()
                } else {
                    e["action"][key].as_str()
                };
                if let Some(id) = id
                    && !names.contains_key(id)
                    && let Some(n) = store_names(id)
                {
                    extra.insert(id.to_owned(), n);
                }
            }
            if let Some(id) = e["action"]["user"].as_str()
                && !names.contains_key(id)
                && let Some(n) = store_names(id)
            {
                extra.insert(id.to_owned(), n);
            }
        }
        names.extend(extra);
        Namer {
            names,
            roles,
            channels,
        }
    }

    fn user_value(&self, id: &str) -> Option<&Value> {
        self.users.iter().find(|u| u.0 == id).map(|u| &u.1)
    }

    fn avatar_of(&self, s: &AppState, id: &str) -> Option<String> {
        if s.store.user(id).is_some() {
            return crate::ui::avatar::user_avatar(s, id, Some(&self.server));
        }
        let user = self.user_value(id)?;
        match user.get("avatar").filter(|a| !a.is_null()) {
            Some(f) => serde_json::from_value::<zrzur_core::models::File>(f.clone())
                .ok()
                .and_then(|f| crate::ui::avatar::file_url(s, &f)),
            None => crate::ui::avatar::user_avatar(s, id, None),
        }
    }

    fn toolbar(&self, p: &Palette, namer: &Namer, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity().downgrade();
        let people: Vec<(String, String)> = self
            .users
            .iter()
            .map(|(id, _)| (id.clone(), namer.user(Some(id))))
            .collect();
        let actor_label = if self.actor.is_empty() {
            t("Everyone").into_owned()
        } else {
            namer.user(Some(&self.actor))
        };
        let m1 = me.clone();
        let person = parts::select(
            p,
            "audit-person",
            actor_label,
            300.,
            move |mut menu, _, _| {
                let m = m1.clone();
                menu = menu.item(SelectItem::new(t("Everyone").into_owned()).on_click(
                    move |_, _, cx| {
                        let _ = m.update(cx, |this, cx| this.set_actor(String::new(), cx));
                    },
                ));
                for (id, name) in people.clone() {
                    let m = m1.clone();
                    menu = menu.item(SelectItem::new(name).on_click(move |_, _, cx| {
                        let id = id.clone();
                        let _ = m.update(cx, |this, cx| this.set_actor(id, cx));
                    }));
                }
                menu
            },
        );
        let group_label = groups()
            .into_iter()
            .find(|g| g.0 == self.group)
            .map(|g| g.1)
            .unwrap_or_default();
        let action = parts::select(
            p,
            "audit-action",
            group_label,
            300.,
            move |mut menu, _, _| {
                for (g, name) in groups() {
                    let m = me.clone();
                    menu = menu.item(SelectItem::new(name).on_click(move |_, _, cx| {
                        let _ = m.update(cx, |this, cx| this.set_group(g, cx));
                    }));
                }
                menu
            },
        );
        hrow()
            .w_full()
            .flex_wrap()
            .gap(px(8.))
            .pt(px(12.))
            .px(px(12.))
            .pb(px(8.))
            .child(person)
            .child(action)
    }

    fn entry(
        &self,
        p: &Palette,
        namer: &Namer,
        entry: &Value,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let s = self.state.read(cx);
        let id = entry["_id"].as_str().unwrap_or_default().to_owned();
        let info = describe(namer, entry);
        let diff = changes(namer, entry);
        let reason = entry["reason"]
            .as_str()
            .filter(|r| !r.is_empty())
            .map(str::to_owned);
        let expanded = self.open.as_deref() == Some(id.as_str());
        let kind_colour: Hsla = match info.kind {
            Kind::Create => success(),
            Kind::Delete => p.error,
            Kind::Edit => p.accent,
        };
        let actor = entry["user"].as_str().unwrap_or_default().to_owned();
        let actor_value = self.user_value(&actor);
        let actor_user = s.store.user(&actor);
        let actor_bot = actor_user
            .map(|u| u.bot.is_some())
            .or_else(|| actor_value.map(|u| !u["bot"].is_null()))
            .unwrap_or(false);
        let official = actor_user
            .map(|u| u.official_bot)
            .or_else(|| actor_value.and_then(|u| u["official_bot"].as_bool()))
            .unwrap_or(false);
        let verified = actor_user
            .and_then(|u| u.bot.as_ref())
            .map(|b| b.verified)
            .or_else(|| actor_value.and_then(|u| u["bot"]["verified"].as_bool()))
            .unwrap_or(false);
        let badge = match &info.bot {
            Some(bot) => crate::ui::avatar::avatar(self.avatar_of(s, bot), 16., p, None),
            None => Icon::new(info.icon).size(px(16.)).into_any_element(),
        };
        let unix = crate::ui::time::ulid_ms(&id) / 1000;
        let clickable = !diff.is_empty() || reason.is_some();
        let hover = p.hover;
        let chevron = Icon::new(if expanded {
            L::ChevronUp
        } else {
            L::ChevronDown
        })
        .size(px(14.))
        .text_color(p.fg_muted);
        let line = hrow()
            .id(SharedString::from(format!("audit-{id}")))
            .w_full()
            .min_h(px(52.))
            .py(px(8.))
            .px(px(12.))
            .gap(px(10.))
            .items_center()
            .when(clickable, |d| {
                let id = id.clone();
                d.cursor_pointer()
                    .hover(move |d| d.bg(hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open = if this.open.as_deref() == Some(id.as_str()) {
                            None
                        } else {
                            Some(id.clone())
                        };
                        cx.notify();
                    }))
            })
            .child(
                div()
                    .flex_none()
                    .size(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(kind_colour)
                    .child(badge),
            )
            // the person opens their profile, the rest of the row its details
            .child(crate::ui::people::opens_profile(
                SharedString::from(format!("audit-face-{id}")),
                &self.state,
                &actor,
                Some(&self.server),
                crate::ui::avatar::avatar(self.avatar_of(s, &actor), 28., p, None),
            ))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(start(
                        hrow()
                            .flex_wrap()
                            .gap(px(4.))
                            .items_center()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .text_color(p.fg_secondary)
                            .child(crate::ui::people::opens_profile(
                                SharedString::from(format!("audit-name-{id}")),
                                &self.state,
                                &actor,
                                Some(&self.server),
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.fg_primary)
                                    .child(crate::ui::dir_text::auto_line(
                                        namer.user(Some(&actor)),
                                    )),
                            ))
                            .when(actor_bot, |d| d.child(bot_label(p, official, verified)))
                            // a long line goes on under itself, its first words first
                            // (Arabic put on two lines had the end above the start)
                            .child(start(
                                div().min_w_0().child(crate::ui::dir_text::says(&info.text)),
                            )),
                    ))
                    .when_some(reason, |d, r| {
                        d.child(start(
                            div()
                                .w_full()
                                .min_w_0()
                                .text_size(px(12.))
                                .line_height(px(16.))
                                .text_color(p.fg_muted)
                                .italic()
                                .child(crate::ui::dir_text::auto(format!("“{r}”"))),
                        ))
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(p.fg_muted)
                    .child(crate::ui::time::timestamp(unix, TimestampStyle::ShortTime)),
            )
            // always there, so the times line up
            .child(
                div()
                    .flex_none()
                    .w(px(14.))
                    .when(!diff.is_empty(), |d| d.child(chevron)),
            );
        let rtl = crate::ui::is_rtl();
        let details = (expanded && !diff.is_empty()).then(|| {
            let mut list = v_flex()
                .w_full()
                .gap(px(4.))
                .pb(px(12.))
                .px(px(12.))
                .when(rtl, |d| d.pr(px(88.)))
                .when(!rtl, |d| d.pl(px(88.)));
            for (key, before, after) in diff {
                list = list.child(
                    hrow()
                        .flex_wrap()
                        .gap(px(8.))
                        .items_center()
                        .text_size(px(13.))
                        .child(
                            div()
                                .min_w(px(120.))
                                .text_color(p.fg_muted)
                                .child(field_name(&key)),
                        )
                        .child(div().text_color(p.error).line_through().child(before))
                        .child(
                            Icon::new(if rtl { L::ArrowLeft } else { L::ArrowRight })
                                .size(px(12.))
                                .text_color(p.fg_muted),
                        )
                        .child(div().text_color(success()).child(after)),
                );
            }
            list
        });
        v_flex()
            .w_full()
            .relative()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(1.))
                    .bg(parts::border_subtle()),
            )
            .child(line)
            .children(details)
    }
}

impl Render for AuditLogPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let namer = self.namer(cx);
        let toolbar = self.toolbar(&p, &namer, cx).into_any_element();
        let mut body = v_flex().w_full().child(toolbar);
        if self.loading && self.entries.is_empty() {
            body = body.child(
                row("audit-loading", t("Loading the audit log…").into_owned())
                    .icon(L::RotateCcwClock),
            );
        } else if self.error {
            body = body.child(
                row(
                    "audit-error",
                    t("The audit log couldn't be loaded").into_owned(),
                )
                .icon(L::CircleAlert)
                .danger(true),
            );
        } else if self.entries.is_empty() {
            body = body.child(
                row("audit-empty", t("Nothing here yet").into_owned()).icon(L::RotateCcwClock),
            );
        } else {
            let mut day = String::new();
            let entries = self.entries.clone();
            for entry in &entries {
                let id = entry["_id"].as_str().unwrap_or_default();
                let label = crate::ui::time::timestamp(
                    crate::ui::time::ulid_ms(id) / 1000,
                    TimestampStyle::LongDateTime,
                );
                // the day without the time
                let label = label
                    .rsplit_once(' ')
                    .map(|(d, _)| d.trim().to_owned())
                    .unwrap_or(label);
                if label != day {
                    body = body.child(start(
                        text(label.clone(), 12., 16., FontWeight::BOLD, p.fg_muted)
                            .pt(px(14.))
                            .pb(px(6.))
                            .px(px(12.)),
                    ));
                    day = label;
                }
                body = body.child(self.entry(&p, &namer, entry, cx));
            }
            if self.more {
                let busy = self.loading;
                let hover = p.hover;
                body = body.child(
                    div()
                        .id("audit-more")
                        .mx(px(12.))
                        .mt(px(8.))
                        .mb(px(4.))
                        .h(px(36.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(parts::btn_border())
                        .bg(p.field)
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.fg_primary)
                        .when(busy, |d| d.opacity(0.6))
                        .when(!busy, |d| {
                            d.cursor_pointer()
                                .hover(move |d| d.bg(hover))
                                .on_click(cx.listener(|this, _, _, cx| this.load_more(cx)))
                        })
                        .child(t("Load older entries").into_owned()),
                );
            }
            let hover = p.hover;
            body = body.child(
                hrow().w_full().justify_center().child(
                    hrow()
                        .id("audit-refresh")
                        .h(px(32.))
                        .px(px(12.))
                        .mx(px(12.))
                        .mt(px(4.))
                        .mb(px(12.))
                        .gap(px(6.))
                        .items_center()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(13.))
                        .text_color(p.accent_text)
                        .hover(move |d| d.bg(hover))
                        .on_click(cx.listener(|this, _, _, cx| this.load(None, cx)))
                        .child(Icon::new(L::RotateCw).size(px(14.)))
                        .child(t("Refresh").into_owned()),
                ),
            );
        }
        let section = parts::untitled().child(body);
        page_stack().child(anchor(&p, "log", None, None, None, section.render(&p)))
    }
}

// ------------------------------------------------------------- describing

/// Names of what entries point at.
struct Namer {
    names: HashMap<String, String>,
    roles: HashMap<String, String>,
    channels: HashMap<String, String>,
}

impl Namer {
    fn user(&self, id: Option<&str>) -> String {
        match id {
            None => t("someone").into_owned(),
            Some(id) => self
                .names
                .get(id)
                .cloned()
                .unwrap_or_else(|| t("a former member").into_owned()),
        }
    }
    /// isolated, so "#name" keeps its order inside Arabic sentences
    fn channel(&self, id: Option<&str>, fallback: Option<&str>) -> String {
        let name = id
            .and_then(|id| self.channels.get(id).cloned())
            .or(fallback.map(str::to_owned))
            .unwrap_or_else(|| t("deleted channel").into_owned());
        format!("\u{2068}#{name}\u{2069}")
    }
    fn role(&self, id: Option<&str>, fallback: Option<&str>) -> String {
        id.and_then(|id| self.roles.get(id).cloned())
            .or(fallback.map(str::to_owned))
            .unwrap_or_else(|| t("deleted role").into_owned())
    }
}

/// `describe(entry)`: one sentence per entry, its icon and kind.
fn describe(n: &Namer, entry: &Value) -> Info {
    let a = &entry["action"];
    let s = |k: &str| a[k].as_str();
    let ty = s("type").unwrap_or_default();
    let info = |kind, icon, text: String| Info {
        text,
        icon,
        kind,
        bot: None,
    };
    match ty {
        "BotAdd" => Info {
            kind: Kind::Create,
            icon: L::Bot,
            text: tn("added the bot {0}", &[&n.user(s("bot"))]),
            bot: s("bot").map(str::to_owned),
        },
        "AutoModAction" => info(
            Kind::Edit,
            L::ShieldCheck,
            tn(
                "was stopped by the AutoMod rule {0} in {1}",
                &[
                    s("rule").unwrap_or_default(),
                    &n.channel(s("channel"), None),
                ],
            ),
        ),
        "BotRemove" => Info {
            kind: Kind::Delete,
            icon: L::Bot,
            text: tn("removed the bot {0}", &[&n.user(s("bot"))]),
            bot: s("bot").map(str::to_owned),
        },
        "CommandPermissionsUpdate" => Info {
            kind: Kind::Edit,
            icon: L::Bot,
            text: if s("command").is_some() {
                tn("changed who can use a command of {0}", &[&n.user(s("bot"))])
            } else {
                tn(
                    "changed who can use the commands of {0}",
                    &[&n.user(s("bot"))],
                )
            },
            bot: s("bot").map(str::to_owned),
        },
        "MessageDelete" => info(
            Kind::Delete,
            L::Trash,
            tn(
                "deleted a message by {0} in {1}",
                &[&n.user(s("author")), &n.channel(s("channel"), None)],
            ),
        ),
        "MessageBulkDelete" => {
            let count = a["count"].as_u64().unwrap_or(0).to_string();
            info(
                Kind::Delete,
                L::Trash,
                tn(
                    "deleted {0} messages in {1}",
                    &[&count, &n.channel(s("channel"), None)],
                ),
            )
        }
        "MessagePin" => info(
            Kind::Edit,
            L::Pin,
            tn(
                "pinned a message by {0} in {1}",
                &[&n.user(s("author")), &n.channel(s("channel"), None)],
            ),
        ),
        "MessageUnpin" => info(
            Kind::Edit,
            L::Pin,
            tn(
                "unpinned a message by {0} in {1}",
                &[&n.user(s("author")), &n.channel(s("channel"), None)],
            ),
        ),
        "BanCreate" => info(
            Kind::Delete,
            L::Gavel,
            tn("banned {0}", &[&n.user(s("user"))]),
        ),
        "BanDelete" => info(
            Kind::Create,
            L::Gavel,
            tn("unbanned {0}", &[&n.user(s("user"))]),
        ),
        "MemberKick" => info(
            Kind::Delete,
            L::UserMinus,
            tn("removed {0} from the server", &[&n.user(s("user"))]),
        ),
        "MemberEdit" => {
            let after = &a["after"];
            let before = &a["before"];
            let truthy =
                |v: &Value| !(v.is_null() || v == &Value::Bool(false) || v.as_str() == Some(""));
            let has = |v: &Value, k: &str| v.as_object().is_some_and(|o| o.contains_key(k));
            let user = n.user(s("user"));
            if truthy(&after["timeout"]) {
                info(Kind::Delete, L::Clock, tn("timed out {0}", &[&user]))
            } else if truthy(&before["timeout"]) {
                info(Kind::Create, L::Clock, tn("ended {0}'s timeout", &[&user]))
            } else if truthy(&after["roles"]) || truthy(&before["roles"]) {
                info(
                    Kind::Edit,
                    L::ShieldCheck,
                    tn("changed {0}'s roles", &[&user]),
                )
            } else if has(after, "nickname") || has(before, "nickname") {
                info(
                    Kind::Edit,
                    L::Pencil,
                    tn("changed {0}'s nickname", &[&user]),
                )
            } else {
                info(Kind::Edit, L::User, tn("updated {0}", &[&user]))
            }
        }
        "ChannelCreate" => info(
            Kind::Create,
            L::Hash,
            tn("created {0}", &[&n.channel(s("channel"), s("name"))]),
        ),
        "ChannelEdit" => info(
            Kind::Edit,
            L::Hash,
            tn("edited {0}", &[&n.channel(s("channel"), None)]),
        ),
        "ChannelRolePermissionsEdit" => info(
            Kind::Edit,
            L::Lock,
            tn(
                "changed {0} permissions in {1}",
                &[&n.role(s("role"), None), &n.channel(s("channel"), None)],
            ),
        ),
        "ChannelMemberPermissionsEdit" => info(
            Kind::Edit,
            L::Lock,
            tn(
                "changed permissions of {0} in {1}",
                &[&n.user(s("member")), &n.channel(s("channel"), None)],
            ),
        ),
        "ChannelDelete" => info(
            Kind::Delete,
            L::Hash,
            tn("deleted {0}", &[&n.channel(None, s("name"))]),
        ),
        "RoleCreate" => info(
            Kind::Create,
            L::ShieldCheck,
            tn("created role {0}", &[&n.role(s("role"), s("name"))]),
        ),
        "RoleEdit" => info(
            Kind::Edit,
            L::ShieldCheck,
            tn("edited role {0}", &[&n.role(s("role"), None)]),
        ),
        "RoleDelete" => info(
            Kind::Delete,
            L::ShieldCheck,
            tn("deleted role {0}", &[s("name").unwrap_or_default()]),
        ),
        "RolesReorder" => info(
            Kind::Edit,
            L::ShieldCheck,
            t("reordered the roles").into_owned(),
        ),
        "ServerEdit" => info(
            Kind::Edit,
            L::Settings,
            t("updated the server settings").into_owned(),
        ),
        "InviteCreate" => info(
            Kind::Create,
            L::Link,
            tn(
                "created invite {0} for {1}",
                &[
                    s("invite").unwrap_or_default(),
                    &n.channel(s("channel"), None),
                ],
            ),
        ),
        "InviteDelete" => info(
            Kind::Delete,
            L::Link,
            tn("deleted invite {0}", &[s("invite").unwrap_or_default()]),
        ),
        "WebhookCreate" => info(
            Kind::Create,
            L::Webhook,
            tn(
                "created webhook {0} in {1}",
                &[
                    s("name").unwrap_or_default(),
                    &n.channel(s("channel"), None),
                ],
            ),
        ),
        "WebhookUpdate" => info(
            Kind::Edit,
            L::Webhook,
            tn("edited webhook {0}", &[s("name").unwrap_or_default()]),
        ),
        "WebhookTokenReset" => info(
            Kind::Edit,
            L::Webhook,
            tn(
                "made a new address for webhook {0}",
                &[s("name").unwrap_or_default()],
            ),
        ),
        "WebhookDelete" => info(
            Kind::Delete,
            L::Webhook,
            tn("deleted webhook {0}", &[s("name").unwrap_or_default()]),
        ),
        "EmojiCreate" => info(
            Kind::Create,
            L::FaceSlightlySmiling,
            tn("added emoji :{0}:", &[s("name").unwrap_or_default()]),
        ),
        "EmojiUpdate" => info(
            Kind::Edit,
            L::FaceSlightlySmiling,
            t("edited an emoji").into_owned(),
        ),
        "EmojiDelete" => info(
            Kind::Delete,
            L::FaceSlightlySmiling,
            tn("deleted emoji :{0}:", &[s("name").unwrap_or_default()]),
        ),
        "SoundboardSoundCreate" => info(
            Kind::Create,
            L::Music,
            tn("added the sound {0}", &[s("name").unwrap_or_default()]),
        ),
        "SoundboardSoundDelete" => info(
            Kind::Delete,
            L::Music,
            tn("removed the sound {0}", &[s("name").unwrap_or_default()]),
        ),
        "StickerCreate" => info(
            Kind::Create,
            L::Image,
            tn("added the sticker {0}", &[s("name").unwrap_or_default()]),
        ),
        "StickerDelete" => info(
            Kind::Delete,
            L::Image,
            tn("removed the sticker {0}", &[s("name").unwrap_or_default()]),
        ),
        "StageEnd" => info(
            Kind::Delete,
            L::AudioWaveform,
            tn("closed the stage {0}", &[&n.channel(s("channel"), None)]),
        ),
        other => info(Kind::Edit, L::Info, other.to_owned()),
    }
}

/// `fieldName`
fn field_name(key: &str) -> String {
    let id = match key {
        "name" => "Name",
        "description" => "Description",
        "icon" => "Icon",
        "banner" => "Banner",
        "nsfw" => "Age-restricted",
        "colour" => "Colour",
        "hoist" => "Shown separately",
        "rank" => "Position",
        "nickname" => "Nickname",
        "avatar" => "Server avatar",
        "roles" => "Roles",
        "timeout" => "Timeout",
        "permissions" => "Permissions",
        "default_permissions" => "Default permissions",
        "role_permissions" => "Role permissions",
        "categories" => "Categories",
        "system_messages" => "System messages",
        "slowmode" => "Slow mode",
        other => return other.to_owned(),
    };
    t(id).into_owned()
}

/// `show(key, value)`
fn show(n: &Namer, key: &str, value: &Value) -> String {
    match value {
        Value::Null => "—".into(),
        Value::String(s) if s.is_empty() => "—".into(),
        Value::Array(ids) if key == "roles" => {
            let names: Vec<String> = ids.iter().map(|id| n.role(id.as_str(), None)).collect();
            if names.is_empty() {
                "—".into()
            } else {
                names.join(", ")
            }
        }
        Value::String(s) if key == "timeout" => chrono::DateTime::parse_from_rfc3339(s)
            .map(|d| crate::ui::time::timestamp(d.timestamp(), TimestampStyle::ShortDateTime))
            .unwrap_or_else(|_| s.clone()),
        Value::Bool(b) => (if *b { t("Yes") } else { t("No") }).into_owned(),
        Value::String(s) => s.clone(),
        Value::Number(v) => v.to_string(),
        _ if matches!(key, "icon" | "banner" | "avatar") => t("new image").into_owned(),
        _ => t("changed").into_owned(),
    }
}

/// `changes(entry)`: the before and after of an edit.
fn changes(n: &Namer, entry: &Value) -> Vec<(String, String, String)> {
    let a = &entry["action"];
    let before = a["before"].as_object();
    let after = a["after"].as_object();
    if before.is_none() && after.is_none() {
        return vec![];
    }
    let mut keys: Vec<String> = vec![];
    for k in before
        .into_iter()
        .flat_map(|o| o.keys())
        .chain(after.into_iter().flat_map(|o| o.keys()))
    {
        if k != "_id" && k != "id" && !keys.contains(k) {
            keys.push(k.clone());
        }
    }
    keys.into_iter()
        .map(|k| {
            let b = show(n, &k, &a["before"][&k]);
            let af = show(n, &k, &a["after"][&k]);
            (k, b, af)
        })
        .collect()
}
