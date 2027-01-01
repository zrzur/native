//! Bot and app dialogs (lane dlgmsg), ported one to one from
//! `components/modal/modals/`:
//!
//! | web                                   | here                           |
//! |---------------------------------------|--------------------------------|
//! | `botName.ts`                          | [`bot_name_problem`]           |
//! | `BotNameField.tsx`                    | [`bot_name_field`]             |
//! | `addBotPermissions.ts`                | [`asked_groups`], [`has_bit`]  |
//! | `permissionTitles.ts`                 | [`permission_name`]            |
//! | `CreateBot.tsx`                       | [`open_create_bot`]            |
//! | `DeleteBot.tsx`                       | [`open_delete_bot`]            |
//! | `EditBotUsername.tsx`                 | [`open_edit_bot_username`]     |
//! | `ResetBotToken.tsx`                   | [`open_reset_bot_token`]       |
//! | `InteractionsEndpoint.tsx`            | [`open_interactions_endpoint`] |
//! | `AddBot.tsx` (+ `consentParts.ts`)    | [`open_add_bot`]               |
//! | `MyApplications.tsx`                  | [`open_my_applications`]       |
//! | `InstallApp.tsx`                      | [`open_install_app`]           |
//! | `MFAFlow.tsx` (`account.rs`)           | [`confirm_identity`]           |
//!
//! Tokens and secrets are shown only where the web shows them and never
//! logged.

use std::rc::Rc;

use gpui::{
    App, AppContext, Context, Entity, FontWeight, Hsla, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, StyledImage,
    Subscription, Window, div, img, prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon, WindowExt as _,
    input::{InputEvent, InputState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_core::{ApiError, models as v0};
use zrzur_i18n::{t, t_args, t_ctx};

use super::event_parts;
use super::frame::{self, Action, ActionVariant, Frame, Size};
use super::kit;
use crate::state::AppState;
use crate::ui::avatar::{avatar, user_avatar};
use crate::ui::settings::parts::{self, hrow};
use crate::ui::{arg, colors, tf};

// ----------------------------------------------------------- helpers

/// Runs an API call off the UI thread and hands the raw result (so the
/// view can read the error's type) back with the window.
fn run_api<V, T, Fut>(
    state: &Entity<AppState>,
    window: &Window,
    cx: &mut Context<V>,
    call: impl FnOnce(zrzur_core::Api) -> Fut,
    done: impl FnOnce(&mut V, Result<T, ApiError>, &mut Window, &mut Context<V>) + 'static,
) where
    V: 'static,
    T: Send + 'static,
    Fut: std::future::Future<Output = Result<T, ApiError>> + Send + 'static,
{
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let fut = call(api);
    cx.spawn_in(window, async move |this, cx| {
        let result = match crate::runtime::run(fut).await {
            Ok(r) => r,
            Err(e) => Err(ApiError::Network(e.to_string())),
        };
        let _ = this.update_in(cx, |view, window, cx| done(view, result, window, cx));
    })
    .detach();
}

/// The error as the server sent it (`{type, …}`), if it is one.
fn error_json(e: &ApiError) -> Option<Value> {
    match e {
        ApiError::Server { error, .. } => serde_json::to_value(error).ok(),
        _ => None,
    }
}

/// An action button handler that calls a method of the view.
fn act<V: 'static>(
    view: &Entity<V>,
    f: fn(&mut V, &mut Window, &mut Context<V>),
) -> impl Fn(&mut Window, &mut App) + 'static {
    let view = view.downgrade();
    move |window, cx| {
        let _ = view.update(cx, |v, cx| f(v, window, cx));
    }
}

/// `--z-status-warning`
fn status_warning() -> Hsla {
    crate::ui::frame::tok::current().status_warning
}

/// A Lingui rich message whose `<0>…</0>` keeps its words.
fn plain(s: &str) -> String {
    super::plain(s)
}

/// `userHandle`: `username`, with `#1234` only for an old tag (not `0000`).
fn user_tag(user: &v0::User) -> String {
    zrzur_logic::common::user_tag::user_handle(
        Some(user.username.as_str()),
        Some(user.discriminator.as_str()),
        false,
    )
}

/// The URL of a file id in a bucket (`avatars`, `banners`, `icons`).
fn bucket_url(state: &AppState, tag: &str, id: &str) -> Option<String> {
    if id.is_empty() {
        return None;
    }
    let base = state.config.as_ref()?.files_url()?;
    Some(format!("{}/{}/{}", base.trim_end_matches('/'), tag, id))
}

fn json_str<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or_default()
}

// ------------------------------------------------------------ botName.ts

pub const BOT_NAME_MIN: usize = 2;
pub const BOT_NAME_MAX: usize = 32;

/// What is wrong with a name typed so far (`botNameProblem`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BotNameProblem {
    Length,
    Space,
    Character,
}

/// `\p{L}`, as the server checks it. `is_alphabetic` also takes vowel marks
/// (Arabic harakat), which the server refuses.
fn is_letter(c: char) -> bool {
    use unicode_properties::{GeneralCategoryGroup, UnicodeGeneralCategory as _};
    c.general_category_group() == GeneralCategoryGroup::Letter
}

/// `botNameProblem`: empty is no problem yet.
pub fn bot_name_problem(name: &str) -> Option<BotNameProblem> {
    if name.is_empty() {
        return None;
    }
    let len = name.chars().count();
    if !(BOT_NAME_MIN..=BOT_NAME_MAX).contains(&len) {
        return Some(BotNameProblem::Length);
    }
    let starts = name.chars().next().is_some_and(char::is_whitespace);
    let ends = name.chars().last().is_some_and(char::is_whitespace);
    let double = name
        .chars()
        .zip(name.chars().skip(1))
        .any(|(a, b)| a.is_whitespace() && b.is_whitespace());
    if starts || ends || double {
        return Some(BotNameProblem::Space);
    }
    // ^(\p{L}|\p{Nd}|[_.-])+( (\p{L}|\p{Nd}|[_.-])+)*$
    let ok = name.split(' ').all(|word| {
        !word.is_empty()
            && word
                .chars()
                .all(|c| is_letter(c) || is_decimal_digit(c) || matches!(c, '_' | '.' | '-'))
    });
    if !ok {
        return Some(BotNameProblem::Character);
    }
    None
}

/// `\p{Nd}`: decimal digits of the common scripts (Arabic-Indic too).
fn is_decimal_digit(c: char) -> bool {
    const ZEROS: [u32; 12] = [
        0x0660, 0x06F0, 0x07C0, 0x0966, 0x09E6, 0x0A66, 0x0AE6, 0x0B66, 0x0BE6, 0x0C66, 0x0E50,
        0xFF10,
    ];
    let cp = c as u32;
    c.is_ascii_digit() || ZEROS.iter().any(|z| cp >= *z && cp < *z + 10)
}

/// `botNameBlocks`: a name problem stops the form.
pub fn bot_name_blocks(name: &str) -> bool {
    bot_name_problem(name).is_some()
}

/// `isBotNameFormatError`: the server refused the name's format.
pub fn is_bot_name_format_error(e: &ApiError) -> bool {
    let Some(v) = error_json(e) else { return false };
    v.get("type").and_then(Value::as_str) == Some("FailedValidation")
        && v.get("fields")
            .and_then(Value::as_array)
            .is_some_and(|fields| {
                fields.iter().any(|f| {
                    f.get("field").and_then(Value::as_str) == Some("name")
                        && f.get("rule").and_then(Value::as_str) == Some("format")
                })
            })
}

fn bot_name_rule() -> String {
    t("Letters, numbers, spaces between words, and _ . -").into_owned()
}

fn bot_name_problem_text(kind: BotNameProblem) -> String {
    match kind {
        BotNameProblem::Length => t_args(
            "Between {min} and {max} characters.",
            &[
                ("min", arg(BOT_NAME_MIN.to_string())),
                ("max", arg(BOT_NAME_MAX.to_string())),
            ],
        ),
        BotNameProblem::Space => {
            t("One space between words, and none at the start or end.").into_owned()
        }
        BotNameProblem::Character => t("Use letters, numbers, spaces and _ . - only.").into_owned(),
    }
}

/// `BotNameField`: the name field (2–32, counter), its rule under it, the
/// problem in its place while the typed name is wrong, and a refusal from
/// the server (a format refusal in plain words).
pub fn bot_name_field(
    window: &Window,
    cx: &App,
    input: &Entity<InputState>,
    error: Option<&ApiError>,
) -> gpui::Div {
    let p = colors(cx);
    let value = input.read(cx).value().to_string();
    let problem = bot_name_problem(&value);
    let hint = |s: String, color: Hsla| {
        div()
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(color)
            .child(crate::ui::dir_text::says(s))
    };
    v_flex()
        .w_full()
        .gap(px(6.))
        .child(
            kit::field("bot-name", input)
                .label(t("Bot name").into_owned())
                .card()
                .counter(BOT_NAME_MAX)
                .render(window, cx),
        )
        .child(match problem {
            Some(kind) => hint(bot_name_problem_text(kind), p.error),
            None => hint(bot_name_rule(), p.fg_muted),
        })
        .when_some(error, |d, e| {
            let text = if is_bot_name_format_error(e) {
                format!(
                    "{} {}",
                    bot_name_problem_text(BotNameProblem::Character),
                    bot_name_rule()
                )
            } else {
                super::error_message(e)
            };
            d.child(hint(text, p.error))
        })
}

