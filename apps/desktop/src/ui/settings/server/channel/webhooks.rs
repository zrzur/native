//! Webhooks of one channel (or all of a server), ported from the web's
//! `server/webhooks/ServerWebhooks.tsx` `WebhooksPanel` with
//! `webhookFilter.ts` and `webhookName.ts`. A token is shown once, when it
//! is made: it is stored as a hash, so a lost address can only be replaced.

use crate::ui::side::Side as _;
use std::path::PathBuf;

use gpui::{
    AppContext, ClipboardItem, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ObjectFit, ParentElement, PathPromptOptions, Render, SharedString, StatefulInteractiveElement,
    Styled, StyledImage, Window, div, img, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, WindowExt as _, input::InputState, v_flex};
use gpui_kit_assets::IconName as L;
use serde_json::json;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::super::layout::{self, bits, error_text, field, form_panel};
use super::super::role_editor::mime_of;
use super::{choose, have, hint};
use crate::state::AppState;
use crate::ui::settings::parts::{self, Variant, hrow, row, text};
use crate::ui::{api_call, arg, colors, tf};

/// Longest webhook name, as on the server.
pub const WEBHOOK_NAME_MAX: usize = 80;

/// `webhookNameProblem`: "empty", "long" or none.
pub fn name_problem(name: &str) -> Option<&'static str> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        Some("empty")
    } else if trimmed.chars().count() > WEBHOOK_NAME_MAX {
        Some("long")
    } else {
        None
    }
}

/// `WebhookMaker`: all webhooks, or those a bot (or a person) made.
#[derive(Clone, Copy, PartialEq)]
enum Maker {
    All,
    Bots,
    People,
}

/// `channelLabel`: "#name", isolated from the text around it.
fn channel_label(name: &str) -> String {
    format!("\u{2068}#{name}\u{2069}")
}

/// A day in the reader's language (`dateStyle: "medium"`).
fn day(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format_localized(&crate::ui::time::intl_pattern("%e %b %Y"), crate::ui::modals::events::chrono_locale())
                .to_string()
                .trim()
                .to_owned()
        })
        .map(|s| crate::ui::dir_text::line(s).to_string())
        .unwrap_or_default()
}

pub struct WebhooksPanel {
    state: Entity<AppState>,
    /// One channel's webhooks, or (`None`) every webhook of `server`.
    channel: Option<String>,
    server: Option<String>,
    hooks: Option<Result<Vec<v0::Webhook>, String>>,
    loading: bool,
    maker: Maker,
    status: Option<String>,
    action_error: Option<String>,
    target: Option<String>,
    name: Entity<InputState>,
    create_error: Option<String>,
    creating: bool,
    testing: Option<String>,
    /// The announcement channels this channel follows, as the server sends them
    follows: Vec<serde_json::Value>,
}

impl WebhooksPanel {
    /// `WebhooksPanel channel={…}`.
    pub fn for_channel(
        state: Entity<AppState>,
        channel: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new(state, Some(channel), None, window, cx)
    }

    /// `ServerWebhooks`: every webhook of the server.
    pub fn for_server(
        state: Entity<AppState>,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new(state, None, Some(server), window, cx)
    }

