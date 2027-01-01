//! (lane pages) The Developer Portal, ported from `src/interface/Developers.tsx`
//! and the bot tabs of `components/app/interface/settings/user/bots/ViewBot.tsx`.
//!
//! | web                                    | here                              |
//! |----------------------------------------|-----------------------------------|
//! | `Developers` (intro, docs card, My applications, app cards, bot header, tabs) | [`Page::render`], `render_home`, `render_bot` |
//! | `IdCopy`, `CopyRow`, `PermissionPicker` | `id_copy`, `copy_row`, `permission_picker` |
//! | `BotGeneral` + `UserProfileEditor` (preview) | `developers/general.rs`, Danger zone in `tab_general` |
//! | `BotAccess` (Connection, created token) | `tab_access`                     |
//! | `PrivilegedIntents`                    | `developers/intents.rs`           |
//! | `Commands` + `CommandManager`          | `developers/commands.rs`          |
//! | `Install`                              | `tab_install`                     |
//! | `OAuth2`, `SignInLink`                 | `tab_oauth`                       |
//! | `BotVerificationTab`, `OfficialServer` | `developers/verification.rs`, `developers/official.rs` |
//! | `Discoverable` (a bot)                 | `developers/discover.rs`          |
//! | `DocsPortal` (`/developers/docs/*`)    | `developers/docs.rs`, `developers/docs/*` |
//!
//! Routes: `GET /bots/@me`, `GET|PATCH /bots/:id`, `PATCH /users/:id`,
//! `GET|PATCH /applications/:id/oauth`, `POST /applications/:id/oauth/secret`
//! (MFA ticket), and the tabs' own. The dialogs (new application, username,
//! delete, token, HTTP interactions, add to a server, confirm identity) are
//! `modals::bots` / `modals::account`.

pub mod commands;
pub mod discover;
pub mod docs;
pub mod general;
pub mod intents;
pub mod verification;

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use std::rc::Rc;

use gpui::{
    AnyElement, AppContext, ClipboardItem, Context, Entity, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window,
    div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon,
    input::{InputEvent, TextareaState},
    v_flex,
};
use gpui_kit_assets::IconName as L;

use serde_json::{Value, json};
use zrzur_core::api::seg;
use zrzur_i18n::t;

use super::super::home_kit::{self as kit, hrow, js, tok};
use super::super::settings::parts::{self, Row, Variant, row, section, untitled};
use crate::state::{AppState, Route};

const TABS: [&str; 8] = [
    "overview",
    "bot",
    "commands",
    "activity",
    "install",
    "oauth2",
    "verification",
    "discover",
];
const SCOPES: [&str; 4] = [
    "identify",
    "servers.read",
    "applications.commands",
    "bot.install",
];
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
/// `usePermissionNames` (`src/interface/OAuth.tsx`)
const PERMISSION_NAMES: [(i64, &str); 20] = [
    (1 << 0, "Manage channels"),
    (1 << 1, "Manage server"),
    (1 << 2, "Manage permissions"),
    (1 << 3, "Manage roles"),
    (1 << 6, "Kick members"),
    (1 << 7, "Ban members"),
    (1 << 8, "Time out members"),
    (1 << 9, "Assign roles"),
    (1 << 11, "Manage nicknames"),
    (1 << 20, "View channels"),
    (1 << 21, "Read message history"),
    (1 << 22, "Send messages"),
    (1 << 23, "Manage messages"),
    (1 << 24, "Manage webhooks"),
    (1 << 26, "Send embeds"),
    (1 << 27, "Upload files"),
    (1 << 29, "React"),
    (1 << 30, "Connect to voice"),
    (1 << 31, "Speak"),
    (1 << 37, "Mention everyone"),
];

/// `getBotLink`: the invite origin's `/b/:id`, with the permissions asked for.
fn bot_link(id: &str, permissions: i64) -> String {
    let query = if permissions > 0 && permissions < (1i64 << 53) {
        format!("?permissions={permissions}")
    } else {
        String::new()
    };
    format!(
        "{}/b/{}{query}",
        super::super::modals::invite_origin().trim_end_matches('/'),
        seg(id)
    )
}

fn tab_label(id: &str) -> String {
    match id {
        "bot" => t("Bot"),
        "commands" => t("Commands"),
        "activity" => t("Activity"),
        "install" => t("Install"),
        "oauth2" => t("OAuth2"),
        "verification" => t("Verification"),
        "discover" => t("Discover"),
        _ => t("General"),
    }
    .into_owned()
}

/// `docsLinkFromApp`: the documentation lives inside the app
/// (`docs::DocsPortal`); `rest` is `/page#anchor`.
pub fn open_docs(state: &Entity<AppState>, rest: &str, cx: &mut gpui::App) {
    let mut path = vec!["docs".to_owned()];
    path.extend(
        rest.trim_start_matches('/')
            .split('/')
            .filter(|p| !p.is_empty())
            .map(str::to_owned),
    );
    state.update(cx, |s, cx| s.navigate(Route::Developers { path }, cx));
}

/// `linkProblem`
fn link_problem(value: &str) -> Option<String> {
    let text = value.trim();
    if text.is_empty() {
        return None;
    }
    if text.chars().count() > LINK_MAX {
        return Some(zrzur_i18n::t_args(
            "At most {LINK_MAX} characters.",
            &[("LINK_MAX", LINK_MAX.into())],
        ));
    }
    let ok = url::Url::parse(text).is_ok_and(|u| u.scheme() == "https" && u.host_str().is_some());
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
        js(&self.user, "display_name")
            .or_else(|| js(&self.user, "username"))
            .unwrap_or("?")
            .to_owned()
    }
    fn public(&self) -> bool {
        self.bot
            .get("public")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }
    /// `isVerified`: `BotFlags.Verified = 1`
    fn verified(&self) -> bool {
        self.bot.get("flags").and_then(Value::as_i64).unwrap_or(0) & 1 != 0
    }
}