// ------------------------------------------------- addBotPermissions.ts

/// `hasBit`
pub fn has_bit(permissions: i64, bit: i64) -> bool {
    permissions & bit != 0
}

/// `askedPermissions`: what the link asks for, else the bot's defaults.
pub fn asked_permissions(default_permissions: Option<i64>, link: Option<i64>) -> Option<i64> {
    [link, default_permissions]
        .into_iter()
        .flatten()
        .find(|v| *v > 0 && *v < (1i64 << 53))
}

const PERMISSION_GROUPS: [(&str, &[u32]); 4] = [
    ("server", &[0, 1, 2, 3, 4, 24, 42, 40]),
    ("members", &[6, 7, 8, 9, 10, 11, 12, 13]),
    (
        "messages",
        &[
            20, 21, 22, 23, 25, 26, 27, 28, 29, 37, 38, 39, 41, 43, 44, 45,
        ],
    ),
    ("voice", &[30, 31, 32, 33, 34, 35, 36]),
];

/// `askedGroups`: every permission asked for, by group; bits without a
/// name go under "other".
pub fn asked_groups(asked: i64) -> Vec<(&'static str, Vec<i64>)> {
    let known: Vec<u32> = PERMISSION_GROUPS
        .iter()
        .flat_map(|(_, b)| b.iter().copied())
        .collect();
    let mut out: Vec<(&'static str, Vec<i64>)> = PERMISSION_GROUPS
        .iter()
        .map(|(id, bits)| {
            (
                *id,
                bits.iter()
                    .map(|n| 1i64 << n)
                    .filter(|b| has_bit(asked, *b))
                    .collect(),
            )
        })
        .collect();
    let other: Vec<i64> = (0..53u32)
        .filter(|n| !known.contains(n))
        .map(|n| 1i64 << n)
        .filter(|b| has_bit(asked, *b))
        .collect();
    out.push(("other", other));
    out.into_iter().filter(|(_, b)| !b.is_empty()).collect()
}

/// `usePermissionTitles().name`
pub fn permission_name(bit: i64) -> String {
    let n = bit.trailing_zeros();
    let key = match n {
        0 => "Manage channel",
        1 => "Manage server",
        2 => "Manage permissions",
        3 => "Manage roles",
        4 => "Manage customisation",
        6 => "Kick members",
        7 => "Ban members",
        8 => "Timeout members",
        9 => "Assign roles",
        10 => "Change nickname",
        11 => "Manage nicknames",
        12 => "Change avatar",
        13 => "Remove avatars",
        20 => "View channel",
        21 => "Read message history",
        22 => "Send messages",
        23 => "Manage messages",
        24 => "Manage webhooks",
        25 => "Invite others",
        26 => "Send embeds",
        27 => "Upload files",
        28 => "Masquerade",
        29 => "React",
        30 => "Connect",
        31 => "Speak",
        32 => "Video",
        33 => "Mute members",
        34 => "Deafen members",
        35 => "Move members",
        36 => "Listen",
        37 => "Mention everyone",
        38 => "Mention roles",
        39 => "Bypass slowmode",
        40 => "View audit log",
        41 => "Use emojis from other servers",
        42 => "Manage join requests",
        43 => "Create threads",
        44 => "Send messages in threads",
        45 => "Create forum posts",
        _ => return t_args("Permission number {n}", &[("n", arg(n.to_string()))]),
    };
    t(key).into_owned()
}

/// `usePermissionTitles().group`
pub fn permission_group(id: &str) -> String {
    match id {
        "server" => t("Server").into_owned(),
        "members" => t("Members").into_owned(),
        "messages" => t("Messages").into_owned(),
        "voice" => t("Voice").into_owned(),
        _ => t("Other").into_owned(),
    }
}

/// Permissions that let a bot change the server or remove people.
const SENSITIVE: [i64; 6] = [1 << 1, 1 << 2, 1 << 3, 1 << 6, 1 << 7, 1 << 37];

// ------------------------------------------------- confirm it's you (MFA)

/// The web's `mfaFlow`: asks the way the account needs (its authenticator
/// or a recovery code when two-step sign-in is on, else the password: the
/// server refuses a password then) and hands the ticket on. Cancel does nothing.
pub fn confirm_identity(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    on_ticket: impl FnOnce(String, &mut Window, &mut App) + 'static,
) {
    super::account::open_mfa_flow(window, cx, state, move |ticket, window, cx| {
        if let Some(ticket) = ticket {
            on_ticket(ticket, window, cx);
        }
    });
}

// --------------------------------------------------------- CreateBot.tsx

pub type OnCreate = Rc<dyn Fn(Value, &mut Window, &mut App)>;

/// "Create a new bot". `on_create` gets the new bot (`props.onCreate`).
pub fn open_create_bot(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    on_create: Option<OnCreate>,
) -> Entity<CreateBot> {
    let view = cx.new(|cx| CreateBot::new(state.clone(), on_create, window, cx));
    frame::open(window, cx, frame::CARD, false, view.clone());
    view.read(cx)
        .name
        .clone()
        .update(cx, |s, cx| s.focus(window, cx));
    super::dev_view(cx, &view, CreateBot::dev);
    view
}

/// The page with the rules for bots.
const BOT_RULES: &str = "https://zrzur.com/legal/developer-terms";

pub struct CreateBot {
    state: Entity<AppState>,
    on_create: Option<OnCreate>,
    name: Entity<InputState>,
    accepted: bool,
    busy: bool,
    error: Option<ApiError>,
    _subs: Vec<Subscription>,
}

impl CreateBot {
    fn new(
        state: Entity<AppState>,
        on_create: Option<OnCreate>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx));
        let subs = vec![cx.subscribe_in(
            &name,
            window,
            |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { .. } => this.submit(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            },
        )];
        Self {
            state,
            on_create,
            name,
            accepted: false,
            busy: false,
            error: None,
            _subs: subs,
        }
    }

    /// `type <name>`, `accept`, `ok`
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => self
                .name
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "accept" => self.accepted = !self.accepted,
            "ok" => self.submit(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn can_submit(&self, cx: &App) -> bool {
        let name = self.name.read(cx).value();
        !name.is_empty() && self.accepted && !bot_name_blocks(&name) && !self.busy
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_submit(cx) {
            return;
        }
        let name = self.name.read(cx).value().to_string();
        self.busy = true;
        self.error = None;
        cx.notify();
        run_api(
            &self.state,
            window,
            cx,
            move |api| async move { api.create_bot(&name).await },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(bot) => {
                        window.close_dialog(cx);
                        if let Some(f) = this.on_create.clone() {
                            f(bot, window, cx);
                        }
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for CreateBot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(crate::ui::stream_privacy::Private::Details, window);
        let p = colors(cx);
        let me = cx.entity();
        let w = me.downgrade();
        let can = self.can_submit(cx);
        Frame::new("create-bot")
            .creation()
            .title(t("What is your bot called?").into_owned())
            .description(t("People see this name in the servers it joins.").into_owned())
            .disabled(self.busy)
            .child(bot_name_field(window, cx, &self.name, self.error.as_ref()))
            // the rules are on their page, as a server's (Maher 2026-12-22)
            .child(div().w_full().pt(px(8.)).child(event_parts::agree_row(
                &p,
                "bot-rules",
                &t("I agree to <0>Zrzur's rules for bots</0>"),
                BOT_RULES,
                self.accepted,
                move |on, _, cx| {
                    let _ = w.update(cx, |this, cx| {
                        if !this.busy {
                            this.accepted = on;
                            cx.notify();
                        }
                    });
                },
            )))
            .action(Action::cancel())
            .action(
                Action::new(t("Create").into_owned())
                    .disabled(!can)
                    .loading(self.busy)
                    .on_click(act(&me, Self::submit)),
            )
    }
}

// --------------------------------------------------------- DeleteBot.tsx

pub type OnDone = Rc<dyn Fn(&mut Window, &mut App)>;

/// "Delete {name}?": confirms who it is (MFA), then deletes the bot.
pub fn open_delete_bot(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    bot: &str,
    name: &str,
    on_delete: Option<OnDone>,
) -> Entity<DeleteBot> {
    let view = cx.new(|_| DeleteBot {
        state: state.clone(),
        bot: bot.into(),
        name: name.into(),
        on_delete,
        busy: false,
        error: None,
    });
    frame::open(window, cx, Size::Sm, false, view.clone());
    super::dev_view(cx, &view, DeleteBot::dev);
    view
}

pub struct DeleteBot {
    state: Entity<AppState>,
    bot: String,
    name: String,
    on_delete: Option<OnDone>,
    busy: bool,
    error: Option<String>,
}

impl DeleteBot {
    /// `ok`
    pub fn dev(&mut self, cmd: &str, _arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        if cmd == "ok" {
            self.start(window, cx);
        }
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity().downgrade();
        let state = self.state.clone();
        confirm_identity(window, cx, &state, move |ticket, window, cx| {
            let _ = me.update(cx, |this, cx| this.delete(ticket, window, cx));
        });
    }

    fn delete(&mut self, ticket: String, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        self.error = None;
        cx.notify();
        let bot = self.bot.clone();
        run_api(
            &self.state,
            window,
            cx,
            move |api| async move { api.delete_bot(&bot, &ticket).await },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(()) => {
                        window.close_dialog(cx);
                        if let Some(f) = this.on_delete.clone() {
                            f(window, cx);
                        }
                    }
                    Err(e) => this.error = Some(super::error_message(&e)),
                }
                cx.notify();
            },
        );
    }
}

