//! (lane devportal) The bot's Verification tab, ported from
//! `settings/user/bots/ViewBot.tsx` (`BotVerificationTab`, `useBotRecord`),
//! `BotVerification.tsx` (status card, what a request needs, the request
//! form, how verification works), `verificationModel.ts`,
//! `verificationLinks.ts` and `badges/useProgramText.ts` (the lines and
//! failure codes the verification uses). The official server is
//! `official.rs` (`OfficialServer.tsx`, `officialLink.ts`).
//!
//! Routes: `GET /bots/:id` (intents, links, official server),
//! `GET /users/:id/profile` (the description), `GET|POST|PATCH|DELETE
//! /bots/:id/verification`.

#[path = "official.rs"]
mod official;

use std::rc::Rc;

use gpui::{
    AnyElement, AppContext, ClickEvent, Context, Entity, FontWeight, Hsla, InteractiveElement,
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
use zrzur_core::ApiError;
use zrzur_core::routes_ui::Op; // (lane infra) the core picks the verb
use zrzur_i18n::t;

use super::intents::intent_names;
use crate::state::{AppState, Route, SettingsTarget};
use crate::theme::Palette;
use crate::ui::home_kit::{self as kit, js};
use crate::ui::settings::parts::{self, Variant, hrow, row, section};

const DEVELOPER_TERMS_URL: &str = "https://zrzur.com/legal/developer-terms";
const GUIDELINES_URL: &str = "https://zrzur.com/legal/community-guidelines";
const APPEALS_URL: &str = "https://zrzur.com/legal/enforcement-appeals";

/// The server's limits for the statement (`DataBotVerification`)
const STATEMENT_MIN: usize = 20;
const STATEMENT_MAX: usize = 1000;

// ------------------------------------------------------------ model

/// `Stage`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stage {
    Draft,
    Waiting,
    Changes,
    Verified,
    Refused,
    Removed,
    Withdrawn,
}

/// `stageOf`: a verified bot may have a newer request for more intents.
fn stage_of(s: &Value) -> Stage {
    let status = s.get("request").and_then(|r| js(r, "status"));
    match status {
        Some("Pending") => return Stage::Waiting,
        Some("ChangesRequested") => return Stage::Changes,
        _ => {}
    }
    if verified(s) {
        return Stage::Verified;
    }
    match status {
        Some("Denied") => Stage::Refused,
        Some("Revoked") => Stage::Removed,
        Some("Withdrawn") => Stage::Withdrawn,
        _ => Stage::Draft,
    }
}

fn verified(s: &Value) -> bool {
    s.get("verified").and_then(Value::as_bool).unwrap_or(false)
}

/// `isOpen`
fn is_open(stage: Stage) -> bool {
    matches!(stage, Stage::Waiting | Stage::Changes)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn num(v: Option<&Value>) -> Option<i64> {
    v.and_then(|x| x.as_i64().or_else(|| x.as_f64().map(|f| f as i64)))
}

/// `canApplyNow`
fn can_apply_now(s: &Value, missing: i64) -> bool {
    if is_open(stage_of(s)) {
        return false;
    }
    if verified(s) {
        return missing != 0;
    }
    match num(s.get("can_apply_at")) {
        None | Some(0) => true,
        Some(at) => at <= now_ms(),
    }
}

/// `Requirement`
#[derive(Clone, Copy, PartialEq)]
enum Fix {
    Overview,
    Account,
}

#[derive(Clone)]
struct Requirement {
    code: &'static str,
    met: bool,
    fix: Option<Fix>,
}

/// `requirements`: the bot's own details first, then the owner's lines;
/// `owner` and `bot_active` only show when they fail.
fn requirements(
    description: &str,
    privacy: &str,
    terms: &str,
    checks: &[Value],
) -> Vec<Requirement> {
    let mut list = vec![
        Requirement {
            code: "description",
            met: !description.trim().is_empty(),
            fix: Some(Fix::Overview),
        },
        Requirement {
            code: "privacy",
            met: !privacy.trim().is_empty(),
            fix: Some(Fix::Overview),
        },
        Requirement {
            code: "terms",
            met: !terms.trim().is_empty(),
            fix: Some(Fix::Overview),
        },
    ];
    for code in ["email", "adult", "owner", "bot_active"] {
        // an older server sends no checklist: nothing to show for these
        let Some(line) = checks.iter().find(|c| js(c, "code") == Some(code)) else {
            continue;
        };
        let met = line.get("met").and_then(Value::as_bool) != Some(false);
        if (code == "owner" || code == "bot_active") && met {
            continue;
        }
        list.push(Requirement {
            code,
            met,
            fix: matches!(code, "email" | "adult").then_some(Fix::Account),
        });
    }
    list
}

/// `teamLines`: lines a person on the team weighs; they never stop a request
fn team_lines(checks: &[Value]) -> Vec<Value> {
    checks
        .iter()
        .filter(|c| matches!(js(c, "code"), Some("bot_age" | "legit_servers")))
        .cloned()
        .collect()
}

/// `charCount`: code points of the trimmed text
fn char_count(text: &str) -> usize {
    text.trim().chars().count()
}

/// `useProgramText().check` for the lines this tab shows
fn check_text(line: &Value) -> String {
    let value = num(line.get("value")).unwrap_or(0);
    let needed = num(line.get("needed")).unwrap_or(0);
    let nums =
        |key: &str| zrzur_i18n::t_args(key, &[("value", value.into()), ("needed", needed.into())]);
    match js(line, "code").unwrap_or("") {
        "owner" => t("You are its owner").into_owned(),
        "bot_active" => t("The bot is not suspended").into_owned(),
        "bot_age" => nums("Days since the bot was made: {value} of {needed}"),
        "legit_servers" => nums("Servers that count: {value} of {needed}"),
        "email" => t("Your e-mail address is confirmed").into_owned(),
        "adult" => t("You are 16 or older").into_owned(),
        "target" => t("The server or bot exists").into_owned(),
        other => other.to_owned(),
    }
}

/// `useProgramText().failure`
fn failure_text(code: &str) -> Option<String> {
    if code.starts_with("not_eligible:") {
        return Some(t("Not every line of the checklist is met yet.").into_owned());
    }
    let key = match code {
        "open_application" => "There is already an open application for this.",
        "already_approved" => "This already has the badge or mark.",
        "reapply_wait" => "After a refusal, a new application has to wait.",
        "too_many_open" => "You have three open applications. Finish or withdraw one first.",
        "not_authorized" => "Confirm that you may represent it before you send.",
        "https_link" => "Links must start with https:// and point to a public website.",
        "too_many_links" => "Add at most five links.",
        "not_editable" => "This application can't be changed now.",
        "changed_meanwhile" => "Something changed meanwhile. Reload and try again.",
        _ => return None,
    };
    Some(t(key).into_owned())
}

/// `failureCode`: the code of a `FailedValidation` answer
fn failure_code(e: &ApiError) -> Option<String> {
    let ApiError::Server { error, .. } = e else {
        return None;
    };
    let v = serde_json::to_value(error).ok()?;
    (js(&v, "type") == Some("FailedValidation"))
        .then(|| js(&v, "error").map(str::to_owned))
        .flatten()
}

// ------------------------------------------------------------ helpers

/// An API call whose failure keeps its type (the web reads `type` and the
/// failure code); `kit::load` only hands back the words.
pub(super) fn call<V, T, Fut>(
    state: &Entity<AppState>,
    cx: &mut Context<V>,
    run: impl FnOnce(zrzur_core::Api) -> Fut,
    done: impl FnOnce(&mut V, Result<T, ApiError>, &mut Context<V>) + 'static,
) where
    V: 'static,
    T: Send + 'static,
    Fut: std::future::Future<Output = Result<T, ApiError>> + Send + 'static,
{
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let fut = run(api);
    cx.spawn(
        async move |this: gpui::WeakEntity<V>, cx: &mut gpui::AsyncApp| {
            let result = match crate::runtime::run(fut).await {
                Ok(r) => r,
                Err(e) => Err(ApiError::Network(e.to_string())),
            };
            let _ = this.update(cx, |view, cx| done(view, result, cx));
        },
    )
    .detach();
}

/// `describeError`: the error in the person's language
pub(super) fn describe(e: &ApiError) -> String {
    crate::ui::modals::error_message(e)
}

/// A click on a marked part of a rich text.
pub(super) type Handler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut gpui::App)>;

