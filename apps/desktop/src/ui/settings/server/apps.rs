//! Apps, ported from the web's `pages.tsx` `AppsPage`: `ServerApps.tsx`
//! (`ServerBots`) and `webhooks/ServerWebhooks.tsx` (`WebhooksPanel`, also
//! usable for one channel), with `webhookFilter.ts` and `webhookName.ts`.

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use std::{collections::HashSet, path::PathBuf, rc::Rc};

use gpui::{
    App, AppContext, ClipboardItem, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ObjectFit, ParentElement, PathPromptOptions, Render, SharedString, StatefulInteractiveElement,
    Styled, StyledImage, WeakEntity, Window, div, img, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, WindowExt as _, input::InputState, v_flex};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_core::models as v0;
use zrzur_i18n::{t, t_args, t_ctx};

use super::layout::{self, anchor, bits, error_text, field, form_panel, have, page_stack, start};
use super::role_editor::mime_of;
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::settings::parts::{self, Variant, hrow, row, text};
use crate::ui::{api_call, colors};

// ------------------------------------------------------------- shared bits

/// `t` with `{0}`, `{1}` … filled in.
pub(super) fn tn(key: &str, args: &[&str]) -> String {
    let names: Vec<String> = (0..args.len()).map(|i| i.to_string()).collect();
    let pairs: Vec<(&str, zrzur_i18n::Arg)> = names
        .iter()
        .zip(args.iter())
        .map(|(n, a)| (n.as_str(), (*a).into()))
        .collect();
    t_args(key, &pairs)
}

/// Seconds since 1970 of an ISO timestamp (as the API sends it).
pub(super) fn ts_unix(v: &impl serde::Serialize) -> Option<i64> {
    let v = serde_json::to_value(v).ok()?;
    chrono::DateTime::parse_from_rfc3339(v.as_str()?)
        .ok()
        .map(|d| d.timestamp())
}

/// `dateStyle: "medium"`.
pub(super) fn medium_date(unix: i64) -> String {
    crate::ui::time::timestamp(unix, zrzur_markdown::TimestampStyle::LongDate)
        .trim()
        .to_owned()
}

/// `BotLabel`: "Bot" (a check inside when verified) or "Official bot".
pub(super) fn bot_label(_p: &Palette, official: bool, verified: bool) -> impl IntoElement {
    // (lane badges) the shared BotLabel (profile/marks.rs)
    crate::ui::profile::bot_label(official, verified, "server-apps")
}

pub(super) fn api_err(e: impl ToString) -> zrzur_core::ApiError {
    zrzur_core::ApiError::Decode(e.to_string())
}

/// The dialog chrome every dialog of these pages shares.
pub(super) fn open_view<V: Render>(window: &mut Window, cx: &mut App, view: Entity<V>, width: f32) {
    // MotionPresence area "modals": follows the Animations switch
    let motion_entrance = crate::ui::kit::presence::dialog_entrance(cx);
    window.open_dialog(cx, move |dialog, _, cx| {
        let dialog = dialog.entrance(motion_entrance);
        // (lane kit, review item 2) the web Dialog surface, in the theme in effect
        crate::ui::modals::frame::shell(dialog.w(px(width)).p_0().close_button(false), cx)
            .child(view.clone())
    });
}

pub(super) fn dialog_title(p: &Palette, s: impl Into<SharedString>) -> gpui::Div {
    start(text(s, 24., 32., FontWeight::BOLD, p.fg_primary))
}

// ------------------------------------------------------------- the page

pub struct AppsPage {
    state: Entity<AppState>,
    server: String,
    bots: Option<Result<Vec<BotRow>, String>>,
    webhooks: Entity<WebhooksPanel>,
    /// (0067) only where the host offers activities
    activities: Option<Entity<crate::ui::room_apps::server::ServerActivities>>,
}

#[derive(Clone)]
struct BotRow {
    id: String,
    name: String,
    username: String,
    official: bool,
    verified: bool,
    added: Option<i64>,
    roles: Vec<String>,
}

