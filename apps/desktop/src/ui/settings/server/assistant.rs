//! (lane setx) Server settings → Apps → Zrzur Assistant, ported from the
//! web's `settings/server/assistant/` (`AssistantPage.tsx`,
//! `AssistantFields.tsx`, `api.ts`, `helpers.ts`, `labels.ts`).
//!
//! The Assistant keeps its settings on its own service, not on the Zrzur
//! API. Signing in is the web's: an OAuth2 "identify" grant to the
//! Assistant's bot (`POST /oauth2/authorize` with a PKCE S256 challenge),
//! then the code is traded for a short session at `<service>/api/session`.
//! The session lives in memory only, never on disk.
//!
//! The service comes from `ZRZUR_ASSISTANT_URL` and
//! `ZRZUR_ASSISTANT_BOT_ID` (the web's `VITE_ASSISTANT_URL` and
//! `VITE_ASSISTANT_BOT_ID`); with either unset the page is hidden, as on the
//! web, and `apps/assistant` shows the apps list. Differences: the web's
//! host allow-list (`assertAllowedServiceUrl`) is not repeated; no "Saved"
//! toast (the native settings have none yet); text boxes save when they
//! lose focus or on Enter (the web's `change` event).

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, PathPromptOptions, Render, SharedString, StatefulInteractiveElement, Styled,
    WeakEntity, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon,
    input::{InputEvent, InputState, TextareaState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use zrzur_core::routes_ui::Op; // (lane infra) the core picks the verb
use zrzur_i18n::t;

use super::layout::{anchor, bits, error_text, have, page_stack};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::settings::parts::{self, Variant, hrow, row, text};
use crate::ui::settings::setx_kit::{self as kit, start, tx};
use crate::ui::{api_call, colors};

// ------------------------------------------------------------- service

/// `resolveAssistant`: (service address, bot id), or None when the page is
/// switched off.
pub fn service() -> Option<(String, String)> {
    // (secfix) the token goes there: only a development build takes an address
    if !cfg!(debug_assertions) {
        return None;
    }
    let url = std::env::var("ZRZUR_ASSISTANT_URL")
        .ok()?
        .trim()
        .trim_end_matches('/')
        .to_owned();
    let id = std::env::var("ZRZUR_ASSISTANT_BOT_ID")
        .ok()?
        .trim()
        .to_owned();
    if url.is_empty() || id.is_empty() {
        return None;
    }
    // https, or http on this computer only
    let url = crate::ui::messages::media_picker::service_url(&url)?;
    // a ULID: 26 of Crockford's base32
    let ok_id = id.len() == 26
        && id
            .chars()
            .all(|c| c.is_ascii_digit() || ("ABCDEFGHJKMNPQRSTVWXYZ").contains(c));
    ok_id.then_some((url, id))
}

/// Whether the Apps page lists the Assistant (`CONFIGURATION.ASSISTANT`
/// and Manage Server).
pub fn listed(s: &AppState, server: &str) -> bool {
    service().is_some() && have(s, server, bits::MANAGE_SERVER)
}

static SESSION: Mutex<Option<(String, Instant)>> = Mutex::new(None);

/// `isConnected`
fn is_connected() -> bool {
    SESSION
        .lock()
        .ok()
        .and_then(|s| s.as_ref().map(|(_, until)| *until > Instant::now()))
        .unwrap_or(false)
}

fn session_token() -> Option<String> {
    SESSION.lock().ok().and_then(|s| {
        s.as_ref()
            .filter(|(_, until)| *until > Instant::now())
            .map(|(t, _)| t.clone())
    })
}

fn set_session(token: Option<(String, u64)>) {
    if let Ok(mut s) = SESSION.lock() {
        *s = token.map(|(t, secs)| (t, Instant::now() + Duration::from_secs(secs)));
    }
}

/// `request`: an answer, or the HTTP status (0: not reached). A 401 ends
/// the session. (lane infra) The client (origin-only redirects, timeouts,
/// bearer token) lives in `zrzur_core::routes_ui::assistant_request`.
async fn request(method: Op, path: String, body: Option<Value>) -> Result<Value, u16> {
    let Some((base, _)) = service() else {
        return Err(0);
    };
    let r =
        zrzur_core::routes_ui::assistant_request(&base, session_token(), method, &path, body).await;
    if matches!(r, Err(401)) {
        set_session(None);
    }
    r
}

/// A request to the Assistant from a view (`crate::runtime::run` keeps it
/// on the Tokio runtime).
fn call<V: 'static>(
    cx: &mut Context<V>,
    method: Op,
    path: String,
    body: Option<Value>,
    done: impl FnOnce(&mut V, Result<Value, u16>, &mut Context<V>) + 'static,
) {
    cx.spawn(async move |this, cx| {
        let r = crate::runtime::run(request(method, path, body))
            .await
            .unwrap_or(Err(0));
        let _ = this.update(cx, |view, cx| done(view, r, cx));
    })
    .detach();
}

// ------------------------------------------------------------- helpers.ts