/// How a `<n>…</n>` part of a Lingui text is drawn.
#[derive(Clone)]
pub(super) enum Part {
    /// left-to-right code (`<Code dir="ltr">`)
    Code,
    /// a link or button: semibold accent text
    Link(Handler),
}

/// A Lingui rich text (`… <0>{0}</0> …`) as words that wrap, the marked
/// parts drawn as `parts[n]` says.
pub(super) fn rich(
    id: &str,
    s: &str,
    size: f32,
    line: f32,
    color: Hsla,
    p: &Palette,
    parts: Vec<Part>,
) -> gpui::Div {
    let mut runs: Vec<(String, Option<usize>)> = Vec::new();
    let mut rest = s;
    while let Some(open) = rest.find('<') {
        let tag_end = rest[open..].find('>').map(|i| open + i);
        let index = tag_end.and_then(|e| rest[open + 1..e].parse::<usize>().ok());
        if let (Some(e), Some(n)) = (tag_end, index) {
            let close = format!("</{n}>");
            if let Some(c) = rest[e + 1..].find(&close) {
                runs.push((rest[..open].to_owned(), None));
                runs.push((rest[e + 1..e + 1 + c].to_owned(), Some(n)));
                rest = &rest[e + 1 + c + close.len()..];
                continue;
            }
        }
        runs.push((rest[..=open].to_owned(), None));
        rest = &rest[open + 1..];
    }
    runs.push((rest.to_owned(), None));
    let rtl = crate::ui::is_rtl();
    let mut words: Vec<AnyElement> = Vec::new();
    let mut key = 0usize;
    for (run, index) in runs {
        let part = index.and_then(|n| parts.get(n).cloned());
        // code stays one piece, read left to right
        let pieces: Vec<String> = if matches!(part, Some(Part::Code)) {
            vec![run.clone()]
        } else {
            run.split_inclusive(' ')
                .map(|w| {
                    if rtl {
                        w.trim_end().to_owned() + if w.ends_with(' ') { " " } else { "" }
                    } else {
                        w.to_owned()
                    }
                })
                .collect()
        };
        for piece in pieces {
            if piece.is_empty() {
                continue;
            }
            key += 1;
            match &part {
                Some(Part::Code) => words.push(
                    div()
                        .whitespace_nowrap()
                        .font_family(crate::ui::reading::code_font())
                        .text_color(p.fg_primary)
                        .child(piece.trim().to_owned())
                        .into_any_element(),
                ),
                Some(Part::Link(handler)) => {
                    let handler = handler.clone();
                    words.push(
                        div()
                            .id(SharedString::from(format!("{id}-{key}")))
                            .whitespace_nowrap()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.accent_text)
                            .cursor_pointer()
                            .hover(|s| s.underline())
                            .on_click(move |ev, window, cx| handler(ev, window, cx))
                            .child(directed(&piece))
                            .into_any_element(),
                    )
                }
                None => words.push(
                    div()
                        .whitespace_nowrap()
                        .child(directed(&piece))
                        .into_any_element(),
                ),
            }
        }
    }
    hrow()
        .flex_wrap()
        .items_baseline()
        .text_size(px(size))
        .line_height(px(line))
        .text_color(color)
        .children(words)
}

/// Arabic words keep their line's direction at the ends (`login.rs`'s
/// `directed`): between two RIGHT-TO-LEFT MARKs in right-to-left.
pub(super) fn directed(s: &str) -> String {
    if crate::ui::is_rtl()
        && s.chars()
            .any(|c| matches!(c, '\u{0590}'..='\u{08FF}' | '\u{FB1D}'..='\u{FEFF}'))
    {
        format!("\u{200F}{s}\u{200F}")
    } else {
        s.to_owned()
    }
}

/// A link to a page outside the app (`target="_blank"`).
pub(super) fn web_link(url: &'static str) -> Part {
    Part::Link(Rc::new(move |_, window, cx| {
        crate::ui::interactions::open_link(url, window, cx)
    }))
}

/// `TextField`'s label, 13/600 secondary.
pub(super) fn label(s: impl Into<SharedString>, p: &Palette) -> gpui::Div {
    kit::start(div())
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.fg_secondary)
        .child(crate::ui::dir_text::says(&Into::<SharedString>::into(s)))
}