    fn new(
        state: Entity<AppState>,
        channel: Option<String>,
        server: Option<String>,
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
        // debug: `webhook-create <name>`, `webhook-test <id>`, `webhook-delete <id>`,
        // `webhook-renew <id>`, `webhook-edit <id>`
        cx.subscribe_in(
            &state,
            window,
            |this: &mut Self, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    match cmd.name.as_str() {
                        "webhook-create" => {
                            let v = cmd.arg.clone();
                            this.name.update(cx, |i, cx| i.set_value(v, window, cx));
                            this.create(window, cx);
                        }
                        "webhook-test" => this.send_test(cmd.arg.clone(), cx),
                        "webhook-delete" => this.open_remove(cmd.arg.clone(), window, cx),
                        "webhook-renew" => this.open_renew(cmd.arg.clone(), window, cx),
                        "webhook-edit" => this.open_edit(cmd.arg.clone(), window, cx),
                        _ => {}
                    }
                }
            },
        )
        .detach();
        let mut this = Self {
            state,
            channel,
            server,
            hooks: None,
            loading: false,
            maker: Maker::All,
            status: None,
            action_error: None,
            target: None,
            name,
            create_error: None,
            creating: false,
            testing: None,
            follows: vec![],
        };
        this.refresh(cx);
        this.refresh_follows(cx);
        this
    }

    /// Without `features.webhooks` in the root answer the routes are not there.
    fn available(s: &AppState) -> bool {
        s.config
            .as_ref()
            .and_then(|c| c.features.pointer("/webhooks"))
            .and_then(|v| v.as_bool())
            == Some(true)
    }

    /// The channels a webhook can be made in.
    fn channels(&self, s: &AppState) -> Vec<(String, String)> {
        if let Some(ch) = &self.channel {
            return vec![(ch.clone(), super::name_of(s, ch))];
        }
        let Some(sv) = self.server.as_ref().and_then(|id| s.store.servers.get(id)) else {
            return vec![];
        };
        s.store
            .server_layout(sv)
            .into_iter()
            .flat_map(|(_, list)| list)
            .filter(|id| {
                matches!(
                    s.store.channels.get(id),
                    Some(v0::Channel::TextChannel { voice: None, .. })
                ) && have(s, id, bits::MANAGE_WEBHOOKS)
            })
            .map(|id| {
                let name = super::name_of(s, &id);
                (id, name)
            })
            .collect()
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if !Self::available(self.state.read(cx)) {
            return;
        }
        self.loading = true;
        cx.notify();
        let (channel, server) = (self.channel.clone(), self.server.clone());
        let known: std::collections::HashSet<String> =
            self.state.read(cx).store.users.keys().cloned().collect();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                let hooks = match (&channel, &server) {
                    (Some(c), _) => api.channel_webhooks(c).await?,
                    (None, Some(s)) => api.server_webhooks(s).await?,
                    _ => vec![],
                };
                // names for "created by"
                let mut users = vec![];
                let mut asked = std::collections::HashSet::new();
                for h in &hooks {
                    if !known.contains(&h.creator_id)
                        && asked.insert(h.creator_id.clone())
                        && let Ok(u) = api.user(&h.creator_id).await
                    {
                        users.push(u);
                    }
                }
                Ok((hooks, users))
            },
            |this: &mut Self, r, cx| {
                this.loading = false;
                this.hooks = Some(r.map(|(hooks, users)| {
                    this.state.update(cx, |s, _| {
                        for u in users {
                            s.store.users.insert(u.id.clone(), u);
                        }
                    });
                    hooks
                }));
                cx.notify();
            },
        );
    }

    /// What this channel follows (one channel's page only).
    fn refresh_follows(&mut self, cx: &mut Context<Self>) {
        let Some(channel) = self.channel.clone() else { return };
        if !crate::ui::modals::thread_follow::known(self.state.read(cx)) {
            return;
        }
        api_call(
            &self.state,
            cx,
            move |api| async move { api.channel_follows(&channel).await },
            |this: &mut Self, r, cx| {
                match r {
                    Ok(follows) => this.follows = follows,
                    Err(e) => this.action_error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn open_unfollow(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(channel) = self.channel.clone() else { return };
        let weak = cx.entity().downgrade();
        let state = self.state.clone();
        layout::confirm(
            window,
            cx,
            t("Unfollow this channel?").into_owned(),
            t("Nothing new arrives from it. The messages already here stay.").into_owned(),
            t("Unfollow").into_owned(),
            true,
            move |dialog, window, cx| {
                let (id, channel, weak) = (id.clone(), channel.clone(), weak.clone());
                layout::confirm_call(
                    &state,
                    dialog,
                    window,
                    cx,
                    move |api| async move { api.unfollow_channel(&channel, &id).await },
                    move |cx| {
                        let _ = weak.update(cx, |this, cx| this.refresh_follows(cx));
                    },
                );
            },
        );
    }

    fn made_by_bot(s: &AppState, user: &str) -> bool {
        s.store.users.get(user).is_some_and(|u| u.bot.is_some())
    }

    fn facts(s: &AppState, hook: &v0::Webhook) -> String {
        // (lane people) never the id
        let creator = crate::ui::people::name(s, &hook.creator_id, None);
        let made = day(crate::ui::time::ulid_ms(&hook.id));
        let used = hook
            .last_used
            .as_ref()
            .and_then(|ts| chrono::DateTime::parse_from_rfc3339(&ts.to_string()).ok())
            .map(|d| day(d.timestamp_millis()));
        match used {
            Some(u) => zrzur_i18n::t_args(
                "Created by {creator} on {made}. Last used {0}.",
                &[
                    ("creator", creator.into()),
                    ("made", made.into()),
                    ("0", u.into()),
                ],
            ),
            None => zrzur_i18n::t_args(
                "Created by {creator} on {made}. Not used yet.",
                &[("creator", creator.into()), ("made", made.into())],
            ),
        }
    }

    fn find(&self, id: &str) -> Option<v0::Webhook> {
        self.hooks
            .as_ref()?
            .as_ref()
            .ok()?
            .iter()
            .find(|h| h.id == id)
            .cloned()
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        let channels = self.channels(s);
        let target = self
            .target
            .clone()
            .filter(|id| channels.iter().any(|c| &c.0 == id))
            .or_else(|| channels.first().map(|c| c.0.clone()));
        let name = self.name.read(cx).value().to_string();
        let Some(channel) = target else { return };
        if self.creating || name_problem(&name).is_some() {
            return;
        }
        self.creating = true;
        self.create_error = None;
        cx.notify();
        let body: Result<v0::CreateWebhookBody, _> =
            serde_json::from_value(json!({ "name": name.trim() }));
        let handle = window.window_handle();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                let body = body.map_err(|e| zrzur_core::ApiError::Decode(e.to_string()))?;
                api.create_webhook(&channel, &body).await
            },
            move |this: &mut Self, r, cx| {
                this.creating = false;
                match r {
                    Ok(hook) => {
                        let _ = handle.update(cx, |_, window, cx| {
                            this.name.update(cx, |i, cx| i.set_value("", window, cx));
                            if let Some(url) = hook.url.clone() {
                                open_fresh(window, cx, hook.name.clone(), url);
                            }
                        });
                        this.refresh(cx);
                    }
                    Err(e) => this.create_error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn send_test(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(hook) = self.find(&id) else { return };
        self.testing = Some(id.clone());
        cx.notify();
        let content = t("This is a test message.").into_owned();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                api.test_webhook(&id, &content).await
            },
            move |this: &mut Self, r, cx| {
                this.testing = None;
                match r {
                    Ok(_) => {
                        let name = super::name_of(this.state.read(cx), &hook.channel_id);
                        this.status = Some(tf("Test message sent to #{0}.", &[arg(name)]));
                        this.action_error = None;
                        this.refresh(cx);
                    }
                    Err(e) => {
                        this.status = None;
                        this.action_error = Some(e);
                    }
                }
                cx.notify();
            },
        );
    }

    fn open_remove(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        let state = self.state.clone();
        layout::confirm(
            window,
            cx,
            t("Delete this webhook?").into_owned(),
            t("Anything that still posts with its address will stop working.").into_owned(),
            t("Delete").into_owned(),
            true,
            move |dialog, window, cx| {
                let (id, weak) = (id.clone(), weak.clone());
                layout::confirm_call(
                    &state,
                    dialog,
                    window,
                    cx,
                    move |api| async move { api.delete_webhook(&id).await },
                    move |cx| {
                        let _ = weak.update(cx, |this, cx| this.refresh(cx));
                    },
                );
            },
        );
    }

    fn open_renew(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.state.clone();
        layout::confirm(
            window,
            cx,
            t("Make a new address?").into_owned(),
            t("The current address stops working at once. Anything that posts with it needs the new one.").into_owned(),
            t("Make new address").into_owned(),
            true,
            move |dialog, window, cx| {
                let id = id.clone();
                let Some(api) = state.read(cx).api.clone() else { return };
                let handle = window.window_handle();
                cx.spawn(async move |cx| {
                    let fut = async move { api.renew_webhook_token(&id).await };
                    let r = match crate::runtime::run(fut).await {
                        Ok(Ok(h)) => Ok(h),
                        Ok(Err(e)) => Err(crate::errors::error_text(&e)),
                        Err(e) => Err(e.to_string()),
                    };
                    let _ = cx.update(|cx| match r {
                        Ok(hook) => {
                            let _ = handle.update(cx, |_, window, cx| {
                                window.close_dialog(cx);
                                if let Some(url) = hook.url {
                                    open_fresh(window, cx, hook.name, url);
                                }
                            });
                        }
                        Err(e) => dialog.update(cx, |d, cx| d.finish(Some(e), cx)),
                    });
                })
                .detach();
            },
        );
    }

    fn open_edit(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hook) = self.find(&id) else { return };
        let s = self.state.read(cx);
        let channels = if self.server.is_some() {
            self.channels(s)
        } else {
            vec![]
        };
        let icon = hook
            .avatar
            .as_ref()
            .and_then(|f| crate::ui::avatar::file_url(s, f));
        let weak = cx.entity().downgrade();
        let state = self.state.clone();
        let view = cx.new(|cx| EditWebhook::new(state, hook, icon, channels, weak, window, cx));
        // MotionPresence area "modals": follows the Animations switch
        let motion_entrance = crate::ui::kit::presence::dialog_entrance(cx);
        window.open_dialog(cx, move |dialog, _, cx| {
            let dialog = dialog.entrance(motion_entrance);
            // (lane kit, review item 2) the web Dialog surface, in the theme in effect
            crate::ui::modals::frame::shell(dialog.w(px(474.)).p_0().close_button(false), cx).child(view.clone())
        });
    }
}

/// "Address of {name}": the address, shown once.
fn open_fresh(window: &mut Window, cx: &mut gpui::App, name: String, url: String) {
    let view = cx.new(|cx| Fresh::new(name, url, window, cx));
    // MotionPresence area "modals": follows the Animations switch
    let motion_entrance = crate::ui::kit::presence::dialog_entrance(cx);
    window.open_dialog(cx, move |dialog, _, cx| {
        let dialog = dialog.entrance(motion_entrance);
        // (lane kit, review item 2) the web Dialog surface, in the theme in effect
        crate::ui::modals::frame::shell(dialog.w(px(474.)).p_0().close_button(false), cx).child(view.clone())
    });
}

struct Fresh {
    name: String,
    url: String,
    field: Entity<InputState>,
    copied: bool,
}

impl Fresh {
    fn new(name: String, url: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| InputState::new(window, cx).default_value(url.clone()));
        Self {
            name,
            url,
            field,
            copied: false,
        }
    }
}

impl Render for Fresh {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let url = self.url.clone();
        v_flex()
            .w_full()
            .p(px(24.))
            .gap(px(16.))
            .child(layout::start(text(tf("Address of {0}", &[arg(self.name.clone())]), 24., 32., FontWeight::BOLD, p.fg_primary)))
            .child(layout::start(text(
                t("Copy it now: it is not shown again. Anyone who has it can post here, so keep it private.").into_owned(),
                14.,
                20.,
                FontWeight::NORMAL,
                p.fg_secondary,
            )))
            .child(field(&p, "webhook-address", Some(t("Webhook address").into_owned().into()), &self.field, None, window, cx))
            .child(
                hrow()
                    .w_full()
                    .map(crate::ui::kit::justify_row_end)
                    .gap(px(8.))
                    .child(parts::button(&p, "fresh-done", t("Done").into_owned(), Variant::Text).h(px(40.)).min_w(px(100.)).on_click(|_, w, cx| w.close_dialog(cx)))
                    .child(
                        parts::button(&p, "fresh-copy", if self.copied { t("Copied") } else { t("Copy") }.into_owned(), Variant::Filled)
                            .h(px(40.))
                            .min_w(px(100.))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                                this.copied = true;
                                cx.notify();
                            })),
                    ),
            )
    }
}

