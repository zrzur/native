//! (lane pages) The Developer Portal, ported from `src/interface/Developers.tsx`
//! and the bot tabs of `components/app/interface/settings/user/bots/ViewBot.tsx`.
//!
//! | web                                    | here                              |
//! |----------------------------------------|-----------------------------------|
//! | `Developers` (intro, docs card, My applications, app cards, bot header, tabs) | [`Page::render`], `render_home`, `render_bot` |
//! | `IdCopy`, `CopyRow`                    | `id_copy`, `copy_row`             |
//! | `BotGeneral` (Account, Links, Danger zone) | `tab_general`                 |
//! | `BotAccess` (Connection)               | `tab_access`                      |
//! | `Commands` + `CommandManager` list     | `tab_commands`                    |
//! | `Install`                              | `tab_install`                     |
//! | `OAuth2`, `SignInLink`                 | `tab_oauth`                       |
//! | `docsLinkFromApp` (the docs site)      | [`open_docs`]                     |
//!
//! Routes: `GET /bots/@me`, `GET|PATCH /bots/:id`, `GET /applications/:id/commands`,
//! `DELETE /applications/:id/commands/:command`, `GET|PATCH /applications/:id/oauth`,
//! `POST /applications/:id/oauth/secret` (MFA ticket). The dialogs (new
//! application, username, delete, token, HTTP interactions, add to a server,
//! confirm identity) are the dlgmsg lane's `modals::bots` / `modals::account`.
//!
//! Not here yet (they open the same page of the web app in the browser):
//! the docs (`/developers/docs/*`), the Verification and Discover tabs, the
//! command editor, the profile editor (avatar, banner, bio) and privileged
//! intents of General/Bot, and the permission ticks of Install and Sign-in link.

pub mod commands;
pub mod docs;
pub mod intents;
pub mod verification;

use std::rc::Rc;

use gpui::{
    AnyElement, AppContext, ClipboardItem, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Window, div, img, prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon, v_flex,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
};
use gpui_kit_assets::IconName as L;
use reqwest::Method;
use serde_json::{Map, Value, json};
use zrzur_core::api::{Extra, seg};
use zrzur_i18n::t;

use super::super::home_kit::{self as kit, hrow, js, tok};
use super::super::settings::parts::{self, Row, Variant, row, section, untitled};
use crate::state::{AppState, Route};

const TABS: [&str; 7] = ["overview", "bot", "commands", "install", "oauth2", "verification", "discover"];
const SCOPES: [&str; 4] = ["identify", "servers.read", "applications.commands", "bot.install"];
/// view channels, read history, send messages, send embeds
const DEFAULT_PERMISSIONS: i64 = (1 << 20) + (1 << 21) + (1 << 22) + (1 << 26);
/// `BOT_LINKS`: the key, and the field name that removes it
const BOT_LINKS: [(&str, &str); 4] = [
    ("privacy_policy_url", "PrivacyPolicyURL"),
    ("terms_of_service_url", "TermsOfServiceURL"),
    ("website_url", "WebsiteURL"),
    ("support_url", "SupportURL"),
];
const LINK_MAX: usize = 200;
/// `LIMITS.chatInput`
const CHAT_INPUT_LIMIT: i64 = 100;

fn tab_label(id: &str) -> String {
    match id {
        "bot" => t("Bot"),
        "commands" => t("Commands"),
        "install" => t("Install"),
        "oauth2" => t("OAuth2"),
        "verification" => t("Verification"),
        "discover" => t("Discover"),
        _ => t("General"),
    }
    .into_owned()
}

/// `docsLinkFromApp`: the documentation is its own site; it opens in the browser.
pub fn open_docs(rest: &str, window: &mut Window, cx: &mut gpui::App) {
    let url = format!("{}/developers/docs{}", super::super::modals::app_origin(), rest);
    crate::ui::interactions::open_link(&url, window, cx);
}

/// `linkProblem`
fn link_problem(value: &str) -> Option<String> {
    let text = value.trim();
    if text.is_empty() {
        return None;
    }
    if text.chars().count() > LINK_MAX {
        return Some(zrzur_i18n::t_args("At most {LINK_MAX} characters.", &[("LINK_MAX", LINK_MAX.into())]));
    }
    let ok = reqwest::Url::parse(text).is_ok_and(|u| u.scheme() == "https" && u.host_str().is_some());
    (!ok).then(|| t("A link starting with https://").into_owned())
}

enum Load<T> {
    Loading,
    Done(T),
    Failed(String),
}

/// One owned bot and its user (`Bot`).
#[derive(Clone)]
struct Bot {
    id: String,
    bot: Value,
    user: Value,
}

impl Bot {
    fn name(&self) -> String {
        js(&self.user, "display_name").or_else(|| js(&self.user, "username")).unwrap_or("?").to_owned()
    }
    fn public(&self) -> bool {
        self.bot.get("public").and_then(Value::as_bool).unwrap_or(false)
    }
    /// `isVerified`: `BotFlags.Verified = 1`
    fn verified(&self) -> bool {
        self.bot.get("flags").and_then(Value::as_i64).unwrap_or(0) & 1 != 0
    }
    fn handle(&self) -> String {
        format!("{}#{}", js(&self.user, "username").unwrap_or(""), js(&self.user, "discriminator").unwrap_or(""))
    }
}