/// `base64url`
fn b64url(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = (chunk[0] as u32) << 16
            | (*chunk.get(1).unwrap_or(&0) as u32) << 8
            | *chunk.get(2).unwrap_or(&0) as u32;
        for i in 0..=chunk.len() {
            out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

/// `crypto.getRandomValues`: the standard library's per-process random
/// hash keys (seeded by the system) mixed through SHA-256.
fn random_bytes(n: usize) -> Vec<u8> {
    use std::hash::{BuildHasher, Hasher};
    let mut h = Sha256::new();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    for i in 0..8u64 {
        let mut s = std::collections::hash_map::RandomState::new().build_hasher();
        s.write_u64(i);
        s.write_u128(nanos);
        h.update(s.finish().to_le_bytes());
    }
    h.finalize()[..n.min(32)].to_vec()
}

/// `makePkce`: a verifier and its S256 challenge.
fn make_pkce() -> (String, String) {
    let verifier = b64url(&random_bytes(32));
    let challenge = b64url(&Sha256::digest(verifier.as_bytes()));
    (verifier, challenge)
}

/// `codeFrom`: the code in an authorize redirect, only when its state is ours.
fn code_from(redirect: &str, state: &str) -> Option<String> {
    let url = url::Url::parse(redirect).ok()?;
    let pairs: HashMap<String, String> = url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    (pairs.get("state").map(String::as_str) == Some(state))
        .then(|| pairs.get("code").cloned())
        .flatten()
}

/// `tabsOf`: module pages show only the tabs that have something in them.
fn tabs_of(meta: &Value) -> Vec<&'static str> {
    let mut tabs = vec!["settings"];
    if meta["messages"].as_array().is_some_and(|m| !m.is_empty()) {
        tabs.push("messages");
    }
    tabs.extend(["permissions", "log", "data"]);
    tabs
}

// ------------------------------------------------------------- labels.ts

const LANGUAGES: [(&str, &str); 3] = [("ar", "العربية"), ("en", "English"), ("de", "Deutsch")];
const GROUPS: [&str; 4] = ["safety", "community", "support", "utilities"];
const TIERS: [&str; 4] = ["admin", "manager", "moderator", "support"];

/// `useAssistantWords().modules`: (name, line).
fn module_words(id: &str) -> Option<(String, String)> {
    let (n, l) = match id {
        "moderation" => (
            "Moderation & Cases",
            "Warn, time out, kick and ban with numbered cases and appeals.",
        ),
        "automod" => (
            "AutoMod Rules",
            "Arabic presets and a ladder of steps on Zrzur's own filters.",
        ),
        "shield" => (
            "Shield",
            "Stops raids and mass deletions, and locks the server in one step.",
        ),
        "verify" => (
            "Verification",
            "A button or a short sum gives new members their role.",
        ),
        "logs" => ("Logs", "What happens in the server, in one staff channel."),
        "welcome" => (
            "Welcome & Goodbye",
            "A card with the Hijri date when someone joins or leaves.",
        ),
        "roles" => ("Roles", "Automatic roles and panels members pick from."),
        "inbox" => ("Support Inbox", "Tickets and direct messages in one queue."),
        "embeds" => (
            "Messages & Embeds",
            "Write, schedule and edit messages for the bot to post.",
        ),
        _ => return None,
    };
    Some((t(n).into_owned(), t(l).into_owned()))
}

const MODULE_IDS: [&str; 9] = [
    "moderation",
    "automod",
    "shield",
    "verify",
    "logs",
    "welcome",
    "roles",
    "inbox",
    "embeds",
];

fn module_name(id: &str) -> String {
    module_words(id)
        .map(|w| w.0)
        .unwrap_or_else(|| id.to_owned())
}

fn group_word(g: &str) -> String {
    match g {
        "safety" => t("Safety"),
        "community" => t("Community"),
        "support" => t("Support"),
        "utilities" => t("Utilities"),
        _ => return g.to_owned(),
    }
    .into_owned()
}

fn field_word(id: &str) -> Option<String> {
    let s = match id {
        "moderation.dmOnAction" => "Tell members by direct message",
        "moderation.appeals" => "Allow ban appeals",
        "moderation.appealsChannel" => "Channel for appeals",
        "moderation.requireReason" => "Ask moderators for a reason",
        "automod.presets" => "Presets",
        "automod.exemptRoles" => "Roles the rules skip",
        "automod.exemptChannels" => "Channels the rules skip",
        "automod.ladderWarn" => "Warn at this many strikes (0 is off)",
        "automod.ladderTimeout" => "Time out at this many strikes (0 is off)",
        "automod.ladderTimeoutMinutes" => "Timeout length in minutes",
        "automod.ladderKick" => "Kick at this many strikes (0 is off)",
        "automod.ladderDays" => "Strikes count for this many days",
        "shield.joinLimit" => "Joins that count as a raid",
        "shield.joinWindow" => "Within this many seconds",
        "shield.autoPause" => "Pause invites during a raid",
        "shield.pauseHours" => "Pause for this many hours",
        "shield.antiNuke" => "Stop mass deletions",
        "shield.nukeLimit" => "Deletions that count as an attack",
        "shield.nukeWindow" => "Deletions within this many seconds",
        "shield.trustedRoles" => "Roles Shield trusts",
        "shield.quarantineRole" => "Quarantine role",
        "verify.mode" => "How members verify",
        "verify.role" => "Role given after verifying",
        "verify.minAccountDays" => "Youngest account allowed, in days",
        "logs.memberEvents" => "Members joining, leaving and changing roles",
        "logs.messageEvents" => "Edited and deleted messages",
        "logs.serverEvents" => "Channel and role changes",
        "logs.storeContent" => "Keep the text of messages",
        "logs.retentionDays" => "Keep message text for this many days (90 at most)",
        "welcome.welcomeChannel" => "Welcome channel",
        "welcome.goodbyeChannel" => "Goodbye channel",
        "welcome.card" => "Show as a card",
        "welcome.showHijri" => "Show the Hijri date",
        "roles.autoRoles" => "Roles given on joining",
        "inbox.mode" => "Where tickets open",
        "inbox.inboxChannel" => "Staff queue channel",
        "inbox.supportRoles" => "Support roles",
        "inbox.categories" => "Ticket categories, one per line",
        "inbox.dmEnabled" => "Direct messages to the bot open a ticket",
        "inbox.autoCloseHours" => "Close quiet tickets after this many hours (0 is off)",
        "inbox.hoursEnabled" => "Use support hours",
        "inbox.hoursStart" => "Support starts at hour",
        "inbox.hoursEnd" => "Support ends at hour",
        "inbox.rating" => "Ask members to rate the help",
        "inbox.transcripts" => "Keep encrypted transcripts",
        _ => return None,
    };
    Some(t(s).into_owned())
}

fn option_word(id: &str) -> Option<String> {
    let s = match id {
        "verify.mode.button" => "A button",
        "verify.mode.captcha" => "A short sum",
        "inbox.mode.channel" => "A private channel",
        "inbox.mode.thread" => "A staff thread and direct messages",
        "automod.presets.insults" => "Insults",
        "automod.presets.scams" => "Scams",
        "automod.presets.links" => "Links from new members",
        "automod.presets.mentions" => "Mass mentions",
        "automod.presets.repeats" => "Repeated messages",
        _ => return None,
    };
    Some(t(s).into_owned())
}

fn message_word(key: &str) -> String {
    let s = match key {
        "mod.dm.warn" => "Direct message for a warning",
        "mod.dm.timeout" => "Direct message for a timeout",
        "mod.dm.kick" => "Direct message for a kick",
        "mod.dm.ban" => "Direct message for a ban",
        "mod.dm.tempban" => "Direct message for a temporary ban",
        "verify.panel" => "Text of the verification panel",
        "welcome.message" => "Welcome text",
        "goodbye.message" => "Goodbye text",
        "inbox.closedDm" => "Direct message when a ticket closes",
        "inbox.offHours" => "Text outside support hours",
        _ => return key.to_owned(),
    };
    t(s).into_owned()
}

fn tab_word(tab: &str) -> String {
    match tab {
        "settings" => t("Settings"),
        "messages" => t("Messages"),
        "permissions" => t("Permissions"),
        "log" => t("Log channel"),
        _ => t("Data and retention"),
    }
    .into_owned()
}

fn preset_word(p: &str) -> String {
    match p {
        "friends" => t("Friends server"),
        "community" => t("Public community"),
        "support" => t("Support or store"),
        "gaming" => t("Gaming"),
        "islamic" => t("Islamic or educational"),
        _ => return p.to_owned(),
    }
    .into_owned()
}

fn case_word(c: &str) -> String {
    match c {
        "warn" => t("Warning"),
        "timeout" => t("Timeout"),
        "untimeout" => t("Timeout ended"),
        "kick" => t("Kick"),
        "ban" => t("Ban"),
        "tempban" => t("Temporary ban"),
        "unban" => t("Unban"),
        "note" => t("Note"),
        "purge" => t("Purge"),
        "quarantine" => t("Quarantine"),
        _ => return c.to_owned(),
    }
    .into_owned()
}

fn tier_word(tier: &str) -> String {
    match tier {
        "admin" => t("Admin"),
        "manager" => t("Manager"),
        "moderator" => t("Moderator"),
        _ => t("Support"),
    }
    .into_owned()
}

// ------------------------------------------------------------- the page

/// What a text box saves when it loses focus.
#[derive(Clone)]
enum Commit {
    Timezone,
    Int {
        module: String,
        key: String,
    },
    Text {
        module: String,
        key: String,
    },
    Lines {
        module: String,
        key: String,
    },
    Message {
        module: String,
        key: String,
        lang: String,
    },
}

type Choice = (String, String);

pub struct AssistantPage {
    state: Entity<AppState>,
    server: String,
    ready: bool,
    busy: bool,
    /// the sign-in error, or a change that was not saved
    error: Option<String>,
    meta: Option<Result<Value, u16>>,
    data: Option<Result<Value, u16>>,
    open: Option<String>,
    tab: &'static str,
    inputs: HashMap<String, Entity<InputState>>,
    areas: HashMap<String, Entity<TextareaState>>,
    file_problem: Option<String>,
}

impl AssistantPage {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let manage = have(state.read(cx), &server, bits::MANAGE_SERVER);
        let mut this = Self {
            state,
            server,
            ready: is_connected(),
            busy: false,
            error: None,
            meta: None,
            data: None,
            open: None,
            tab: "settings",
            inputs: HashMap::new(),
            areas: HashMap::new(),
            file_problem: None,
        };
        if this.ready {
            this.load(cx);
        } else if manage {
            // `alreadyAuthorized`: an earlier grant signs in without a click
            let bot = service().map(|s| s.1).unwrap_or_default();
            api_call(
                &this.state,
                cx,
                |api| async move { api.oauth_authorized().await },
                move |this: &mut Self, r, cx| {
                    let known = r
                        .ok()
                        .and_then(|v| v.as_array().cloned())
                        .unwrap_or_default()
                        .iter()
                        .any(|a| a["application"]["_id"].as_str() == Some(bot.as_str()));
                    if known && !this.ready {
                        this.sign_in(cx);
                    }
                },
            );
        }
        this
    }

    fn unreachable() -> String {
        t("Zrzur Assistant can't be reached right now. Try again soon.").into_owned()
    }

    /// `connect`
    fn sign_in(&mut self, cx: &mut Context<Self>) {
        let Some((base, bot)) = service() else { return };
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        let (verifier, challenge) = make_pkce();
        let st = b64url(&random_bytes(16));
        let body = json!({
            "client_id": bot,
            "redirect_uri": format!("{base}/oauth/callback"),
            "response_type": "code",
            "scope": "identify",
            "state": st,
            "code_challenge": challenge,
            "code_challenge_method": "S256",
            "approve": true,
        });
        api_call(
            &self.state,
            cx,
            move |api| async move { api.oauth_authorize(&body).await },
            move |this: &mut Self, r, cx| {
                let code = r
                    .ok()
                    .and_then(|v| v["redirect"].as_str().and_then(|u| code_from(u, &st)));
                let Some(code) = code else {
                    this.busy = false;
                    this.error = Some(Self::unreachable());
                    cx.notify();
                    return;
                };
                call(
                    cx,
                    Op::Create,
                    "/api/session".into(),
                    Some(json!({ "code": code, "verifier": verifier })),
                    |this: &mut Self, r, cx| {
                        this.busy = false;
                        match r.ok().and_then(|v| {
                            Some((
                                v["session"].as_str()?.to_owned(),
                                v["expires_in"].as_u64().unwrap_or(0),
                            ))
                        }) {
                            Some(session) => {
                                set_session(Some(session));
                                this.ready = true;
                                this.load(cx);
                            }
                            None => this.error = Some(Self::unreachable()),
                        }
                        cx.notify();
                    },
                );
            },
        );
        cx.notify();
    }

    fn base(&self) -> String {
        format!("/api/servers/{}", zrzur_core::api::seg(&self.server))
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        if self.meta.as_ref().is_none_or(|m| m.is_err()) {
            call(
                cx,
                Op::Read,
                "/api/meta".into(),
                None,
                |this: &mut Self, r, cx| {
                    this.meta = Some(r);
                    cx.notify();
                },
            );
        }
        self.refetch(cx);
    }

    fn refetch(&mut self, cx: &mut Context<Self>) {
        call(cx, Op::Read, self.base(), None, |this: &mut Self, r, cx| {
            if matches!(r, Err(401)) {
                this.ready = false;
            }
            this.data = Some(r);
            cx.notify();
        });
    }

    /// `apply`: the page shows the server's answer, or says what went wrong.
    fn apply(&mut self, method: Op, path: String, body: Value, cx: &mut Context<Self>) {
        self.error = None;
        call(cx, method, path, Some(body), |this: &mut Self, r, cx| {
            match r {
                Ok(v) => {
                    if let Some(Ok(data)) = &mut this.data
                        && !v["config"].is_null()
                    {
                        data["config"] = v["config"].clone();
                    }
                }
                Err(401) => this.ready = false,
                Err(_) => {
                    this.error =
                        Some(t("That change wasn't saved. Check it and try again.").into_owned())
                }
            }
            cx.notify();
        });
        cx.notify();
    }

    fn change_module(&mut self, module: &str, patch: Value, cx: &mut Context<Self>) {
        let path = format!("{}/modules/{}", self.base(), zrzur_core::api::seg(module));
        self.apply(Op::Change, path, patch, cx);
    }

    fn change_global(&mut self, patch: Value, cx: &mut Context<Self>) {
        let path = format!("{}/global", self.base());
        self.apply(Op::Change, path, patch, cx);
    }

    fn config(&self) -> Value {
        match &self.data {
            Some(Ok(d)) => d["config"].clone(),
            _ => Value::Null,
        }
    }

    /// A text box saved.
    fn commit(&mut self, c: Commit, value: String, cx: &mut Context<Self>) {
        let config = self.config();
        match c {
            Commit::Timezone => {
                if config["global"]["timezone"].as_str() != Some(value.as_str()) {
                    self.change_global(json!({ "timezone": value }), cx);
                }
            }
            Commit::Int { module, key } => {
                let Ok(n) = value.trim().parse::<i64>() else {
                    return;
                };
                if config["modules"][&module]["settings"][&key].as_i64() != Some(n) {
                    self.change_module(&module, json!({ "settings": { key: n } }), cx);
                }
            }
            Commit::Text { module, key } => {
                if config["modules"][&module]["settings"][&key]
                    .as_str()
                    .unwrap_or_default()
                    != value
                {
                    self.change_module(&module, json!({ "settings": { key: value } }), cx);
                }
            }
            Commit::Lines { module, key } => {
                let lines: Vec<String> = value
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(str::to_owned)
                    .collect();
                if config["modules"][&module]["settings"][&key] != json!(lines) {
                    self.change_module(&module, json!({ "settings": { key: lines } }), cx);
                }
            }
            Commit::Message { module, key, lang } => {
                let old = &config["modules"][&module]["messages"][&key];
                if old[&lang].as_str().unwrap_or_default() == value {
                    return;
                }
                let mut both = old.as_object().cloned().unwrap_or_else(Map::new);
                both.insert(lang, json!(value));
                self.change_module(
                    &module,
                    json!({ "messages": { key: Value::Object(both) } }),
                    cx,
                );
            }
        }
    }

    /// A one-line box (made once per key).
    fn input(
        &mut self,
        key: String,
        initial: String,
        c: Commit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        if let Some(i) = self.inputs.get(&key) {
            return i.clone();
        }
        let input = cx.new(|cx| InputState::new(window, cx).default_value(initial));
        cx.subscribe(
            &input,
            move |this: &mut Self, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                    let v = input.read(cx).value().to_string();
                    this.commit(c.clone(), v, cx);
                }
            },
        )
        .detach();
        self.inputs.insert(key, input.clone());
        input
    }

    /// A three-line box (made once per key).
    fn area(
        &mut self,
        key: String,
        initial: String,
        placeholder: String,
        c: Commit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextareaState> {
        if let Some(a) = self.areas.get(&key) {
            return a.clone();
        }
        let area = cx.new(|cx| {
            let mut s = TextareaState::new(window, cx)
                .rows(3)
                .placeholder(placeholder);
            s.set_value(initial, window, cx);
            s
        });
        cx.subscribe(&area, move |this: &mut Self, area, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Blur) {
                let v = area.read(cx).value().to_string();
                this.commit(c.clone(), v, cx);
            }
        })
        .detach();
        self.areas.insert(key, area.clone());
        area
    }

    /// `downloadJson`: asks where, then writes the answer of `path`.
    fn export(&mut self, path: String, name: String, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let r = crate::runtime::run(request(Op::Read, path, None))
                .await
                .unwrap_or(Err(0));
            let data = match r {
                Ok(d) => d,
                Err(status) => {
                    let _ = this.update(cx, |this, cx| {
                        if status == 401 {
                            this.ready = false;
                        } else {
                            this.error = Some(Self::unreachable());
                        }
                        cx.notify();
                    });
                    return;
                }
            };
            let Ok(rx) = this.update(cx, |_, cx| {
                cx.prompt_for_new_path(&downloads(), Some(&name))
            }) else {
                return;
            };
            let Ok(Ok(Some(file))) = rx.await else { return };
            let text = serde_json::to_string_pretty(&data).unwrap_or_default();
            let _ = std::fs::write(file, text);
        })
        .detach();
    }

    /// "Load settings file"
    fn import(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Load settings file").into_owned().into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let parsed = std::fs::read_to_string(&path)
                .ok()
                .and_then(|s| serde_json::from_str::<Value>(&s).ok());
            let _ = this.update(cx, |this, cx| match parsed {
                Some(data) => {
                    this.file_problem = None;
                    let path = format!("{}/import", this.base());
                    this.apply(Op::Create, path, data, cx);
                }
                None => {
                    this.file_problem = Some(t("That file can't be read.").into_owned());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn roles(&self, cx: &App) -> Vec<Choice> {
        super::channel::ordered_roles(self.state.read(cx), &self.server)
            .into_iter()
            .map(|(id, r)| (id, r.name))
            .collect()
    }

    fn channels(&self, cx: &App) -> Vec<Choice> {
        super::joining::text_channels(self.state.read(cx), &self.server)
    }
}

fn downloads() -> std::path::PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|h| std::path::PathBuf::from(h).join("Downloads"))
        .unwrap_or_else(std::env::temp_dir)
}

// ------------------------------------------------------------- parts

fn note(p: &Palette, s: impl Into<SharedString>) -> AnyElement {
    start(
        div()
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(p.fg_muted),
    )
    .child(s.into())
    .into_any_element()
}

fn label(p: &Palette, s: impl Into<SharedString>) -> gpui::Div {
    start(
        div()
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.fg_secondary),
    )
    .child(s.into())
}