/// `Developers` (`/developers/:bot?/:tab?`).
pub struct Page {
    state: Entity<AppState>,
    bots: Load<Vec<Bot>>,
    asked: bool,
    /// the bot whose tabs are built (its forms are rebuilt for each bot)
    open_bot: Option<String>,
    /// the General tab saved: Verification and Discover read the bot again
    /// (the web reads the live bot from the client store)
    stale_tabs: bool,
    redirects: Entity<TextareaState>,
    /// the redirects were edited (`uris() !== undefined`)
    redirects_typed: bool,
    /// Field values waiting for the next render (setting a value needs a window).
    pending_redirects: Option<String>,
    oauth: Load<Value>,
    oauth_error: Option<String>,
    /// said beside the secret, not under the redirects
    secret_error: Option<String>,
    secret: Option<String>,
    /// the tab on screen (a tab that opens reads the bot again)
    open_tab: String,
    scopes: Vec<&'static str>,
    /// `Install`'s and `SignInLink`'s permission ticks
    install_permissions: i64,
    signin_permissions: i64,
    /// `SignInLink`: the chosen redirect when there are several
    signin_redirect: Option<String>,
    /// the token handed back when a bot was made (`takeCreatedToken`): it
    /// moves into the Bot tab the first time that tab opens
    created_token: Option<(String, String)>,
    access_token: Option<String>,
    general: Option<Entity<general::GeneralTab>>,
    discover: Option<Entity<discover::DiscoverTab>>,
    copied: Option<String>,
    error: Option<String>,
    busy: bool,
    /// the docs portal, made the first time a docs page opens
    docs: Option<Entity<docs::DocsPortal>>,
    /// the open bot's own tabs (rebuilt for each bot)
    verification: Option<Entity<verification::VerificationTab>>,
    intents: Option<Entity<intents::IntentsPanel>>,
    command_editor: Option<Entity<commands::CommandsTab>>,
    /// made when its tab opens, only where the host offers activities
    activity: Option<Entity<crate::ui::room_apps::tab::ActivityTab>>,
    setting_redirects: bool,
    /// (debug) the next redirects set counts as typed
    typed_next: bool,
}