impl Render for DeleteBot {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        Frame::new("delete-bot")
            .danger()
            .title(tf("Delete {0}?", &[arg(self.name.clone())]))
            .description(t("Once it's deleted, there's no going back.").into_owned())
            .error(self.error.clone())
            .disabled(self.busy)
            .action(Action::cancel())
            .action(
                Action::new(t("Delete").into_owned())
                    .icon(L::Trash)
                    .variant(ActionVariant::Destructive)
                    .loading(self.busy)
                    .on_click(act(&me, Self::start)),
            )
    }
}

// --------------------------------------------------- EditBotUsername.tsx

/// "Change bot name": the name people see (a space becomes `_` in the
/// handle). `on_saved`: the new name is on the server.
pub fn open_edit_bot_username(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    bot: &str,
    on_saved: Option<OnDone>,
) -> Entity<EditBotUsername> {
    let (current, tag) = {
        let s = state.read(cx);
        match s.store.user(bot) {
            Some(u) => (
                u.display_name.clone().unwrap_or_else(|| u.username.clone()),
                user_tag(u),
            ),
            None => (String::new(), String::new()),
        }
    };
    let view = cx.new(|cx| {
        EditBotUsername::new(
            state.clone(),
            bot.into(),
            current,
            tag,
            on_saved,
            window,
            cx,
        )
    });
    frame::open(window, cx, Size::Md, false, view.clone());
    super::dev_view(cx, &view, EditBotUsername::dev);
    view
}

pub struct EditBotUsername {
    state: Entity<AppState>,
    bot: String,
    tag: String,
    on_saved: Option<OnDone>,
    name: Entity<InputState>,
    busy: bool,
    error: Option<ApiError>,
    _subs: Vec<Subscription>,
}

impl EditBotUsername {
    fn new(
        state: Entity<AppState>,
        bot: String,
        current: String,
        tag: String,
        on_saved: Option<OnDone>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).default_value(current));
        let subs = vec![cx.subscribe_in(
            &name,
            window,
            |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { .. } => this.submit(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            },
        )];
        let mut this = Self {
            state,
            bot,
            tag,
            on_saved,
            name,
            busy: false,
            error: None,
            _subs: subs,
        };
        if this.tag.is_empty() {
            this.fetch(window, cx);
        }
        this
    }

    /// The bot (and its name) when it is not in the store yet.
    fn fetch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let bot = self.bot.clone();
        run_api(
            &self.state,
            window,
            cx,
            move |api| async move { api.fetch_bot(&bot).await },
            |this: &mut Self, r, window, cx| {
                if let Ok(v) = r
                    && let Some(user) = v
                        .get("user")
                        .and_then(|u| serde_json::from_value::<v0::User>(u.clone()).ok())
                {
                    this.tag = user_tag(&user);
                    let name = user
                        .display_name
                        .clone()
                        .unwrap_or_else(|| user.username.clone());
                    this.name.update(cx, |s, cx| s.set_value(name, window, cx));
                }
                cx.notify();
            },
        );
    }

    /// `type <name>`, `ok`
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => self
                .name
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "ok" => self.submit(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn can_submit(&self, cx: &App) -> bool {
        let name = self.name.read(cx).value();
        !name.is_empty() && !bot_name_blocks(&name) && !self.busy
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_submit(cx) {
            return;
        }
        let name = self.name.read(cx).value().to_string();
        self.busy = true;
        self.error = None;
        cx.notify();
        let bot = self.bot.clone();
        run_api(
            &self.state,
            window,
            cx,
            move |api| async move { api.edit_bot(&bot, &json!({ "name": name })).await },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(_) => {
                        window.close_dialog(cx);
                        if let Some(f) = this.on_saved.clone() {
                            f(window, cx);
                        }
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for EditBotUsername {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let me = cx.entity();
        let can = self.can_submit(cx);
        Frame::new("edit-bot-username")
            .title(t("Change bot name").into_owned())
            .disabled(self.busy)
            .child(
                frame::column().child(
                    hrow()
                        .w_full()
                        .items_center()
                        .gap(px(8.))
                        .child(div().flex_1().min_w_0().child(bot_name_field(
                            window,
                            cx,
                            &self.name,
                            self.error.as_ref(),
                        )))
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.fg_secondary)
                                .child(self.tag.clone()),
                        ),
                ),
            )
            .action(Action::cancel())
            .action(
                Action::new(t("Change").into_owned())
                    .disabled(!can)
                    .loading(self.busy)
                    .on_click(act(&me, Self::submit)),
            )
    }
}

// ----------------------------------------------------- ResetBotToken.tsx

/// "Reset {name}'s token?": confirms who it is, then shows the new token
/// once (dots until asked for).
pub fn open_reset_bot_token(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    bot: &str,
    username: &str,
) -> Entity<ResetBotToken> {
    let view = cx.new(|_| ResetBotToken {
        state: state.clone(),
        bot: bot.into(),
        username: username.into(),
        token: None,
        busy: false,
        visible: false,
        copy_failed: false,
        error: None,
    });
    frame::open(window, cx, Size::Sm, false, view.clone());
    super::dev_view(cx, &view, ResetBotToken::dev);
    view
}

pub struct ResetBotToken {
    state: Entity<AppState>,
    bot: String,
    username: String,
    /// shown once; never logged
    token: Option<String>,
    busy: bool,
    visible: bool,
    copy_failed: bool,
    error: Option<String>,
}

impl ResetBotToken {
    /// `ok` (reset), `show`
    pub fn dev(&mut self, cmd: &str, _arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "ok" => self.reset(window, cx),
            "show" => self.visible = !self.visible,
            _ => {}
        }
        cx.notify();
    }

    /// Closing or cancelling the confirmation leaves the token as it is.
    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity().downgrade();
        let state = self.state.clone();
        confirm_identity(window, cx, &state, move |ticket, window, cx| {
            let _ = me.update(cx, |this, cx| this.reset_with(ticket, window, cx));
        });
    }

    fn reset_with(&mut self, ticket: String, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        self.error = None;
        cx.notify();
        let bot = self.bot.clone();
        run_api(
            &self.state,
            window,
            cx,
            move |api| async move { api.reset_bot_token(&bot, &ticket).await },
            |this: &mut Self, r, _window, cx| {
                this.busy = false;
                match r {
                    // an answer without a token is a failure, never the same question again
                    Ok(v) => match v
                        .get("token")
                        .and_then(Value::as_str)
                        .filter(|t| !t.is_empty())
                    {
                        Some(token) => this.token = Some(token.to_owned()),
                        None => {
                            this.error =
                                Some(t("That didn't work. Try again in a moment.").into_owned())
                        }
                    },
                    Err(e) => this.error = Some(super::error_message(&e)),
                }
                cx.notify();
            },
        );
    }

    /// The dialog stays open: closing it would lose the token.
    fn copy(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(token) = &self.token {
            super::copy(cx, token.clone());
            self.copy_failed = false;
        } else {
            self.copy_failed = true;
        }
        cx.notify();
    }
}