/// `TextField`'s helper (12, muted) or its error (danger).
pub(super) fn helper(s: impl Into<SharedString>, error: bool, p: &Palette) -> gpui::Div {
    kit::start(div())
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(if error { p.danger } else { p.fg_muted })
        .child(crate::ui::dir_text::says(&Into::<SharedString>::into(s)))
}

/// `Refused`: 13/20 danger
pub(super) fn refused(s: impl Into<SharedString>, p: &Palette) -> gpui::Div {
    kit::start(div())
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(p.danger)
        .child(crate::ui::dir_text::says(&Into::<SharedString>::into(s)))
}

/// `Muted` (14, muted)
pub(super) fn muted(s: impl Into<SharedString>, p: &Palette) -> gpui::Div {
    kit::start(div())
        .text_size(px(14.))
        .text_color(p.fg_muted)
        .child(crate::ui::dir_text::says(&Into::<SharedString>::into(s)))
}

/// `SettingsFormPanel`: the panel with 16px inside.
pub(super) fn form_panel(p: &Palette) -> gpui::Div {
    parts::panel(p).p(px(16.)).gap(px(12.))
}

/// A disabled button: dimmed and not pressable.
pub(super) fn dim(b: gpui::Stateful<gpui::Div>, disabled: bool) -> gpui::Stateful<gpui::Div> {
    if disabled {
        b.opacity(0.5).cursor_default()
    } else {
        b
    }
}

// ------------------------------------------------------------ record

/// `BotRecord`: what `GET /bots/{id}` carries beside the SDK's bot.
#[derive(Clone, Default)]
pub(super) struct Record {
    pub privileged_intents: i64,
    pub approved_intents: i64,
    /// privacy, terms, website, support
    pub links: [String; 4],
    pub official_server: Option<String>,
    pub username: Option<String>,
}

fn record_of(v: &Value) -> Record {
    let bot = v.get("bot").unwrap_or(v);
    let link = |k: &str| js(bot, k).unwrap_or("").to_owned();
    Record {
        privileged_intents: num(bot.get("privileged_intents")).unwrap_or(0),
        approved_intents: num(bot.get("approved_intents")).unwrap_or(0),
        links: [
            link("privacy_policy_url"),
            link("terms_of_service_url"),
            link("website_url"),
            link("support_url"),
        ],
        official_server: js(bot, "official_server")
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        username: v
            .get("user")
            .and_then(|u| js(u, "username"))
            .map(str::to_owned),
    }
}

enum Load<T> {
    Loading,
    Failed,
    Done(T),
}

#[derive(Clone, Copy, PartialEq)]
enum Busy {
    Send,
    Withdraw,
}

// ------------------------------------------------------------ the tab

/// `BotVerificationTab`: one per open bot (rebuilt when the bot changes).
pub struct VerificationTab {
    state: Entity<AppState>,
    bot_id: String,
    record: Load<Record>,
    /// the bot's profile text
    description: String,
    /// the profile could not be read: the description is unknown, not missing
    description_failed: bool,
    verification: Load<Value>,
    editing: bool,
    statement: Entity<TextareaState>,
    agreed: bool,
    tried: bool,
    busy: Option<Busy>,
    error: Option<String>,
    notice: Option<String>,
    official: Entity<official::OfficialServer>,
}