impl AppsPage {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let webhooks =
            cx.new(|cx| WebhooksPanel::new(state.clone(), server.clone(), None, window, cx));
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        // debug: `bots-reload`
        cx.subscribe_in(
            &state,
            window,
            |this, _, ev: &crate::state::StateEvent, _window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev
                    && cmd.name == "bots-reload"
                {
                    this.load_bots(cx);
                }
            },
        )
        .detach();
        let activities = crate::ui::room_apps::server::offered(state.read(cx)).then(|| {
            cx.new(|cx| {
                crate::ui::room_apps::server::ServerActivities::new(
                    state.clone(),
                    server.clone(),
                    cx,
                )
            })
        });
        let mut page = Self {
            state,
            server,
            bots: None,
            webhooks,
            activities,
        };
        page.load_bots(cx);
        page
    }

    /// `fetchServerBots` (members read a page at a time, only the bots
    /// kept) and, with Manage Server, who added each one.
    fn load_bots(&mut self, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        let manage = have(s, &self.server, bits::MANAGE_SERVER);
        if !manage && !have(s, &self.server, bits::KICK_MEMBERS) {
            return;
        }
        self.bots = None;
        cx.notify();
        let server = self.server.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                let mut members: Vec<Value> = vec![];
                let mut users: Vec<Value> = vec![];
                let mut after: Option<String> = None;
                let mut pages = 0;
                loop {
                    let page: Value = api.members_page(&server, 1000, after.as_deref()).await?;
                    let bots: Vec<Value> = page["users"]
                        .as_array()
                        .map(|a| a.iter().filter(|u| !u["bot"].is_null()).cloned().collect())
                        .unwrap_or_default();
                    let ids: HashSet<String> = bots
                        .iter()
                        .filter_map(|u| u["_id"].as_str().map(str::to_owned))
                        .collect();
                    for m in page["members"].as_array().into_iter().flatten() {
                        if m["_id"]["user"].as_str().is_some_and(|u| ids.contains(u)) {
                            members.push(m.clone());
                        }
                    }
                    users.extend(bots);
                    after = page["next"].as_str().map(str::to_owned);
                    pages += 1;
                    if after.is_none() || pages >= 20 {
                        break;
                    }
                }
                let installs: Vec<Value> = if manage {
                    api.server_apps::<Value>(&server)
                        .await
                        .ok()
                        .and_then(|v| v.as_array().cloned())
                        .unwrap_or_default()
                } else {
                    vec![]
                };
                // a bot past the members that were read is still listed if installed
                if after.is_some() {
                    let found: HashSet<String> = members
                        .iter()
                        .filter_map(|m| m["_id"]["user"].as_str().map(str::to_owned))
                        .collect();
                    for entry in &installs {
                        let Some(id) = entry["application"]["_id"].as_str() else {
                            continue;
                        };
                        if found.contains(id) {
                            continue;
                        }
                        if let Ok(m) = api.member_as::<Value>(&server, id).await {
                            members.push(m);
                            if let Ok(u) = api.user_as::<Value>(id).await {
                                users.push(u);
                            }
                        }
                    }
                }
                Ok((members, users, installs))
            },
            |this: &mut Self, r, cx| {
                match r {
                    Ok((members, users, installs)) => {
                        let parsed: Vec<v0::User> = users
                            .iter()
                            .filter_map(|u| serde_json::from_value(u.clone()).ok())
                            .collect();
                        this.state.update(cx, |s, _| {
                            for u in parsed {
                                s.store.upsert_user(u);
                            }
                        });
                        let rows = members
                            .iter()
                            .filter_map(|m| {
                                let id = m["_id"]["user"].as_str()?.to_owned();
                                let user = users
                                    .iter()
                                    .find(|u| u["_id"].as_str() == Some(id.as_str()));
                                let username = user
                                    .and_then(|u| u["username"].as_str())
                                    .unwrap_or_default()
                                    .to_owned();
                                let name = m["nickname"]
                                    .as_str()
                                    .or_else(|| user.and_then(|u| u["display_name"].as_str()))
                                    .unwrap_or(username.as_str())
                                    .to_owned();
                                let added = installs
                                    .iter()
                                    .find(|e| e["application"]["_id"].as_str() == Some(id.as_str()))
                                    .and_then(|e| ts_unix(&e["installed_at"]));
                                Some(BotRow {
                                    official: user
                                        .and_then(|u| u["official_bot"].as_bool())
                                        .unwrap_or(false),
                                    verified: user
                                        .and_then(|u| u["bot"]["verified"].as_bool())
                                        .unwrap_or(false),
                                    roles: m["roles"]
                                        .as_array()
                                        .map(|a| {
                                            a.iter()
                                                .filter_map(|r| r.as_str().map(str::to_owned))
                                                .collect()
                                        })
                                        .unwrap_or_default(),
                                    id,
                                    name,
                                    username,
                                    added,
                                })
                            })
                            .collect();
                        this.bots = Some(Ok(rows));
                    }
                    Err(e) => this.bots = Some(Err(e)),
                }
                cx.notify();
            },
        );
    }

    /// The `kick_member` modal for a bot (Kick Members without Manage Server).
    fn kick(&mut self, bot: &BotRow, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.entity().downgrade();
        let (state, server, user) = (self.state.clone(), self.server.clone(), bot.id.clone());
        layout::confirm_input(
            window,
            cx,
            t("Kick member").into_owned(),
            tn("You are about to kick {0}", &[&bot.username]),
            t("Reason (optional)").into_owned(),
            t("Shown in the audit log").into_owned(),
            None,
            t("Kick").into_owned(),
            true,
            |_| true,
            move |dialog, window, cx| {
                let reason = dialog.read(cx).value(cx);
                let (server, user) = (server.clone(), user.clone());
                let page = page.clone();
                layout::confirm_call(
                    &state,
                    dialog,
                    window,
                    cx,
                    move |api| async move {
                        api.kick_because(&server, &user, (!reason.is_empty()).then_some(reason))
                            .await
                    },
                    move |cx| {
                        let _ = page.update(cx, |this, cx| this.load_bots(cx));
                    },
                );
            },
        );
    }

    fn bots_section(&self, p: &Palette, cx: &mut Context<Self>) -> gpui::AnyElement {
        let s = self.state.read(cx);
        let manage = have(s, &self.server, bits::MANAGE_SERVER);
        let can_kick_any = have(s, &self.server, bits::KICK_MEMBERS);
        let mine = layout::my_ranking(s, &self.server);
        let ranks: Vec<(String, i64)> = s
            .store
            .servers
            .get(&self.server)
            .map(|v| v.roles.iter().map(|(id, r)| (id.clone(), r.rank)).collect())
            .unwrap_or_default();
        let mut section = parts::untitled();
        match &self.bots {
            None => section = section.row(row("bots-loading", t("Loading…").into_owned())),
            Some(Err(_)) => {
                section = section.row(
                    row("bots-error", t("Couldn't load the bots.").into_owned())
                        .icon(L::CircleAlert),
                )
            }
            Some(Ok(list)) if list.is_empty() => {
                section = section.row(
                    row("bots-none", t("No bots in this server.").into_owned())
                        .icon(L::Bot)
                        .description(t("Bots you add show up here.").into_owned()),
                )
            }
            Some(Ok(list)) => {
                let list = list.clone();
                for bot in list {
                    let avatar = crate::ui::avatar::user_avatar(
                        self.state.read(cx),
                        &bot.id,
                        Some(&self.server),
                    );
                    let title = hrow()
                        .gap(px(6.))
                        .items_center()
                        .child(text(
                            bot.name.clone(),
                            14.,
                            20.,
                            FontWeight::MEDIUM,
                            p.fg_primary,
                        ))
                        .child(bot_label(p, bot.official, bot.verified));
                    let description = match bot.added {
                        Some(at) => format!(
                            "@{} · {}",
                            bot.username,
                            tn("Added {0}", &[&medium_date(at)])
                        ),
                        None => format!("@{}", bot.username),
                    };
                    let id = bot.id.clone();
                    let on_click: Option<Rc<dyn Fn(&mut Window, &mut App)>> = if manage {
                        let (state, server) = (self.state.clone(), self.server.clone());
                        Some(Rc::new(move |_, cx| {
                            layout::navigate(&state, &server, &format!("apps/bot/{id}"), cx)
                        }))
                    } else {
                        None
                    };
                    let mut el = layout::element_row(
                        p,
                        SharedString::from(format!("bot-{}", bot.id)),
                        Some(crate::ui::avatar::avatar(avatar, 24., p, None)),
                        title.into_any_element(),
                        Some(description.into()),
                        manage,
                        on_click,
                    );
                    // the same check as the member menu: only bots ranked below you
                    let ranking = bot
                        .roles
                        .iter()
                        .filter_map(|r| ranks.iter().find(|x| &x.0 == r).map(|x| x.1))
                        .min()
                        .unwrap_or(i64::MAX);
                    if !manage && can_kick_any && ranking > mine {
                        let b = bot.clone();
                        el = el.child(
                            parts::button(
                                p,
                                SharedString::from(format!("bot-kick-{}", bot.id)),
                                t("Remove").into_owned(),
                                Variant::Tonal,
                            )
                            .h(px(32.))
                            .on_click(
                                cx.listener(move |this, _, window, cx| this.kick(&b, window, cx)),
                            ),
                        );
                    }
                    section = section.row_el(el);
                }
            }
        }
        section.render(p)
    }
}