impl Render for ResetBotToken {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(crate::ui::stream_privacy::Private::Details, window);
        let p = colors(cx);
        let me = cx.entity();
        match self.token.clone() {
            None => Frame::new("reset-bot-token")
                .danger()
                .title(tf("Reset {0}'s token?", &[arg(self.username.clone())]))
                .description(
                    t("This will invalidate the current token and stop any existing instances of the bot from running.")
                        .into_owned(),
                )
                .error(self.error.clone())
                .action(Action::cancel())
                .action(
                    Action::new(t("Reset").into_owned())
                        .variant(ActionVariant::Destructive)
                        .loading(self.busy)
                        .on_click(act(&me, Self::reset)),
                ),
            Some(token) => {
                let visible = self.visible;
                let shown = if visible { token } else { "\u{2022}".repeat(32) };
                let btn_hover = frame::float_button_hover();
                let toggle = {
                    let me = me.downgrade();
                    move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                        let _ = me.update(cx, |this, cx| {
                            this.visible = !this.visible;
                            cx.notify();
                        });
                    }
                };
                Frame::new("reset-bot-token")
                    .title(t("Your new token").into_owned())
                    .child(div().mb(px(12.)).child(crate::ui::dir_text::says(t("Copy it now and keep it secret. Zrzur can't show it again."))))
                    .child(
                        hrow()
                            .w_full()
                            .items_start()
                            .gap(px(8.))
                            .child(
                                // the token reads left to right in every language
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .px(px(12.))
                                    .py(px(8.))
                                    .rounded(px(8.))
                                    .bg(p.bg_input)
                                    .font_family(crate::ui::reading::code_font())
                                    .text_size(px(13.))
                                    .text_color(p.fg_primary)
                                    .child(shown),
                            )
                            .child(
                                div()
                                    .id("token-toggle")
                                    .flex_none()
                                    .px(px(12.))
                                    .py(px(8.))
                                    .rounded(px(8.))
                                    .cursor_pointer()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.fg_primary)
                                    .bg(frame::float_button())
                                    .hover(move |d| d.bg(btn_hover))
                                    .on_click(toggle)
                                    .child(if visible { t("Hide").into_owned() } else { t("Show").into_owned() }),
                            ),
                    )
                    .when(self.copy_failed, |d| {
                        d.child(
                            div()
                                .mt(px(8.))
                                .text_size(px(13.))
                                .text_color(p.error)
                                .child(crate::ui::dir_text::says(t("The token couldn't be copied. Show it and copy it by hand, or try again."))),
                        )
                    })
                    .action(Action::new(t("Done").into_owned()).variant(ActionVariant::Secondary))
                    .action(Action::new(t("Copy token").into_owned()).variant(ActionVariant::Primary).on_click(act(&me, Self::copy)))
            }
        }
    }
}

// ---------------------------------------------- InteractionsEndpoint.tsx

/// "HTTP interactions": the bot's signing secret (shown once) and the
/// address the server tests before saving.
pub fn open_interactions_endpoint(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    bot: &str,
) -> Entity<InteractionsEndpoint> {
    let view = cx.new(|cx| InteractionsEndpoint::new(state.clone(), bot.into(), window, cx));
    frame::open(window, cx, Size::Sm, false, view.clone());
    super::dev_view(cx, &view, InteractionsEndpoint::dev);
    view
}

#[derive(Clone, Copy, PartialEq)]
enum Read {
    Waiting,
    Failed,
    Done,
}

pub struct InteractionsEndpoint {
    state: Entity<AppState>,
    bot: String,
    url: Entity<InputState>,
    saved: Option<String>,
    /// what the server holds was read: before that a secret could be
    /// replaced without a warning
    read: Read,
    has_secret: bool,
    /// shown once; never logged
    secret: Option<String>,
    busy: bool,
    just_saved: bool,
    replacing: bool,
    problem: Option<String>,
    details: Option<String>,
    _subs: Vec<Subscription>,
}

impl InteractionsEndpoint {
    fn new(
        state: Entity<AppState>,
        bot: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let url = cx.new(|cx| {
            InputState::new(window, cx).placeholder("https://bot.example.com/interactions")
        });
        let subs =
            vec![
                cx.subscribe_in(&url, window, |_: &mut Self, _, ev: &InputEvent, _, cx| {
                    if let InputEvent::Change = ev {
                        cx.notify()
                    }
                }),
            ];
        let mut this = Self {
            state,
            bot,
            url,
            saved: None,
            read: Read::Waiting,
            has_secret: false,
            secret: None,
            busy: false,
            just_saved: false,
            replacing: false,
            problem: None,
            details: None,
            _subs: subs,
        };
        this.load(window, cx);
        this
    }

    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.read = Read::Waiting;
        self.problem = None;
        self.details = None;
        let bot = self.bot.clone();
        run_api(
            &self.state,
            window,
            cx,
            move |api| async move { api.fetch_bot(&bot).await },
            |this: &mut Self, r, window, cx| {
                match r {
                    Ok(v) => {
                        let bot = v.get("bot").cloned().unwrap_or_default();
                        let endpoint = bot
                            .get("interactions_endpoint")
                            .and_then(Value::as_str)
                            .map(str::to_owned);
                        this.saved = endpoint.clone();
                        this.url.update(cx, |s, cx| {
                            s.set_value(endpoint.unwrap_or_default(), window, cx)
                        });
                        this.has_secret = bot
                            .get("interactions_secret_version")
                            .and_then(Value::as_i64)
                            .unwrap_or(0)
                            > 0;
                        this.read = Read::Done;
                    }
                    Err(e) => {
                        this.read = Read::Failed;
                        this.problem = Some(super::error_message(&e));
                    }
                }
                cx.notify();
            },
        );
    }

    /// `url <address>`, `secret`, `save`, `remove`
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "url" => self
                .url
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "secret" => self.secret_pressed(window, cx),
            "save" => self.save(window, cx),
            "remove" => self.remove(window, cx),
            _ => {}
        }
        cx.notify();
    }

    /// A refused address in plain words; the code stays under "Details".
    fn explain(&mut self, e: &ApiError) {
        let v = error_json(e).unwrap_or_default();
        let kind = json_str(&v, "type").to_owned();
        let reason = json_str(&v, "reason").to_owned();
        let reason_text = match reason.as_str() {
            "invalid_url" => Some(t("Enter a plain https:// address.").into_owned()),
            "blocked_address" => Some(t("This address is private or blocked. Use a public address.").into_owned()),
            "not_reachable" => {
                Some(t("Nothing answered at this address. Check that your server is running and public.").into_owned())
            }
            "timed_out" => Some(t("Your server took longer than 3 seconds to answer.").into_owned()),
            "accepts_bad_signatures" => {
                Some(t("Your server accepted a request with a wrong signature. Check signatures and answer 401.").into_owned())
            }
            "bad_status" => Some(t("Your server did not answer the test request with 200.").into_owned()),
            "bad_answer" => Some(t_args(
                "Your server did not answer the test request with {pong}.",
                &[("pong", arg("{\"type\":\"Pong\"}"))],
            )),
            "answer_too_large" => Some(t("Your server's answer was too large.").into_owned()),
            _ => None,
        };
        if kind == "SignedDeliveryRejected"
            && let Some(text) = reason_text
        {
            self.problem = Some(text);
            self.details = Some(reason);
        } else if kind == "FeatureDisabled" {
            self.problem = Some(t("This server does not offer HTTP interactions.").into_owned());
            self.details = Some(kind);
        } else {
            self.problem = Some(t("That didn't work. Try again in a moment.").into_owned());
            self.details = (!kind.is_empty()).then_some(kind);
        }
    }

    fn begin(&mut self, cx: &mut Context<Self>) {
        self.busy = true;
        self.problem = None;
        self.details = None;
        self.just_saved = false;
        cx.notify();
    }

    /// Make / New / Replace secret: the secret in use stops working at
    /// once, so say so first.
    fn secret_pressed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.read {
            Read::Waiting => return,
            Read::Failed => return self.load(window, cx),
            Read::Done => {}
        }
        if self.has_secret && !self.replacing {
            self.replacing = true;
            cx.notify();
            return;
        }
        let me = cx.entity().downgrade();
        let state = self.state.clone();
        confirm_identity(window, cx, &state, move |ticket, window, cx| {
            let _ = me.update(cx, |this, cx| {
                this.begin(cx);
                let bot = this.bot.clone();
                run_api(
                    &this.state,
                    window,
                    cx,
                    move |api| async move { api.bot_interactions_secret(&bot, &ticket).await },
                    |this: &mut Self, r, _window, cx| {
                        this.busy = false;
                        match r {
                            Ok(v) => {
                                this.secret =
                                    v.get("secret").and_then(Value::as_str).map(str::to_owned);
                                this.has_secret = true;
                                this.replacing = false;
                            }
                            Err(e) => this.explain(&e),
                        }
                        cx.notify();
                    },
                );
            });
        });
    }

    /// This address will receive what people type: confirm it's you.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let url = self.url.read(cx).value().trim().to_owned();
        if !self.has_secret || url.is_empty() {
            return;
        }
        let me = cx.entity().downgrade();
        let state = self.state.clone();
        confirm_identity(window, cx, &state, move |ticket, window, cx| {
            let url = url.clone();
            let _ = me.update(cx, |this, cx| {
                this.begin(cx);
                let bot = this.bot.clone();
                run_api(
                    &this.state,
                    window,
                    cx,
                    move |api| async move {
                        api.bot_set_interactions_endpoint(&bot, &url, &ticket).await
                    },
                    |this: &mut Self, r, _window, cx| {
                        this.busy = false;
                        match r {
                            Ok(v) => {
                                this.saved = v
                                    .get("interactions_endpoint")
                                    .and_then(Value::as_str)
                                    .map(str::to_owned);
                                this.just_saved = true;
                            }
                            Err(e) => this.explain(&e),
                        }
                        cx.notify();
                    },
                );
            });
        });
    }

    fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.begin(cx);
        let bot = self.bot.clone();
        run_api(
            &self.state,
            window,
            cx,
            move |api| async move { api.bot_remove_interactions_endpoint(&bot).await },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(()) => {
                        this.saved = None;
                        this.url.update(cx, |s, cx| s.set_value("", window, cx));
                    }
                    Err(e) => this.explain(&e),
                }
                cx.notify();
            },
        );
    }

    fn copy_secret(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(s) = &self.secret {
            super::copy(cx, s.clone());
        }
    }
}