/// `TextField`'s look around a box.
fn boxed(p: &Palette, title: String, inner: AnyElement, _tall: bool) -> AnyElement {
    v_flex()
        .w_full()
        .gap(px(6.))
        .child(label(p, title))
        // (lane inputs) `inner` is the whole field, in the app's one look
        .child(inner)
        .into_any_element()
}

/// `Grid`: buttons in columns of at least 160.
fn grid(items: Vec<AnyElement>) -> AnyElement {
    hrow()
        .w_full()
        .flex_wrap()
        .gap(px(8.))
        .children(
            items
                .into_iter()
                .map(|e| div().flex_1().min_w(px(160.)).child(e)),
        )
        .into_any_element()
}

/// `FloatingSelect`: a label over a select.
fn labelled_select(
    p: &Palette,
    id: String,
    title: String,
    value: String,
    items: Vec<(String, String)>,
    chosen: String,
    w: WeakEntity<AssistantPage>,
    pick: Rc<dyn Fn(&mut AssistantPage, String, &mut Context<AssistantPage>)>,
) -> AnyElement {
    v_flex()
        .w_full()
        .gap(px(6.))
        .child(label(p, title))
        .child(parts::select(
            p,
            SharedString::from(id),
            value,
            320.,
            move |mut menu, _, _| {
                for (v, name) in items.clone() {
                    let (w, pick) = (w.clone(), pick.clone());
                    menu = menu.item(SelectItem::new(name).checked(v == chosen).on_click(
                        move |_, _, cx| {
                            let _ = w.update(cx, |this, cx| pick(this, v.clone(), cx));
                        },
                    ));
                }
                menu
            },
        ))
        .into_any_element()
}