impl Render for AppsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let s = self.state.read(cx);
        let manage = have(s, &self.server, bits::MANAGE_SERVER);
        let kick = have(s, &self.server, bits::KICK_MEMBERS);
        let hooks = have(s, &self.server, bits::MANAGE_WEBHOOKS);
        // (lane setx) `AppsPage`'s Zrzur Assistant entry
        let assistant_on = super::assistant::listed(s, &self.server);
        let bots = (manage || kick).then(|| self.bots_section(&p, cx));
        let assistant = assistant_on.then(|| {
            let (state, server) = (self.state.clone(), self.server.clone());
            parts::untitled()
                .row(
                    row("assistant-entry", t("Zrzur Assistant").into_owned())
                        .icon(L::Bot)
                        .description(t("Choose modules and set them up.").into_owned())
                        .navigational()
                        .on_click(move |_, cx| {
                            layout::navigate(&state, &server, "apps/assistant", cx)
                        }),
                )
                .render(&p)
        });
        page_stack()
            .when_some(assistant, |d, body| {
                d.child(anchor(
                    &p,
                    "assistant",
                    Some(t("Zrzur Assistant").into_owned().into()),
                    Some(
                        t("The official bot: safety, community and support in one place.")
                            .into_owned()
                            .into(),
                    ),
                    None,
                    body,
                ))
            })
            .when_some(bots, |d, body| {
                d.child(anchor(
                    &p,
                    "bots",
                    Some(t("Bots").into_owned().into()),
                    None,
                    None,
                    body,
                ))
            })
            .when_some(self.activities.clone().filter(|_| manage), |d, body| {
                d.child(anchor(
                    &p,
                    "activities",
                    Some(t("Activities").into_owned().into()),
                    None,
                    None,
                    body,
                ))
            })
            .when(hooks, |d| {
                d.child(anchor(
                    &p,
                    "webhooks",
                    Some(t_ctx("server-settings", "Webhooks").into_owned().into()),
                    Some(t("Links that let other services post.").into_owned().into()),
                    None,
                    self.webhooks.clone(),
                ))
            })
    }
}

// ------------------------------------------------------------- webhooks

/// `WEBHOOK_NAME_MAX`
const NAME_MAX: usize = 80;

/// `webhookNameProblem`
fn name_problem(name: &str) -> Option<&'static str> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        Some("empty")
    } else if trimmed.chars().count() > NAME_MAX {
        Some("long")
    } else {
        None
    }
}

/// `WebhookMaker`
#[derive(Clone, Copy, PartialEq, Eq)]
enum Maker {
    All,
    Bots,
    People,
}

/// `WebhooksPanel`: all webhooks of a server, or one channel's. A token is
/// shown once, when it is made: it is stored as a hash, so a lost address
/// can only be replaced.
pub struct WebhooksPanel {
    state: Entity<AppState>,
    server: String,
    channel: Option<String>,
    /// `None` while loading the first time.
    hooks: Option<Result<Vec<v0::Webhook>, String>>,
    maker: Maker,
    status: Option<String>,
    action_error: Option<String>,
    channel_pick: String,
    name: Entity<InputState>,
    create_error: Option<String>,
    creating: bool,
    testing: Option<String>,
    /// Set by a call that has no window: done at the next render.
    clear_name: bool,
    fresh: Option<(String, String)>,
}

fn channel_label(name: &str) -> String {
    format!("#{name}")
}

pub(super) fn text_channel_name(c: &v0::Channel) -> Option<&str> {
    match c {
        v0::Channel::TextChannel { name, .. } => Some(name.as_str()),
        _ => None,
    }
}