impl VerificationTab {
    /// `bot` is the bot as `GET /bots/@me` lists it, `user` its user.
    pub fn new(
        state: Entity<AppState>,
        bot_id: String,
        bot: Value,
        user: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let statement = cx.new(|cx| {
            TextareaState::new(window, cx)
                .spell_checker(crate::ui::spellcheck::checker())
                .rows(5)
                .placeholder(t("What it does, who uses it, and what data it keeps").into_owned())
        });
        cx.subscribe_in(
            &statement,
            window,
            |_: &mut Self, _, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify();
                }
            },
        )
        .detach();
        // debug: `verify-statement <text>`, `verify-agree`, `verify-send`, `verify-withdraw`, `verify-edit`
        cx.subscribe_in(
            &state,
            window,
            |this: &mut Self, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    this.dev(&cmd.name, cmd.arg.trim(), window, cx);
                }
            },
        )
        .detach();
        // `!!props.bot.user?.verifiedBot`
        let is_verified = user
            .get("bot")
            .and_then(|b| b.get("verified"))
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || num(bot.get("flags")).unwrap_or(0) & 1 != 0;
        let username = js(&user, "username").map(str::to_owned);
        let st = state.clone();
        let id = bot_id.clone();
        let official =
            cx.new(|cx| official::OfficialServer::new(st, id, is_verified, username, window, cx));
        let mut this = Self {
            state,
            bot_id,
            record: Load::Loading,
            description: String::new(),
            description_failed: false,
            verification: Load::Loading,
            editing: false,
            statement,
            agreed: false,
            tried: false,
            busy: None,
            error: None,
            notice: None,
            official,
        };
        this.load_record(cx);
        this.load_description(cx);
        this.load_verification(cx);
        this
    }

    /// The tab opens again, or the bot changed on another tab: what the
    /// server has now, and what is typed here stays.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.official.update(cx, |o, cx| o.look_again(cx));
        self.load_record(cx);
        self.load_description(cx);
        if self.busy.is_none() {
            self.load_verification(cx);
        }
    }

    /// something typed or ticked and not sent
    pub fn has_unsaved(&self, cx: &gpui::App) -> bool {
        self.editing || self.agreed || !self.statement_text(cx).trim().is_empty()
    }

    /// `useBotRecord`
    fn load_record(&mut self, cx: &mut Context<Self>) {
        let bot = self.bot_id.clone();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.fetch_bot(&bot).await },
            |this: &mut Self, r, cx| {
                match r {
                    Ok(v) => {
                        let rec = record_of(&v);
                        let (linked, name) = (rec.official_server.clone(), rec.username.clone());
                        this.official
                            .update(cx, |o, cx| o.set_record(linked, name, cx));
                        this.record = Load::Done(rec);
                    }
                    // a failed refresh keeps what is known
                    Err(_) if matches!(this.record, Load::Done(_)) => {}
                    Err(_) => this.record = Load::Failed,
                }
                cx.notify();
            },
        );
    }

    /// `createProfileResource(bot.user)`: the description is the profile text
    fn load_description(&mut self, cx: &mut Context<Self>) {
        let bot = self.bot_id.clone();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.profile_json(&bot).await },
            |this: &mut Self, r, cx| {
                this.description_failed = r.is_err() && this.description.is_empty();
                if let Ok(v) = r {
                    this.description = js(&v, "content").unwrap_or("").to_owned();
                }
                cx.notify();
            },
        );
    }

    fn load_verification(&mut self, cx: &mut Context<Self>) {
        let bot = self.bot_id.clone();
        if matches!(self.verification, Load::Failed) {
            self.verification = Load::Loading;
        }
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.bot_verification_request(&bot, Op::Read, None).await },
            |this: &mut Self, r, cx| {
                this.verification = match r {
                    Ok(v) => Load::Done(v),
                    Err(_) if matches!(this.verification, Load::Done(_)) => return,
                    Err(_) => Load::Failed,
                };
                cx.notify();
            },
        );
    }

    fn current(&self) -> Option<&Value> {
        match &self.verification {
            Load::Done(v) => Some(v),
            _ => None,
        }
    }

    fn rec(&self) -> Option<&Record> {
        match &self.record {
            Load::Done(r) => Some(r),
            _ => None,
        }
    }

    fn enabled(&self) -> i64 {
        self.rec().map(|r| r.privileged_intents).unwrap_or(0)
    }

    /// `missingIntents`: switched on but not approved yet
    fn missing(&self) -> i64 {
        self.enabled() & !self.rec().map(|r| r.approved_intents).unwrap_or(0)
    }

    /// what a new request asks for: a verified bot only the new ones
    fn asked_intents(&self) -> i64 {
        if self.current().is_some_and(verified) {
            self.missing()
        } else {
            self.enabled()
        }
    }

    fn needs(&self) -> Vec<Requirement> {
        let links = self.rec().map(|r| r.links.clone()).unwrap_or_default();
        let checks = self
            .current()
            .and_then(|s| s.get("checks"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        requirements(&self.description, &links[0], &links[1], &checks)
    }

    fn blocked(&self) -> bool {
        self.needs().iter().any(|l| !l.met)
    }

    fn can_apply(&self) -> bool {
        self.current()
            .is_some_and(|s| can_apply_now(s, self.missing()))
    }

    fn stage(&self) -> Option<Stage> {
        self.current().map(stage_of)
    }

    /// the form is on screen: a new request, a request sent back, or an edit
    fn form_open(&self) -> bool {
        let stage = self.stage();
        (self.can_apply() && (stage != Some(Stage::Verified) || self.editing))
            || stage == Some(Stage::Changes)
            || (stage == Some(Stage::Waiting) && self.editing)
    }

    fn statement_text(&self, cx: &gpui::App) -> String {
        self.statement.read(cx).value().to_string()
    }

    fn statement_error(&self, cx: &gpui::App) -> Option<String> {
        if !self.tried {
            return None;
        }
        let n = char_count(&self.statement_text(cx));
        if n < STATEMENT_MIN {
            return Some(zrzur_i18n::t_args(
                "Write at least {STATEMENT_MIN} characters.",
                &[("STATEMENT_MIN", (STATEMENT_MIN as i64).into())],
            ));
        }
        if n > STATEMENT_MAX {
            return Some(zrzur_i18n::t_args(
                "At most {STATEMENT_MAX} characters.",
                &[("STATEMENT_MAX", (STATEMENT_MAX as i64).into())],
            ));
        }
        None
    }

    fn start_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self
            .current()
            .and_then(|s| s.get("request"))
            .and_then(|r| js(r, "statement"))
            .unwrap_or("")
            .to_owned();
        self.statement
            .update(cx, |s, cx| s.set_value(text, window, cx));
        self.tried = false;
        self.error = None;
        self.editing = true;
        cx.notify();
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        if self.busy.is_some() || self.rec().is_none() {
            return;
        }
        let Some(s) = self.current() else { return };
        let stage = stage_of(s);
        self.tried = true;
        self.error = None;
        self.notice = None;
        let open = is_open(stage);
        if self.statement_error(cx).is_some() || (!open && !self.agreed) {
            cx.notify();
            return;
        }
        if stage != Stage::Waiting && self.blocked() {
            cx.notify();
            return;
        }
        self.busy = Some(Busy::Send);
        cx.notify();
        let mut body =
            json!({ "statement": self.statement_text(cx).trim(), "intents": self.asked_intents() });
        let bot = self.bot_id.clone();
        let method = if open {
            // a request sent back goes into the queue again
            body["resubmit"] = json!(stage == Stage::Changes);
            Op::Change
        } else {
            Op::Create
        };
        call(
            &self.state,
            cx,
            move |api| async move { api.bot_verification_request(&bot, method, Some(body)).await },
            move |this: &mut Self, r, cx| {
                this.busy = None;
                match r {
                    Ok(next) => {
                        this.verification = Load::Done(next);
                        this.notice = Some(
                            if stage == Stage::Waiting {
                                t("Your request was updated.")
                            } else {
                                t("Your request was sent. A person on the Zrzur team will read it.")
                            }
                            .into_owned(),
                        );
                        this.editing = false;
                        this.tried = false;
                        this.agreed = false;
                    }
                    Err(e) => {
                        let code = failure_code(&e);
                        // the checklist changed meanwhile: show it as it is now
                        if code
                            .as_deref()
                            .is_some_and(|c| c.starts_with("not_eligible:"))
                        {
                            this.load_verification(cx);
                        }
                        this.error = Some(
                            code.as_deref()
                                .and_then(failure_text)
                                .unwrap_or_else(|| describe(&e)),
                        );
                    }
                }
                cx.notify();
            },
        );
    }

    fn withdraw(&mut self, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        self.busy = Some(Busy::Withdraw);
        self.error = None;
        self.notice = None;
        cx.notify();
        let bot = self.bot_id.clone();
        call(
            &self.state,
            cx,
            move |api| async move { api.bot_verification_request(&bot, Op::Withdraw, None).await },
            |this: &mut Self, r, cx| {
                this.busy = None;
                match r {
                    Ok(next) => {
                        this.verification = Load::Done(next);
                        this.editing = false;
                        this.notice = Some(
                            t("Your request was withdrawn. You can send a new one at any time.")
                                .into_owned(),
                        );
                    }
                    Err(e) => this.error = Some(describe(&e)),
                }
                cx.notify();
            },
        );
    }

    fn open_tab(&self, tab: &str, cx: &mut gpui::App) {
        let path = vec![self.bot_id.clone(), tab.to_owned()];
        self.state
            .update(cx, |s, cx| s.navigate(Route::Developers { path }, cx));
    }

    /// dev commands: `verify-statement <text>`, `verify-agree`, `verify-send`, `verify-withdraw`, `verify-edit`
    pub fn dev(
        &mut self,
        name: &str,
        arg: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match name {
            "verify-statement" => self
                .statement
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "verify-agree" => self.agreed = !self.agreed,
            "verify-send" => self.send(cx),
            "verify-withdraw" => self.withdraw(cx),
            "verify-edit" => self.start_edit(window, cx),
            _ => return false,
        }
        cx.notify();
        true
    }

    // -------------------------------------------------------- parts

    /// `StatusCard`
    fn status_card(&self, s: &Value, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let stage = stage_of(s);
        let (icon, tone) = match stage {
            Stage::Draft => (L::Badge, None),
            Stage::Waiting => (L::Hourglass, Some(p.warning)),
            Stage::Changes => (L::NotebookPen, Some(p.warning)),
            Stage::Verified => (L::BadgeCheck, Some(p.success)),
            Stage::Refused => (L::Ban, Some(p.danger)),
            Stage::Removed => (L::OctagonAlert, Some(p.danger)),
            Stage::Withdrawn => (L::RotateCcw, None),
        };
        // `SettingsStatus` shows danger as warning
        let pill_tone = tone.map(|c| if c == p.danger { p.warning } else { c });
        let stage_name = match stage {
            Stage::Draft => t("Not applied"),
            Stage::Waiting => t("In review"),
            Stage::Changes => t("Changes requested"),
            Stage::Verified => t("Verified"),
            Stage::Refused => t("Refused"),
            Stage::Removed => t("Mark removed"),
            Stage::Withdrawn => t("Withdrawn"),
        };
        let wait_until = num(s.get("can_apply_at")).filter(|at| *at > now_ms());
        let date = |at: i64| crate::ui::settings::setx_kit::long_date(at);
        let title = match stage {
            Stage::Draft => t("Not verified yet"),
            Stage::Waiting => t("Waiting for review"),
            Stage::Changes => t("Changes requested"),
            Stage::Verified => t("Verified"),
            Stage::Refused => t("Not verified this time"),
            Stage::Removed => t("The verified mark was removed"),
            Stage::Withdrawn => t("Request withdrawn"),
        };
        let with_date =
            |key: &str, at: i64| zrzur_i18n::t_args(key, &[("0", crate::ui::arg(date(at)))]);
        let text = match (stage, wait_until) {
            (Stage::Draft, _) => t("Check what a request needs below, then send it. A person on the Zrzur team reads every request.").into_owned(),
            (Stage::Waiting, _) => t("A person on the Zrzur team will read your request. You'll get a message from Zrzur when it is decided. Until then you can still change the bot and this request.").into_owned(),
            (Stage::Changes, _) => t("The team needs a few changes before it can verify the bot. Make them, then send the request again. There's no waiting time.").into_owned(),
            (Stage::Verified, _) => t("The mark shows next to the bot's name and it can join any number of servers. You can keep changing its details: changes go live at once, and the team is told about changed links or a new name so it can look again.").into_owned(),
            (Stage::Refused, Some(at)) => with_date("You can send a new request on {0}. Until then you can improve the bot and its details.", at),
            (Stage::Refused, None) => t("You can send a new request with more detail.").into_owned(),
            (Stage::Removed, Some(at)) => with_date("The bot is limited to 100 servers again. You can send a new request on {0}.", at),
            (Stage::Removed, None) => t("The bot is limited to 100 servers again. You can send a new request.").into_owned(),
            (Stage::Withdrawn, _) => t("You can send a new request whenever you're ready.").into_owned(),
        };
        let tone_color = tone.unwrap_or(p.fg_secondary);
        let head = hrow()
            .items_start()
            .gap(px(14.))
            // bare icon in the tone, no filled circle (Maher 2026-12-15)
            .child(
                div()
                    .flex_none()
                    .size(px(40.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Icon::new(icon).size(px(22.)).text_color(tone_color)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        kit::start(div())
                            .text_size(px(15.))
                            .line_height(px(22.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.fg_primary)
                            .child(crate::ui::dir_text::says(&title)),
                    )
                    .child(
                        kit::start(div())
                            .mt(px(2.))
                            .text_size(px(13.))
                            .line_height(px(20.))
                            .text_color(p.fg_secondary)
                            .child(crate::ui::dir_text::says(&text)),
                    ),
            );
        let request = s.get("request");
        let note = request
            .and_then(|r| js(r, "decision_note"))
            .filter(|n| {
                !n.is_empty() && matches!(stage, Stage::Changes | Stage::Refused | Stage::Removed)
            })
            .map(|n| {
                // `Note`: the reviewer's words, a 3px warning edge at the start
                hrow()
                    .relative()
                    .items_stretch()
                    .rounded(px(10.))
                    .bg(crate::ui::modals::frame::box_bg()) // (lane sweep) real surface, not a pale wash
                    .border_1()
                    .border_color(crate::ui::modals::frame::box_border())
                    // the 3 px edge takes the box's rounded corners
                    .child(crate::ui::kit::shape::start_stripe(3., p.warning, 10., 1.))
                    // the content keeps its place beside the edge
                    .child(div().flex_none().w(px(3.)))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(4.))
                            .py(px(12.))
                            .px(px(14.))
                            .child(
                                kit::start(div())
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.fg_muted)
                                    .child(t("The reviewer wrote").into_owned()),
                            )
                            .child(
                                kit::auto_dir(n)
                                    .text_size(px(14.))
                                    .line_height(px(21.))
                                    .text_color(p.fg_primary),
                            ),
                    )
            });
        let facts = request.filter(|_| stage != Stage::Draft).map(|r| {
            let fact = |name: String, value: String| {
                v_flex()
                    .min_w_0()
                    .child(
                        kit::start(div())
                            .text_size(px(12.))
                            .text_color(p.fg_muted)
                            .child(name),
                    )
                    .child(
                        kit::start(div())
                            .text_size(px(13.))
                            .text_color(p.fg_primary)
                            .child(value),
                    )
            };
            let mut row_ = hrow().flex_wrap().gap_x(px(24.)).gap_y(px(8.));
            if let Some(at) = num(r.get("created_at")) {
                row_ = row_.child(fact(t("Sent on").into_owned(), date(at)));
            }
            if let Some(at) = num(r.get("updated_at")).filter(|a| *a != 0) {
                row_ = row_.child(fact(t("Changed on").into_owned(), date(at)));
            }
            if let Some(at) = num(r.get("decided_at")).filter(|a| *a != 0 && !is_open(stage)) {
                row_ = row_.child(fact(t("Decided on").into_owned(), date(at)));
            }
            if is_open(stage) {
                let names = intent_names(num(r.get("intents")).unwrap_or(0));
                row_ = row_.child(fact(
                    t("Privileged intents asked for").into_owned(),
                    if names.is_empty() {
                        t("None").into_owned()
                    } else {
                        names
                    },
                ));
            }
            row_
        });
        // `actions`
        let mut actions: Vec<AnyElement> = vec![];
        let busy = self.busy.is_some();
        if stage == Stage::Waiting && !self.editing {
            let t1 = cx.entity().downgrade();
            let t2 = cx.entity().downgrade();
            actions.push(
                parts::icon_button(
                    &p,
                    "verify-edit",
                    L::Pencil,
                    t("Edit request").into_owned(),
                    Variant::Tonal,
                )
                .on_click(move |_, window, cx| {
                    let _ = t1.update(cx, |v, cx| v.start_edit(window, cx));
                })
                .into_any_element(),
            );
            actions.push(
                dim(
                    parts::button(
                        &p,
                        "verify-withdraw",
                        if self.busy == Some(Busy::Withdraw) {
                            t("Withdrawing…")
                        } else {
                            t("Withdraw")
                        }
                        .into_owned(),
                        Variant::Text,
                    ),
                    busy,
                )
                .on_click(move |_, _, cx| {
                    let _ = t2.update(cx, |v, cx| v.withdraw(cx));
                })
                .into_any_element(),
            );
        } else if stage == Stage::Changes {
            let t2 = cx.entity().downgrade();
            actions.push(
                dim(
                    parts::button(
                        &p,
                        "verify-withdraw",
                        t("Withdraw").into_owned(),
                        Variant::Text,
                    ),
                    busy,
                )
                .on_click(move |_, _, cx| {
                    let _ = t2.update(cx, |v, cx| v.withdraw(cx));
                })
                .into_any_element(),
            );
        } else if stage == Stage::Verified
            && self.missing() != 0
            && self.can_apply()
            && !self.editing
        {
            let t1 = cx.entity().downgrade();
            actions.push(
                parts::icon_button(
                    &p,
                    "verify-ask-intents",
                    L::ShieldCheck,
                    t("Ask for the new intents").into_owned(),
                    Variant::Tonal,
                )
                .on_click(move |_, window, cx| {
                    let _ = t1.update(cx, |v, cx| v.start_edit(window, cx));
                })
                .into_any_element(),
            );
        }
        let body = v_flex()
            .gap(px(14.))
            .p(px(16.))
            .child(head)
            .children(note)
            .children(facts)
            .when(!actions.is_empty(), |d| {
                d.child(hrow().flex_wrap().gap(px(8.)).children(actions))
            });
        section(t("Verification status").into_owned())
            .aside(parts::status(&p, stage_name.into_owned(), pill_tone))
            .child(body)
            .render(&p)
    }

    /// `Requirements`
    fn requirements(&self, s: &Value, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        // not read: none of it is "missing"
        let failed = matches!(self.record, Load::Failed) || self.description_failed;
        let loading = failed || matches!(self.record, Load::Loading);
        let mut sec = section(t("What a request needs").into_owned()).description(directed(&t(
            "Everything here can be fixed and changed at any time, also while a request waits.",
        )));
        if failed {
            let this = cx.entity().downgrade();
            sec = sec.row(
                row(
                    "verify-record-failed",
                    t("This application could not be loaded.").into_owned(),
                )
                .icon(L::TriangleAlert)
                .control(
                    parts::button(
                        &p,
                        "verify-record-retry",
                        t("Try again").into_owned(),
                        Variant::Tonal,
                    )
                    .on_click(move |_, _, cx| {
                        let _ = this.update(cx, |v, cx| v.refresh(cx));
                    }),
                ),
            );
        }
        for line in self.needs() {
            let (title, why) = match line.code {
                "description" => (
                    t("A description of the bot"),
                    t(
                        "People and the team see what the bot does. Write it in the bot's profile on the General tab.",
                    ),
                ),
                "privacy" => (
                    t("A privacy policy"),
                    t("It tells people what data the bot keeps, why and for how long (GDPR)."),
                ),
                "terms" => (
                    t("Terms of service"),
                    t("The rules people agree to when they use the bot."),
                ),
                "email" => (
                    t("A confirmed e-mail address"),
                    t("So the team can reach you about the bot."),
                ),
                "adult" => (
                    t("You are 16 or older"),
                    t("The person responsible for a verified bot must be 16 or older."),
                ),
                "owner" => (t("You own the bot"), t("Only the owner can ask.")),
                _ => (
                    t("The bot is not suspended"),
                    t("A suspended bot can't be verified."),
                ),
            };
            let icon = if loading {
                Icon::new(L::Circle)
                    .size(px(20.))
                    .text_color(p.fg_muted)
                    .into_any_element()
            } else if line.met {
                Icon::new(L::CircleCheck)
                    .size(px(20.))
                    .text_color(p.success)
                    .into_any_element()
            } else {
                Icon::new(L::Circle)
                    .size(px(20.))
                    .text_color(p.fg_muted)
                    .into_any_element()
            };
            let icon = div().when(loading, |d| d.opacity(0.4)).child(icon);
            let mut r = row(
                SharedString::from(format!("need-{}", line.code)),
                title.into_owned(),
            )
            .icon_el(icon)
            .description(directed(&why));
            if !loading
                && !line.met
                && let Some(fix) = line.fix
            {
                let this = cx.entity().downgrade();
                let st = self.state.clone();
                let label = if fix == Fix::Account {
                    t("Open account")
                } else {
                    t("Add")
                };
                r = r.control(
                    parts::button(
                        &p,
                        SharedString::from(format!("need-fix-{}", line.code)),
                        label.into_owned(),
                        Variant::Tonal,
                    )
                    .on_click(move |_, _, cx| {
                        if fix == Fix::Account {
                            st.update(cx, |s, cx| {
                                s.open_settings(SettingsTarget::User("account".into()), cx)
                            });
                        } else {
                            let _ = this.update(cx, |v, cx| v.open_tab("overview", cx));
                        }
                    }),
                );
            }
            sec = sec.row(r);
        }
        let team = team_lines(
            s.get("checks")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or(&[]),
        );
        if !team.is_empty() {
            let mut list = v_flex().gap(px(6.));
            for line in &team {
                list = list.child(
                    hrow()
                        .items_start()
                        .gap(px(8.))
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .text_color(p.fg_secondary)
                        .child(
                            div()
                                .mt(px(2.))
                                .flex_none()
                                .child(Icon::new(L::Users).size(px(16.))),
                        )
                        .child(kit::start(div()).flex_1().min_w_0().child(format!(
                            "{} · {}",
                            check_text(line),
                            t("a person checks it, it never stops a request")
                        ))),
                );
            }
            sec = sec.child(
                v_flex()
                    .pt(px(12.))
                    .px(px(16.))
                    .pb(px(14.))
                    .border_t_1()
                    .border_color(p.border_soft)
                    .child(
                        kit::start(div())
                            .mb(px(6.))
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.fg_muted)
                            .child(t("The team also looks at").into_owned()),
                    )
                    .child(list),
            );
        }
        sec.render(&p)
    }

    /// `RequestForm`
    fn request_form(&self, stage: Stage, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let open = is_open(stage);
        let title = match stage {
            Stage::Changes => t("Change your request"),
            Stage::Waiting => t("Edit your request"),
            _ => t("Your request"),
        };
        let statement = self.statement_text(cx);
        let statement_error = self.statement_error(cx);
        let count = char_count(&statement);
        let field = v_flex()
            .gap(px(6.))
            .child(label(t("About your bot").into_owned(), &p))
            .child(crate::ui::kit::text_field::textarea_field("bot-statement", &self.statement, crate::ui::kit::text_field::FieldLook::default(), window, cx))
            .child(
                hrow()
                    .gap(px(12.))
                    .items_start()
                    .child(helper(
                        statement_error.clone().unwrap_or_else(|| {
                            t("What it does, who uses it, what data it keeps and for how long, and why it needs each privileged intent.").into_owned()
                        }),
                        statement_error.is_some(),
                        &p,
                    ).flex_1())
                    .child(div().flex_none().text_size(px(12.)).text_color(if count > STATEMENT_MAX { p.danger } else { p.fg_muted }).child(format!("{count}/{STATEMENT_MAX}"))),
            );

        // `Summary`
        let intents = self.rec().map(|_| intent_names(self.asked_intents()));
        let t_bot = cx.entity().downgrade();
        let t_gen = cx.entity().downgrade();
        let inline_link = |id: &'static str, s: String, go: Rc<dyn Fn(&mut gpui::App)>| {
            div()
                .id(id)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.accent_text)
                .cursor_pointer()
                .hover(|d| d.underline())
                .on_click(move |_, _, cx| go(cx))
                .child(directed(&s))
        };
        let dt = |icon: L, s: String| {
            hrow()
                .items_center()
                .gap(px(6.))
                .mb(px(4.))
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.fg_primary)
                .child(Icon::new(icon).size(px(16.)))
                .child(directed(&s))
        };
        let intents_box = v_flex()
            .flex_1()
            .min_w(px(240.))
            .child(dt(
                L::ShieldCheck,
                t("Privileged intents in this request").into_owned(),
            ))
            .child(
                kit::start(div())
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(p.fg_secondary)
                    .child(crate::ui::dir_text::says(&match &intents {
                        None => t("Loading…").into_owned(),
                        Some(n) if n.is_empty() => {
                            t("None. Turn them on in the Bot tab first if your bot needs them.")
                                .into_owned()
                        }
                        Some(n) => n.clone(),
                    })),
            )
            .child(div().text_size(px(13.)).child(inline_link(
                "verify-to-bot",
                t("Change in the Bot tab").into_owned(),
                Rc::new(move |cx| {
                    let _ = t_bot.update(cx, |v, cx| v.open_tab("bot", cx));
                }),
            )));
        let links = self.rec().map(|r| r.links.clone()).unwrap_or_default();
        let link_line = |name: String, value: &str| {
            // its name in the reader's language, then the address left to right
            hrow()
                .flex_wrap()
                .gap(px(6.))
                .text_size(px(13.))
                .line_height(px(20.))
                .child(
                    div()
                        .text_color(p.fg_muted)
                        .child(directed(&format!("{name}:"))),
                )
                .child(if value.is_empty() {
                    div()
                        .text_color(p.fg_secondary)
                        .child(directed(&t("Not set")))
                } else {
                    div().text_color(p.fg_secondary).child(directed(value))
                })
        };
        let mut link_list = v_flex()
            .mb(px(4.))
            .child(link_line(t("Privacy policy").into_owned(), &links[0]))
            .child(link_line(t("Terms of service").into_owned(), &links[1]));
        if !links[2].is_empty() {
            link_list = link_list.child(link_line(t("Website").into_owned(), &links[2]));
        }
        if !links[3].is_empty() {
            link_list = link_list.child(link_line(t("Support").into_owned(), &links[3]));
        }
        let links_box = v_flex()
            .flex_1()
            .min_w(px(240.))
            .child(dt(L::Link, t("Links sent with the request").into_owned()))
            .child(link_list)
            .child(div().text_size(px(13.)).child(inline_link(
                "verify-to-general",
                t("Change on the General tab").into_owned(),
                Rc::new(move |cx| {
                    let _ = t_gen.update(cx, |v, cx| v.open_tab("overview", cx));
                }),
            )));
        let summary = hrow()
            .flex_wrap()
            .items_start()
            .gap(px(16.))
            .child(intents_box)
            .child(links_box);

        let agree_error = self.tried && !self.agreed && !open;
        let agree = (!open).then(|| {
            let this = cx.entity().downgrade();
            let on = self.agreed;
            v_flex()
                .gap(px(6.))
                .child(
                    hrow()
                        .id("verify-agree")
                        .items_start()
                        .gap(px(10.))
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            let _ = this.update(cx, |v, cx| {
                                v.agreed = !v.agreed;
                                cx.notify();
                            });
                        })
                        .child(div().flex_none().mt(px(1.)).child(Icon::new(if on { L::SquareCheck } else { L::Square }).size(px(18.)).text_color(if on { p.accent } else { p.fg_muted })))
                        .child(
                            rich(
                                "verify-agree-text",
                                &t("I confirm that what I wrote is true, and that the bot follows the <0>Developer Terms</0> and the <1>Community Guidelines</1>."),
                                14.,
                                20.,
                                p.fg_primary,
                                &p,
                                vec![web_link(DEVELOPER_TERMS_URL), web_link(GUIDELINES_URL)],
                            )
                            .flex_1()
                            .min_w_0(),
                        ),
                )
                .when(agree_error, |d| d.child(refused(t("Tick the box to confirm.").into_owned(), &p)))
        });
        let unread = self.rec().is_none() || self.description_failed;
        let blocked = stage != Stage::Waiting && !unread && self.blocked();
        let busy = self.busy == Some(Busy::Send);
        let send_label = if busy {
            t("Sending…")
        } else {
            match stage {
                Stage::Changes => t("Send again"),
                Stage::Waiting => t("Save changes"),
                _ => t("Send request"),
            }
        };
        let disabled = busy || blocked || unread;
        let t_send = cx.entity().downgrade();
        let mut submit = hrow()
            .map(crate::ui::kit::justify_row_end)
            .gap(px(8.))
            .flex_wrap();
        if self.editing {
            let t_cancel = cx.entity().downgrade();
            submit = submit.child(
                dim(
                    parts::button(&p, "verify-cancel", t("Cancel").into_owned(), Variant::Text),
                    busy,
                )
                .on_click(move |_, _, cx| {
                    let _ = t_cancel.update(cx, |v, cx| {
                        if v.busy.is_none() {
                            v.editing = false;
                            v.error = None;
                            cx.notify();
                        }
                    });
                }),
            );
        }
        submit = submit.child(
            dim(
                parts::button(&p, "verify-send", send_label.into_owned(), Variant::Filled),
                disabled,
            )
            .on_click(move |_, _, cx| {
                if !disabled {
                    let _ = t_send.update(cx, |v, cx| v.send(cx));
                }
            }),
        );
        let form = form_panel(&p)
            .gap(px(15.))
            .child(field)
            .child(summary)
            .children(agree)
            .when(blocked, |d| {
                d.child(refused(
                    t("Something in \"What a request needs\" is still missing.").into_owned(),
                    &p,
                ))
            })
            .children(self.error.clone().map(|e| refused(e, &p)))
            .child(submit);
        section(title.into_owned()).bare().child(form).render(&p)
    }

    /// `HowItWorks`
    fn how_it_works(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let appeal = rich(
            "verify-appeal",
            &t(
                "If the bot breaks the Developer Terms or the Community Guidelines, or its details no longer match what it does, the team can remove the mark and says why. If you think a decision is wrong, you can <0>appeal it</0>.",
            ),
            13.,
            18.,
            p.fg_muted,
            &p,
            vec![web_link(APPEALS_URL)],
        );
        section(t("How verification works").into_owned())
            .row(row("verify-how-gives", t("What it gives").into_owned()).icon(L::BadgeCheck).description(directed(&t("A verified mark next to the bot's name, no limit of 100 servers, and the privileged intents the team approved, also past 100 servers."))))
            .row(row("verify-how-long", t("How long it takes").into_owned()).icon(L::Clock).description(directed(&t("A person reads every request. There is no fixed time; Zrzur sends you a message when it is decided."))))
            .row(row("verify-how-answers", t("The possible answers").into_owned()).icon(L::NotebookPen).description(directed(&t("Verified; changes requested (fix them and send again, no waiting); or not verified (you can ask again after 7 days). Each answer other than verified comes with the reviewer's reason."))))
            .row(row("verify-how-later", t("Changing the bot later").into_owned()).icon(L::Pencil).description(directed(&t("Nothing is locked. Its description, links and other details can be changed in every state. On a verified bot, changes go live at once and the team is told about changed links or a new name so it can look again."))))
            .row(row("verify-how-removed", t("When the mark is removed").into_owned()).icon(L::TriangleAlert).description_el(appeal))
            .render(&p)
    }
}