impl Render for InteractionsEndpoint {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(crate::ui::stream_privacy::Private::Details, window);
        let p = colors(cx);
        let me = cx.entity();
        let url_empty = self.url.read(cx).value().trim().is_empty();
        let secret_text = if self.read == Read::Failed {
            t("Try again")
        } else if self.replacing {
            t("Replace secret")
        } else if self.has_secret {
            t("New secret")
        } else {
            t("Make secret")
        }
        .into_owned();
        let mono = |s: String| {
            div()
                .w_full()
                .px(px(12.))
                .py(px(8.))
                .rounded(px(8.))
                .bg(p.bg_input)
                .font_family(crate::ui::reading::code_font())
                .text_size(px(13.))
                .text_color(p.fg_primary)
                .child(s)
        };
        let copy_handler = {
            let me = me.downgrade();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                let _ = me.update(cx, |this, cx| this.copy_secret(window, cx));
            }
        };
        let mut f = Frame::new("interactions-endpoint")
            .title(t("HTTP interactions").into_owned())
            .description(
                t("Commands, buttons and forms go to your server instead of the gateway. It must check our signature.")
                    .into_owned(),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap(px(12.))
                    .child(kit::field("interactions-url", &self.url).label(t("Address").into_owned()).ltr().render(window, cx))
                    .when(self.replacing, |d| {
                        d.child(div().text_color(p.danger).child(crate::ui::dir_text::says(t("The current secret stops working at once. Your server fails every check until it has the new one."))))
                    })
                    .when_some(self.secret.clone(), |d, secret| {
                        d.child(div().child(crate::ui::dir_text::says(t("Copy it now and keep it secret. Zrzur can't show it again."))))
                            .child(mono(secret))
                            .child(hrow().child(
                                parts::button(&p, "copy-secret", t("Copy secret").into_owned(), parts::Variant::Tonal).on_click(copy_handler),
                            ))
                    })
                    .when(self.just_saved, |d| {
                        d.child(div().child(crate::ui::dir_text::says(t("Address saved. Interactions now go to your server."))))
                    })
                    .when_some(self.problem.clone(), |d, problem| {
                        d.child(v_flex().gap(px(4.)).text_color(p.danger).child(problem).when_some(self.details.clone(), |d, details| {
                            d.child(div().text_size(px(12.)).text_color(p.fg_muted).child(format!("{}: {}", t("Details"), details)))
                        }))
                    }),
            )
            .action(Action::close().variant(ActionVariant::Text));
        if self.saved.is_some() {
            f = f.action(
                Action::new(t("Remove address").into_owned())
                    .variant(ActionVariant::Destructive)
                    .loading(self.busy)
                    .on_click(act(&me, Self::remove)),
            );
        }
        f.action(
            Action::new(secret_text)
                .variant(if self.replacing {
                    ActionVariant::Destructive
                } else {
                    ActionVariant::Secondary
                })
                .loading(self.busy || self.read == Read::Waiting)
                .on_click(act(&me, Self::secret_pressed)),
        )
        .action(
            Action::new(t("Test and save").into_owned())
                .variant(ActionVariant::Primary)
                .loading(self.busy)
                .disabled(!self.has_secret || url_empty)
                .on_click(act(&me, Self::save)),
        )
    }
}

// ------------------------------------------------------------ AddBot.tsx

/// Adds a bot, in two steps (the place, then on a server the permissions
/// it asks for). `permissions`: what the invite link asks for.
pub fn open_add_bot(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    bot: &str,
    permissions: Option<i64>,
) -> Entity<AddBot> {
    let view = cx.new(|cx| AddBot::new(state.clone(), bot.into(), permissions, window, cx));
    frame::open(window, cx, Size::Sm, false, view.clone());
    super::dev_view(cx, &view, AddBot::dev);
    view
}

#[derive(Clone, PartialEq)]
struct Place {
    id: String,
    name: String,
    server: bool,
    icon: Option<String>,
}

pub struct AddBot {
    state: Entity<AppState>,
    bot_id: String,
    link_permissions: Option<i64>,
    invite: Option<v0::PublicBot>,
    asked: i64,
    granted: i64,
    filter: Entity<InputState>,
    chosen: Option<String>,
    permissions_step: bool,
    busy: bool,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

impl AddBot {
    fn new(
        state: Entity<AppState>,
        bot_id: String,
        link: Option<i64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t("Search for groups...").into_owned())
        });
        let subs = vec![cx.subscribe_in(
            &filter,
            window,
            |_: &mut Self, _, ev: &InputEvent, _, cx| {
                if let InputEvent::Change = ev {
                    cx.notify()
                }
            },
        )];
        let this = Self {
            state,
            bot_id: bot_id.clone(),
            link_permissions: link,
            invite: None,
            asked: 0,
            granted: 0,
            filter,
            chosen: None,
            permissions_step: false,
            busy: false,
            error: None,
            _subs: subs,
        };
        run_api(
            &this.state,
            window,
            cx,
            move |api| async move { api.public_bot(&bot_id).await },
            |this: &mut Self, r, _window, cx| {
                match r {
                    Ok(bot) => {
                        this.asked =
                            asked_permissions(bot.default_permissions, this.link_permissions)
                                .unwrap_or(0);
                        this.granted = this.asked;
                        this.invite = Some(bot);
                    }
                    Err(e) => this.error = Some(super::error_message(&e)),
                }
                cx.notify();
            },
        );
        this
    }

    /// `pick <server-or-group>`, `next`, `back`, `toggle <bit-number>`, `ok`
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "pick" => self.chosen = Some(arg.to_owned()),
            "next" => self.next(window, cx),
            "back" => self.permissions_step = false,
            "toggle" => {
                if let Ok(n) = arg.parse::<u32>() {
                    self.granted ^= 1i64 << n;
                }
            }
            "ok" => self.add(window, cx),
            _ => {}
        }
        cx.notify();
    }

    /// Servers where you have Manage Server and the bot is not yet, and
    /// your own groups it is not in, by name.
    fn places(&self, cx: &App) -> Vec<Place> {
        let s = self.state.read(cx);
        let me = s.store.me.clone().unwrap_or_default();
        let filter = self.filter.read(cx).value().to_lowercase();
        let mut out: Vec<Place> = Vec::new();
        for server in s.store.servers.values() {
            let perms = zrzur_core::permissions::server_permissions(&s.store, &server.id);
            if perms & (1 << 1) == 0 || s.store.member(&server.id, &self.bot_id).is_some() {
                continue;
            }
            let icon = server
                .icon
                .as_ref()
                .and_then(|f| crate::ui::avatar::file_url(s, f));
            out.push(Place {
                id: server.id.clone(),
                name: server.name.clone(),
                server: true,
                icon,
            });
        }
        for channel in s.store.channels.values() {
            if let v0::Channel::Group {
                id,
                name,
                owner,
                recipients,
                icon,
                ..
            } = channel
                && *owner == me
                && !recipients.iter().any(|r| r == &self.bot_id)
            {
                let icon = icon
                    .as_ref()
                    .and_then(|f| crate::ui::avatar::file_url(s, f));
                out.push(Place {
                    id: id.clone(),
                    name: name.clone(),
                    server: false,
                    icon,
                });
            }
        }
        out.retain(|p| filter.is_empty() || p.name.to_lowercase().contains(&filter));
        out.sort_by_key(|p| p.name.to_lowercase());
        out
    }

    fn chosen_place(&self, cx: &App) -> Option<Place> {
        let id = self.chosen.as_ref()?;
        self.places(cx).into_iter().find(|p| &p.id == id)
    }

    fn next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.chosen_place(cx) {
            Some(p) if p.server => {
                self.permissions_step = true;
                cx.notify();
            }
            Some(_) => self.add(window, cx),
            None => {}
        }
    }

    fn back(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        self.permissions_step = false;
        cx.notify();
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(place) = self.chosen_place(cx) else {
            return;
        };
        if self.busy {
            return;
        }
        self.error = None;
        self.busy = true;
        cx.notify();
        let bot = self.bot_id.clone();
        let permissions = place.server.then_some(self.granted);
        let body = if place.server {
            json!({ "server": place.id })
        } else {
            json!({ "group": place.id })
        };
        run_api(
            &self.state,
            window,
            cx,
            move |api| async move { api.invite_bot(&bot, permissions, &body).await },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(()) => window.close_dialog(cx),
                    Err(e) => this.error = Some(super::error_message(&e)),
                }
                cx.notify();
            },
        );
    }
}