impl WebhooksPanel {
    /// `channel`: only that channel's webhooks (channel settings).
    pub fn new(
        state: Entity<AppState>,
        server: String,
        channel: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx));
        cx.observe(&name, |this: &mut Self, _, cx| {
            this.create_error = None;
            cx.notify();
        })
        .detach();
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        // debug: `webhook-create <name>`, `webhook-reload`, and on the first
        // listed webhook `webhook-edit`, `webhook-renew`, `webhook-delete`
        cx.subscribe_in(
            &state,
            window,
            |this, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    let first = this
                        .hooks
                        .as_ref()
                        .and_then(|h| h.as_ref().ok())
                        .and_then(|h| h.first().cloned());
                    match cmd.name.as_str() {
                        "webhook-create" => {
                            let v = cmd.arg.clone();
                            this.name.update(cx, |i, cx| i.set_value(v, window, cx));
                            this.create(cx);
                        }
                        "webhook-reload" => this.refresh(cx),
                        "webhook-edit" => {
                            if let Some(h) = first {
                                this.start_edit(h, window, cx)
                            }
                        }
                        "webhook-renew" => {
                            if let Some(h) = first {
                                this.ask_renew(h, window, cx)
                            }
                        }
                        "webhook-delete" => {
                            if let Some(h) = first {
                                this.ask_remove(h, window, cx)
                            }
                        }
                        _ => {}
                    }
                }
            },
        )
        .detach();
        let mut panel = Self {
            state,
            server,
            channel,
            hooks: None,
            maker: Maker::All,
            status: None,
            action_error: None,
            channel_pick: String::new(),
            name,
            create_error: None,
            creating: false,
            testing: None,
            clear_name: false,
            fresh: None,
        };
        panel.refresh(cx);
        panel
    }

    /// Without `features.webhooks` in the root response the routes are not there.
    fn available(s: &AppState) -> bool {
        s.config
            .as_ref()
            .and_then(|c| c.features.get("webhooks"))
            .and_then(|v| v.as_bool())
            == Some(true)
    }

    /// Channels where you can make webhooks.
    fn channels(&self, s: &AppState) -> Vec<(String, String)> {
        let perms = zrzur_core::permissions::Perms::new(&s.store);
        let ids: Vec<String> = match &self.channel {
            Some(c) => vec![c.clone()],
            None => s
                .store
                .servers
                .get(&self.server)
                .map(|v| v.channels.clone())
                .unwrap_or_default(),
        };
        ids.into_iter()
            .filter_map(|id| {
                let c = s.store.channels.get(&id)?;
                let name = text_channel_name(c)?.to_owned();
                if self.channel.is_none() {
                    let voice = matches!(c, v0::Channel::TextChannel { voice: Some(_), .. });
                    if voice || perms.channel(&id) & bits::MANAGE_WEBHOOKS != bits::MANAGE_WEBHOOKS
                    {
                        return None;
                    }
                }
                Some((id, name))
            })
            .collect()
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if !Self::available(self.state.read(cx)) {
            return;
        }
        let (server, channel) = (self.server.clone(), self.channel.clone());
        let known: HashSet<String> = self.state.read(cx).store.users.keys().cloned().collect();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                let mut hooks = match &channel {
                    Some(c) => api.channel_webhooks(c).await?,
                    None => api.server_webhooks(&server).await?,
                };
                // newest first
                hooks.sort_by(|a, b| b.id.cmp(&a.id));
                // names for "created by"
                let mut users = vec![];
                let creators: HashSet<String> = hooks
                    .iter()
                    .map(|h| h.creator_id.clone())
                    .filter(|id| !known.contains(id))
                    .collect();
                for id in creators {
                    if let Ok(u) = api.user(&id).await {
                        users.push(u);
                    }
                }
                Ok((hooks, users))
            },
            |this: &mut Self, r, cx| {
                match r {
                    Ok((hooks, users)) => {
                        this.state.update(cx, |s, _| {
                            for u in users {
                                s.store.upsert_user(u);
                            }
                        });
                        this.hooks = Some(Ok(hooks));
                    }
                    Err(e) => this.hooks = Some(Err(e)),
                }
                cx.notify();
            },
        );
    }

    fn made_by_bot(s: &AppState, id: &str) -> bool {
        s.store.user(id).is_some_and(|u| u.bot.is_some())
    }

    fn report(&mut self, status: Option<String>, error: Option<String>, cx: &mut Context<Self>) {
        self.status = status;
        self.action_error = error;
        cx.notify();
    }

    fn create(&mut self, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        let channels = self.channels(s);
        let target = channels
            .iter()
            .find(|c| c.0 == self.channel_pick)
            .or(channels.first())
            .map(|c| c.0.clone());
        let name = self.name.read(cx).value().to_string();
        let Some(channel) = target else { return };
        if self.creating || name_problem(&name).is_some() {
            return;
        }
        self.creating = true;
        self.create_error = None;
        cx.notify();
        let name = name.trim().to_owned();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                let data: v0::CreateWebhookBody =
                    serde_json::from_value(json!({ "name": name })).map_err(api_err)?;
                api.create_webhook(&channel, &data).await
            },
            |this: &mut Self, r, cx| {
                this.creating = false;
                match r {
                    Ok(hook) => {
                        this.clear_name = true;
                        if let Some(url) = hook.url.clone() {
                            this.fresh = Some((hook.name.clone(), url));
                        }
                        this.refresh(cx);
                    }
                    Err(e) => this.create_error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn copy_address(url: &str, cx: &mut App) {
        cx.write_to_clipboard(ClipboardItem::new_string(url.to_owned()));
    }

    fn show_address(name: String, url: String, window: &mut Window, cx: &mut App) {
        let view = cx.new(|_| AddressDialog {
            name,
            url,
            copied: false,
        });
        open_view(window, cx, view, 440.);
    }

    fn start_edit(&mut self, hook: v0::Webhook, window: &mut Window, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        let channels = if self.channel.is_none() {
            self.channels(s)
        } else {
            vec![]
        };
        let stored = hook
            .avatar
            .as_ref()
            .and_then(|f| crate::ui::avatar::file_url(s, f));
        let panel = cx.entity().downgrade();
        let state = self.state.clone();
        let view = cx.new(|cx| EditHook::new(state, panel, hook, channels, stored, window, cx));
        open_view(window, cx, view, 440.);
    }

    fn ask_renew(&mut self, hook: v0::Webhook, window: &mut Window, cx: &mut Context<Self>) {
        let panel = cx.entity().downgrade();
        let state = self.state.clone();
        layout::confirm(
            window,
            cx,
            t("Make a new address?").into_owned(),
            t("The current address stops working at once. Anything that posts with it needs the new one.").into_owned(),
            t("Make new address").into_owned(),
            true,
            move |dialog, window, cx| {
                let Some(api) = state.read(cx).api.clone() else { return };
                let (id, name) = (hook.id.clone(), hook.name.clone());
                let handle = window.window_handle();
                let panel = panel.clone();
                let fut = async move {
                    api.renew_webhook_token(&id).await
                };
                cx.spawn(async move |cx| {
                    let result = match crate::runtime::run(fut).await {
                        Ok(Ok(h)) => Ok(h),
                        Ok(Err(e)) => Err(crate::errors::error_text(&e)),
                        Err(e) => Err(e.to_string()),
                    };
                    let _ = cx.update(|cx| match result {
                        Ok(h) => {
                            let url = h.url.unwrap_or_default();
                            let _ = handle.update(cx, |_, w, cx| {
                                w.close_dialog(cx);
                                Self::show_address(name, url, w, cx);
                            });
                            let _ = panel.update(cx, |this, cx| this.report(None, None, cx));
                        }
                        Err(e) => dialog.update(cx, |d, cx| d.finish(Some(e), cx)),
                    });
                })
                .detach();
            },
        );
    }

    fn ask_remove(&mut self, hook: v0::Webhook, window: &mut Window, cx: &mut Context<Self>) {
        let panel = cx.entity().downgrade();
        let state = self.state.clone();
        layout::confirm(
            window,
            cx,
            t("Delete this webhook?").into_owned(),
            t("Anything that still posts with its address will stop working.").into_owned(),
            t("Delete").into_owned(),
            true,
            move |dialog, window, cx| {
                let id = hook.id.clone();
                let panel = panel.clone();
                layout::confirm_call(
                    &state,
                    dialog,
                    window,
                    cx,
                    move |api| async move { api.delete_webhook(&id).await },
                    move |cx| {
                        let _ = panel.update(cx, |this, cx| this.refresh(cx));
                    },
                );
            },
        );
    }

    fn send_test(&mut self, hook: &v0::Webhook, cx: &mut Context<Self>) {
        self.testing = Some(hook.id.clone());
        cx.notify();
        let id = hook.id.clone();
        let channel = self
            .state
            .read(cx)
            .store
            .channels
            .get(&hook.channel_id)
            .and_then(text_channel_name)
            .unwrap_or_default()
            .to_owned();
        let content = t("This is a test message.").into_owned();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.test_webhook(&id, &content).await },
            move |this: &mut Self, r, cx| {
                this.testing = None;
                match r {
                    Ok(_) => {
                        this.report(
                            Some(tn("Test message sent to #{0}.", &[&channel])),
                            None,
                            cx,
                        );
                        this.refresh(cx);
                    }
                    Err(e) => this.report(None, Some(e), cx),
                }
            },
        );
    }

    fn facts(s: &AppState, hook: &v0::Webhook) -> String {
        // never the bare id: "Loading…" until the person is known
        let creator = crate::ui::people::name_in(&s.store, &hook.creator_id, None);
        let made = medium_date(crate::ui::time::ulid_ms(&hook.id) / 1000);
        match hook.last_used.as_ref().and_then(ts_unix) {
            Some(used) => {
                let used = medium_date(used);
                t_args(
                    "Created by {creator} on {made}. Last used {0}.",
                    &[
                        ("creator", creator.as_str().into()),
                        ("made", made.as_str().into()),
                        ("0", used.as_str().into()),
                    ],
                )
            }
            None => t_args(
                "Created by {creator} on {made}. Not used yet.",
                &[
                    ("creator", creator.as_str().into()),
                    ("made", made.as_str().into()),
                ],
            ),
        }
    }

    fn hook_row(
        &self,
        p: &Palette,
        hook: &v0::Webhook,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let s = self.state.read(cx);
        let avatar = hook
            .avatar
            .as_ref()
            .and_then(|f| crate::ui::avatar::file_url(s, f));
        // its picture, else the same default face its messages show
        let pic = crate::ui::kit::avatar::Avatar::new(
            Some(avatar.unwrap_or_else(|| crate::ui::avatar::default_avatar_for(&hook.id))),
            hook.name.clone(),
            32.,
        )
        .into_any_element();
        let by_bot = Self::made_by_bot(s, &hook.creator_id);
        let creator = s.store.user(&hook.creator_id);
        let official = creator.is_some_and(|u| u.official_bot);
        let verified = creator
            .and_then(|u| u.bot.as_ref())
            .is_some_and(|b| b.verified);
        let description = hrow()
            .flex_wrap()
            .gap(px(4.))
            .items_center()
            .child(zrzur_ui_kit::dir_text::says(Self::facts(s, hook)))
            .when(by_bot, |d| d.child(bot_label(p, official, verified)));
        let id = hook.id.clone();
        let mut actions = hrow()
            .flex_wrap()
            .gap(px(4.))
            .map(crate::ui::kit::justify_row_end);
        if let Some(url) = hook.url.clone() {
            actions = actions.child(
                parts::toolbar_button(p, SharedString::from(format!("wh-copy-{id}")), L::Copy, 18.)
                    .tooltip(crate::ui::kit::tooltip::tooltip(
                        t("Copy address").into_owned(),
                    ))
                    .on_click(move |_, _, cx| Self::copy_address(&url, cx)),
            );
        }
        let (h1, h2, h3, h4) = (hook.clone(), hook.clone(), hook.clone(), hook.clone());
        let testing = self.testing.as_deref() == Some(id.as_str());
        actions = actions
            .child(
                parts::toolbar_button(
                    p,
                    SharedString::from(format!("wh-edit-{id}")),
                    L::Pencil,
                    18.,
                )
                .tooltip(crate::ui::kit::tooltip::tooltip(t("Edit").into_owned()))
                .on_click(
                    cx.listener(move |this, _, window, cx| this.start_edit(h1.clone(), window, cx)),
                ),
            )
            .child(
                parts::toolbar_button(p, SharedString::from(format!("wh-test-{id}")), L::Send, 18.)
                    .tooltip(crate::ui::kit::tooltip::tooltip(
                        t("Send test").into_owned(),
                    ))
                    .when(testing, |d| d.opacity(0.5))
                    .when(!testing, |d| {
                        d.on_click(cx.listener(move |this, _, _, cx| this.send_test(&h2, cx)))
                    }),
            )
            .child(
                parts::toolbar_button(
                    p,
                    SharedString::from(format!("wh-renew-{id}")),
                    L::RefreshCw,
                    18.,
                )
                .tooltip(crate::ui::kit::tooltip::tooltip(
                    t("New address").into_owned(),
                ))
                .on_click(
                    cx.listener(move |this, _, window, cx| this.ask_renew(h3.clone(), window, cx)),
                ),
            )
            .child(
                // toolbar_button already has its hover (a second one panics)
                parts::toolbar_button(
                    p,
                    SharedString::from(format!("wh-delete-{id}")),
                    L::Trash,
                    18.,
                )
                .tooltip(crate::ui::kit::tooltip::tooltip(t("Delete").into_owned()))
                .on_click(
                    cx.listener(move |this, _, window, cx| this.ask_remove(h4.clone(), window, cx)),
                ),
            );
        row(SharedString::from(format!("wh-{id}")), hook.name.clone())
            .icon_el(pic)
            .description_el(description)
            .control(actions)
            .into_any_element()
    }
}