/// "Edit webhook": the icon, the name and (server-wide) the channel.
struct EditWebhook {
    state: Entity<AppState>,
    hook: v0::Webhook,
    name: Entity<InputState>,
    stored_icon: Option<String>,
    icon: Option<String>,
    picked: Option<PathBuf>,
    channels: Vec<(String, String)>,
    channel: String,
    error: Option<String>,
    busy: bool,
    panel: gpui::WeakEntity<WebhooksPanel>,
}

impl EditWebhook {
    fn new(
        state: Entity<AppState>,
        hook: v0::Webhook,
        icon: Option<String>,
        channels: Vec<(String, String)>,
        panel: gpui::WeakEntity<WebhooksPanel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).default_value(hook.name.clone()));
        cx.observe(&name, |this: &mut Self, _, cx| {
            this.error = None;
            cx.notify();
        })
        .detach();
        let channel = hook.channel_id.clone();
        Self {
            state,
            hook,
            name,
            stored_icon: icon.clone(),
            icon,
            picked: None,
            channels,
            channel,
            error: None,
            busy: false,
            panel,
        }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().to_string();
        if self.busy || name_problem(&name).is_some() {
            return;
        }
        let mut body = json!({});
        let mut remove: Vec<&str> = vec![];
        if name.trim() != self.hook.name {
            body["name"] = name.trim().into();
        }
        if self.channel != self.hook.channel_id {
            body["channel_id"] = self.channel.clone().into();
        }
        if self.icon.is_none() && self.picked.is_none() && self.stored_icon.is_some() {
            remove.push("Avatar");
        }
        body["remove"] = json!(remove);
        let picked = self.picked.clone();
        let base = self
            .state
            .read(cx)
            .config
            .as_ref()
            .and_then(|c| c.files_url())
            .unwrap_or_default();
        let id = self.hook.id.clone();
        self.busy = true;
        cx.notify();
        let handle = window.window_handle();
        let panel = self.panel.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                let mut body = body;
                if let Some(path) = picked {
                    let bytes = std::fs::read(&path)
                        .map_err(|e| zrzur_core::ApiError::Decode(e.to_string()))?;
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
                        let _ = panel.update(cx, |p, cx| p.refresh(cx));
                    }
                    // the reason shows next to the field and the dialog stays open
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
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
                    this.picked = Some(path);
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