/// `Panel` of the consent parts: 16 padding, 12 gap, the box.
fn panel() -> gpui::Div {
    v_flex()
        .w_full()
        .min_w_0()
        .gap(px(12.))
        .p(px(16.))
        .rounded(px(frame::BOX_RADIUS))
        .bg(frame::box_bg())
        .border_1()
        .border_color(frame::box_border())
}

fn panel_title(p: &crate::theme::Palette, s: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.fg_primary)
        .child(crate::ui::dir_text::says(Into::<SharedString>::into(s)))
}

fn consent_hint(p: &crate::theme::Palette, s: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(p.fg_muted)
        .child(crate::ui::dir_text::says(Into::<SharedString>::into(s)))
}

fn divider() -> gpui::Div {
    div()
        .w_full()
        .my(px(4.))
        .h(px(1.))
        .bg(parts::border_subtle())
}

fn square_icon(
    url: Option<String>,
    name: &str,
    size: f32,
    round: bool,
    p: &crate::theme::Palette,
) -> gpui::AnyElement {
    let radius = if round { size / 2. } else { size * 0.25 };
    match url {
        Some(u) => img(SharedString::from(u))
            .size(px(size))
            .rounded(px(radius))
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
        None => div()
            .size(px(size))
            .flex_none()
            .rounded(px(radius))
            .bg(p.field)
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(size * 0.4))
            .text_color(p.fg_primary)
            .child(
                name.chars()
                    .next()
                    .map(|c| c.to_string())
                    .unwrap_or_default(),
            )
            .into_any_element(),
    }
}

impl Render for AddBot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let me = cx.entity();
        let Some(invite) = self.invite.clone() else {
            return Frame::new("add-bot")
                .title(t("Add bot").into_owned())
                .error(self.error.clone())
                // nothing turns once it is known that the bot is not there
                .when(self.error.is_none(), |f| {
                    f.child(
                        div()
                            .h(px(120.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(frame::spinner(p.fg_muted, "add-bot-loading")),
                    )
                })
                .action(Action::cancel());
        };
        let places = self.places(cx);
        let chosen = self
            .chosen
            .as_ref()
            .and_then(|id| places.iter().find(|p| &p.id == id).cloned());
        let to_group = chosen.as_ref().is_some_and(|c| !c.server);
        let (bot_avatar, my_avatar, banner) = {
            let s = self.state.read(cx);
            let bot_avatar = bucket_url(s, "avatars", &invite.avatar).unwrap_or_else(|| {
                format!(
                    "{}/users/{}/default_avatar",
                    s.api_base.trim_end_matches('/'),
                    invite.id
                )
            });
            let mine = s.store.me.clone().and_then(|me| user_avatar(s, &me, None));
            (
                bot_avatar,
                mine,
                bucket_url(s, "backgrounds", &invite.banner),
            )
        };
        let dots = hrow().gap(px(5.)).children([1.0f32, 0.7, 0.45].map(|o| {
            div()
                .size(px(5.))
                .rounded_full()
                .bg(p.accent.opacity(0.7 * o))
        }));
        let pair = hrow()
            .w_full()
            .justify_center()
            .items_center()
            .gap(px(16.))
            .pt(px(8.))
            .child(avatar(Some(bot_avatar), 64., &p, None))
            .child(dots)
            .child(avatar(my_avatar, 64., &p, None));
        let lead = if self.permissions_step {
            chosen
                .as_ref()
                .map(|c| plain(&tf("What it may do on <0>{0}</0>", &[arg(c.name.clone())])))
        } else {
            Some(t("wants to join one of your servers").into_owned())
        };
        let verified_mark = invite.verified.then(|| {
            Icon::new(L::BadgeCheck)
                .size(px(18.))
                .text_color(p.accent_text)
        });
        let who = v_flex()
            .w_full()
            .items_center()
            .gap(px(4.))
            .child(
                hrow()
                    .justify_center()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(20.))
                            .line_height(px(28.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.fg_primary)
                            .child(invite.username.clone()),
                    )
                    // (lane badges) AddBot.tsx: `BotLabel verified` (the check sits inside; no second seal)
                    .child(crate::ui::profile::bot_label(
                        false,
                        verified_mark.is_some(),
                        &invite.username,
                    )),
            )
            .when_some(lead, |d, l| {
                d.child(
                    div()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .text_color(p.fg_secondary)
                        .child(l),
                )
            });

        let body = v_flex().w_full().min_w_0().gap(px(16.));
        let body = body.when_some(banner, |d, b| {
            d.child(
                img(SharedString::from(b))
                    .w_full()
                    .h(px(340. * 240. / 680.))
                    .rounded(px(12.))
                    .object_fit(ObjectFit::Cover),
            )
        });
        let body = body.child(pair).child(who);

        let body = if !self.permissions_step {
            let check = |s: String| {
                hrow()
                    .gap(px(10.))
                    .items_center()
                    .text_size(px(14.))
                    .text_color(p.fg_primary)
                    // (lane sweep) Maher's rule: a small coloured dot, no circled check
                    .child(
                        div()
                            .flex_none()
                            .size(px(18.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(div().size(px(6.)).rounded_full().bg(p.success)),
                    )
                    .child(s)
            };
            let filter_empty = self.filter.read(cx).value().is_empty();
            let rows: Vec<_> = places
                .iter()
                .take(200)
                .map(|place| {
                    let selected = chosen.as_ref().is_some_and(|c| c.id == place.id);
                    let id = place.id.clone();
                    let me = me.downgrade();
                    hrow()
                        .id(SharedString::from(format!("place-{}", place.id)))
                        .w_full()
                        .h(px(44.))
                        .px(px(10.))
                        .gap(px(10.))
                        .items_center()
                        .rounded(px(8.))
                        .cursor_pointer()
                        .text_size(px(14.))
                        .text_color(p.fg_primary)
                        .when(selected, |d| {
                            d.bg(p.selected).border_1().border_color(p.accent)
                        })
                        .when(!selected, |d| d.hover(|d| d.bg(frame::float_hover())))
                        .on_click(move |_, _, cx| {
                            let _ = me.update(cx, |this, cx| {
                                this.chosen = Some(id.clone());
                                cx.notify();
                            });
                        })
                        .child(square_icon(
                            place.icon.clone(),
                            &place.name,
                            24.,
                            place.server,
                            &p,
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(place.name.clone()),
                        )
                })
                .collect();
            let list_height = (places.len().clamp(1, 4) as f32) * 44.;
            body.child(
                panel()
                    .child(panel_title(&p, t("This lets the bot:").into_owned()))
                    .child(
                        v_flex()
                            .gap(px(8.))
                            .child(check(t("Join the server you choose").into_owned()))
                            .child(check(t("Add its commands there").into_owned())),
                    )
                    .when(!invite.description.is_empty(), |d| {
                        d.child(
                            div()
                                .id("bot-description")
                                .max_h(px(96.))
                                .overflow_y_scroll()
                                .px(px(12.))
                                .py(px(10.))
                                .rounded(px(frame::BOX_RADIUS))
                                .border_1()
                                .border_color(frame::box_border())
                                .bg(frame::box_bg())
                                .text_size(px(13.))
                                .text_color(p.fg_secondary)
                                .child(invite.description.clone()),
                        )
                    })
                    .child(divider())
                    .child(panel_title(&p, t("Add to server").into_owned()))
                    .child(kit::field("add-bot-filter", &self.filter).render(window, cx))
                    .child(if places.is_empty() && filter_empty {
                        consent_hint(
                            &p,
                            t("You have no server to add it to: you need Manage Server there.")
                                .into_owned(),
                        )
                        .into_any_element()
                    } else {
                        div()
                            .id("add-bot-places")
                            .w_full()
                            .h(px(list_height))
                            .overflow_y_scroll()
                            .child(v_flex().w_full().children(rows))
                            .into_any_element()
                    })
                    .child(consent_hint(
                        &p,
                        t("You need Manage Server on that server.").into_owned(),
                    )),
            )
        } else {
            let groups = asked_groups(self.asked);
            let sensitive = SENSITIVE.iter().any(|b| has_bit(self.asked, *b));
            let mut perm_panel = panel();
            if groups.is_empty() {
                perm_panel = perm_panel.child(consent_hint(
                    &p,
                    t("The bot will not be granted any permissions.").into_owned(),
                ));
            } else {
                let list = v_flex()
                    .gap(px(12.))
                    .children(groups.into_iter().map(|(gid, bits)| {
                        v_flex()
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.fg_muted)
                                    .child(permission_group(gid)),
                            )
                            .children(bits.into_iter().map(|bit| {
                                let is_sensitive = SENSITIVE.contains(&bit);
                                let me = me.downgrade();
                                hrow()
                                    .items_center()
                                    .gap(px(6.))
                                    .child(kit::checkbox(
                                        SharedString::from(format!("permission-{bit}")),
                                        has_bit(self.granted, bit),
                                        false,
                                        permission_name(bit),
                                        cx,
                                        move |_, _, cx| {
                                            let _ = me.update(cx, |this, cx| {
                                                this.granted ^= bit;
                                                cx.notify();
                                            });
                                        },
                                    ))
                                    .when(is_sensitive, |d| {
                                        d.child(
                                            Icon::new(L::TriangleAlert)
                                                .size(px(14.))
                                                .text_color(status_warning()),
                                        )
                                    })
                            }))
                    }));
                perm_panel = perm_panel
                    .child(panel_title(&p, t("On a server the bot gets:").into_owned()))
                    .child(consent_hint(
                        &p,
                        t("Untick anything you do not want to give it.").into_owned(),
                    ))
                    .when(sensitive, |d| {
                        d.child(
                            hrow()
                                .items_center()
                                .gap(px(6.))
                                .text_size(px(12.))
                                .text_color(p.fg_muted)
                                .child(
                                    Icon::new(L::TriangleAlert)
                                        .size(px(12.))
                                        .text_color(status_warning()),
                                )
                                .child(crate::ui::dir_text::says(t(
                                    "Lets the bot change the server or remove people.",
                                ))),
                        )
                    })
                    .child(
                        div()
                            .id("perm-list")
                            .max_h(px(260.))
                            .overflow_y_scroll()
                            .child(list),
                    );
            }
            let fact = |icon: L, s: String| {
                hrow()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(13.))
                    .text_color(p.fg_secondary)
                    .child(Icon::new(icon).size(px(16.)).text_color(p.fg_muted))
                    .child(s)
            };
            let registered = {
                let ms = crate::ui::time::ulid_ms(&invite.id);
                let date =
                    crate::ui::time::timestamp(ms / 1000, zrzur_markdown::TimestampStyle::LongDate);
                t("Registered since <0/>").replace("<0/>", &date)
            };
            let creator = invite.creator.as_ref().map(|c| {
                plain(&tf(
                    "Made by <0>{0}</0>",
                    &[arg(c
                        .display_name
                        .clone()
                        .unwrap_or_else(|| c.username.clone()))],
                ))
            });
            body.child(
                perm_panel.child(divider()).child(
                    v_flex()
                        .gap(px(8.))
                        .child(fact(
                            L::ShieldCheck,
                            if invite.verified {
                                t("Zrzur verified who runs this bot.").into_owned()
                            } else {
                                t("This bot is not verified by Zrzur.").into_owned()
                            },
                        ))
                        .children(creator.map(|c| fact(L::User, c)))
                        .child(fact(L::Clock, registered)),
                ),
            )
        };
        let body = body.when_some(self.error.clone(), |d, e| {
            d.child(div().text_color(p.error).child(e))
        });

        let f = Frame::new("add-bot").disabled(self.busy).child(body);
        if !self.permissions_step {
            let label = if to_group {
                t("Add bot")
            } else {
                t("Continue")
            }
            .into_owned();
            f.action(Action::cancel()).action(
                Action::new(label)
                    .disabled(chosen.is_none() || self.busy)
                    .loading(self.busy)
                    .on_click(act(&me, Self::next)),
            )
        } else {
            f.action(Action::new(t("Back").into_owned()).on_click(act(&me, Self::back)))
                .action(
                    Action::new(t("Add bot").into_owned())
                        .disabled(self.busy)
                        .loading(self.busy)
                        .on_click(act(&me, Self::add)),
                )
        }
    }
}