impl Render for WebhooksPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        if self.clear_name {
            self.clear_name = false;
            self.name.update(cx, |i, cx| i.set_value("", window, cx));
        }
        if let Some((name, url)) = self.fresh.take() {
            Self::show_address(name, url, window, cx);
        }
        let s = self.state.read(cx);
        if !Self::available(s) {
            return v_flex().w_full().gap(px(16.)).child(
                parts::untitled()
                    .row(
                        row("wh-off", t("Webhooks are switched off here.").into_owned())
                            .icon(L::Webhook)
                            .description(t("Whoever runs this Zrzur server can turn them on in its configuration.").into_owned()),
                    )
                    .render(&p),
            );
        }
        let channels = self.channels(s);

        // ----- create
        let name = self.name.read(cx).value().to_string();
        let problem = name_problem(&name);
        let name_error = self.create_error.clone().or_else(|| {
            (!name.trim().is_empty() && problem == Some("long")).then(|| {
                t_args(
                    "Use at most {WEBHOOK_NAME_MAX} characters.",
                    &[("WEBHOOK_NAME_MAX", NAME_MAX.into())],
                )
            })
        });
        let create_body: gpui::AnyElement = if channels.is_empty() {
            start(text(
                t("There is no channel where you can manage webhooks.").into_owned(),
                14.,
                20.,
                FontWeight::NORMAL,
                p.fg_secondary,
            ))
            .into_any_element()
        } else {
            let target = channels
                .iter()
                .find(|c| c.0 == self.channel_pick)
                .or(channels.first())
                .cloned();
            let me = cx.entity().downgrade();
            let list = channels.clone();
            let picker = self.channel.is_none().then(|| {
                parts::select(
                    &p,
                    "wh-channel",
                    channel_label(&target.as_ref().map(|c| c.1.clone()).unwrap_or_default()),
                    320.,
                    move |mut menu, _, _| {
                        for (id, name) in list.clone() {
                            let me = me.clone();
                            menu = menu.item(SelectItem::new(channel_label(&name)).on_click(
                                move |_, _, cx| {
                                    let _ = me.update(cx, |this, cx| {
                                        this.channel_pick = id.clone();
                                        cx.notify();
                                    });
                                },
                            ));
                        }
                        menu
                    },
                )
            });
            let disabled = self.creating || problem.is_some();
            v_flex()
                .w_full()
                .gap(px(16.))
                .children(picker)
                .child(field(
                    &p,
                    "wh-name",
                    Some(t("Webhook name").into_owned().into()),
                    &self.name,
                    Some(NAME_MAX),
                    window,
                    cx,
                ))
                .when_some(name_error, |d, e| d.child(error_text(&p, e)))
                .child(
                    hrow().child(
                        parts::button(
                            &p,
                            "wh-create",
                            t("Create webhook").into_owned(),
                            Variant::Filled,
                        )
                        .h(px(36.))
                        .when(disabled, |d| d.opacity(0.5))
                        .when(!disabled, |d| {
                            d.on_click(cx.listener(|this, _, _, cx| this.create(cx)))
                        }),
                    ),
                )
                .into_any_element()
        };
        let create = parts::section(t("New webhook").into_owned())
            .description(t("A webhook posts into one channel through its address. The address is shown once, so keep it safe.").into_owned())
            .child(form_panel().child(create_body))
            .render(&p);

        // ----- list
        let mut list: Vec<gpui::AnyElement> = vec![];
        match self.hooks.clone() {
            Some(Err(e)) => list.push(
                parts::untitled()
                    .row(
                        row(
                            "wh-error",
                            t("The webhooks could not be loaded.").into_owned(),
                        )
                        .icon(L::Webhook)
                        .description(e)
                        .control(
                            parts::button(
                                &p,
                                "wh-retry",
                                t("Try again").into_owned(),
                                Variant::Tonal,
                            )
                            .h(px(32.))
                            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                        ),
                    )
                    .render(&p),
            ),
            None => list.push(
                parts::untitled()
                    .row(row("wh-loading", t("Loading…").into_owned()))
                    .render(&p),
            ),
            Some(Ok(hooks)) if hooks.is_empty() => list.push(
                parts::untitled()
                    .row(
                        row("wh-none", t("No webhooks yet.").into_owned())
                            .icon(L::Webhook)
                            .description(t("Create one above.").into_owned()),
                    )
                    .render(&p),
            ),
            Some(Ok(hooks)) => {
                let s = self.state.read(cx);
                let bot_made: HashSet<String> = hooks
                    .iter()
                    .filter(|h| Self::made_by_bot(s, &h.creator_id))
                    .map(|h| h.id.clone())
                    .collect();
                if !bot_made.is_empty() {
                    let me = cx.entity().downgrade();
                    list.push(
                        hrow()
                            .child(parts::segmented(
                                &p,
                                "wh-maker",
                                &self.maker,
                                vec![
                                    (Maker::All, t("All").into_owned().into(), None),
                                    (Maker::Bots, t("Made by bots").into_owned().into(), None),
                                    (Maker::People, t("Made by people").into_owned().into(), None),
                                ],
                                move |m, _, cx| {
                                    let _ = me.update(cx, |this, cx| {
                                        this.maker = m;
                                        cx.notify();
                                    });
                                },
                            ))
                            .into_any_element(),
                    );
                }
                // newest first, grouped by channel
                let mut groups: Vec<(String, Vec<v0::Webhook>)> = vec![];
                for hook in hooks {
                    let keep = match self.maker {
                        Maker::All => true,
                        m => bot_made.contains(&hook.id) == (m == Maker::Bots),
                    };
                    if !keep {
                        continue;
                    }
                    match groups.iter_mut().find(|g| g.0 == hook.channel_id) {
                        Some(g) => g.1.push(hook),
                        None => groups.push((hook.channel_id.clone(), vec![hook])),
                    }
                }
                if groups.is_empty() {
                    list.push(
                        parts::untitled()
                            .row(
                                row(
                                    "wh-nomatch",
                                    t("No webhooks match this filter.").into_owned(),
                                )
                                .icon(L::Webhook),
                            )
                            .render(&p),
                    );
                }
                for (channel, hooks) in groups {
                    let name = self
                        .state
                        .read(cx)
                        .store
                        .channels
                        .get(&channel)
                        .and_then(text_channel_name)
                        .map(str::to_owned)
                        .unwrap_or_else(|| channel.clone());
                    let mut section = if self.channel.is_some() {
                        parts::untitled()
                    } else {
                        parts::section(channel_label(&name))
                    };
                    for hook in &hooks {
                        section = section.child(self.hook_row(&p, hook, cx));
                    }
                    list.push(section.render(&p));
                }
            }
        }

        v_flex()
            .w_full()
            .gap(px(16.))
            .child(create)
            .when_some(self.status.clone(), |d, s| {
                d.child(start(text(s, 14., 20., FontWeight::NORMAL, p.fg_secondary)))
            })
            .when_some(self.action_error.clone(), |d, e| d.child(error_text(&p, e)))
            .children(list)
    }
}