/// `Developers` (`/developers/:bot?/:tab?`).
pub struct Page {
    state: Entity<AppState>,
    bots: Load<Vec<Bot>>,
    asked: bool,
    /// the bot whose tabs are built (its forms are rebuilt for each bot)
    open_bot: Option<String>,
    links: Vec<Entity<InputState>>,
    saved_links: Vec<String>,
    redirects: Entity<TextareaState>,
    /// Field values waiting for the next render (setting a value needs a window).
    pending_links: Option<Vec<String>>,
    pending_redirects: Option<String>,
    oauth: Load<Value>,
    commands: Load<Vec<Value>>,
    secret: Option<String>,
    scopes: Vec<&'static str>,
    copied: Option<String>,
    error: Option<String>,
    busy: bool,
    /// the docs portal, made the first time a docs page opens
    docs: Option<Entity<docs::DocsPortal>>,
    /// the open bot's own tabs (rebuilt for each bot)
    verification: Option<Entity<verification::VerificationTab>>,
    intents: Option<Entity<intents::IntentsPanel>>,
    command_editor: Option<Entity<commands::CommandsTab>>,
}

impl Page {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        let links: Vec<Entity<InputState>> = BOT_LINKS.iter().map(|_| cx.new(|cx| InputState::new(window, cx).placeholder("https://"))).collect();
        for l in &links {
            cx.subscribe_in(l, window, |_: &mut Self, _, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify();
                }
            })
            .detach();
        }
        let redirects = cx.new(|cx| TextareaState::new(window, cx).rows(4));
        cx.subscribe_in(&redirects, window, |_: &mut Self, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        Self {
            state,
            bots: Load::Loading,
            asked: false,
            open_bot: None,
            links,
            saved_links: vec![String::new(); 4],
            redirects,
            pending_links: None,
            pending_redirects: None,
            oauth: Load::Loading,
            commands: Load::Loading,
            secret: None,
            scopes: vec!["identify"],
            copied: None,
            error: None,
            busy: false,
            docs: None,
            verification: None,
            intents: None,
            command_editor: None,
        }
    }

    /// `developers [bot] [tab]`, `developers docs`
    pub fn dev(&mut self, name: &str, arg: &str, cx: &mut Context<Self>) -> bool {
        if name != "developers" {
            return false;
        }
        let path: Vec<String> = arg.split_whitespace().map(str::to_owned).collect();
        self.state.update(cx, |s, cx| s.navigate(Route::Developers { path }, cx));
        true
    }

    fn navigate(&self, path: Vec<String>, cx: &mut gpui::App) {
        self.state.update(cx, |s, cx| s.navigate(Route::Developers { path }, cx));
    }

    /// `client().bots.fetchOwned()`
    fn load_bots(&mut self, cx: &mut Context<Self>) {
        self.asked = true;
        kit::load(&self.state, cx, |api| async move { api.get::<Value>("/bots/@me").await }, |this: &mut Self, r, cx| {
            this.bots = match r {
                Ok(v) => {
                    let users = v.get("users").and_then(Value::as_array).cloned().unwrap_or_default();
                    let list = v.get("bots").and_then(Value::as_array).cloned().unwrap_or_default();
                    Load::Done(
                        list.into_iter()
                            .map(|bot| {
                                let id = js(&bot, "_id").unwrap_or_default().to_owned();
                                let user = users.iter().find(|u| js(u, "_id") == Some(id.as_str())).cloned().unwrap_or(Value::Null);
                                Bot { id, bot, user }
                            })
                            .collect(),
                    )
                }
                Err(e) => Load::Failed(e),
            };
            cx.notify();
        });
    }

    /// A bot opens: its record (links), commands and sign-in settings.
    fn open(&mut self, b: &Bot, window: &mut Window, cx: &mut Context<Self>) {
        let id = b.id.as_str();
        self.open_bot = Some(id.to_owned());
        let st = self.state.clone();
        let (bid, bv, uv) = (b.id.clone(), b.bot.clone(), b.user.clone());
        self.verification = Some(cx.new(|cx| verification::VerificationTab::new(st.clone(), bid.clone(), bv, uv, window, cx)));
        self.intents = Some(cx.new(|cx| intents::IntentsPanel::new(st.clone(), bid.clone(), window, cx)));
        self.command_editor = Some(cx.new(|cx| commands::CommandsTab::new(st, bid, window, cx)));
        self.secret = None;
        self.error = None;
        self.copied = None;
        self.scopes = vec!["identify"];
        self.oauth = Load::Loading;
        self.commands = Load::Loading;
        for l in self.links.clone() {
            l.update(cx, |s, cx| s.set_value("", window, cx));
        }
        let bot = id.to_owned();
        let path = format!("/bots/{}", seg(&bot));
        kit::load(&self.state, cx, move |api| async move { api.get::<Value>(&path).await }, |this: &mut Self, r, cx| {
            if let Ok(v) = r {
                let record = v.get("links").cloned().or_else(|| v.get("bot").cloned()).unwrap_or(Value::Null);
                this.saved_links = BOT_LINKS.iter().map(|(k, _)| js(&record, k).unwrap_or("").to_owned()).collect();
                this.reset_links_later(cx);
            }
        });
        self.load_commands(cx);
        let path = format!("/applications/{}/oauth", seg(id));
        kit::load(&self.state, cx, move |api| async move { api.get::<Value>(&path).await }, |this: &mut Self, r, cx| {
            this.oauth = match r {
                Ok(v) => Load::Done(v),
                Err(e) => Load::Failed(e),
            };
            this.reset_redirects_later(cx);
            cx.notify();
        });
    }

    /// The saved links go into the fields on the next frame (a window is needed).
    fn reset_links_later(&mut self, cx: &mut Context<Self>) {
        self.pending_links = Some(self.saved_links.clone());
        cx.notify();
    }

    fn reset_redirects_later(&mut self, cx: &mut Context<Self>) {
        let text = match &self.oauth {
            Load::Done(v) => v
                .get("redirect_uris")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n"))
                .unwrap_or_default(),
            _ => String::new(),
        };
        self.pending_redirects = Some(text);
        cx.notify();
    }

    fn load_commands(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.open_bot.clone() else { return };
        let path = format!("/applications/{}/commands", seg(&id));
        kit::load(&self.state, cx, move |api| async move { api.get::<Value>(&path).await }, |this: &mut Self, r, cx| {
            this.commands = match r {
                Ok(Value::Array(a)) => Load::Done(a),
                Ok(v) => Load::Done(v.get("commands").and_then(Value::as_array).cloned().unwrap_or_default()),
                Err(e) => Load::Failed(e),
            };
            cx.notify();
        });
    }

    /// `props.bot.edit(…)`: `PATCH /bots/:id`
    fn edit(&mut self, data: Value, cx: &mut Context<Self>) {
        let Some(id) = self.open_bot.clone() else { return };
        self.busy = true;
        self.error = None;
        cx.notify();
        kit::load(&self.state, cx, move |api| async move { api.edit_bot(&id, &data).await }, |this: &mut Self, r, cx| {
            this.busy = false;
            match r {
                Ok(_) => this.load_bots(cx),
                Err(e) => this.error = Some(e),
            }
            cx.notify();
        });
    }

    fn copy(&mut self, key: &str, value: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(value));
        self.copied = Some(key.to_owned());
        cx.notify();
        let key = key.to_owned();
        cx.spawn(async move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            cx.background_executor().timer(std::time::Duration::from_millis(1500)).await;
            let _ = this.update(cx, |v, cx| {
                if v.copied.as_deref() == Some(key.as_str()) {
                    v.copied = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    // ------------------------------------------------------------ home

    fn render_home(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let st = self.state.clone();
        let this = cx.entity().downgrade();
        let docs = hrow()
            .id("developers-docs")
            .items_center()
            .gap(px(12.))
            .p(px(16.))
            .rounded(px(14.))
            .border_1()
            .border_color(tok::card_border())
            .bg(tok::box_bg())
            .hover(|d| d.bg(tok::card_bg_hover()))
            .cursor_pointer()
            .on_click(|_, window, cx| open_docs("", window, cx))
            .child(kit::icon("books", 24., tok::fg_secondary()))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(kit::start(div()).text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(tok::fg_primary()).child(t("Documentation").into_owned()))
                    .child(muted(t("Guides, tutorials and the full Bot API reference.").into_owned())),
            )
            .child(kit::icon("caret-right", 16., tok::fg_muted()));
        let new_app = parts::icon_button(&p, "developers-new", L::Plus, t("New application").into_owned(), Variant::Filled).on_click(move |_, window, cx| {
            let this = this.clone();
            let on_create: super::super::modals::bots::OnCreate = Rc::new(move |bot: Value, _window, cx| {
                let id = js(&bot, "_id").unwrap_or_default().to_owned();
                let _ = this.update(cx, |v, cx| {
                    v.load_bots(cx);
                    v.navigate(vec![id], cx);
                });
            });
            super::super::modals::bots::open_create_bot(window, cx, &st, Some(on_create));
        });
        let list: AnyElement = match &self.bots {
            Load::Loading => muted(t("Loading…").into_owned()).into_any_element(),
            Load::Failed(e) => muted(e.clone()).text_color(tok::danger()).into_any_element(),
            Load::Done(bots) if bots.is_empty() => muted(t("No applications yet. Create one to get a bot account and its token.").into_owned()).into_any_element(),
            Load::Done(bots) => {
                let mut grid = hrow().flex_wrap().gap(px(12.));
                for bot in bots {
                    let s = self.state.read(cx);
                    let id = bot.id.clone();
                    let st = self.state.clone();
                    grid = grid.child(
                        hrow()
                            .id(SharedString::from(format!("developers-app-{id}")))
                            .w(px(300.))
                            .items_center()
                            .gap(px(12.))
                            .p(px(12.))
                            .rounded(px(14.))
                            .border_1()
                            .border_color(tok::card_border())
                            .bg(tok::box_bg())
                            .hover(|d| d.bg(tok::card_bg_hover()))
                            .cursor_pointer()
                            .on_click(move |_, _, cx| st.update(cx, |s, cx| s.navigate(Route::Developers { path: vec![id.clone()] }, cx)))
                            .child(avatar(s, bot, 40.))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .child(kit::auto_dir(&bot.name()).text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(tok::fg_primary()))
                                    .child(public_line(bot)),
                            ),
                    );
                }
                grid.into_any_element()
            }
        };
        v_flex()
            .gap(px(20.))
            .child(
                v_flex()
                    .gap(px(8.))
                    .child(kit::start(div()).text_size(px(24.)).font_weight(FontWeight::BOLD).text_color(tok::header_primary()).child(t("Build bots for Zrzur").into_owned()))
                    .child(muted(
                        t("An application is a bot account. Create one, register slash commands, and answer them with buttons, menus, forms and private replies.").into_owned(),
                    )),
            )
            .child(docs)
            .child(
                hrow()
                    .items_center()
                    .gap(px(12.))
                    .child(kit::start(div()).flex_1().text_size(px(18.)).font_weight(FontWeight(650.)).text_color(tok::header_primary()).child(t("My applications").into_owned()))
                    .child(new_app),
            )
            .child(list)
            .into_any_element()
    }

    // ------------------------------------------------------------- bot

    fn render_bot(&mut self, bot: Bot, tab: &str, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.open_bot.as_deref() != Some(bot.id.as_str()) {
            self.open(&bot, window, cx);
        }
        let st = self.state.clone();
        let back = hrow()
            .id("developers-back")
            .items_center()
            .gap(px(4.))
            .text_size(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(tok::fg_secondary())
            .hover(|d| d.text_color(tok::fg_primary()))
            .cursor_pointer()
            .on_click(move |_, _, cx| st.update(cx, |s, cx| s.navigate(Route::Developers { path: vec![] }, cx)))
            .child(kit::icon("caret-left", 16., tok::fg_secondary()))
            .child(t("My applications").into_owned());
        let s = self.state.read(cx);
        let header = hrow()
            .items_center()
            .gap(px(16.))
            .child(avatar(s, &bot, 48.))
            .child(
                v_flex()
                    .min_w_0()
                    .gap(px(2.))
                    .child(kit::auto_dir(&bot.name()).text_size(px(20.)).font_weight(FontWeight(650.)).text_color(tok::header_primary()))
                    .child(hrow().items_center().gap(px(6.)).child(public_line(&bot)).child(muted("·".into())).child(self.id_copy(&bot.id, cx))),
            );
        let mut tabs = hrow().gap(px(4.)).border_b_1().border_color(tok::border_subtle()).pb(px(6.));
        for id in TABS {
            let st = self.state.clone();
            let bot_id = bot.id.clone();
            tabs = tabs.child(super::list_tab(format!("developers-tab-{id}"), tab_label(id), tab == id).on_click(move |_, _, cx| {
                let path = vec![bot_id.clone(), id.to_owned()];
                st.update(cx, |s, cx| s.navigate(Route::Developers { path }, cx));
            }));
        }
        let body = match tab {
            "bot" => self.tab_access(&bot, cx),
            "commands" => self.command_editor.clone().map(|e| e.into_any_element()).unwrap_or_else(|| div().into_any_element()),
            "install" => self.tab_install(&bot, cx),
            "oauth2" => self.tab_oauth(&bot, cx),
            "verification" => self.verification.clone().map(|e| e.into_any_element()).unwrap_or_else(|| div().into_any_element()),
            "discover" => self.tab_on_web(&bot, tab, cx),
            _ => self.tab_general(&bot, cx),
        };
        let error = self.error.clone().map(|e| div().text_size(px(13.)).text_color(tok::danger()).child(e));
        v_flex().gap(px(20.)).child(div().child(back)).child(header).child(tabs).children(error).child(body).into_any_element()
    }

    /// `IdCopy`: the application ID, copied with a click.
    fn id_copy(&self, id: &str, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity().downgrade();
        let value = id.to_owned();
        let done = self.copied.as_deref() == Some("id");
        hrow()
            .id("developers-id")
            .items_center()
            .gap(px(4.))
            .cursor_pointer()
            .text_size(px(12.))
            .text_color(tok::fg_muted())
            .hover(|d| d.text_color(tok::fg_primary()))
            .tooltip(crate::ui::kit::tooltip::tooltip(t("Copy application ID").into_owned()))
            .on_click(move |_, _, cx| {
                let _ = this.update(cx, |v, cx| v.copy("id", value.clone(), cx));
            })
            .child(div().font_family("monospace").child(id.to_owned()))
            .child(Icon::new(if done { L::Check } else { L::Copy }).size(px(14.)))
            .into_any_element()
    }

    /// `CopyRow`: a value's name, the value, and a Copy button.
    fn copy_row(&self, key: &'static str, icon: L, title: String, value: String, hint: Option<String>, cx: &mut Context<Self>) -> Row {
        let p = crate::ui::colors(cx);
        let this = cx.entity().downgrade();
        let done = self.copied.as_deref() == Some(key);
        let v2 = value.clone();
        let label = if done { t("Copied") } else { t("Copy") }.into_owned();
        row(format!("developers-copy-{key}"), title)
            .icon(icon)
            .description_el(
                v_flex()
                    .child(div().font_family("monospace").text_size(px(13.)).text_color(tok::fg_secondary()).child(value))
                    .children(hint.map(|h| div().text_size(px(13.)).text_color(tok::fg_muted()).child(h))),
            )
            .control(parts::button(&p, SharedString::from(format!("developers-copy-btn-{key}")), label, Variant::Tonal).on_click(move |_, _, cx| {
                let _ = this.update(cx, |v, cx| v.copy(key, v2.clone(), cx));
            }))
    }

    /// `BotGeneral`: Account, Links, Danger zone.
    fn tab_general(&mut self, bot: &Bot, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let this = cx.entity().downgrade();
        let st = self.state.clone();
        let id = bot.id.clone();
        let public = bot.public();
        let creator = bot.bot.get("show_creator").and_then(Value::as_bool).unwrap_or(false);
        let t1 = this.clone();
        let t2 = this.clone();
        let account = section(t("Account").into_owned())
            .row(row("developers-username", t("Username").into_owned()).icon(L::AtSign).description(bot.handle()).navigational().on_click({
                let st = st.clone();
                let id = id.clone();
                move |window, cx| {
                    super::super::modals::bots::open_edit_bot_username(window, cx, &st, &id);
                }
            }))
            .row(
                row("developers-public", t("Public bot").into_owned())
                    .icon(L::Globe)
                    .description(t("Anyone can add it to their servers. When off, only you can.").into_owned())
                    .control(parts::toggle(&p, "developers-public-toggle", public, move |on, _, cx| {
                        let _ = t1.update(cx, |v, cx| v.edit(json!({ "public": on }), cx));
                    })),
            )
            .row(row("developers-creator", t("Show your name on the bot's page").into_owned()).icon(L::User).control(parts::toggle(
                &p,
                "developers-creator-toggle",
                creator,
                move |on, _, cx| {
                    let _ = t2.update(cx, |v, cx| v.edit(json!({ "show_creator": on }), cx));
                },
            )));

        // the links: changed ones are set, emptied ones removed (`linkChanges`)
        let labels = [t("Privacy policy"), t("Terms of service"), t("Website"), t("Support")];
        let helps = [
            t("What data the bot keeps, why and for how long."),
            t("The rules for using the bot."),
            t("A page or documentation about the bot."),
            t("Where people get help, e.g. a support server."),
        ];
        let values: Vec<String> = self.links.iter().map(|l| l.read(cx).value().to_string()).collect();
        let changed = values.iter().zip(self.saved_links.iter()).any(|(a, b)| a.trim() != b.trim());
        let problem = values.iter().any(|v| link_problem(v).is_some());
        let mut grid = hrow().flex_wrap().gap(px(16.));
        for (i, field) in self.links.iter().enumerate() {
            let err = link_problem(&values[i]);
            grid = grid.child(
                v_flex()
                    .w(px(300.))
                    .gap(px(4.))
                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(tok::fg_secondary()).child(labels[i].to_string()))
                    .child(Input::new(field))
                    .child(div().text_size(px(12.)).text_color(if err.is_some() { tok::danger() } else { tok::fg_muted() }).child(err.unwrap_or_else(|| helps[i].to_string()))),
            );
        }
        let saved = self.saved_links.clone();
        let save = parts::button(&p, "developers-links-save", t("Save changes").into_owned(), Variant::Filled)
            .when(!changed || problem || self.busy, |d| d.opacity(0.5))
            .on_click(move |_, _, cx| {
                if !changed || problem {
                    return;
                }
                let mut data = Map::new();
                let mut remove = vec![];
                for (i, (key, field)) in BOT_LINKS.iter().enumerate() {
                    let before = saved[i].trim();
                    let after = values[i].trim();
                    if before == after {
                        continue;
                    }
                    if after.is_empty() {
                        remove.push(Value::String((*field).to_owned()));
                    } else {
                        data.insert((*key).to_owned(), Value::String(after.to_owned()));
                    }
                }
                if !remove.is_empty() {
                    data.insert("remove".into(), Value::Array(remove));
                }
                let next: Vec<String> = values.iter().map(|v| v.trim().to_owned()).collect();
                let _ = this.update(cx, |v, cx| {
                    v.saved_links = next.clone();
                    v.edit(Value::Object(data.clone()), cx);
                });
            });
        let links = section(t("Links").into_owned())
            .description(
                t("Shown on the bot's page. You can change them at any time, also during and after verification. On a verified bot the team is told about changed links and may look again.")
                    .into_owned(),
            )
            .child(v_flex().p(px(16.)).gap(px(12.)).child(grid).when(problem, |d| d.child(div().text_size(px(13.)).text_color(tok::danger()).child(t("Check the links: each one starts with https://").into_owned()))).child(div().child(save)));

        let name = bot.name();
        let this2 = cx.entity().downgrade();
        let st2 = self.state.clone();
        let id2 = bot.id.clone();
        let danger = section(t("Danger zone").into_owned()).row(
            row("developers-delete", t("Delete bot").into_owned())
                .icon(L::Trash)
                .danger(true)
                .description(t("This can't be undone.").into_owned())
                .control(parts::button(&p, "developers-delete-btn", t("Delete").into_owned(), Variant::Danger).on_click(move |_, window, cx| {
                    let this = this2.clone();
                    let on_delete: super::super::modals::bots::OnDone = Rc::new(move |_window, cx| {
                        let _ = this.update(cx, |v, cx| {
                            v.open_bot = None;
                            v.load_bots(cx);
                            v.navigate(vec![], cx);
                        });
                    });
                    super::super::modals::bots::open_delete_bot(window, cx, &st2, &id2, &name, Some(on_delete));
                })),
        );
        v_flex().gap(px(24.)).child(account.render(&p)).child(links.render(&p)).child(danger.render(&p)).into_any_element()
    }

    /// `BotAccess`: the token and HTTP interactions.
    fn tab_access(&mut self, bot: &Bot, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let st = self.state.clone();
        let st2 = self.state.clone();
        let id = bot.id.clone();
        let id2 = bot.id.clone();
        let username = js(&bot.user, "username").unwrap_or("").to_owned();
        let connection = section(t("Connection").into_owned())
            .description(t("The token signs in as your bot. Never share it or show it on screen.").into_owned())
            .row(
                row("developers-token", t("Reset token").into_owned())
                    .icon(L::Key)
                    .description(t("Zrzur can't show it again. A new token stops the old one.").into_owned())
                    .control(parts::button(&p, "developers-token-reset", t("Reset").into_owned(), Variant::Tonal).on_click(move |_, window, cx| {
                        super::super::modals::bots::open_reset_bot_token(window, cx, &st, &id, &username);
                    })),
            )
            .row(
                row("developers-http", t("HTTP interactions").into_owned())
                    .icon(L::Webhook)
                    .description(t("Receive commands at your own address instead of the gateway.").into_owned())
                    .navigational()
                    .on_click(move |window, cx| {
                        super::super::modals::bots::open_interactions_endpoint(window, cx, &st2, &id2);
                    }),
            );
        // `PrivilegedIntents`
        v_flex().gap(px(24.)).child(connection.render(&p)).children(self.intents.clone()).into_any_element()
    }

    /// `Commands`: the list of the bot's global commands.
    fn tab_commands(&mut self, bot: &Bot, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let list = match &self.commands {
            Load::Done(l) => Some(l.clone()),
            _ => None,
        };
        let count = |kind: &str| list.as_ref().map(|l| l.iter().filter(|c| js(c, "type").unwrap_or("ChatInput") == kind).count()).unwrap_or(0);
        let head = muted(crate::ui::tf(
            "{0} of {1} slash commands · {2} menu commands",
            &[count("ChatInput").into(), CHAT_INPUT_LIMIT.into(), (count("User") + count("Message")).into()],
        ));
        let explain = hrow()
            .flex_wrap()
            .gap(px(6.))
            .child(muted(t("If your bot sends its list when it starts, that list replaces what you save here.").into_owned()))
            .child(doc_link("developers-docs-commands", t("How commands work").into_owned(), "/commands#register"));
        let body: AnyElement = match &self.commands {
            Load::Loading => muted(t("Loading…").into_owned()).into_any_element(),
            Load::Failed(e) => muted(e.clone()).text_color(tok::danger()).into_any_element(),
            Load::Done(l) if l.is_empty() => super::problem_box()
                .child(muted(t("No commands yet. Add one here, or let your bot register its list when it starts.").into_owned()))
                .into_any_element(),
            Load::Done(l) => {
                let mut rows = vec![];
                for c in l {
                    let cid = js(c, "_id").or_else(|| js(c, "id")).unwrap_or_default().to_owned();
                    let name = js(c, "name").unwrap_or_default().to_owned();
                    let kind = js(c, "type").unwrap_or("ChatInput");
                    let title = if kind == "ChatInput" { format!("/{name}") } else { name };
                    let this = cx.entity().downgrade();
                    let app = bot.id.clone();
                    rows.push(
                        row(SharedString::from(format!("developers-command-{cid}")), title)
                            .icon(if kind == "ChatInput" { L::Hash } else { L::List })
                            .description(js(c, "description").unwrap_or("").to_owned())
                            .control(parts::icon_button(&p, SharedString::from(format!("developers-command-del-{cid}")), L::Trash, t("Remove").into_owned(), Variant::Text).on_click(
                                move |_, _, cx| {
                                    let path = format!("/applications/{}/commands/{}", seg(&app), seg(&cid));
                                    let _ = this.update(cx, |v, cx| {
                                        kit::load(&v.state, cx, move |api| async move { api.delete(&path).await }, |this: &mut Self, r, cx| {
                                            if let Err(e) = r {
                                                this.error = Some(e);
                                            }
                                            this.load_commands(cx);
                                        });
                                    });
                                },
                            )),
                    );
                }
                untitled().rows(rows).render(&p)
            }
        };
        v_flex().gap(px(12.)).child(head).child(explain).child(body).into_any_element()
    }

    /// `Install`: add to a server now, or the invite link.
    fn tab_install(&mut self, bot: &Bot, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let st = self.state.clone();
        let id = bot.id.clone();
        let link = format!("{}/b/{}?permissions={DEFAULT_PERMISSIONS}", super::super::modals::invite_origin().trim_end_matches('/'), seg(&bot.id));
        let add = untitled().row(
            row("developers-add", t("Add to a server").into_owned())
                .icon(L::UserPlus)
                .description(t("Choose one of your servers.").into_owned())
                .navigational()
                .on_click(move |window, cx| {
                    super::super::modals::bots::open_add_bot(window, cx, &st, &id, Some(DEFAULT_PERMISSIONS));
                }),
        );
        let invite = section(t("Invite link").into_owned())
            .description(t("Whoever opens it picks a server, and the bot joins with these permissions.").into_owned())
            .row(self.copy_row("invite", L::Link, t("Link").into_owned(), link, None, cx));
        v_flex().gap(px(24.)).child(add.render(&p)).child(invite.render(&p)).into_any_element()
    }

    /// `OAuth2`: the secret, where people come back to, the sign-in link.
    fn tab_oauth(&mut self, bot: &Bot, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let has_secret = matches!(&self.oauth, Load::Done(v) if v.get("has_secret").and_then(Value::as_bool) == Some(true));
        let saved: Vec<String> = match &self.oauth {
            Load::Done(v) => v.get("redirect_uris").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect()).unwrap_or_default(),
            _ => vec![],
        };
        let typed: Vec<String> = self.redirects.read(cx).value().lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect();
        let intro = hrow()
            .flex_wrap()
            .gap(px(6.))
            .child(muted(t("Let people sign in to your app with Zrzur. The client ID is the application ID above.").into_owned()))
            .child(doc_link("developers-docs-oauth", t("How OAuth2 sign-in works").into_owned(), "/oauth2"));

        let secret_row = match self.secret.clone() {
            Some(secret) => self.copy_row("secret", L::Key, t("Client secret").into_owned(), secret, Some(t("Copy it now. It won't be shown again.").into_owned()), cx),
            None => {
                let this = cx.entity().downgrade();
                let st = self.state.clone();
                let app = bot.id.clone();
                row("developers-secret", t("Client secret").into_owned())
                    .icon(L::Key)
                    .description(if has_secret { t("A new secret stops the old one at once.") } else { t("None yet. Without one, your app must use PKCE.") }.into_owned())
                    .control(
                        parts::button(&p, "developers-secret-btn", if has_secret { t("Reset secret") } else { t("Create secret") }.into_owned(), Variant::Tonal).on_click(
                            move |_, window, cx| {
                                let this = this.clone();
                                let st2 = st.clone();
                                let app = app.clone();
                                super::super::modals::account::open_mfa_flow(window, cx, &st, move |ticket, _window, cx| {
                                    let Some(ticket) = ticket else { return };
                                    let path = format!("/applications/{}/oauth/secret", seg(&app));
                                    let _ = this.update(cx, |v, cx| {
                                        let extra = Extra { mfa_ticket: Some(ticket), ..Extra::default() };
                                        let _ = &st2;
                                        kit::load(&v.state, cx, move |api| async move { api.request::<Value>(Method::POST, &path, None, &extra).await }, |this: &mut Self, r, cx| {
                                            match r {
                                                Ok(v) => {
                                                    // the secret is shown once and never logged
                                                    this.secret = js(&v, "client_secret").map(str::to_owned);
                                                    if let Load::Done(o) = &mut this.oauth {
                                                        o["has_secret"] = json!(true);
                                                    }
                                                }
                                                Err(e) => this.error = Some(e),
                                            }
                                            cx.notify();
                                        });
                                    });
                                });
                            },
                        ),
                    )
            }
        };

        let this = cx.entity().downgrade();
        let app = bot.id.clone();
        let dirty = typed != saved;
        let list = typed.clone();
        let save = parts::button(&p, "developers-redirects-save", t("Save").into_owned(), Variant::Filled)
            .when(!dirty || self.busy, |d| d.opacity(0.5))
            .on_click(move |_, _, cx| {
                if !dirty {
                    return;
                }
                let path = format!("/applications/{}/oauth", seg(&app));
                let body = json!({ "redirect_uris": list.clone() });
                let _ = this.update(cx, |v, cx| {
                    v.busy = true;
                    kit::load(&v.state, cx, move |api| async move { api.request::<Value>(Method::PATCH, &path, Some(body), &Extra::default()).await }, |this: &mut Self, r, cx| {
                        this.busy = false;
                        match r {
                            Ok(v) => {
                                this.oauth = Load::Done(v);
                                this.reset_redirects_later(cx);
                            }
                            Err(e) => this.error = Some(e),
                        }
                        cx.notify();
                    });
                });
            });
        let redirects = section(t("Redirects").into_owned())
            .description(t("Where people return after signing in. One per line: https, or http://localhost while you test.").into_owned())
            .child(
                v_flex()
                    .p(px(16.))
                    .gap(px(8.))
                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(tok::fg_secondary()).child(t("Redirect URIs").into_owned()))
                    .child(Textarea::new(&self.redirects))
                    .child(div().child(save)),
            );

        // `SignInLink`
        let mut ticks = hrow().flex_wrap().gap(px(8.));
        for scope in SCOPES {
            let on = self.scopes.contains(&scope);
            let this = cx.entity().downgrade();
            ticks = ticks.child(
                hrow()
                    .id(SharedString::from(format!("developers-scope-{scope}")))
                    .items_center()
                    .gap(px(6.))
                    .h(px(28.))
                    .px(px(10.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .border_1()
                    .border_color(if on { tok::accent() } else { tok::border_subtle() })
                    .when(on, |d| d.bg(tok::accent().opacity(0.14)))
                    .on_click(move |_, _, cx| {
                        let _ = this.update(cx, |v, cx| {
                            // the ticked scopes keep the order of SCOPES
                            let mut next: Vec<&'static str> = SCOPES.iter().copied().filter(|s| if *s == scope { !on } else { v.scopes.contains(s) }).collect();
                            next.dedup();
                            v.scopes = next;
                            cx.notify();
                        });
                    })
                    .child(Icon::new(if on { L::SquareCheck } else { L::Square }).size(px(14.)).text_color(if on { tok::accent() } else { tok::fg_muted() }))
                    .child(div().font_family("monospace").text_size(px(13.)).text_color(tok::fg_primary()).child(scope)),
            );
        }
        let link_row = if !saved.is_empty() && !self.scopes.is_empty() {
            let mut query = vec![
                format!("client_id={}", bot.id),
                format!("redirect_uri={}", super::video::q(&saved[0])),
                "response_type=code".to_owned(),
                format!("scope={}", super::video::q(&self.scopes.join(" "))),
            ];
            if self.scopes.contains(&"bot.install") {
                query.push(format!("permissions={DEFAULT_PERMISSIONS}"));
            }
            query.extend(["state={state}".to_owned(), "code_challenge={code_challenge}".to_owned(), "code_challenge_method=S256".to_owned()]);
            let url = format!("{}/oauth2/authorize?{}", super::super::modals::app_origin(), query.join("&"));
            self.copy_row("signin", L::Link, t("Link").into_owned(), url, None, cx)
        } else {
            row("developers-signin-none", t("Add a redirect to get the link.").into_owned()).icon(L::Link)
        };
        let signin = section(t("Sign-in link").into_owned())
            .description(t("Your app adds a new state and code challenge for every sign-in, so the link doesn't work opened as it is.").into_owned())
            .child(v_flex().p(px(16.)).child(ticks))
            .row(link_row);

        v_flex()
            .gap(px(24.))
            .child(intro)
            .child(untitled().row(secret_row).render(&p))
            .child(redirects.render(&p))
            .child(signin.render(&p))
            .into_any_element()
    }

    /// Verification and Discover: the web app's page, in the browser.
    fn tab_on_web(&mut self, bot: &Bot, tab: &str, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let url = format!("{}/developers/{}/{}", super::super::modals::app_origin(), seg(&bot.id), tab);
        let on_web = super::problem_box()
            .child(parts::icon_button(&p, "developers-on-web", L::SquareArrowOutUpRight, t("Open in your browser").into_owned(), Variant::Tonal).on_click(move |_, window, cx| {
                crate::ui::interactions::open_link(&url, window, cx);
            }));
        // `Discoverable`'s `PromoteCta` for a listed bot (`promote_bot`)
        let listed = bot.bot.get("discoverable").and_then(Value::as_bool).unwrap_or(false);
        if tab != "discover" || !listed {
            return on_web.into_any_element();
        }
        super::super::modals::plus::ensure(&self.state, cx);
        if !super::super::modals::plus::billing_available(cx) {
            return on_web.into_any_element();
        }
        let target = super::super::modals::promote::PromoteTarget {
            bot: true,
            id: bot.id.clone(),
            name: bot.name(),
            icon: bot.user.get("avatar").filter(|a| !a.is_null()).and_then(|a| kit::file_url_of(self.state.read(cx), a, "avatars")),
        };
        let st = self.state.clone();
        let cta = super::promote_cta(move |window, cx| {
            super::super::modals::promote::open_promote(window, cx, &st, target.clone());
        });
        v_flex().w_full().gap(px(16.)).child(on_web).child(cta).into_any_element()
    }
}

/// `Muted`
fn muted(text: String) -> gpui::Div {
    kit::start(div()).text_size(px(14.)).line_height(px(20.)).text_color(tok::fg_secondary()).child(text)
}

/// `DocsLink`: a page of the docs, in the browser.
fn doc_link(id: &'static str, label: String, rest: &'static str) -> impl IntoElement {
    div()
        .id(id)
        .text_size(px(14.))
        .text_color(tok::accent_text())
        .cursor_pointer()
        .hover(|d| d.underline())
        .on_click(move |_, window, cx| open_docs(rest, window, cx))
        .child(label)
}

/// "Public application" / "Private application", and "Verified".
fn public_line(bot: &Bot) -> impl IntoElement {
    hrow()
        .items_center()
        .gap(px(8.))
        .text_size(px(13.))
        .text_color(tok::fg_secondary())
        .child(if bot.public() { t("Public application") } else { t("Private application") }.into_owned())
        .when(bot.verified(), |d| {
            d.child(
                hrow()
                    .items_center()
                    .gap(px(4.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tok::success())
                    .child(kit::icon("seal-check", 14., tok::success()))
                    .child(t("Verified").into_owned()),
            )
        })
}

/// `Avatar` of a bot: its picture, or its initials on a circle.
fn avatar(s: &AppState, bot: &Bot, size: f32) -> AnyElement {
    let url = bot.user.get("avatar").filter(|a| !a.is_null()).and_then(|a| kit::file_url_of(s, a, "avatars"));
    match url {
        Some(u) => img(SharedString::from(u)).size(px(size)).flex_none().rounded_full().into_any_element(),
        None => div()
            .size(px(size))
            .flex_none()
            .rounded_full()
            .bg(tok::bg_raised())
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(size * 0.4))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(tok::fg_primary())
            .child(bot.name().chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default())
            .into_any_element(),
    }
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(values) = self.pending_links.take() {
            for (f, v) in self.links.clone().iter().zip(values.iter()) {
                f.update(cx, |s, cx| s.set_value(v.clone(), window, cx));
            }
        }
        if let Some(text) = self.pending_redirects.take() {
            self.redirects.update(cx, |s, cx| s.set_value(text, window, cx));
        }
        let path = match &self.state.read(cx).route {
            Route::Developers { path } => path.clone(),
            _ => vec![],
        };
        if !self.asked {
            self.load_bots(cx);
        }
        if path.first().map(String::as_str) == Some("docs") {
            // `DocsPortal`: the documentation, inside the app
            let st = self.state.clone();
            let docs = self.docs.get_or_insert_with(|| cx.new(|cx| docs::DocsPortal::new(st, window, cx))).clone();
            return docs.into_any_element();
        }
        let body: AnyElement = {
            let selected = path.first().and_then(|id| match &self.bots {
                Load::Done(b) => b.iter().find(|b| &b.id == id).cloned(),
                _ => None,
            });
            match (selected, &self.bots) {
                (Some(bot), _) => {
                    // old links to removed tabs open the overview
                    let tab = path.get(1).map(String::as_str).filter(|t| TABS.contains(t)).unwrap_or("overview").to_owned();
                    self.render_bot(bot, &tab, window, cx)
                }
                (None, Load::Loading) => muted(t("Loading…").into_owned()).into_any_element(),
                _ => self.render_home(cx),
            }
        };
        let header = hrow()
            .flex_none()
            .h(px(56.))
            .px(px(20.))
            .gap(px(10.))
            .items_center()
            .bg(tok::bg_page())
            .border_b_1()
            .border_color(tok::border_subtle())
            .child(kit::icon("code", 22., tok::icon_muted()))
            .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).text_color(tok::header_primary()).child(t("Developer Portal").into_owned()));
        super::page().child(header).child(super::body("developers-body", body)).into_any_element()
    }
}