impl Render for VerificationTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = crate::ui::colors(cx);
        let mut col = v_flex().w_full().gap(px(32.));
        match &self.verification {
            Load::Failed => {
                let this = cx.entity().downgrade();
                col = col.child(
                    section(t("Verification").into_owned())
                        .row(
                            row(
                                "verify-load-failed",
                                t("Couldn't load the verification.").into_owned(),
                            )
                            .icon(L::TriangleAlert)
                            .control(
                                parts::button(
                                    &p,
                                    "verify-retry",
                                    t("Try again").into_owned(),
                                    Variant::Tonal,
                                )
                                .on_click(move |_, _, cx| {
                                    let _ = this.update(cx, |v, cx| v.load_verification(cx));
                                }),
                            ),
                        )
                        .render(&p),
                );
            }
            Load::Loading => col = col.child(muted(t("Loading…").into_owned(), &p)),
            Load::Done(s) => {
                let s = s.clone();
                let stage = stage_of(&s);
                col = col.child(self.status_card(&s, cx));
                if let Some(n) = self.notice.clone() {
                    col = col.child(
                        hrow()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .text_color(p.fg_primary)
                            .child(
                                Icon::new(L::CircleCheck)
                                    .size(px(18.))
                                    .text_color(p.success),
                            )
                            .child(
                                kit::start(div())
                                    .flex_1()
                                    .child(crate::ui::dir_text::says(&n)),
                            ),
                    );
                }
                if (self.can_apply() && stage != Stage::Verified) || stage == Stage::Changes {
                    col = col.child(self.requirements(&s, cx));
                }
                if self.form_open() {
                    col = col.child(self.request_form(stage, window, cx));
                } else if let Some(e) = self.error.clone() {
                    col = col.child(refused(e, &p));
                }
                col = col.child(self.how_it_works(cx));
            }
        }
        // a verified bot's support server and its zrzur.cc link
        col.child(self.official.clone())
    }
}