// ------------------------------------------------------------- dialogs

/// "Address of {name}": shown once, with Copy.
struct AddressDialog {
    name: String,
    url: String,
    copied: bool,
}

impl Render for AddressDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let url = self.url.clone();
        v_flex()
            .w_full()
            .p(px(24.))
            .gap(px(16.))
            .child(dialog_title(&p, tn("Address of {0}", &[&self.name])))
            .child(start(text(
                t("Copy it now: it is not shown again. Anyone who has it can post here, so keep it private.").into_owned(),
                14.,
                20.,
                FontWeight::NORMAL,
                p.fg_secondary,
            )))
            .child(
                v_flex().gap(px(8.)).child(start(text(t("Webhook address").into_owned(), 13., 20., FontWeight::SEMIBOLD, p.fg_secondary))).child(
                    // the address reads left to right in every language
                    div()
                        .w_full()
                        .min_h(px(44.))
                        .px(px(14.))
                        .py(px(10.))
                        .rounded(px(crate::ui::kit::shape::field()))
                        .bg(p.field)
                        .border_1()
                        .border_color(parts::field_border())
                        .text_size(px(14.))
                        .text_color(p.fg_primary)
                        .child(self.url.clone()),
                ),
            )
            .child(
                hrow()
                    .w_full()
                    .map(crate::ui::kit::justify_row_end)
                    .gap(px(8.))
                    .child(parts::button(&p, "addr-done", t("Done").into_owned(), Variant::Text).h(px(40.)).min_w(px(100.)).on_click(|_, w, cx| w.close_dialog(cx)))
                    .child(
                        parts::button(&p, "addr-copy", if self.copied { t("Copied") } else { t("Copy") }.into_owned(), Variant::Filled)
                            .h(px(40.))
                            .min_w(px(100.))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                WebhooksPanel::copy_address(&url, cx);
                                this.copied = true;
                                cx.notify();
                                cx.spawn(async move |this, cx| {
                                    cx.background_executor().timer(std::time::Duration::from_millis(1500)).await;
                                    let _ = this.update(cx, |this, cx| {
                                        this.copied = false;
                                        cx.notify();
                                    });
                                })
                                .detach();
                            })),
                    ),
            )
    }
}