impl Render for EditWebhook {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let name = self.name.read(cx).value().to_string();
        let blocked = self.busy || name_problem(&name).is_some();
        let pic = match (&self.picked, &self.icon) {
            (Some(path), _) => Some(img(path.clone())),
            (None, Some(u)) => Some(img(SharedString::from(u.clone()))),
            _ => None,
        };
        let has = pic.is_some();
        let picker = div()
            .id("webhook-icon-picker")
            .relative()
            .flex_none()
            .size(px(72.))
            .rounded_full()
            .bg(p.field)
            .border_1()
            .border_color(parts::field_border())
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|this, _, window, cx| this.pick(window, cx)))
            .map(|d| match pic {
                Some(i) => d.child(i.size_full().rounded_full().object_fit(ObjectFit::Cover)),
                None => d.child(Icon::new(L::ImagePlus).size(px(22.)).text_color(p.fg_muted)),
            });
        let weak = cx.entity().downgrade();
        v_flex()
            .w_full()
            .p(px(24.))
            .gap(px(16.))
            .child(layout::start(text(
                t("Edit webhook").into_owned(),
                24.,
                32.,
                FontWeight::BOLD,
                p.fg_primary,
            )))
            .child(
                hrow()
                    .gap(px(16.))
                    .items_center()
                    .child(picker)
                    .child(text(
                        t("Webhook icon").into_owned(),
                        13.,
                        20.,
                        FontWeight::SEMIBOLD,
                        p.fg_secondary,
                    ))
                    .when(has, |d| {
                        d.child(
                            parts::button(
                                &p,
                                "webhook-icon-remove",
                                t("Remove").into_owned(),
                                Variant::Text,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.icon = None;
                                this.picked = None;
                                cx.notify();
                            })),
                        )
                    }),
            )
            .child(field(
                &p,
                "webhook-edit-name",
                Some(t("Webhook name").into_owned().into()),
                &self.name,
                Some(WEBHOOK_NAME_MAX),
                window,
                cx,
            ))
            .when_some(self.error.clone(), |d, e| d.child(error_text(&p, e)))
            .when(self.channels.len() > 1, |d| {
                let options = self
                    .channels
                    .iter()
                    .map(|(id, n)| (id.clone(), channel_label(n)))
                    .collect();
                d.child(choose(
                    &p,
                    "webhook-edit-channel",
                    Some(t("Channel").into_owned()),
                    &self.channel,
                    options,
                    392.,
                    move |v, _, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.channel = v;
                            cx.notify();
                        });
                    },
                ))
            })
            .child(
                hrow()
                    .w_full()
                    .map(crate::ui::kit::justify_row_end)
                    .gap(px(8.))
                    .child(
                        parts::button(
                            &p,
                            "webhook-edit-cancel",
                            t("Cancel").into_owned(),
                            Variant::Text,
                        )
                        .h(px(40.))
                        .min_w(px(100.))
                        .on_click(|_, w, cx| w.close_dialog(cx)),
                    )
                    .child(
                        parts::button(
                            &p,
                            "webhook-edit-save",
                            t("Save").into_owned(),
                            Variant::Filled,
                        )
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

impl Render for WebhooksPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let weak = cx.entity().downgrade();
        let state = self.state.clone();
        let s = state.read(cx);
        let mut col = v_flex().w_full().gap(px(16.));

        if !Self::available(s) {
            return col
                .child(
                    parts::untitled()
                        .row(
                            row("webhooks-off", t("Webhooks are switched off here.").into_owned())
                                .icon(L::Webhook)
                                .description(t("Whoever runs this Zrzur server can turn them on in its configuration.").into_owned()),
                        )
                        .render(&p),
                )
                .into_any_element();
        }

        // ------------------------------------------------ followed channels
        if !self.follows.is_empty() {
            let mut sec = parts::section(t("Followed channels").into_owned());
            for follow in &self.follows {
                let get = |key: &str| follow.get(key).and_then(|v| v.as_str()).unwrap_or_default().to_owned();
                let (id, server) = (get("_id"), get("origin_server_name"));
                let icon = follow
                    .get("origin_server_icon")
                    .and_then(|f| serde_json::from_value::<v0::File>(f.clone()).ok())
                    .and_then(|f| crate::ui::avatar::file_url(s, &f));
                let w = weak.clone();
                let one = id.clone();
                sec = sec.row(
                    row(SharedString::from(format!("follow-{id}")), channel_label(&get("origin_name")))
                        .icon_el(
                            crate::ui::kit::avatar::Avatar::new(
                                Some(icon.unwrap_or_else(|| crate::ui::avatar::default_avatar_for(&id))),
                                server.clone(),
                                32.,
                            )
                            .into_any_element(),
                        )
                        .description(server)
                        .control(
                            parts::button(
                                &p,
                                SharedString::from(format!("unfollow-{id}")),
                                t("Unfollow").into_owned(),
                                Variant::Text,
                            )
                            .on_click(move |_, window, cx| {
                                let _ = w.update(cx, |this, cx| this.open_unfollow(one.clone(), window, cx));
                            }),
                        ),
                );
            }
            col = col.child(sec.render(&p));
        }

        // ------------------------------------------------ new webhook
        let channels = self.channels(s);
        let mut panel = form_panel();
        if channels.is_empty() {
            panel = panel.child(hint(
                &p,
                t("There is no channel where you can manage webhooks.").into_owned(),
            ));
        } else {
            let target = self
                .target
                .clone()
                .filter(|id| channels.iter().any(|c| &c.0 == id))
                .unwrap_or_else(|| channels[0].0.clone());
            if self.channel.is_none() {
                let w = weak.clone();
                let options = channels
                    .iter()
                    .map(|(id, n)| (id.clone(), channel_label(n)))
                    .collect();
                panel = panel.child(choose(
                    &p,
                    "webhook-channel",
                    None,
                    &target,
                    options,
                    360.,
                    move |v, _, cx| {
                        let _ = w.update(cx, |this, cx| {
                            this.target = Some(v);
                            cx.notify();
                        });
                    },
                ));
            }
            let name = self.name.read(cx).value().to_string();
            let problem = name_problem(&name);
            panel = panel.child(field(
                &p,
                "webhook-name",
                Some(t("Webhook name").into_owned().into()),
                &self.name,
                Some(WEBHOOK_NAME_MAX),
                window,
                cx,
            ));
            let name_error = self.create_error.clone().or_else(|| {
                (!name.trim().is_empty() && problem == Some("long")).then(|| {
                    zrzur_i18n::t_args(
                        "Use at most {WEBHOOK_NAME_MAX} characters.",
                        &[("WEBHOOK_NAME_MAX", (WEBHOOK_NAME_MAX as i64).into())],
                    )
                })
            });
            if let Some(e) = name_error {
                panel = panel.child(error_text(&p, e));
            }
            let blocked = self.creating || problem.is_some();
            panel = panel.child(
                hrow().child(
                    parts::button(
                        &p,
                        "webhook-create",
                        t("Create webhook").into_owned(),
                        Variant::Filled,
                    )
                    .h(px(36.))
                    .px(px(16.))
                    .when(blocked, |d| d.opacity(0.5))
                    .when(!blocked, |d| {
                        d.on_click(cx.listener(|this, _, window, cx| this.create(window, cx)))
                    }),
                ),
            );
        }
        let s = state.read(cx);
        col = col.child(
            parts::section(t("New webhook").into_owned())
                .description(t("A webhook posts into one channel through its address. The address is shown once, so keep it safe.").into_owned())
                .child(panel)
                .render(&p),
        );

        if let Some(st) = &self.status {
            col = col.child(layout::start(text(
                st.clone(),
                14.,
                20.,
                FontWeight::NORMAL,
                p.fg_secondary,
            )));
        }
        if let Some(e) = &self.action_error {
            col = col.child(error_text(&p, e.clone()));
        }

        // ------------------------------------------------ the list
        match &self.hooks {
            Some(Err(e)) => {
                let w = weak.clone();
                col = col.child(
                    parts::untitled()
                        .row(
                            row(
                                "webhooks-error",
                                t("The webhooks could not be loaded.").into_owned(),
                            )
                            .icon(L::Webhook)
                            .description(e.clone())
                            .control(
                                parts::button(
                                    &p,
                                    "webhooks-retry",
                                    t("Try again").into_owned(),
                                    Variant::Tonal,
                                )
                                .on_click(move |_, _, cx| {
                                    let _ = w.update(cx, |this, cx| this.refresh(cx));
                                }),
                            ),
                        )
                        .render(&p),
                );
            }
            None => {
                col = col.child(
                    parts::untitled()
                        .row(row("webhooks-loading", t("Loading…").into_owned()))
                        .render(&p),
                );
            }
            Some(Ok(hooks)) if hooks.is_empty() => {
                col = col.child(
                    parts::untitled()
                        .row(
                            row("webhooks-empty", t("No webhooks yet.").into_owned())
                                .icon(L::Webhook)
                                .description(t("Create one above.").into_owned()),
                        )
                        .render(&p),
                );
            }
            Some(Ok(hooks)) => {
                if hooks.iter().any(|h| Self::made_by_bot(s, &h.creator_id)) {
                    let w = weak.clone();
                    col = col.child(hrow().child(parts::segmented(
                        &p,
                        "webhook-maker",
                        &self.maker,
                        vec![
                            (Maker::All, t("All").into_owned().into(), None),
                            (Maker::Bots, t("Made by bots").into_owned().into(), None),
                            (Maker::People, t("Made by people").into_owned().into(), None),
                        ],
                        move |v, _, cx| {
                            let _ = w.update(cx, |this, cx| {
                                this.maker = v;
                                cx.notify();
                            });
                        },
                    )));
                }
                // newest first, grouped by channel
                let mut filtered: Vec<&v0::Webhook> = hooks
                    .iter()
                    .filter(|h| match self.maker {
                        Maker::All => true,
                        Maker::Bots => Self::made_by_bot(s, &h.creator_id),
                        Maker::People => !Self::made_by_bot(s, &h.creator_id),
                    })
                    .collect();
                filtered.sort_by(|a, b| b.id.cmp(&a.id));
                let mut groups: Vec<(String, Vec<&v0::Webhook>)> = vec![];
                for h in filtered {
                    match groups.iter_mut().find(|g| g.0 == h.channel_id) {
                        Some(g) => g.1.push(h),
                        None => groups.push((h.channel_id.clone(), vec![h])),
                    }
                }
                if groups.is_empty() {
                    col = col.child(
                        parts::untitled()
                            .row(
                                row(
                                    "webhooks-none",
                                    t("No webhooks match this filter.").into_owned(),
                                )
                                .icon(L::Webhook),
                            )
                            .render(&p),
                    );
                }
                for (channel, list) in groups {
                    let mut sec = if self.channel.is_some() {
                        parts::untitled()
                    } else {
                        let n = super::name_of(s, &channel);
                        parts::section(channel_label(if n.is_empty() { &channel } else { &n }))
                    };
                    for hook in list {
                        let mut description = div().child(zrzur_ui_kit::dir_text::says(Self::facts(s, hook)));
                        if Self::made_by_bot(s, &hook.creator_id) {
                            // (lane badges) ServerWebhooks.tsx: `BotLabel` of the creator
                            let u = s.store.users.get(&hook.creator_id);
                            description = description.child(div().from_start().mt(px(4.)).child(crate::ui::profile::bot_label(
                                u.is_some_and(|u| u.official_bot),
                                u.and_then(|u| u.bot.as_ref()).is_some_and(|b| b.verified),
                                &hook.id,
                            )));
                        }
                        let url = hook
                            .avatar
                            .as_ref()
                            .and_then(|f| crate::ui::avatar::file_url(s, f));
                        let id = hook.id.clone();
                        let testing = self.testing.as_deref() == Some(id.as_str());
                        let tool = |name: &str, icon: L, f: Box<dyn Fn(&mut Self, &mut Window, &mut Context<Self>)>| {
                            let w = weak.clone();
                            parts::toolbar_button(&p, SharedString::from(format!("webhook-{name}-{id}")), icon, 18.)
                                .tooltip({
                                    let label = match name {
                                        "copy" => t("Copy address"),
                                        "edit" => t("Edit"),
                                        "test" => t("Send test"),
                                        "renew" => t("New address"),
                                        _ => t("Delete"),
                                    }
                                    .into_owned();
                                    move |window, cx| crate::ui::kit::tooltip::tooltip(label.clone())(window, cx)
                                })
                                .on_click(move |_, window, cx| {
                                    let _ = w.update(cx, |this, cx| f(this, window, cx));
                                })
                        };
                        let mut actions = hrow().gap(px(4.)).flex_wrap().map(crate::ui::kit::justify_row_end);
                        if let Some(u) = hook.url.clone() {
                            actions = actions.child(tool(
                                "copy",
                                L::Copy,
                                Box::new(move |_, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(u.clone()))
                                }),
                            ));
                        }
                        let (i1, i2, i3, i4) = (id.clone(), id.clone(), id.clone(), id.clone());
                        actions = actions
                            .child(tool(
                                "edit",
                                L::Pencil,
                                Box::new(move |this, window, cx| {
                                    this.open_edit(i1.clone(), window, cx)
                                }),
                            ))
                            .child(
                                tool(
                                    "test",
                                    L::Send,
                                    Box::new(move |this, _, cx| this.send_test(i2.clone(), cx)),
                                )
                                .when(testing, |d| d.opacity(0.5)),
                            )
                            .child(tool(
                                "renew",
                                L::RefreshCw,
                                Box::new(move |this, window, cx| {
                                    this.open_renew(i3.clone(), window, cx)
                                }),
                            ))
                            .child(
                                tool(
                                    "delete",
                                    L::Trash,
                                    Box::new(move |this, window, cx| {
                                        this.open_remove(i4.clone(), window, cx)
                                    }),
                                ),
                            );
                        sec = sec.row(
                            row(
                                SharedString::from(format!("webhook-{id}")),
                                hook.name.clone(),
                            )
                            // ServerWebhooks.tsx `<Avatar src={webhook.avatarURL}>`: its picture,
                            // else the same default face its messages show (was: an empty circle)
                            .icon_el(
                                crate::ui::kit::avatar::Avatar::new(
                                    Some(url.unwrap_or_else(|| crate::ui::avatar::default_avatar_for(&hook.id))),
                                    hook.name.clone(),
                                    32.,
                                )
                                .into_any_element(),
                            )
                            .description_el(description)
                            .control(actions),
                        );
                    }
                    col = col.child(sec.render(&p));
                }
            }
        }
        col.into_any_element()
    }
}