// ---------------------------------------------------- MyApplications.tsx

/// "My applications": your applications to servers, newest first; a
/// waiting one can be withdrawn.
pub fn open_my_applications(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> Entity<MyApplications> {
    let view = cx.new(|cx| {
        let mut v = MyApplications {
            state: state.clone(),
            list: vec![],
            more: false,
            loading: true,
            error: None,
            busy: None,
        };
        v.load(None, window, cx);
        v
    });
    frame::open(window, cx, Size::Md, false, view.clone());
    super::dev_view(cx, &view, MyApplications::dev);
    view
}

/// The server sends this many at once.
const PAGE: usize = 50;

pub struct MyApplications {
    state: Entity<AppState>,
    list: Vec<Value>,
    more: bool,
    loading: bool,
    error: Option<String>,
    busy: Option<String>,
}

impl MyApplications {
    /// `more`, `withdraw <id>`
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "more" => {
                let last = self.list.last().map(|a| json_str(a, "_id").to_owned());
                self.load(last, window, cx);
            }
            "withdraw" => self.withdraw(arg.to_owned(), window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn load(&mut self, before: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.loading = true;
        self.error = None;
        let b = before.clone();
        run_api(
            &self.state,
            window,
            cx,
            move |api| async move { api.my_applications(b.as_deref()).await },
            move |this: &mut Self, r, _window, cx| {
                this.loading = false;
                match r {
                    Ok(v) => {
                        let page: Vec<Value> = match v {
                            Value::Array(a) => a,
                            Value::Object(ref o) => o
                                .get("applications")
                                .and_then(Value::as_array)
                                .cloned()
                                .unwrap_or_default(),
                            _ => vec![],
                        };
                        let seen: Vec<String> = this
                            .list
                            .iter()
                            .map(|a| json_str(a, "_id").to_owned())
                            .collect();
                        let fresh: Vec<Value> = page
                            .iter()
                            .filter(|a| !seen.iter().any(|s| s == json_str(a, "_id")))
                            .cloned()
                            .collect();
                        this.more = !fresh.is_empty() && page.len() >= PAGE;
                        if before.is_some() {
                            this.list.extend(fresh);
                        } else {
                            this.list = page;
                        }
                    }
                    Err(e) => this.error = Some(super::error_message(&e)),
                }
                cx.notify();
            },
        );
    }

    fn withdraw(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(app) = self.list.iter().find(|a| json_str(a, "_id") == id) else {
            return;
        };
        let server = json_str(app, "server").to_owned();
        self.busy = Some(id.clone());
        cx.notify();
        run_api(
            &self.state,
            window,
            cx,
            move |api| async move { api.withdraw_application(&server, &id).await },
            |this: &mut Self, r, _window, cx| {
                let id = this.busy.take().unwrap_or_default();
                match r {
                    Ok(()) => {
                        if let Some(a) = this.list.iter_mut().find(|a| json_str(a, "_id") == id)
                            && let Some(o) = a.as_object_mut()
                        {
                            o.insert("status".into(), Value::String("Withdrawn".into()));
                        }
                    }
                    Err(e) => this.error = Some(super::error_message(&e)),
                }
                cx.notify();
            },
        );
    }
}

/// When an application was sent (`sentAt`), in ms.
fn sent_at(a: &Value) -> i64 {
    match a.get("created_at") {
        Some(Value::String(s)) => chrono::DateTime::parse_from_rfc3339(s)
            .map(|d| d.timestamp_millis())
            .ok(),
        Some(Value::Number(n)) => n.as_i64(),
        _ => None,
    }
    .unwrap_or_else(|| crate::ui::time::ulid_ms(json_str(a, "_id")))
}

/// `StatusChip`: a 24 high tag, the state's mark in its colour.
fn status_chip(p: &crate::theme::Palette, status: &str) -> gpui::Div {
    let (icon, mark, fg, label) = match status {
        "Pending" => (
            Some(L::Hourglass),
            p.warning,
            p.fg_primary,
            t_ctx("application status", "Waiting").into_owned(),
        ),
        "Accepted" => (
            Some(L::Check),
            p.success,
            p.fg_primary,
            t_ctx("application status", "Accepted").into_owned(),
        ),
        "Refused" => (
            Some(L::X),
            p.danger,
            p.fg_primary,
            t_ctx("application status", "Refused").into_owned(),
        ),
        "Withdrawn" => (
            Some(L::Undo2),
            p.fg_muted,
            p.fg_muted,
            t_ctx("application status", "Withdrawn").into_owned(),
        ),
        other => (None, p.fg_muted, p.fg_secondary, other.to_owned()),
    };
    hrow()
        .flex_none()
        .h(px(24.))
        .pl(px(8.))
        .pr(px(9.))
        .gap(px(6.))
        .items_center()
        .rounded(px(8.))
        .bg(p.fg_primary.opacity(0.07))
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .line_height(px(16.))
        .text_color(fg)
        .children(icon.map(|i| Icon::new(i).size(px(14.)).text_color(mark)))
        .child(label)
}

impl Render for MyApplications {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(crate::ui::stream_privacy::Private::Details, window);
        let p = colors(cx);
        let me = cx.entity();
        let state = self.state.read(cx);
        let note = |s: String, error: bool| {
            div()
                .text_size(px(13.))
                .line_height(px(20.))
                .text_color(if error { p.danger } else { p.fg_secondary })
                .child(s)
        };
        let busy = self.busy.is_some();
        let rows: Vec<_> = self
            .list
            .iter()
            .map(|a| {
                let id = json_str(a, "_id").to_owned();
                let server_id = json_str(a, "server");
                let server = state.store.servers.get(server_id);
                let server_name = server.map(|s| s.name.clone());
                let icon = server
                    .and_then(|s| s.icon.as_ref())
                    .and_then(|f| crate::ui::avatar::file_url(state, f));
                let title = json_str(a, "title");
                let status = json_str(a, "status");
                let reason = json_str(a, "reason");
                let heading = if !title.is_empty() {
                    title.to_owned()
                } else {
                    server_name
                        .clone()
                        .unwrap_or_else(|| t_ctx("server applications", "Application").into_owned())
                };
                let date = crate::ui::time::timestamp(
                    sent_at(a) / 1000,
                    zrzur_markdown::TimestampStyle::ShortDate,
                );
                let meta: Vec<String> = [
                    if title.is_empty() {
                        None
                    } else {
                        server_name.clone()
                    },
                    Some(date),
                ]
                .into_iter()
                .flatten()
                .filter(|s| !s.is_empty())
                .map(|s| format!("\u{2068}{s}\u{2069}"))
                .collect();
                let withdraw = (status == "Pending").then(|| {
                    let id = id.clone();
                    let me = me.downgrade();
                    let b = parts::button(
                        &p,
                        SharedString::from(format!("withdraw-{id}")),
                        t("Withdraw").into_owned(),
                        parts::Variant::Tonal,
                    );
                    if busy {
                        b.opacity(0.5).into_any_element()
                    } else {
                        b.on_click(move |_, window, cx| {
                            let _ = me.update(cx, |this, cx| this.withdraw(id.clone(), window, cx));
                        })
                        .into_any_element()
                    }
                });
                hrow()
                    .w_full()
                    .min_h(px(68.))
                    .p(px(14.))
                    .gap(px(14.))
                    .items_center()
                    .rounded(px(12.))
                    .border_1()
                    .border_color(parts::field_border())
                    .bg(p.field)
                    .child(square_icon(
                        icon,
                        server_name.as_deref().unwrap_or("?"),
                        40.,
                        false,
                        &p,
                    ))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .line_height(px(20.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.fg_primary)
                                    .child(heading),
                            )
                            .child(
                                hrow()
                                    .mt(px(4.))
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(status_chip(&p, status))
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .line_height(px(18.))
                                            .text_color(p.fg_secondary)
                                            .child(meta.join(" \u{b7} ")),
                                    ),
                            )
                            .when(status != "Pending" && !reason.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_size(px(13.))
                                        .text_color(p.fg_secondary)
                                        .child(reason.to_owned()),
                                )
                            }),
                    )
                    .children(withdraw)
            })
            .collect();
        let has_rows = !rows.is_empty();
        let more = self.more.then(|| {
            let me = me.downgrade();
            let b = parts::button(
                &p,
                "load-more",
                t("Load more").into_owned(),
                parts::Variant::Tonal,
            );
            if self.loading {
                b.opacity(0.5).into_any_element()
            } else {
                b.on_click(move |_, window, cx| {
                    let _ = me.update(cx, |this, cx| {
                        let last = this.list.last().map(|a| json_str(a, "_id").to_owned());
                        this.load(last, window, cx);
                    });
                })
                .into_any_element()
            }
        });
        let empty = !self.loading && self.list.is_empty() && self.error.is_none();
        Frame::new("my-applications")
            .title(t_ctx("server applications", "My applications").into_owned())
            .description(t("Applications you sent to servers, and what was decided.").into_owned())
            .child(
                v_flex()
                    .w_full()
                    .gap(px(12.))
                    .when_some(self.error.clone(), |d, e| d.child(note(e, true)))
                    .when(empty, |d| {
                        d.child(note(
                            t("You haven't sent any applications yet.").into_owned(),
                            false,
                        ))
                    })
                    .when(has_rows, |d| {
                        d.child(v_flex().w_full().gap(px(8.)).children(rows))
                    })
                    .children(more),
            )
            .action(Action::close().variant(ActionVariant::Text))
    }
}