/// `PickOne`: one channel or role, or none.
fn pick_one(
    p: &Palette,
    id: String,
    title: String,
    value: Option<String>,
    choices: Vec<Choice>,
    w: WeakEntity<AssistantPage>,
    on: Rc<dyn Fn(&mut AssistantPage, Value, &mut Context<AssistantPage>)>,
) -> AnyElement {
    let none = t("None").into_owned();
    let shown = value
        .as_ref()
        .map(|v| {
            choices
                .iter()
                .find(|c| &c.0 == v)
                .map(|c| c.1.clone())
                .unwrap_or_else(|| v.clone())
        })
        .unwrap_or_else(|| none.clone());
    let mut items = vec![(String::new(), none)];
    items.extend(choices);
    let pick: Rc<dyn Fn(&mut AssistantPage, String, &mut Context<AssistantPage>)> =
        Rc::new(move |this, v, cx| on(this, if v.is_empty() { Value::Null } else { json!(v) }, cx));
    labelled_select(
        p,
        id,
        title,
        shown,
        items,
        value.unwrap_or_default(),
        w,
        pick,
    )
}

/// `PickMany`: chips to remove, a menu to add.
fn pick_many(
    p: &Palette,
    id: String,
    title: String,
    value: Vec<String>,
    choices: Vec<Choice>,
    w: WeakEntity<AssistantPage>,
    on: Rc<dyn Fn(&mut AssistantPage, Vec<String>, &mut Context<AssistantPage>)>,
) -> AnyElement {
    let name_of = |v: &str| {
        choices
            .iter()
            .find(|c| c.0 == v)
            .map(|c| c.1.clone())
            .unwrap_or_else(|| v.to_owned())
    };
    let left: Vec<(String, String)> = choices
        .iter()
        .filter(|c| !value.contains(&c.0))
        .cloned()
        .collect();
    let add = {
        let (value, on) = (value.clone(), on.clone());
        let pick: Rc<dyn Fn(&mut AssistantPage, String, &mut Context<AssistantPage>)> =
            Rc::new(move |this, v, cx| {
                if !v.is_empty() {
                    let mut next = value.clone();
                    next.push(v);
                    on(this, next, cx);
                }
            });
        labelled_select(
            p,
            format!("{id}-add"),
            title,
            t("Add…").into_owned(),
            left,
            String::new(),
            w.clone(),
            pick,
        )
    };
    let chips: Vec<AnyElement> = value
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let (w, on, value, v) = (w.clone(), on.clone(), value.clone(), v.clone());
            parts::button(
                p,
                SharedString::from(format!("{id}-chip-{i}")),
                format!("{} ×", name_of(&v)),
                Variant::Tonal,
            )
            .on_click(move |_, _, cx| {
                let next: Vec<String> = value.iter().filter(|x| **x != v).cloned().collect();
                let _ = w.update(cx, |this, cx| on(this, next, cx));
            })
            .into_any_element()
        })
        .collect();
    v_flex()
        .w_full()
        .min_w_0()
        .gap(px(8.))
        .child(add)
        .when(!chips.is_empty(), |d| {
            d.child(hrow().w_full().flex_wrap().gap(px(8.)).children(chips))
        })
        .into_any_element()
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn opt_str(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_owned)
}