impl Page {
    /// Something typed and not saved, or a new bot's token not seen yet.
    /// Else the page is let go of: it reads everything again next time, and
    /// a token or secret shown once does not wait in it.
    pub fn has_unsaved(&self, cx: &gpui::App) -> bool {
        self.open_bot.is_some()
            && (self.redirects_typed
                || self.created_token.is_some()
                || self.general.as_ref().is_some_and(|g| g.read(cx).dirty(cx))
                || self
                    .discover
                    .as_ref()
                    .is_some_and(|d| d.read(cx).has_unsaved())
                || self
                    .verification
                    .as_ref()
                    .is_some_and(|v| v.read(cx).has_unsaved(cx))
                || self
                    .command_editor
                    .as_ref()
                    .is_some_and(|c| c.read(cx).has_unsaved(cx)))
    }

    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        // debug: `dev-new-app` presses New application (its `onCreate` keeps the token)
        cx.subscribe_in(
            &state,
            window,
            |this: &mut Self, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev
                    && cmd.name == "dev-new-app"
                {
                    this.new_application(window, cx);
                }
            },
        )
        .detach();
        let redirects = cx.new(|cx| TextareaState::new(window, cx).rows(4));
        cx.subscribe_in(
            &redirects,
            window,
            |this: &mut Self, _, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::Change) {
                    // a value set from the server is not an edit
                    if this.pending_redirects.is_none() && !this.setting_redirects {
                        this.redirects_typed = true;
                        this.oauth_error = None;
                    }
                    cx.notify();
                }
            },
        )
        .detach();
        Self {
            state,
            bots: Load::Loading,
            asked: false,
            open_bot: None,
            stale_tabs: false,
            redirects,
            redirects_typed: false,
            setting_redirects: false,
            typed_next: false,
            pending_redirects: None,
            oauth: Load::Loading,
            oauth_error: None,
            secret_error: None,
            secret: None,
            open_tab: String::new(),
            scopes: vec!["identify"],
            install_permissions: DEFAULT_PERMISSIONS,
            signin_permissions: DEFAULT_PERMISSIONS,
            signin_redirect: None,
            created_token: None,
            access_token: None,
            general: None,
            discover: None,
            copied: None,
            error: None,
            busy: false,
            docs: None,
            verification: None,
            intents: None,
            command_editor: None,
            activity: None,
        }
    }

    /// `developers [bot] [tab]`, `developers docs`
    /// `dev-perm install|signin <bit>`, `dev-scope <scope>`,
    /// `dev-redirects <a|b|c>` (lines split at `|`), `dev-redirects-save`,
    /// `dev-signin-redirect <uri>`, `dev-copy <key>`
    pub fn dev(&mut self, name: &str, arg: &str, cx: &mut Context<Self>) -> bool {
        match name {
            "developers" => {
                let mut path: Vec<String> = arg.split_whitespace().map(str::to_owned).collect();
                // `first`: whichever bot comes first
                if let (Some("first"), Load::Done(bots)) =
                    (path.first().map(String::as_str), &self.bots)
                    && let Some(b) = bots.first()
                {
                    path[0] = b.id.clone();
                }
                self.state
                    .update(cx, |s, cx| s.navigate(Route::Developers { path }, cx));
            }
            "dev-perm" => {
                let (which, bit) = arg.split_once(' ').unwrap_or(("install", arg));
                let bit: i64 = bit.trim().parse().unwrap_or(0);
                if which == "signin" {
                    self.signin_permissions ^= bit;
                } else {
                    self.install_permissions ^= bit;
                }
            }
            "dev-scope" => {
                if let Some(scope) = SCOPES.iter().copied().find(|s| *s == arg.trim()) {
                    self.scopes = if self.scopes.contains(&scope) {
                        self.scopes
                            .iter()
                            .copied()
                            .filter(|s| *s != scope)
                            .collect()
                    } else {
                        SCOPES
                            .iter()
                            .copied()
                            .filter(|s| *s == scope || self.scopes.contains(s))
                            .collect()
                    };
                }
            }
            "dev-redirects" => {
                self.pending_redirects =
                    Some(arg.split('|').map(str::trim).collect::<Vec<_>>().join("\n"));
                self.typed_next = true;
            }
            "dev-redirects-save" => self.save_redirects(cx),
            "dev-signin-redirect" => self.signin_redirect = Some(arg.trim().to_owned()),
            _ => return false,
        }
        cx.notify();
        true
    }

    fn navigate(&self, path: Vec<String>, cx: &mut gpui::App) {
        self.state
            .update(cx, |s, cx| s.navigate(Route::Developers { path }, cx));
    }

    /// `client().bots.fetchOwned()`
    fn load_bots(&mut self, cx: &mut Context<Self>) {
        self.asked = true;
        kit::load(
            &self.state,
            cx,
            |api| async move { api.discover_own_bots().await },
            |this: &mut Self, r, cx| {
                this.stale_tabs = this.open_bot.is_some() && r.is_ok();
                this.bots = match r {
                    Ok(v) => {
                        let users = v
                            .get("users")
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default();
                        let list = v
                            .get("bots")
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default();
                        Load::Done(
                            list.into_iter()
                                .map(|bot| {
                                    let id = js(&bot, "_id").unwrap_or_default().to_owned();
                                    let user = users
                                        .iter()
                                        .find(|u| js(u, "_id") == Some(id.as_str()))
                                        .cloned()
                                        .unwrap_or(Value::Null);
                                    Bot { id, bot, user }
                                })
                                .collect(),
                        )
                    }
                    // a failed refresh keeps the list and the open bot
                    Err(_) if matches!(this.bots, Load::Done(_)) => return,
                    Err(e) => Load::Failed(e),
                };
                cx.notify();
            },
        );
    }

    /// A bot opens: its record (links), commands and sign-in settings.
    fn open(&mut self, b: &Bot, window: &mut Window, cx: &mut Context<Self>) {
        let id = b.id.as_str();
        self.open_bot = Some(id.to_owned());
        let st = self.state.clone();
        let (bid, bv, uv) = (b.id.clone(), b.bot.clone(), b.user.clone());
        self.verification = Some(cx.new(|cx| {
            verification::VerificationTab::new(st.clone(), bid.clone(), bv, uv, window, cx)
        }));
        self.intents =
            Some(cx.new(|cx| intents::IntentsPanel::new(st.clone(), bid.clone(), window, cx)));
        self.command_editor =
            Some(cx.new(|cx| commands::CommandsTab::new(st.clone(), bid.clone(), window, cx)));
        let this = cx.entity().downgrade();
        let on_saved: general::OnSaved = Rc::new(move |cx| {
            let _ = this.update(cx, |v, cx| v.load_bots(cx));
        });
        let (bv, uv) = (b.bot.clone(), b.user.clone());
        self.general = Some(cx.new(|cx| {
            general::GeneralTab::new(st.clone(), bid.clone(), bv, uv, on_saved, window, cx)
        }));
        let (bv, uv) = (b.bot.clone(), b.user.clone());
        self.discover = Some(cx.new(|cx| discover::DiscoverTab::new(st, bid, bv, uv, window, cx)));
        self.activity = None;
        self.secret = None;
        self.error = None;
        self.oauth_error = None;
        self.secret_error = None;
        self.redirects_typed = false;
        self.busy = false;
        self.copied = None;
        self.scopes = vec!["identify"];
        self.install_permissions = DEFAULT_PERMISSIONS;
        self.signin_permissions = DEFAULT_PERMISSIONS;
        self.signin_redirect = None;
        self.access_token = None;
        self.load_oauth(cx);
    }

    /// The bot's sign-in settings. Until they are here nothing of them can
    /// be changed: saving would replace redirects nobody has seen.
    fn load_oauth(&mut self, cx: &mut Context<Self>) {
        let Some(app) = self.open_bot.clone() else {
            return;
        };
        self.oauth = Load::Loading;
        cx.notify();
        let asked = app.clone();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.app_oauth(&app).await },
            move |this: &mut Self, r, cx| {
                // the answer for a bot that was left
                if this.open_bot.as_deref() != Some(asked.as_str()) {
                    return;
                }
                this.oauth = match r {
                    Ok(v) => Load::Done(v),
                    Err(e) => Load::Failed(e),
                };
                this.reset_redirects_later(cx);
                cx.notify();
            },
        );
    }

    fn reset_redirects_later(&mut self, cx: &mut Context<Self>) {
        let text = match &self.oauth {
            Load::Done(v) => v
                .get("redirect_uris")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_default(),
            _ => String::new(),
        };
        self.pending_redirects = Some(text);
        self.redirects_typed = false;
        cx.notify();
    }

    /// New application: `create_bot`, then the new bot opens (`onCreate`);
    /// the token it carries waits for the Bot tab (`takeCreatedToken`).
    fn new_application(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        let on_create: super::super::modals::bots::OnCreate =
            Rc::new(move |bot: Value, _window, cx| {
                let id = js(&bot, "_id").unwrap_or_default().to_owned();
                let token = js(&bot, "token")
                    .filter(|t| !t.is_empty())
                    .map(str::to_owned);
                let _ = this.update(cx, |v, cx| {
                    v.created_token = token.map(|t| (id.clone(), t));
                    v.load_bots(cx);
                    v.navigate(vec![id], cx);
                });
            });
        super::super::modals::bots::open_create_bot(window, cx, &self.state, Some(on_create));
    }

    /// `OAuth2.save`: the typed lines, trimmed, empty ones dropped.
    fn save_redirects(&mut self, cx: &mut Context<Self>) {
        let Some(app) = self.open_bot.clone() else {
            return;
        };
        if !self.redirects_typed || self.busy || !matches!(self.oauth, Load::Done(_)) {
            return;
        }
        let list: Vec<String> = self
            .redirects
            .read(cx)
            .value()
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect();
        if let Some(problem) = redirects_problem(&list) {
            self.oauth_error = Some(problem);
            cx.notify();
            return;
        }
        let asked = app.clone();
        let body = json!({ "redirect_uris": list });
        self.busy = true;
        self.oauth_error = None;
        cx.notify();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.edit_app_oauth(&app, body).await },
            move |this: &mut Self, r, cx| {
                if this.open_bot.as_deref() != Some(asked.as_str()) {
                    return;
                }
                this.busy = false;
                match r {
                    Ok(v) => {
                        this.oauth = Load::Done(v);
                        this.reset_redirects_later(cx);
                    }
                    Err(e) => this.oauth_error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn copy(&mut self, key: &str, value: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(value));
        self.copied = Some(key.to_owned());
        cx.notify();
        let key = key.to_owned();
        cx.spawn(
            async move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(1500))
                    .await;
                let _ = this.update(cx, |v, cx| {
                    if v.copied.as_deref() == Some(key.as_str()) {
                        v.copied = None;
                        cx.notify();
                    }
                });
            },
        )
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
            .min_h(px(72.))
            .rounded(px(12.))
            .border_1()
            .border_color(tok::border_subtle())
            .bg(p.card)
            .hover(|d| d.bg(tok::card_bg_hover()))
            .cursor_pointer()
            .on_click({
                let st = self.state.clone();
                move |_, _, cx| open_docs(&st, "", cx)
            })
            .child(kit::icon("books", 24., tok::accent_text()))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        kit::start(div())
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tok::fg_primary())
                            .child(t("Documentation").into_owned()),
                    )
                    .child(muted(
                        t("Guides, tutorials and the full Bot API reference.").into_owned(),
                    )),
            )
            // direction icons turn in right-to-left
            .child(kit::icon(
                if crate::ui::is_rtl() {
                    "caret-left"
                } else {
                    "caret-right"
                },
                16.,
                tok::fg_muted(),
            ));
        let new_app = parts::icon_button(
            &p,
            "developers-new",
            L::Plus,
            t("New application").into_owned(),
            Variant::Filled,
        )
        .on_click(move |_, window, cx| {
            let _ = this.update(cx, |v, cx| v.new_application(window, cx));
        });
        let _ = &st;
        let list: AnyElement = match &self.bots {
            Load::Loading => muted(t("Loading…").into_owned()).into_any_element(),
            Load::Failed(e) => {
                let this = cx.entity().downgrade();
                untitled()
                    .row(retry_row(&p, "developers-list", e.clone(), move |cx| {
                        let _ = this.update(cx, |v, cx| {
                            v.bots = Load::Loading;
                            v.load_bots(cx);
                            cx.notify();
                        });
                    }))
                    .render(&p)
                    .into_any_element()
            }
            Load::Done(bots) if bots.is_empty() => muted(
                t("No applications yet. Create one to get a bot account and its token.")
                    .into_owned(),
            )
            .into_any_element(),
            Load::Done(bots) => {
                // `AppGrid`: repeat(auto-fill, minmax(240px, 1fr))
                let mut grid = hrow().flex_wrap().gap(px(12.));
                for bot in bots {
                    let s = self.state.read(cx);
                    let id = bot.id.clone();
                    let st = self.state.clone();
                    grid = grid.child(
                        hrow()
                            .id(SharedString::from(format!("developers-app-{id}")))
                            // three columns of the 960 page
                            .map(|d| {
                                if crate::ui::screens::phone() {
                                    d.w_full()
                                } else {
                                    d.w(px(312.))
                                }
                            })
                            .min_h(px(72.))
                            .items_center()
                            .gap(px(12.))
                            .p(px(16.))
                            .rounded(px(12.))
                            .border_1()
                            .border_color(tok::border_subtle())
                            .bg(p.card)
                            .hover(|d| d.bg(tok::card_bg_hover()))
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                st.update(cx, |s, cx| {
                                    s.navigate(
                                        Route::Developers {
                                            path: vec![id.clone()],
                                        },
                                        cx,
                                    )
                                })
                            })
                            .child(avatar(s, bot, 40., &p))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(px(2.))
                                    .child(
                                        kit::auto_dir(&bot.name())
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(tok::fg_primary()),
                                    )
                                    .child(public_line(bot)),
                            ),
                    );
                }
                grid.into_any_element()
            }
        };
        v_flex()
            .gap(px(16.))
            .child(
                v_flex()
                    .gap(px(8.))
                    .child(kit::start(div()).text_size(px(24.)).font_weight(FontWeight::BOLD).text_color(tok::fg_primary()).child(t("Build bots for Zrzur").into_owned()))
                    .child(secondary(
                        t("An application is a bot account. Create one, register slash commands, and answer them with buttons, menus, forms and private replies.").into_owned(),
                    ))
                    .child(secondary(t("It can also open a game or a tool in voice rooms.").into_owned())),
            )
            .child(docs)
            .child(
                hrow()
                    .mt(px(8.))
                    .items_center()
                    .gap(px(12.))
                    .child(kit::start(div()).flex_1().min_w_0().text_size(px(if crate::ui::screens::phone() { 16. } else { 18. })).font_weight(FontWeight(650.)).text_color(tok::fg_primary()).child(t("My applications").into_owned()))
                    .child(new_app),
            )
            .child(list)
            .into_any_element()
    }

    // ------------------------------------------------------------- bot

    fn render_bot(
        &mut self,
        bot: Bot,
        tab: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.open_bot.as_deref() != Some(bot.id.as_str()) {
            self.open(&bot, window, cx);
        } else if std::mem::take(&mut self.stale_tabs) {
            // read again in place: what is typed in them stays
            if let Some(v) = &self.verification {
                v.update(cx, |v, cx| v.refresh(cx));
            }
            if let Some(d) = &self.discover {
                d.update(cx, |d, cx| d.refresh(bot.bot.clone(), bot.user.clone(), cx));
            }
            if let Some(a) = &self.activity {
                a.update(cx, |a, cx| a.refresh(&bot.bot, &bot.user, cx));
            }
        } else if self.open_tab != tab {
            // an intent switched on, or a profile saved, on another tab
            match (tab, &self.verification, &self.discover) {
                ("verification", Some(v), _) => v.update(cx, |v, cx| v.refresh(cx)),
                ("discover", _, Some(d)) => {
                    d.update(cx, |d, cx| d.refresh(bot.bot.clone(), bot.user.clone(), cx))
                }
                _ => {}
            }
        }
        if self.open_tab != tab {
            self.open_tab = tab.to_owned();
        }
        if tab == "bot" {
            if self
                .created_token
                .as_ref()
                .is_some_and(|(id, _)| *id == bot.id)
            {
                self.access_token = self.created_token.take().map(|(_, t)| t);
            }
        } else {
            self.access_token = None;
        }
        let st = self.state.clone();
        let rtl = crate::ui::is_rtl();
        let back = hrow()
            .id("developers-back")
            .items_center()
            .gap(px(6.))
            .h(px(32.))
            .px(px(8.))
            .when(!rtl, |d| d.ml(px(-8.)))
            .when(rtl, |d| d.mr(px(-8.)))
            .rounded(px(8.))
            .text_size(px(15.))
            .text_color(tok::accent_text())
            .hover(|d| d.bg(tok::card_bg_hover()))
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                st.update(cx, |s, cx| {
                    s.navigate(Route::Developers { path: vec![] }, cx)
                })
            })
            // the arrow points back in reading direction
            .child(kit::icon(
                if rtl { "caret-right" } else { "caret-left" },
                16.,
                tok::accent_text(),
            ))
            .child(t("My applications").into_owned());
        let pal = crate::ui::colors(cx);
        let s = self.state.read(cx);
        let header = hrow()
            .items_center()
            .gap(px(12.))
            .child(avatar(s, &bot, 48., &pal))
            .child(
                v_flex()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        kit::auto_dir(&bot.name())
                            .text_size(px(20.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(tok::fg_primary()),
                    )
                    .child(
                        hrow()
                            .items_center()
                            .gap(px(6.))
                            .child(public_line(&bot))
                            .child(muted("·".into()))
                            .child(muted(t("Application ID").into_owned()))
                            .child(self.id_copy(&bot.id, cx)),
                    ),
            );
        let mut tabs = hrow()
            .gap(px(4.))
            .border_b_1()
            .border_color(tok::border_subtle())
            .pb(px(6.));
        let activities = crate::ui::room_apps::offered(self.state.read(cx));
        for id in TABS
            .into_iter()
            .filter(|id| activities || *id != "activity")
        {
            let st = self.state.clone();
            let bot_id = bot.id.clone();
            tabs = tabs.child(
                super::list_tab(format!("developers-tab-{id}"), tab_label(id), tab == id).on_click(
                    move |_, _, cx| {
                        let path = vec![bot_id.clone(), id.to_owned()];
                        st.update(cx, |s, cx| s.navigate(Route::Developers { path }, cx));
                    },
                ),
            );
        }
        let body = match tab {
            "bot" => self.tab_access(&bot, cx),
            "commands" => self
                .command_editor
                .clone()
                .map(|e| e.into_any_element())
                .unwrap_or_else(|| div().into_any_element()),
            "activity" if activities => {
                let st = self.state.clone();
                self.activity
                    .get_or_insert_with(|| {
                        cx.new(|cx| {
                            crate::ui::room_apps::tab::ActivityTab::new(
                                st, &bot.id, &bot.bot, &bot.user, cx,
                            )
                        })
                    })
                    .clone()
                    .into_any_element()
            }
            "install" => self.tab_install(&bot, cx),
            "oauth2" => self.tab_oauth(&bot, window, cx),
            "verification" => self
                .verification
                .clone()
                .map(|e| e.into_any_element())
                .unwrap_or_else(|| div().into_any_element()),
            "discover" => self
                .discover
                .clone()
                .map(|e| e.into_any_element())
                .unwrap_or_else(|| div().into_any_element()),
            _ => self.tab_general(&bot, cx),
        };
        let error = self
            .error
            .clone()
            .map(|e| div().text_size(px(13.)).text_color(tok::danger()).child(e));
        v_flex()
            .gap(px(16.))
            .child(hrow().child(back))
            .child(header)
            .child(tabs)
            .children(error)
            .child(body)
            .into_any_element()
    }

    /// `IdCopy`: the application ID, copied with a click.
    fn id_copy(&self, id: &str, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity().downgrade();
        let value = id.to_owned();
        let done = self.copied.as_deref() == Some("id");
        // `IdButton`: always left to right
        gpui_component::h_flex() // ltr-ok: IdButton, always left to right
            .id("developers-id")
            .items_center()
            .gap(px(6.))
            .px(px(6.))
            .py(px(2.))
            .rounded(px(6.))
            .cursor_pointer()
            .text_color(tok::fg_muted())
            .hover(|d| d.bg(tok::bg_raised()).text_color(tok::fg_primary()))
            .tooltip(crate::ui::kit::tooltip::tooltip(
                t("Copy application ID").into_owned(),
            ))
            .on_click(move |_, _, cx| {
                let _ = this.update(cx, |v, cx| v.copy("id", value.clone(), cx));
            })
            .child(
                div()
                    .font_family(crate::ui::reading::code_font())
                    .text_size(px(12.))
                    .child(id.to_owned()),
            )
            .child(Icon::new(if done { L::Check } else { L::Copy }).size(px(14.)))
            .into_any_element()
    }

    /// `CopyRow`: a value's name, the value, and a Copy button.
    fn copy_row(
        &self,
        key: &'static str,
        icon: L,
        title: String,
        value: String,
        hint: Option<String>,
        cx: &mut Context<Self>,
    ) -> Row {
        let p = crate::ui::colors(cx);
        let this = cx.entity().downgrade();
        let done = self.copied.as_deref() == Some(key);
        let v2 = value.clone();
        let label = if done { t("Copied") } else { t("Copy") }.into_owned();
        row(format!("developers-copy-{key}"), title)
            .icon(icon)
            .description_el(
                v_flex()
                    // `Value`: code, 12px, read left to right
                    .child(
                        div()
                            .font_family(crate::ui::reading::code_font())
                            .text_size(px(12.))
                            .text_color(tok::fg_secondary())
                            .child(value),
                    )
                    .children(hint.map(|h| {
                        div()
                            .text_size(px(13.))
                            .text_color(tok::fg_muted())
                            .child(h)
                    })),
            )
            .control(
                parts::button(
                    &p,
                    SharedString::from(format!("developers-copy-btn-{key}")),
                    label,
                    Variant::Tonal,
                )
                .on_click(move |_, _, cx| {
                    let _ = this.update(cx, |v, cx| v.copy(key, v2.clone(), cx));
                }),
            )
    }

    /// `BotGeneral`: the profile editor with Account and Links
    /// (`developers/general.rs`), then the Danger zone.
    fn tab_general(&mut self, bot: &Bot, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let name = bot.name();
        let this2 = cx.entity().downgrade();
        let st2 = self.state.clone();
        let id2 = bot.id.clone();
        let danger = section(t("Danger zone").into_owned()).row(
            row("developers-delete", t("Delete bot").into_owned())
                .icon(L::Trash)
                .danger(true)
                .description(kit::says(t("This can't be undone.")))
                .control(
                    parts::button(
                        &p,
                        "developers-delete-btn",
                        t("Delete").into_owned(),
                        Variant::Danger,
                    )
                    .on_click(move |_, window, cx| {
                        let this = this2.clone();
                        let on_delete: super::super::modals::bots::OnDone =
                            Rc::new(move |_window, cx| {
                                let _ = this.update(cx, |v, cx| {
                                    v.open_bot = None;
                                    v.load_bots(cx);
                                    v.navigate(vec![], cx);
                                });
                            });
                        super::super::modals::bots::open_delete_bot(
                            window,
                            cx,
                            &st2,
                            &id2,
                            &name,
                            Some(on_delete),
                        );
                    }),
                ),
        );
        v_flex()
            .gap(px(24.))
            .children(self.general.clone())
            .child(danger.render(&p))
            .into_any_element()
    }

    /// `BotAccess`: the token (copied only right after creation, else
    /// reset), HTTP interactions, then `PrivilegedIntents`.
    fn tab_access(&mut self, bot: &Bot, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let st = self.state.clone();
        let st2 = self.state.clone();
        let id = bot.id.clone();
        let id2 = bot.id.clone();
        let username = js(&bot.user, "username").unwrap_or("").to_owned();
        // only a hash is stored: the token exists here only right after creation
        let token_row = match self.access_token.clone() {
            Some(token) => row("developers-token", t("Bot token").into_owned())
                .icon(L::Key)
                .description(kit::says(t("Copy it now. It won't be shown again.")))
                .control(
                    parts::button(
                        &p,
                        "developers-token-copy",
                        t("Copy token").into_owned(),
                        Variant::Filled,
                    )
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(token.clone()));
                        // the clipboard can't refuse here: always "copied"
                        crate::ui::kit::snackbar::Snackbars::show(
                            crate::ui::kit::snackbar::SnackbarItem::new(
                                t("Token copied to clipboard").into_owned(),
                            )
                            .closeable(),
                            cx,
                        );
                    }),
                ),
            None => row("developers-token", t("Reset token").into_owned())
                .icon(L::Key)
                .description(kit::says(t(
                    "Zrzur can't show it again. A new token stops the old one.",
                )))
                .control(
                    parts::button(
                        &p,
                        "developers-token-reset",
                        t("Reset").into_owned(),
                        Variant::Tonal,
                    )
                    .on_click(move |_, window, cx| {
                        super::super::modals::bots::open_reset_bot_token(
                            window, cx, &st, &id, &username,
                        );
                    }),
                ),
        };
        let connection = section(t("Connection").into_owned())
            .description(kit::says(t(
                "The token signs in as your bot. Never share it or show it on screen.",
            )))
            .row(token_row)
            .row(
                row("developers-http", t("HTTP interactions").into_owned())
                    .icon(L::Webhook)
                    .description(kit::says(t(
                        "Receive commands at your own address instead of the gateway.",
                    )))
                    .navigational()
                    .on_click(move |window, cx| {
                        super::super::modals::bots::open_interactions_endpoint(
                            window, cx, &st2, &id2,
                        );
                    }),
            );
        // `PrivilegedIntents`
        v_flex()
            .gap(px(24.))
            .child(connection.render(&p))
            .children(self.intents.clone())
            .into_any_element()
    }

    /// `PermissionPicker`: ticks for the bot's permissions, in columns.
    fn permission_picker(
        &self,
        key: &'static str,
        value: i64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut grid = hrow().flex_wrap().gap_x(px(16.)).gap_y(px(6.));
        for (bit, name) in PERMISSION_NAMES {
            let on = value & bit != 0;
            let this = cx.entity().downgrade();
            // `Checks`: repeat(auto-fill, minmax(200px, 1fr)), four columns of the panel
            grid = grid.child(div().w(px(216.)).child(super::super::modals::kit::checkbox(
                SharedString::from(format!("developers-{key}-perm-{bit}")),
                on,
                false,
                t(name).into_owned(),
                cx,
                move |_, _, cx| {
                    let _ = this.update(cx, |v, cx| {
                        let slot = if key == "install" {
                            &mut v.install_permissions
                        } else {
                            &mut v.signin_permissions
                        };
                        *slot ^= bit;
                        cx.notify();
                    });
                },
            )));
        }
        grid.into_any_element()
    }

    /// `Install`: add to a server now, or build the invite link others
    /// open, with the permissions it asks for.
    fn tab_install(&mut self, bot: &Bot, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let st = self.state.clone();
        let id = bot.id.clone();
        let link = bot_link(&bot.id, self.install_permissions);
        let add = untitled().row(
            row("developers-add", t("Add to a server").into_owned())
                .icon(L::UserPlus)
                .description(kit::says(t("Choose one of your servers.")))
                .navigational()
                .on_click(move |window, cx| {
                    super::super::modals::bots::open_add_bot(window, cx, &st, &id, None);
                }),
        );
        let invite = section(t("Invite link").into_owned())
            .description(kit::says(t(
                "Whoever opens it picks a server, and the bot joins with these permissions.",
            )))
            .child(
                v_flex()
                    .p(px(16.))
                    .gap(px(18.))
                    .child(self.permission_picker("install", self.install_permissions, cx)),
            )
            .row(self.copy_row("invite", L::Link, t("Link").into_owned(), link, None, cx));
        v_flex()
            .gap(px(24.))
            .child(add.render(&p))
            .child(invite.render(&p))
            .into_any_element()
    }

    /// `OAuth2`: the secret, where people come back to, the sign-in link.
    fn tab_oauth(&mut self, bot: &Bot, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let has_secret = matches!(&self.oauth, Load::Done(v) if v.get("has_secret").and_then(Value::as_bool) == Some(true));
        let saved: Vec<String> = match &self.oauth {
            Load::Done(v) => v
                .get("redirect_uris")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
            _ => vec![],
        };
        let intro = hrow()
            .flex_wrap()
            .gap(px(6.))
            .child(muted(t("Let people sign in to your app with Zrzur. The client ID is the application ID above.").into_owned()))
            .child(doc_link(&self.state, p.link, "developers-docs-oauth", t("How OAuth2 sign-in works").into_owned(), "/oauth2"));
        // not read yet, or not readable: never shown as "none"
        match &self.oauth {
            Load::Done(_) => {}
            Load::Loading => {
                return v_flex()
                    .gap(px(24.))
                    .child(intro)
                    .child(muted(t("Loading…").into_owned()))
                    .into_any_element();
            }
            Load::Failed(e) => {
                let this = cx.entity().downgrade();
                let failed =
                    untitled().row(retry_row(&p, "developers-oauth", e.clone(), move |cx| {
                        let _ = this.update(cx, |v, cx| v.load_oauth(cx));
                    }));
                return v_flex()
                    .gap(px(24.))
                    .child(intro)
                    .child(failed.render(&p))
                    .into_any_element();
            }
        }

        let secret_row = match self.secret.clone() {
            Some(secret) => self.copy_row(
                "secret",
                L::Key,
                t("Client secret").into_owned(),
                secret,
                Some(t("Copy it now. It won't be shown again.").into_owned()),
                cx,
            ),
            None => {
                let this = cx.entity().downgrade();
                let st = self.state.clone();
                let app = bot.id.clone();
                row("developers-secret", t("Client secret").into_owned())
                    .icon(L::Key)
                    .description(kit::says(if has_secret {
                        t("A new secret stops the old one at once.")
                    } else {
                        t("None yet. Without one, your app must use PKCE.")
                    }))
                    .control(
                        parts::button(
                            &p,
                            "developers-secret-btn",
                            if has_secret {
                                t("Reset secret")
                            } else {
                                t("Create secret")
                            }
                            .into_owned(),
                            Variant::Tonal,
                        )
                        .on_click(move |_, window, cx| {
                            let this = this.clone();
                            let app = app.clone();
                            super::super::modals::account::open_mfa_flow(
                                window,
                                cx,
                                &st,
                                move |ticket, _window, cx| {
                                    let Some(ticket) = ticket else { return };
                                    let _ = this.update(cx, |v, cx| {
                                        v.secret_error = None;
                                        let asked = app.clone();
                                        kit::load(
                                            &v.state,
                                            cx,
                                            move |api| async move {
                                                api.reset_app_secret(&app, ticket).await
                                            },
                                            move |this: &mut Self, r, cx| {
                                                if this.open_bot.as_deref() != Some(asked.as_str())
                                                {
                                                    return;
                                                }
                                                match r {
                                                    Ok(v) => {
                                                        // the secret is shown once and never logged
                                                        this.secret = js(&v, "client_secret")
                                                            .map(str::to_owned);
                                                        if let Load::Done(o) = &mut this.oauth {
                                                            o["has_secret"] = json!(true);
                                                        }
                                                    }
                                                    Err(e) => this.secret_error = Some(e),
                                                }
                                                cx.notify();
                                            },
                                        );
                                    });
                                },
                            );
                        }),
                    )
            }
        };

        let this = cx.entity().downgrade();
        let dirty = self.redirects_typed;
        let save = parts::button(
            &p,
            "developers-redirects-save",
            t("Save").into_owned(),
            Variant::Filled,
        )
        .when(!dirty || self.busy, |d| d.opacity(0.5))
        .on_click(move |_, _, cx| {
            let _ = this.update(cx, |v, cx| v.save_redirects(cx));
        });
        let redirects = section(t("Redirects").into_owned())
            .description(kit::says(t("Where people return after signing in. One per line: https, or http://localhost while you test.")))
            .child(
                v_flex()
                    .p(px(16.))
                    .gap(px(18.))
                    .child(
                        v_flex()
                            .gap(px(8.))
                            .child(super::super::modals::frame::field_label(&p, t("Redirect URIs").into_owned()))
                            .child(
                                crate::ui::kit::text_field::textarea_field(("ta", (&self.redirects).entity_id()), &self.redirects, crate::ui::kit::text_field::FieldLook::default(), window, cx),
                            ),
                    )
                    // `Actions`: the form's one action, at its end
                    .child(hrow().map(crate::ui::kit::justify_row_end).child(save)),
            );
        let error = self
            .oauth_error
            .clone()
            .map(|e| kit::start(div()).text_color(tok::danger()).child(para(e)));
        let secret_error = self
            .secret_error
            .clone()
            .map(|e| kit::start(div()).text_color(tok::danger()).child(para(e)));

        // `SignInLink`
        let mut ticks = hrow().flex_wrap().gap_x(px(16.)).gap_y(px(6.));
        for scope in SCOPES {
            let on = self.scopes.contains(&scope);
            let this = cx.entity().downgrade();
            ticks = ticks.child(div().w(px(216.)).child(super::super::modals::kit::checkbox(
                SharedString::from(format!("developers-scope-{scope}")),
                on,
                false,
                scope,
                cx,
                move |_, _, cx| {
                    let _ = this.update(cx, |v, cx| {
                        // `toggleScope`: the ticked scopes keep the order of SCOPES
                        v.scopes = if on {
                            v.scopes.iter().copied().filter(|s| *s != scope).collect()
                        } else {
                            SCOPES
                                .iter()
                                .copied()
                                .filter(|s| *s == scope || v.scopes.contains(s))
                                .collect()
                        };
                        cx.notify();
                    });
                },
            )));
        }
        let mut form = v_flex().p(px(16.)).gap(px(18.)).child(ticks);
        if self.scopes.contains(&"servers.read") {
            // `ScopeWarning`: amber edge, the text stays readable
            let warning = t("The servers list shows servers the user is in. Check <0>can_manage</0> before letting them change settings.").into_owned();
            let (before, rest) = warning.split_once("<0>").unwrap_or((warning.as_str(), ""));
            let (code, after) = rest.split_once("</0>").unwrap_or(("", rest));
            let rtl = crate::ui::is_rtl();
            form = form.child(
                hrow()
                    .flex_wrap()
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .when(!rtl, |d| d.border_l_4())
                    .when(rtl, |d| d.border_r_4())
                    .border_color(tok::warning())
                    .bg(tok::warning().opacity(0.12))
                    .text_color(tok::fg_primary())
                    .child(before.to_owned())
                    .child(
                        div()
                            .font_family(crate::ui::reading::code_font())
                            .child(code.to_owned()),
                    )
                    .child(after.to_owned()),
            );
        }
        if self.scopes.contains(&"bot.install") {
            form = form.child(self.permission_picker("signin", self.signin_permissions, cx));
        }
        let chosen = self
            .signin_redirect
            .clone()
            .filter(|r| saved.contains(r))
            .or_else(|| saved.first().cloned())
            .unwrap_or_default();
        if saved.len() > 1 {
            let this = cx.entity().downgrade();
            let list = saved.clone();
            let current = chosen.clone();
            form = form.child(parts::select(
                &p,
                "developers-signin-redirect",
                chosen.clone(),
                360.,
                move |mut menu, _, _| {
                    for uri in list.clone() {
                        let this = this.clone();
                        let u2 = uri.clone();
                        menu = menu.item(
                            SelectItem::new(uri.clone())
                                .checked(uri == current)
                                .on_click(move |_, _, cx| {
                                    let _ = this.update(cx, |v, cx| {
                                        v.signin_redirect = Some(u2.clone());
                                        cx.notify();
                                    });
                                }),
                        );
                    }
                    menu
                },
            ));
        }
        let link_row = if !saved.is_empty() && !self.scopes.is_empty() {
            let mut query = vec![
                format!("client_id={}", bot.id),
                format!("redirect_uri={}", super::video::q(&chosen)),
                "response_type=code".to_owned(),
                format!("scope={}", super::video::q(&self.scopes.join(" "))),
            ];
            if self.scopes.contains(&"bot.install") {
                query.push(format!("permissions={}", self.signin_permissions));
            }
            query.extend([
                "state={state}".to_owned(),
                "code_challenge={code_challenge}".to_owned(),
                "code_challenge_method=S256".to_owned(),
            ]);
            let url =
                crate::ui::own_links::web_page(&format!("/oauth2/authorize?{}", query.join("&")));
            self.copy_row("signin", L::Link, t("Link").into_owned(), url, None, cx)
        } else {
            row(
                "developers-signin-none",
                t("Add a redirect to get the link.").into_owned(),
            )
            .icon(L::Link)
        };
        let signin = section(t("Sign-in link").into_owned())
            .description(kit::says(t("Your app adds a new state and code challenge for every sign-in, so the link doesn't work opened as it is.")))
            .child(form)
            .row(link_row);

        v_flex()
            .gap(px(24.))
            .child(intro)
            .child(untitled().row(secret_row).render(&p))
            .children(secret_error)
            .child(redirects.render(&p))
            .children(error)
            .child(signin.render(&p))
            .into_any_element()
    }
}