#[derive(Clone, PartialEq)]
enum Pic {
    Stored(Option<String>),
    Picked(PathBuf),
}

/// "Edit webhook": icon, name and (in server settings) channel.
struct EditHook {
    state: Entity<AppState>,
    panel: WeakEntity<WebhooksPanel>,
    hook: v0::Webhook,
    name: Entity<InputState>,
    channel: String,
    channels: Vec<(String, String)>,
    avatar: Pic,
    stored: Pic,
    error: Option<String>,
    busy: bool,
}

impl EditHook {
    fn new(
        state: Entity<AppState>,
        panel: WeakEntity<WebhooksPanel>,
        hook: v0::Webhook,
        channels: Vec<(String, String)>,
        stored: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let value = hook.name.clone();
        let name = cx.new(|cx| InputState::new(window, cx).default_value(value));
        cx.observe(&name, |this: &mut Self, _, cx| {
            this.error = None;
            cx.notify();
        })
        .detach();
        Self {
            state,
            panel,
            channel: hook.channel_id.clone(),
            hook,
            name,
            channels,
            avatar: Pic::Stored(stored.clone()),
            stored: Pic::Stored(stored),
            error: None,
            busy: false,
        }
    }

    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Webhook icon").into_owned().into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| {
                    this.avatar = Pic::Picked(path);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// `saveEdit()`: only what changed; the dialog stays open on an error.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().to_string();
        if self.busy || name_problem(&name).is_some() {
            return;
        }
        let mut body = json!({ "remove": [] });
        if name.trim() != self.hook.name {
            body["name"] = name.trim().into();
        }
        if self.channel != self.hook.channel_id {
            body["channel_id"] = self.channel.clone().into();
        }
        let mut upload = None;
        if self.avatar != self.stored {
            match &self.avatar {
                Pic::Stored(None) => body["remove"] = json!(["Avatar"]),
                Pic::Picked(p) => upload = Some(p.clone()),
                _ => {}
            }
        }
        let base = self
            .state
            .read(cx)
            .config
            .as_ref()
            .and_then(|c| c.files_url())
            .unwrap_or_default();
        let id = self.hook.id.clone();
        self.busy = true;
        self.error = None;
        cx.notify();
        let handle = window.window_handle();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                let mut body = body;
                if let Some(path) = upload {
                    let bytes = std::fs::read(&path).map_err(api_err)?;
                    let filename = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "image.png".into());
                    body["avatar"] = api
                        .upload(&base, "avatars", &filename, &bytes, mime_of(&filename))
                        .await?
                        .into();
                }
                api.edit_webhook_raw(&id, &body).await
            },
            move |this: &mut Self, r, cx| {
                this.busy = false;
                match r {
                    Ok(_) => {
                        let _ = handle.update(cx, |_, w, cx| w.close_dialog(cx));
                        let _ = this.panel.update(cx, |p, cx| p.refresh(cx));
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for EditHook {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let pic = match &self.avatar {
            Pic::Stored(u) => u.clone().map(|u| img(SharedString::from(u))),
            Pic::Picked(path) => Some(img(path.clone())),
        };
        let has = pic.is_some();
        let picker = div()
            .id("wh-icon-picker")
            .relative()
            .flex_none()
            .size(px(64.))
            .rounded_full()
            .bg(p.field)
            .border_1()
            .border_color(parts::field_border())
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_click(cx.listener(|this, _, window, cx| this.pick(window, cx)))
            .map(|d| match pic {
                Some(i) => d.child(i.size(px(64.)).rounded_full().object_fit(ObjectFit::Cover)),
                None => d.child(
                    Icon::new(L::ImagePlus)
                        .size(px(24.))
                        .text_color(parts::icon_muted()),
                ),
            })
            .when(has, |d| {
                d.child(
                    div()
                        .id("wh-icon-remove")
                        .absolute()
                        .top(px(-2.))
                        .right(px(-2.))
                        .size(px(22.))
                        .rounded(px(6.)) // (lane buttons) no icon in a circle
                        .bg(crate::ui::frame::tok::danger_strong())
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.avatar = Pic::Stored(None);
                            cx.notify();
                        }))
                        .child(Icon::new(L::X).size(px(14.)).text_color(gpui::white())),
                )
            });
        let name = self.name.read(cx).value().to_string();
        let blocked = self.busy || name_problem(&name).is_some();
        let channel_name = self
            .channels
            .iter()
            .find(|c| c.0 == self.channel)
            .map(|c| c.1.clone())
            .unwrap_or_default();
        let me = cx.entity().downgrade();
        let list = self.channels.clone();
        let select = (self.channels.len() > 1).then(|| {
            parts::select(
                &p,
                "wh-edit-channel",
                channel_label(&channel_name),
                392.,
                move |mut menu, _, _| {
                    for (id, name) in list.clone() {
                        let me = me.clone();
                        menu = menu.item(SelectItem::new(channel_label(&name)).on_click(
                            move |_, _, cx| {
                                let _ = me.update(cx, |this, cx| {
                                    this.channel = id.clone();
                                    cx.notify();
                                });
                            },
                        ));
                    }
                    menu
                },
            )
        });
        v_flex()
            .w_full()
            .p(px(24.))
            .gap(px(16.))
            .child(dialog_title(&p, t("Edit webhook").into_owned()))
            .child(hrow().gap(px(16.)).items_center().child(picker).child(text(
                t("Webhook icon").into_owned(),
                14.,
                20.,
                FontWeight::MEDIUM,
                p.fg_primary,
            )))
            .child(field(
                &p,
                "wh-edit-name",
                Some(t("Webhook name").into_owned().into()),
                &self.name,
                Some(NAME_MAX),
                window,
                cx,
            ))
            .when_some(self.error.clone(), |d, e| d.child(error_text(&p, e)))
            .children(select)
            .child(
                hrow()
                    .w_full()
                    .map(crate::ui::kit::justify_row_end)
                    .gap(px(8.))
                    .child(
                        parts::button(
                            &p,
                            "wh-edit-cancel",
                            t("Cancel").into_owned(),
                            Variant::Text,
                        )
                        .h(px(40.))
                        .min_w(px(100.))
                        .on_click(|_, w, cx| w.close_dialog(cx)),
                    )
                    .child(
                        parts::button(&p, "wh-edit-save", t("Save").into_owned(), Variant::Filled)
                            .h(px(40.))
                            .min_w(px(100.))
                            .when(blocked, |d| d.opacity(0.5))
                            .when(!blocked, |d| {
                                d.on_click(cx.listener(|this, _, window, cx| this.save(window, cx)))
                            }),
                    ),
            )
    }
}