fn value_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

// ------------------------------------------------------------- render

impl Render for AssistantPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let manage = have(self.state.read(cx), &self.server, bits::MANAGE_SERVER);
        if !manage {
            return page_stack().child(note(
                &p,
                t("Only people who manage the server can change this.").into_owned(),
            ));
        }
        if !self.ready {
            return page_stack().child(self.connect_section(&p, cx));
        }
        let phase = match &self.data {
            None => 0,
            Some(Err(404)) => 1,
            Some(Err(_)) => 2,
            Some(Ok(_)) => 3,
        };
        match phase {
            0 => page_stack().child(kit::progress(&p)),
            1 => {
                let bot = service().map(|s| s.1).unwrap_or_default();
                let href = crate::ui::own_links::bot(&bot, None);
                page_stack().child(
                    hrow()
                        .flex_wrap()
                        .gap(px(4.))
                        .child(note(
                            &p,
                            t("Add Zrzur Assistant to this server first.").into_owned(),
                        ))
                        .child(
                            div()
                                .id("assistant-add-it")
                                .text_size(px(13.))
                                .line_height(px(18.))
                                .text_color(p.accent_text)
                                .cursor_pointer()
                                .hover(|d| d.underline())
                                .child(t("Add it").into_owned())
                                .on_click(move |_, window, cx| {
                                    crate::ui::link_open::open_user_link(&href, &href, window, cx)
                                }),
                        ),
                )
            }
            2 => page_stack().child(error_text(&p, Self::unreachable())),
            _ => {
                let config = self.config();
                let module = self.open.clone().and_then(|id| {
                    let m = self.meta.as_ref()?.as_ref().ok()?["modules"]
                        .as_array()?
                        .iter()
                        .find(|m| m["id"].as_str() == Some(id.as_str()))?
                        .clone();
                    Some(m)
                });
                match module {
                    Some(m) => self.module_page(&p, &m, &config, window, cx),
                    None => self.overview(&p, &config, window, cx),
                }
            }
        }
    }
}

impl AssistantPage {
    fn connect_section(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let w = cx.entity().downgrade();
        let button = parts::row_button(
            p,
            "assistant-connect",
            t("Connect").into_owned(),
            Variant::Filled,
        )
        .when(self.busy, |d| d.opacity(0.5))
        .on_click(move |_, _, cx| {
            let _ = w.update(cx, |this, cx| this.sign_in(cx));
        });
        let mut sec = parts::untitled().row(
            row("assistant-connect-row", t("Connect Zrzur Assistant").into_owned())
                .icon(L::Bot)
                .description(t("It learns your username, so it knows you may change these settings. You can remove it under Connected apps.").into_owned())
                .control(button),
        );
        if let Some(e) = &self.error {
            sec = sec.child(
                div()
                    .px(px(16.))
                    .pb(px(12.))
                    .child(error_text(p, e.clone())),
            );
        }
        sec.render(p)
    }