/// "This could not be loaded", why, and Try again.
fn retry_row(
    p: &crate::theme::Palette,
    id: &'static str,
    why: String,
    again: impl Fn(&mut gpui::App) + 'static,
) -> Row {
    row(
        format!("{id}-failed"),
        t("This could not be loaded. Try again.").into_owned(),
    )
    .icon(L::TriangleAlert)
    .description(why)
    .control(
        parts::button(
            p,
            SharedString::from(format!("{id}-retry")),
            t("Try again").into_owned(),
            Variant::Tonal,
        )
        .on_click(move |_, _, cx| again(cx)),
    )
}

/// `oauth_limits`: how many redirects, and how long one may be
const REDIRECTS_MAX: usize = 10;
const REDIRECT_MAX: usize = 512;

/// `validate_redirect_uri` on the server
fn redirect_ok(uri: &str) -> bool {
    if uri.is_empty()
        || uri.len() > REDIRECT_MAX
        || uri.contains('#')
        || uri.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return false;
    }
    let (rest, local) = match (uri.strip_prefix("https://"), uri.strip_prefix("http://")) {
        (Some(rest), _) => (rest, false),
        (_, Some(rest)) => (rest, true),
        _ => return false,
    };
    let host = rest.split(['/', '?']).next().unwrap_or_default();
    if host.is_empty() || host.contains('@') {
        return false;
    }
    let name = host.rsplit_once(':').map(|(h, _)| h).unwrap_or(host);
    !local || matches!(name, "localhost" | "127.0.0.1" | "[::1]")
}