// --------------------------------------------------------- InstallApp.tsx

/// "Install Zrzur on your phone" (`prompt`: the browser can install it)
/// or "Add Zrzur to your home screen" (three steps).
pub fn open_install_app(window: &mut Window, cx: &mut App, prompt: bool) -> Entity<InstallApp> {
    let view = cx.new(|_| InstallApp { prompt });
    frame::open(window, cx, Size::Sm, false, view.clone());
    view
}

pub struct InstallApp {
    prompt: bool,
}

impl Render for InstallApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let f = Frame::new("install-app");
        if self.prompt {
            let reasons = [
                (L::Smartphone, "No browser bar, like any app"),
                (L::Bell, "Notifications for messages and mentions"),
                (L::Zap, "Opens faster every time"),
            ];
            f.title(t("Install Zrzur on your phone").into_owned())
                .description(t("Opens from your home screen, in full screen.").into_owned())
                .child(
                    v_flex()
                        .gap(px(12.))
                        .text_size(px(15.))
                        .line_height(px(24.))
                        .text_color(p.fg_primary)
                        .children(reasons.map(|(icon, text)| {
                            hrow()
                                .items_center()
                                .gap(px(12.))
                                .child(
                                    Icon::new(icon)
                                        .size(px(22.))
                                        .flex_none()
                                        .text_color(p.accent_text),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(crate::ui::dir_text::says(t(text))),
                                )
                        })),
                )
                .action(Action::new(t("Not now").into_owned()).variant(ActionVariant::Text))
                .action(Action::new(t("Install").into_owned()))
        } else {
            let steps = [
                (L::Upload, "Tap the Share button in the browser's bar"),
                (L::SquarePlus, "Choose “Add to Home Screen”"),
                (L::Check, "Tap “Add”, then open Zrzur from its icon"),
            ];
            let n = steps.len();
            f.title(t("Add Zrzur to your home screen").into_owned())
                .description(t("Three steps in your browser.").into_owned())
                .child(
                    v_flex()
                        .text_size(px(15.))
                        .line_height(px(24.))
                        .text_color(p.fg_primary)
                        .children(steps.into_iter().enumerate().map(|(i, (icon, text))| {
                            hrow()
                                .items_center()
                                .gap(px(12.))
                                .py(px(12.))
                                .when(i + 1 < n, |d| {
                                    d.border_b_1().border_color(parts::border_subtle())
                                })
                                .child(
                                    div()
                                        .flex_none()
                                        .size(px(28.))
                                        .rounded_full()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(14.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .bg(frame::float_button())
                                        .child((i + 1).to_string()),
                                )
                                .child(div().flex_1().min_w_0().child(t(text).into_owned()))
                                .child(
                                    div()
                                        .flex_none()
                                        .size(px(40.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        // bare glyph, no tile (Maher 2026-12-15)
                                        .child(
                                            Icon::new(icon).size(px(20.)).text_color(p.fg_primary),
                                        ),
                                )
                        })),
                )
                .action(Action::new(t("Got it").into_owned()).variant(ActionVariant::Secondary))
        }
    }
}

// ------------------------------------------------------------ dev

/// `modal create-bot | my-apps | delete-bot <id> | add-bot <id> [perms] |
/// reset-bot-token <id> | edit-bot-username <id> | interactions <id> |
/// install-app [prompt]`
pub fn dev_modal(
    name: &str,
    args: &[String],
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> bool {
    let a = args.first().cloned().unwrap_or_default();
    let username = |cx: &App| {
        state
            .read(cx)
            .store
            .user(&a)
            .map(|u| u.username.clone())
            .unwrap_or_else(|| a.clone())
    };
    match name {
        "create-bot" => {
            open_create_bot(window, cx, state, None);
        }
        "my-apps" => {
            open_my_applications(window, cx, state);
        }
        "delete-bot" => {
            let n = username(cx);
            open_delete_bot(window, cx, state, &a, &n, None);
        }
        "add-bot" => {
            let perms = args.get(1).and_then(|p| p.parse().ok());
            open_add_bot(window, cx, state, &a, perms);
        }
        "reset-bot-token" => {
            let n = username(cx);
            open_reset_bot_token(window, cx, state, &a, &n);
        }
        "edit-bot-username" => {
            open_edit_bot_username(window, cx, state, &a, None);
        }
        "interactions" => {
            open_interactions_endpoint(window, cx, state, &a);
        }
        "install-app" => {
            open_install_app(window, cx, a == "prompt");
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bot_names() {
        assert_eq!(bot_name_problem(""), None);
        assert_eq!(bot_name_problem("a"), Some(BotNameProblem::Length));
        assert_eq!(bot_name_problem("Liro Bot"), None);
        assert_eq!(bot_name_problem(" Liro"), Some(BotNameProblem::Space));
        assert_eq!(bot_name_problem("Liro  Bot"), Some(BotNameProblem::Space));
        assert_eq!(bot_name_problem("Liro!"), Some(BotNameProblem::Character));
        assert_eq!(bot_name_problem("بوت_١٢"), None);
    }

    #[test]
    fn permission_groups() {
        let g = asked_groups((1 << 1) | (1 << 22) | (1 << 50));
        assert_eq!(
            g.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            vec!["server", "messages", "other"]
        );
        assert_eq!(asked_permissions(Some(8), None), Some(8));
        assert_eq!(asked_permissions(Some(8), Some(0)), Some(8));
        assert_eq!(asked_permissions(None, Some(4)), Some(4));
    }
}