    fn overview(
        &mut self,
        p: &Palette,
        config: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let w = cx.entity().downgrade();
        let data = match &self.data {
            Some(Ok(d)) => d.clone(),
            _ => Value::Null,
        };
        let modules: Vec<Value> = self
            .meta
            .as_ref()
            .and_then(|m| m.as_ref().ok())
            .and_then(|m| m["modules"].as_array().cloned())
            .unwrap_or_default()
            .into_iter()
            .filter(|m| m["group"].as_str() != Some("core"))
            .collect();

        let mut stack = page_stack();
        if let Some(e) = &self.error {
            stack = stack.child(error_text(p, e.clone()));
        }

        // Overview (`Health`)
        stack = stack.child(anchor(
            p,
            "assistant-health",
            Some(t("Overview").into_owned().into()),
            Some(
                t("What the Assistant needs, and what happened lately.")
                    .into_owned()
                    .into(),
            ),
            None,
            self.health(p, &data, config, cx),
        ));

        // Quick setup
        let presets: Vec<AnyElement> = strings(&data["presets"])
            .into_iter()
            .enumerate()
            .map(|(i, preset)| {
                let w = w.clone();
                parts::button(
                    p,
                    SharedString::from(format!("assistant-preset-{i}")),
                    preset_word(&preset),
                    Variant::Tonal,
                )
                .on_click(move |_, _, cx| {
                    let preset = preset.clone();
                    let _ = w.update(cx, |this, cx| {
                        let path = format!("{}/wizard", this.base());
                        this.apply(Op::Create, path, json!({ "preset": preset }), cx);
                    });
                })
                .into_any_element()
            })
            .collect();
        stack = stack.child(anchor(
            p,
            "assistant-wizard",
            Some(t("Quick setup").into_owned().into()),
            Some(
                t("Pick what your server is like; modules turn on to match.")
                    .into_owned()
                    .into(),
            ),
            None,
            grid(presets),
        ));

        // the module groups
        for group in GROUPS {
            let mut sec = parts::untitled();
            for m in modules
                .iter()
                .filter(|m| m["group"].as_str() == Some(group))
            {
                let id = m["id"].as_str().unwrap_or_default().to_owned();
                let (name, line) = module_words(&id).unwrap_or_else(|| (id.clone(), String::new()));
                let on = config["modules"][&id]["enabled"].as_bool().unwrap_or(false);
                let (w1, w2, id1, id2) = (w.clone(), w.clone(), id.clone(), id.clone());
                let controls = hrow()
                    .items_center()
                    .gap(px(12.))
                    .child(parts::toggle(
                        p,
                        SharedString::from(format!("assistant-on-{id}")),
                        on,
                        move |enabled, _, cx| {
                            let _ = w1.update(cx, |this, cx| {
                                this.change_module(&id1, json!({ "enabled": enabled }), cx)
                            });
                        },
                    ))
                    .child(
                        parts::button(
                            p,
                            SharedString::from(format!("assistant-open-{id}")),
                            t("Configure").into_owned(),
                            Variant::Tonal,
                        )
                        .on_click(move |_, _, cx| {
                            let _ = w2.update(cx, |this, cx| {
                                this.open = Some(id2.clone());
                                this.tab = "settings";
                                this.error = None;
                                cx.notify();
                            });
                        }),
                    );
                let mut r =
                    row(SharedString::from(format!("assistant-mod-{id}")), name).control(controls);
                if !line.is_empty() {
                    r = r.description(line);
                }
                sec = sec.row(r);
            }
            stack = stack.child(anchor(
                p,
                format!("assistant-{group}"),
                Some(group_word(group).into()),
                None,
                None,
                sec.render(p),
            ));
        }

        // General
        let general = self.global(p, config, window, cx);
        stack = stack.child(anchor(
            p,
            "assistant-global",
            Some(t("General").into_owned().into()),
            Some(
                t("Language, time and who counts as staff.")
                    .into_owned()
                    .into(),
            ),
            None,
            general,
        ));

        // Settings file
        let (w1, w2) = (w.clone(), w.clone());
        let base = self.base();
        let mut backup = v_flex().w_full().gap(px(16.)).child(grid(vec![
            parts::button(
                p,
                "assistant-save-file",
                t("Save settings file").into_owned(),
                Variant::Tonal,
            )
            .on_click(move |_, _, cx| {
                let path = format!("{base}/export");
                let _ = w1.update(cx, |this, cx| {
                    this.export(path, "zrzur-assistant-settings.json".into(), cx)
                });
            })
            .into_any_element(),
            parts::button(
                p,
                "assistant-load-file",
                t("Load settings file").into_owned(),
                Variant::Tonal,
            )
            .on_click(move |_, _, cx| {
                let _ = w2.update(cx, |this, cx| this.import(cx));
            })
            .into_any_element(),
        ]));
        if let Some(problem) = &self.file_problem {
            backup = backup.child(error_text(p, problem.clone()));
        }
        let changes = data["overview"]["changes"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if !changes.is_empty() {
            let mut log = v_flex()
                .w_full()
                .gap(px(2.))
                .when(crate::ui::is_rtl(), |d| d.pr(px(16.)))
                .when(!crate::ui::is_rtl(), |d| d.pl(px(16.)));
            for c in changes {
                let at = kit::ms(&c["at"])
                    .map(|ms| {
                        crate::ui::time::timestamp(
                            ms / 1000,
                            zrzur_markdown::TimestampStyle::ShortDateTime,
                        )
                        .trim()
                        .to_owned()
                    })
                    .unwrap_or_default();
                log = log.child(note(
                    p,
                    format!(
                        "{at} \u{2068}{}\u{2069}",
                        c["what"].as_str().unwrap_or_default()
                    ),
                ));
            }
            backup = backup.child(log);
        }
        stack.child(anchor(
            p,
            "assistant-backup",
            Some(t("Settings file").into_owned().into()),
            Some(
                t("Save these settings as a file, or load them back.")
                    .into_owned()
                    .into(),
            ),
            None,
            backup,
        ))
    }

    fn health(
        &self,
        p: &Palette,
        data: &Value,
        config: &Value,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let missing = strings(&data["health"]["missing"]);
        let above = strings(&data["health"]["rolesAbove"]);
        let w = cx.entity().downgrade();
        let s = self.state.read(cx);
        let user_name = |id: &str| {
            crate::ui::people::username(s, id)
                .unwrap_or_else(|| crate::ui::people::name(s, id, None))
        };
        let mut sec = parts::untitled();
        let mut first = row(
            "assistant-perms",
            if missing.is_empty() {
                t("All permissions are in place")
            } else {
                t("Some permissions are missing")
            }
            .into_owned(),
        )
        .icon_el(
            Icon::new(if missing.is_empty() {
                L::CircleCheck
            } else {
                L::CircleAlert
            })
            .size(px(20.))
            .text_color(if missing.is_empty() {
                p.success
            } else {
                p.warning
            }),
        )
        .control(
            parts::button(
                p,
                "assistant-check",
                t("Check again").into_owned(),
                Variant::Tonal,
            )
            .on_click(move |_, _, cx| {
                let _ = w.update(cx, |this, cx| this.refetch(cx));
            }),
        );
        if !missing.is_empty() {
            first = first.description(format!("\u{2068}{}\u{2069}", missing.join(", ")));
        }
        sec = sec.row(first);
        if !above.is_empty() {
            sec = sec.row(
                row(
                    "assistant-above",
                    t("These roles are above the Assistant").into_owned(),
                )
                .icon_el(
                    Icon::new(L::CircleAlert)
                        .size(px(20.))
                        .text_color(p.warning),
                )
                .description(format!("\u{2068}{}\u{2069}", above.join(", "))),
            );
        }
        let active: Vec<String> = MODULE_IDS
            .iter()
            .filter(|id| config["modules"][**id]["enabled"].as_bool() == Some(true))
            .map(|id| module_name(id))
            .collect();
        let cases: Vec<String> = data["overview"]["cases"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|c| {
                format!(
                    "#{} {} · {}",
                    c["number"],
                    case_word(c["action"].as_str().unwrap_or_default()),
                    user_name(c["target"].as_str().unwrap_or_default())
                )
            })
            .collect();
        let tickets: Vec<String> = data["overview"]["tickets"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|c| {
                format!(
                    "#{} · {}",
                    c["number"],
                    user_name(c["user"].as_str().unwrap_or_default())
                )
            })
            .collect();
        for (id, title, list) in [
            ("assistant-active", t("Active modules").into_owned(), active),
            ("assistant-cases", t("Recent cases").into_owned(), cases),
            (
                "assistant-tickets",
                t("Recent tickets").into_owned(),
                tickets,
            ),
        ] {
            let mut r = row(id, title);
            if !list.is_empty() {
                r = r.description(list.join("، "));
            }
            sec = sec.row(r);
        }
        sec.render(p)
    }

    fn global(
        &mut self,
        p: &Palette,
        config: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let w = cx.entity().downgrade();
        let g = &config["global"];
        let lang = g["language"].as_str().unwrap_or("ar").to_owned();
        let lang_name = LANGUAGES
            .iter()
            .find(|l| l.0 == lang)
            .map(|l| l.1.to_owned())
            .unwrap_or_else(|| lang.clone());
        let language = labelled_select(
            p,
            "assistant-language".into(),
            t("Language of the bot's messages").into_owned(),
            lang_name,
            LANGUAGES
                .iter()
                .map(|(id, name)| ((*id).to_owned(), (*name).to_owned()))
                .collect(),
            lang,
            w.clone(),
            Rc::new(|this, v, cx| this.change_global(json!({ "language": v }), cx)),
        );
        let tz = self.input(
            "g.timezone".into(),
            g["timezone"].as_str().unwrap_or_default().to_owned(),
            Commit::Timezone,
            window,
            cx,
        );
        let timezone = boxed(
            p,
            t("Time zone").into_owned(),
            crate::ui::kit::text_field::input_field(
                ("field", (&tz).entity_id()),
                &tz,
                crate::ui::kit::text_field::FieldLook::default().height(40.),
                false,
                window,
                cx,
            ),
            false,
        );
        let hijri = g["hijri"].as_bool().unwrap_or(false);
        let w1 = w.clone();
        let hijri_row = parts::untitled()
            .row(
                row("assistant-hijri", t("Use the Hijri calendar").into_owned()).control(
                    parts::toggle(p, "assistant-hijri-toggle", hijri, move |on, _, cx| {
                        let _ = w1.update(cx, |this, cx| {
                            this.change_global(json!({ "hijri": on }), cx)
                        });
                    }),
                ),
            )
            .render(p);
        let roles = self.roles(cx);
        let mut col = v_flex()
            .w_full()
            .gap(px(16.))
            .child(language)
            .child(timezone)
            .child(hijri_row);
        for tier in TIERS {
            col = col.child(pick_many(
                p,
                format!("assistant-staff-{tier}"),
                tier_word(tier),
                strings(&g["staff"][tier]),
                roles.clone(),
                w.clone(),
                Rc::new(move |this, v, cx| this.change_global(json!({ "staff": { tier: v } }), cx)),
            ));
        }
        col.into_any_element()
    }

    fn module_page(
        &mut self,
        p: &Palette,
        meta: &Value,
        config: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let w = cx.entity().downgrade();
        let id = meta["id"].as_str().unwrap_or_default().to_owned();
        let state = config["modules"][&id].clone();
        let (name, line) = module_words(&id).unwrap_or_else(|| (id.clone(), String::new()));
        let (w1, w2, id1) = (w.clone(), w.clone(), id.clone());
        let head = hrow()
            .w_full()
            .items_center()
            .gap(px(12.))
            .child(
                parts::button(p, "assistant-back", t("Back").into_owned(), Variant::Tonal)
                    .on_click(move |_, _, cx| {
                        let _ = w1.update(cx, |this, cx| {
                            this.open = None;
                            this.error = None;
                            cx.notify();
                        });
                    }),
            )
            .child(start(div().flex_1().min_w_0()).child(text(
                name,
                18.,
                24.,
                FontWeight::SEMIBOLD,
                p.fg_primary,
            )))
            .child(parts::toggle(
                p,
                "assistant-module-on",
                state["enabled"].as_bool().unwrap_or(false),
                move |enabled, _, cx| {
                    let _ = w2.update(cx, |this, cx| {
                        this.change_module(&id1, json!({ "enabled": enabled }), cx)
                    });
                },
            ));
        let mut stack = page_stack().child(head);
        if !line.is_empty() {
            stack = stack.child(note(p, line));
        }
        if let Some(e) = &self.error {
            stack = stack.child(error_text(p, e.clone()));
        }
        let tabs: Vec<(&'static str, SharedString, Option<L>)> = tabs_of(meta)
            .into_iter()
            .map(|tab| (tab, tab_word(tab).into(), None))
            .collect();
        if !tabs.iter().any(|tb| tb.0 == self.tab) {
            self.tab = "settings";
        }
        let w3 = w.clone();
        stack = stack.child(parts::segmented(
            p,
            "assistant-tabs",
            &self.tab,
            tabs,
            move |tab, _, cx| {
                let _ = w3.update(cx, |this, cx| {
                    this.tab = tab;
                    cx.notify();
                });
            },
        ));

        let mut fields = v_flex().w_full().min_w_0().gap(px(16.));
        match self.tab {
            "settings" => {
                let list = meta["fields"].as_array().cloned().unwrap_or_default();
                if list.is_empty() {
                    fields = fields.child(note(
                        p,
                        t("This module has no settings. Use its slash commands.").into_owned(),
                    ));
                }
                for f in list {
                    fields = fields.child(self.field_control(
                        p,
                        &id,
                        &f,
                        &state["settings"],
                        window,
                        cx,
                    ));
                }
            }
            "messages" => {
                fields = fields.child(note(
                    p,
                    t("Leave a box empty to use the standard text.").into_owned(),
                ));
                for m in meta["messages"].as_array().cloned().unwrap_or_default() {
                    let key = m["key"].as_str().unwrap_or_default().to_owned();
                    let mut group = v_flex().w_full().gap(px(16.)).child(start(text(
                        message_word(&key),
                        15.,
                        20.,
                        FontWeight::SEMIBOLD,
                        p.fg_primary,
                    )));
                    for (lang, language) in LANGUAGES {
                        let initial = state["messages"][&key][lang]
                            .as_str()
                            .unwrap_or_default()
                            .to_owned();
                        let commit = Commit::Message {
                            module: id.clone(),
                            key: key.clone(),
                            lang: lang.to_owned(),
                        };
                        let placeholder =
                            m["defaults"][lang].as_str().unwrap_or_default().to_owned();
                        let area = self.area(
                            format!("m.{id}.{key}.{lang}"),
                            initial,
                            placeholder,
                            commit,
                            window,
                            cx,
                        );
                        group = group.child(boxed(
                            p,
                            language.to_owned(),
                            crate::ui::kit::text_field::textarea_field(
                                ("area", (&area).entity_id()),
                                &area,
                                crate::ui::kit::text_field::FieldLook::default().height(80.),
                                window,
                                cx,
                            ),
                            true,
                        ));
                    }
                    fields = fields.child(group);
                }
            }
            "permissions" => {
                let (roles, channels) = (self.roles(cx), self.channels(cx));
                let (ida, idb) = (id.clone(), id.clone());
                fields = fields
                    .child(note(
                        p,
                        t("Empty lists follow the staff levels and work everywhere.").into_owned(),
                    ))
                    .child(pick_many(
                        p,
                        "assistant-allow-roles".into(),
                        t("Roles that may use this module").into_owned(),
                        strings(&state["allowRoles"]),
                        roles,
                        w.clone(),
                        Rc::new(move |this, v, cx| {
                            this.change_module(&ida, json!({ "allowRoles": v }), cx)
                        }),
                    ))
                    .child(pick_many(
                        p,
                        "assistant-allow-channels".into(),
                        t("Channels where its commands work").into_owned(),
                        strings(&state["allowChannels"]),
                        channels,
                        w.clone(),
                        Rc::new(move |this, v, cx| {
                            this.change_module(&idb, json!({ "allowChannels": v }), cx)
                        }),
                    ));
            }
            "log" => {
                let ida = id.clone();
                fields = fields.child(pick_one(
                    p,
                    "assistant-log-channel".into(),
                    t("Log channel").into_owned(),
                    opt_str(&state["logChannel"]),
                    self.channels(cx),
                    w.clone(),
                    Rc::new(move |this, v, cx| {
                        this.change_module(&ida, json!({ "logChannel": v }), cx)
                    }),
                ));
            }
            _ => fields = fields.child(self.data_tab(p, &id, &state, cx)),
        }
        stack.child(fields)
    }

    /// `DataTab`
    fn data_tab(
        &self,
        p: &Palette,
        module: &str,
        state: &Value,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let w = cx.entity().downgrade();
        let mut col = v_flex().w_full().gap(px(16.)).child(note(
            p,
            t("Data of a module that stays off is deleted after 30 days. The server owner gets a copy first. No IP addresses are ever kept.").into_owned(),
        ));
        if let Some(at) = kit::ms(&state["disabledAt"]) {
            col = col.child(note(
                p,
                tx(
                    "This module's data will be deleted on {0}.",
                    &[&kit::long_date(at + 30 * 86_400_000)],
                ),
            ));
        }
        let base = self.base();
        let (w1, m1) = (w.clone(), module.to_owned());
        let (state_e, server, m2) = (self.state.clone(), self.server.clone(), module.to_owned());
        col.child(grid(vec![
            parts::button(
                p,
                "assistant-export",
                t("Export data").into_owned(),
                Variant::Tonal,
            )
            .on_click(move |_, _, cx| {
                let path = format!("{base}/modules/{}/export", zrzur_core::api::seg(&m1));
                let name = format!("zrzur-assistant-{m1}.json");
                let _ = w1.update(cx, |this, cx| this.export(path, name, cx));
            })
            .into_any_element(),
            parts::button(
                p,
                "assistant-purge",
                t("Delete data now").into_owned(),
                Variant::Danger,
            )
            .on_click(move |_, window, cx| open_purge(&state_e, &server, &m2, window, cx))
            .into_any_element(),
        ]))
        .into_any_element()
    }

    /// `FieldControl`: one setting of a module, saved as soon as it changes.
    fn field_control(
        &mut self,
        p: &Palette,
        module: &str,
        f: &Value,
        settings: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let w = cx.entity().downgrade();
        let key = f["key"].as_str().unwrap_or_default().to_owned();
        let fid = format!("{module}.{key}");
        let title = field_word(&fid).unwrap_or_else(|| key.clone());
        let value = settings[&key].clone();
        let options: Option<Vec<Value>> = f["options"].as_array().cloned();
        let choice_name = |o: &Value| {
            option_word(&format!("{fid}.{}", value_text(o))).unwrap_or_else(|| value_text(o))
        };
        let el_id = format!("assistant-f-{module}-{key}");
        let (m, k) = (module.to_owned(), key.clone());
        let set: Rc<dyn Fn(&mut AssistantPage, Value, &mut Context<AssistantPage>)> =
            Rc::new(move |this, v, cx| {
                this.change_module(&m, json!({ "settings": { (k.clone()): v } }), cx)
            });
        match f["type"].as_str().unwrap_or_default() {
            "bool" => {
                let on = value.as_bool().unwrap_or(false);
                let (w1, set) = (w.clone(), set.clone());
                parts::untitled()
                    .row(
                        row(SharedString::from(el_id.clone()), title).control(parts::toggle(
                            p,
                            SharedString::from(format!("{el_id}-t")),
                            on,
                            move |on, _, cx| {
                                let set = set.clone();
                                let _ = w1.update(cx, |this, cx| set(this, json!(on), cx));
                            },
                        )),
                    )
                    .render(p)
            }
            "int" if options.is_some() => {
                let items: Vec<(String, String)> = options
                    .unwrap_or_default()
                    .iter()
                    .map(|o| (value_text(o), value_text(o)))
                    .collect();
                let pick: Rc<dyn Fn(&mut AssistantPage, String, &mut Context<AssistantPage>)> =
                    Rc::new(move |this, v, cx| {
                        if let Ok(n) = v.parse::<i64>() {
                            set(this, json!(n), cx);
                        }
                    });
                labelled_select(
                    p,
                    el_id,
                    title,
                    value_text(&value),
                    items,
                    value_text(&value),
                    w,
                    pick,
                )
            }
            "int" => {
                let input = self.input(
                    format!("f.{fid}"),
                    value_text(&value),
                    Commit::Int {
                        module: module.to_owned(),
                        key,
                    },
                    window,
                    cx,
                );
                boxed(
                    p,
                    title,
                    crate::ui::kit::text_field::input_field(
                        ("field", (&input).entity_id()),
                        &input,
                        crate::ui::kit::text_field::FieldLook::default().height(40.),
                        false,
                        window,
                        cx,
                    ),
                    false,
                )
            }
            "enum" => {
                let items: Vec<(String, String)> = options
                    .unwrap_or_default()
                    .iter()
                    .map(|o| (value_text(o), choice_name(o)))
                    .collect();
                let shown = items
                    .iter()
                    .find(|i| i.0 == value_text(&value))
                    .map(|i| i.1.clone())
                    .unwrap_or_else(|| value_text(&value));
                let pick: Rc<dyn Fn(&mut AssistantPage, String, &mut Context<AssistantPage>)> =
                    Rc::new(move |this, v, cx| set(this, json!(v), cx));
                labelled_select(p, el_id, title, shown, items, value_text(&value), w, pick)
            }
            "channel" => pick_one(p, el_id, title, opt_str(&value), self.channels(cx), w, set),
            "role" => pick_one(p, el_id, title, opt_str(&value), self.roles(cx), w, set),
            kind @ ("channels" | "roles") => {
                let choices = if kind == "channels" {
                    self.channels(cx)
                } else {
                    self.roles(cx)
                };
                pick_many(
                    p,
                    el_id,
                    title,
                    strings(&value),
                    choices,
                    w,
                    Rc::new(move |this, v, cx| set(this, json!(v), cx)),
                )
            }
            "list" if options.is_some() => {
                let choices: Vec<Choice> = options
                    .unwrap_or_default()
                    .iter()
                    .map(|o| (value_text(o), choice_name(o)))
                    .collect();
                pick_many(
                    p,
                    el_id,
                    title,
                    strings(&value),
                    choices,
                    w,
                    Rc::new(move |this, v, cx| set(this, json!(v), cx)),
                )
            }
            "list" => {
                let area = self.area(
                    format!("f.{fid}"),
                    strings(&value).join("\n"),
                    String::new(),
                    Commit::Lines {
                        module: module.to_owned(),
                        key,
                    },
                    window,
                    cx,
                );
                boxed(
                    p,
                    title,
                    crate::ui::kit::text_field::textarea_field(
                        ("area", (&area).entity_id()),
                        &area,
                        crate::ui::kit::text_field::FieldLook::default().height(80.),
                        window,
                        cx,
                    ),
                    true,
                )
            }
            _ => {
                let input = self.input(
                    format!("f.{fid}"),
                    value_text(&value),
                    Commit::Text {
                        module: module.to_owned(),
                        key,
                    },
                    window,
                    cx,
                );
                boxed(
                    p,
                    title,
                    crate::ui::kit::text_field::input_field(
                        ("field", (&input).entity_id()),
                        &input,
                        crate::ui::kit::text_field::FieldLook::default().height(40.),
                        false,
                        window,
                        cx,
                    ),
                    false,
                )
            }
        }
    }
}

// ------------------------------------------------------------- purge dialog

use crate::ui::modals::frame::{self, Action, ActionVariant, Frame, Size};

/// `ConfirmDialog` "Delete this module's data?"
struct PurgeDialog {
    server: String,
    module: String,
    busy: bool,
    error: Option<String>,
}

fn open_purge(
    _state: &Entity<AppState>,
    server: &str,
    module: &str,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|_| PurgeDialog {
        server: server.to_owned(),
        module: module.to_owned(),
        busy: false,
        error: None,
    });
    frame::open(window, cx, Size::Sm, false, view);
}

impl PurgeDialog {
    fn purge(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        let path = format!(
            "/api/servers/{}/modules/{}/purge",
            zrzur_core::api::seg(&self.server),
            zrzur_core::api::seg(&self.module)
        );
        cx.spawn_in(window, async move |this, cx| {
            let r = crate::runtime::run(request(Op::Create, path, Some(json!({}))))
                .await
                .unwrap_or(Err(0));
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match r {
                    Ok(_) => frame::close(window, cx),
                    Err(_) => this.error = Some(AssistantPage::unreachable()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for PurgeDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let w = cx.entity().downgrade();
        Frame::new("assistant-purge")
            .title(t("Delete this module's data?").into_owned())
            .disabled(self.busy)
            .error(self.error.clone())
            .action(Action::cancel().variant(ActionVariant::Text))
            .action(
                Action::new(t("Delete data").into_owned())
                    .variant(ActionVariant::Destructive)
                    .loading(self.busy)
                    .on_click(move |window, cx| {
                        let _ = w.update(cx, |this, cx| this.purge(window, cx));
                    }),
            )
            .child(note(&p, t("This can't be undone.").into_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64url_has_no_padding() {
        assert_eq!(b64url(b"f"), "Zg");
        assert_eq!(b64url(b"fo"), "Zm8");
        assert_eq!(b64url(b"foo"), "Zm9v");
        assert_eq!(b64url(&[0xfb, 0xff]), "-_8");
    }

    #[test]
    fn code_only_with_our_state() {
        assert_eq!(
            code_from("https://a.example/cb?code=abc&state=s1", "s1").as_deref(),
            Some("abc")
        );
        assert_eq!(
            code_from("https://a.example/cb?code=abc&state=s2", "s1"),
            None
        );
    }

    #[test]
    fn tabs_skip_empty_messages() {
        assert_eq!(
            tabs_of(&json!({ "messages": [] })),
            vec!["settings", "permissions", "log", "data"]
        );
        assert_eq!(tabs_of(&json!({ "messages": [{}] })).len(), 5);
    }
}