/// The first redirect the server would refuse, in plain words.
fn redirects_problem(list: &[String]) -> Option<String> {
    if list.len() > REDIRECTS_MAX {
        return Some(zrzur_i18n::t_args(
            "At most {0} redirects.",
            &[("0", (REDIRECTS_MAX as i64).into())],
        ));
    }
    let bad = list.iter().find(|u| !redirect_ok(u))?;
    Some(zrzur_i18n::t_args(
        "This redirect doesn't work: {0}. Use https without # or spaces, or http://localhost while you test.",
        &[(
            "0",
            crate::ui::arg(crate::ui::messages::reminders::cut(bad, 80)),
        )],
    ))
}

#[cfg(test)]
mod redirect_tests {
    use super::*;

    #[test]
    fn redirects_as_the_server_takes_them() {
        for ok in [
            "https://a.example/cb",
            "http://localhost:3000/cb",
            "http://127.0.0.1/cb",
            "http://[::1]:80/cb",
        ] {
            assert!(redirect_ok(ok), "{ok}");
        }
        for bad in [
            "http://example.com/cb",
            "https://",
            "ftp://a.example",
            "https://a.example/#x",
            "https://a b.example",
            "https://me@a.example/",
            "a.example",
        ] {
            assert!(!redirect_ok(bad), "{bad}");
        }
        assert!(redirects_problem(&vec!["https://a.example".to_owned(); 10]).is_none());
        assert!(redirects_problem(&vec!["https://a.example".to_owned(); 11]).is_some());
    }
}

/// `Muted`
fn muted(text: String) -> gpui::Div {
    kit::start(div())
        .text_color(tok::fg_muted())
        .child(para(text))
}

/// `Intro p`: `--z-fg-secondary`, at most 640 wide
fn secondary(text: String) -> gpui::Div {
    // the 640 box sits at the start of the column (right in Arabic)
    kit::start(div())
        .max_w(px(640.))
        .when(crate::ui::is_rtl(), |d| d.ml_auto())
        .text_color(tok::fg_secondary())
        .child(para(text))
}

/// A paragraph that may wrap: in Arabic GPUI would wrap it left to right
/// (the first words on the second line), so it goes through `BidiText`.
pub(super) fn para(text: String) -> AnyElement {
    if !crate::ui::is_rtl() {
        return text.into_any_element();
    }
    use std::hash::{Hash as _, Hasher as _};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    crate::ui::bidi_text::BidiText::new(
        SharedString::from(format!("dev-p-{:x}", h.finish())),
        SharedString::from(text),
    )
    .into_any_element()
}

/// `DocsLink`: the docs page that explains a tab, inside the app.
fn doc_link(
    state: &Entity<AppState>,
    color: gpui::Hsla,
    id: &'static str,
    label: String,
    rest: &'static str,
) -> impl IntoElement {
    let st = state.clone();
    div()
        .id(id)
        .min_h(px(24.))
        .text_color(color)
        .underline()
        .cursor_pointer()
        .on_click(move |_, _, cx| open_docs(&st, rest, cx))
        .child(label)
}

/// "Public application" / "Private application", and "Verified".
fn public_line(bot: &Bot) -> impl IntoElement {
    hrow()
        .items_center()
        .gap(px(8.))
        .text_color(tok::fg_muted())
        .child(
            if bot.public() {
                t("Public application")
            } else {
                t("Private application")
            }
            .into_owned(),
        )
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

/// `Avatar` of a bot: its picture, or the pack's default face.
fn avatar(s: &AppState, bot: &Bot, size: f32, p: &crate::theme::Palette) -> AnyElement {
    let url = bot
        .user
        .get("avatar")
        .filter(|a| !a.is_null())
        .and_then(|a| kit::file_url_of(s, a, "avatars"))
        .unwrap_or_else(|| crate::ui::avatar::default_avatar_for(&bot.id));
    crate::ui::avatar::avatar(Some(url), size, p, None)
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(text) = self.pending_redirects.take() {
            self.setting_redirects = true;
            self.redirects
                .update(cx, |s, cx| s.set_value(text, window, cx));
            self.setting_redirects = false;
            if std::mem::take(&mut self.typed_next) {
                self.redirects_typed = true;
            }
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
            let docs = self
                .docs
                .get_or_insert_with(|| cx.new(|cx| docs::DocsPortal::new(st, window, cx)))
                .clone();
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
                    let tab = path
                        .get(1)
                        .map(String::as_str)
                        .filter(|t| TABS.contains(t))
                        .unwrap_or("overview")
                        .to_owned();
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
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tok::header_primary())
                    .child(t("Developer Portal").into_owned()),
            );
        super::page()
            .child(header)
            .child(super::body("developers-body", body))
            .into_any_element()
    }
}
