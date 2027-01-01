//! (lane pagesx) "Copy a server setup", ported from
//! `components/modal/lib/ServerImportFlow.tsx` and `serverImport.ts`: paste
//! a server template link from Discord (or the template's text), see what
//! will be built, build it, get an invite for the old community and bring
//! the emoji files you hold. It runs inside the create-server dialog
//! (`server_flow.rs`), which takes its title, line and actions from here.
//!
//! The layout and its report stay the server's JSON (`ImportPreview`), as
//! the web reads them; only `POST /servers/import` is decoded.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use gpui::{
    App, AppContext, ClipboardItem, Context, Entity, EventEmitter, FontWeight, HighlightStyle,
    InteractiveElement, IntoElement, ParentElement, PathPromptOptions, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, StyledText, Subscription, Window, div, img,
    prelude::FluentBuilder, px,
};
use gpui_component::{
    input::{InputEvent, InputState, TextareaState},
    v_flex,
};
use serde_json::{Value, json};
use zrzur_core::models as v0;
use zrzur_i18n::{RichNode, t, t_args};

use super::call;
use super::frame::{self, Action, ActionVariant};
use crate::state::AppState;
use crate::ui::home_kit::tok;
use crate::ui::kit::icon::icon;
use crate::ui::settings::parts::{self, hrow};
use crate::ui::{arg, colors, is_rtl, tf};

const NAME_LIMIT: usize = 32;
const SERVER_RULES: &str = "https://zrzur.com/legal/server-owner-rules";
/// Where a template's text can be read in a browser, by its code
const TEMPLATE_ADDRESS: &str = "https://discord.com/api/v10/guilds/templates/";
const EMOJI_NAME_LIMIT: usize = 32;
const VIEW_CHANNEL: u64 = 1 << 20;
const SEND_MESSAGE: u64 = 1 << 22;

// --------------------------------------------------------- serverImport.ts

/// `importAvailability`: is the feature open, and may a template be read by link?
pub fn availability(state: &Entity<AppState>, cx: &App) -> (bool, bool) {
    let s = state.read(cx);
    let on = |name: &str| {
        s.config
            .as_ref()
            .is_some_and(|c| c.features.get(name).and_then(Value::as_bool) == Some(true))
    };
    (on("server_import"), on("server_import_link"))
}

/// `sourceOf`: a link (or bare code), or the template's own text
fn source_of(input: &str) -> Value {
    let value = input.trim();
    if value.starts_with('{') || value.contains('\n') {
        json!({ "text": value })
    } else {
        json!({ "link": value })
    }
}

/// `codeIn`: the code at the end of a template link
pub fn code_in(link: &str) -> Option<String> {
    let s = link.trim().trim_end_matches('/');
    let code = s.rsplit('/').next()?;
    (code.len() >= 2 && code.len() <= 32 && code.chars().all(|c| c.is_ascii_alphanumeric()))
        .then(|| code.to_owned())
}

/// `ImportFailure`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    InviteLink,
    NotALink,
    NotATemplate,
    Empty,
    TooLarge,
    NothingGiven,
    NotFound,
    Unavailable,
    NotEmpty,
    Limited,
    Other,
}

/// `apiError` + `importFailure`: the API error's type and reason, as the
/// dialog words it.
fn failure_of(e: &zrzur_core::ApiError) -> Failure {
    let v = match e {
        zrzur_core::ApiError::Server { error, .. } => serde_json::to_value(error).ok(),
        zrzur_core::ApiError::Status { body, .. } => serde_json::from_str::<Value>(body).ok(),
        _ => None,
    };
    // the type sits at the top or one level in (`error_type`)
    let found = v.as_ref().and_then(|v| {
        if v.get("type").is_some_and(Value::is_string) {
            Some(v.clone())
        } else {
            v.as_object()?
                .values()
                .find(|x| x.get("type").is_some_and(Value::is_string))
                .cloned()
        }
    });
    let ty = found
        .as_ref()
        .and_then(|v| v.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let reason = found
        .as_ref()
        .and_then(|v| v.get("reason"))
        .and_then(Value::as_str)
        .unwrap_or("");
    match ty {
        "ImportInvalid" => match reason {
            "invite_link" => Failure::InviteLink,
            "not_a_link" => Failure::NotALink,
            "empty" => Failure::Empty,
            "too_large" => Failure::TooLarge,
            "nothing_given" => Failure::NothingGiven,
            _ => Failure::NotATemplate,
        },
        "ImportTemplateNotFound" => Failure::NotFound,
        "ImportSourceUnavailable" => Failure::Unavailable,
        "ImportTargetNotEmpty" => Failure::NotEmpty,
        "RateLimited" => Failure::Limited,
        _ => Failure::Other,
    }
}

fn holds(value: Option<u64>, bit: u64) -> bool {
    value.unwrap_or(0) & bit != 0
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}
fn n(v: &Value, k: &str) -> u64 {
    v.get(k).and_then(Value::as_u64).unwrap_or(0)
}
fn list<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v.get(k)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}
fn strs(v: &Value, k: &str) -> Vec<String> {
    list(v, k)
        .iter()
        .filter_map(|x| x.as_str().map(str::to_owned))
        .collect()
}

/// `PreviewRow` (channel)
#[derive(Clone)]
struct ChannelRow {
    key: String,
    name: String,
    kind: String,
    announcement: bool,
    private: bool,
    read_only: bool,
    mature: bool,
}

/// `previewRows`, grouped as `PreviewStep.groups`: the channels under
/// their categories, the uncategorised ones first; empty groups out.
fn groups(layout: &Value) -> Vec<(Option<String>, Vec<ChannelRow>)> {
    let row = |c: &Value, category: Option<&Value>| {
        let rights = if c.get("synced").and_then(Value::as_bool) == Some(true) && category.is_some()
        {
            category.and_then(|g| g.get("default_permissions"))
        } else {
            c.get("default_permissions")
        };
        let deny = rights.and_then(|r| r.get("deny")).and_then(Value::as_u64);
        let hidden = holds(deny, VIEW_CHANNEL);
        ChannelRow {
            key: s(c, "key").to_owned(),
            name: s(c, "name").to_owned(),
            kind: s(c, "type").to_owned(),
            announcement: c.get("announcement").and_then(Value::as_bool) == Some(true),
            private: hidden,
            read_only: !hidden && holds(deny, SEND_MESSAGE),
            mature: c.get("nsfw").and_then(Value::as_bool) == Some(true),
        }
    };
    let mut out = vec![(
        None,
        list(layout, "channels")
            .iter()
            .map(|c| row(c, None))
            .collect::<Vec<_>>(),
    )];
    for g in list(layout, "categories") {
        out.push((
            Some(s(g, "title").to_owned()),
            list(g, "channels")
                .iter()
                .map(|c| row(c, Some(g)))
                .collect(),
        ));
    }
    out.retain(|(_, rows)| !rows.is_empty());
    out
}

/// `openingKey`: the first text channel members can write in
fn opening_key(layout: &Value) -> Option<String> {
    let rows: Vec<ChannelRow> = groups(layout)
        .into_iter()
        .flat_map(|(_, r)| r)
        .filter(|r| r.kind == "Text")
        .collect();
    rows.iter()
        .find(|r| !r.private && !r.read_only && !r.announcement)
        .or_else(|| rows.iter().find(|r| !r.private))
        .or(rows.first())
        .map(|r| r.key.clone())
}

/// `openingChannelId`: the server answers with the channels in the
/// layout's order, so the position finds it.
fn opening_channel_id(layout: &Value, channels: &[v0::Channel]) -> Option<String> {
    let keys: Vec<&str> = list(layout, "channels")
        .iter()
        .chain(
            list(layout, "categories")
                .iter()
                .flat_map(|g| list(g, "channels").iter()),
        )
        .map(|c| s(c, "key"))
        .collect();
    let index = opening_key(layout).and_then(|k| keys.iter().position(|x| *x == k));
    index
        .and_then(|i| channels.get(i))
        .or(channels.first())
        .map(|c| super::server_flow::channel_id(c).to_owned())
}

/// `emojiName`: `Party Parrot.gif` → `party_parrot`
pub fn emoji_name(file_name: &str, taken: &HashSet<String>) -> String {
    let stem = match file_name.rsplit_once('.') {
        Some((stem, ext))
            if (1..=5).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()) =>
        {
            stem
        }
        _ => file_name,
    };
    let mut base = String::new();
    for c in stem.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            base.push(c);
        } else if !base.ends_with('_') {
            base.push('_');
        }
    }
    while base.contains("__") {
        base = base.replace("__", "_");
    }
    let mut base: String = base
        .trim_matches('_')
        .chars()
        .take(EMOJI_NAME_LIMIT)
        .collect();
    while base.ends_with('_') {
        base.pop();
    }
    if base.is_empty() {
        base = "emoji".into();
    }
    if !taken.contains(&base) {
        return base;
    }
    let mut number = 2;
    loop {
        let suffix = format!("_{number}");
        let name: String = base
            .chars()
            .take(EMOJI_NAME_LIMIT - suffix.len())
            .collect::<String>()
            + &suffix;
        if !taken.contains(&name) {
            return name;
        }
        number += 1;
    }
}

/// `EmojiSkip` and a failed upload
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Why {
    Type,
    Size,
    Room,
    Failed,
}

/// `Intl.ListFormat(lang, { style: "short", type: "conjunction" })`
fn listed(names: &[String]) -> String {
    use zrzur_i18n::Locale as L;
    let (pair, last, sep) = match zrzur_i18n::locale() {
        L::Ar => (" و", " و", "، "),
        L::De => (" und ", " und ", ", "),
        L::Fr => (" et ", " et ", ", "),
        L::Es => (" y ", " y ", ", "),
        L::Ru => (" и ", " и ", ", "),
        L::ZhHans => ("和", "和", "、"),
        _ => (" & ", ", & ", ", "),
    };
    match names {
        [] => String::new(),
        [a] => a.clone(),
        [a, b] => format!("{a}{pair}{b}"),
        _ => {
            let (end, head) = names.split_last().expect("3+");
            format!("{}{last}{end}", head.join(sep))
        }
    }
}

// ------------------------------------------------------------- the flow

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Link,
    Preview,
    Done,
}

/// The parts of the look at what will be built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    Channels,
    Roles,
    Left,
}

#[derive(Clone)]
struct Built {
    server: String,
    channel: Option<String>,
    invite: String,
}

#[derive(Clone, Default)]
struct EmojiProgress {
    busy: bool,
    done: usize,
    total: usize,
    left: Vec<(String, Why)>,
}

/// What the host dialog is asked to do.
pub enum ImportEvent {
    /// Back on the first step
    Leave,
    /// Open what was built
    Open {
        server: String,
        channel: Option<String>,
    },
}

pub struct ServerImport {
    state: Entity<AppState>,
    pub stage: Stage,
    /// the second half of a stage: after the look at what comes over, the new
    /// server's name; after its invite, the emoji
    second: bool,
    /// the part of the look on screen
    look: Look,
    link: Entity<InputState>,
    text: Entity<TextareaState>,
    pasting: bool,
    pub busy: bool,
    failure: Option<Failure>,
    cause: Option<String>,
    preview: Option<Value>,
    name: Entity<InputState>,
    icon: Option<PathBuf>,
    agreed: bool,
    built: Option<Built>,
    message: Entity<TextareaState>,
    copied: Option<&'static str>,
    copied_gen: u64,
    emoji: Option<EmojiProgress>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<ImportEvent> for ServerImport {}

impl ServerImport {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let by_link = availability(&state, cx).1;
        let link = cx.new(|cx| InputState::new(window, cx).placeholder("https://discord.new/…"));
        let text = cx.new(|cx| TextareaState::new(window, cx).auto_grow(5, 5));
        let name = cx.new(|cx| InputState::new(window, cx));
        let message = cx.new(|cx| {
            TextareaState::new(window, cx)
                .spell_checker(crate::ui::spellcheck::checker())
                .auto_grow(4, 4)
        });
        let subs = vec![
            cx.subscribe_in(
                &link,
                window,
                |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
                    InputEvent::PressEnter { .. } => this.read(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &name,
                window,
                |this: &mut Self, input, ev: &InputEvent, window, cx| match ev {
                    InputEvent::PressEnter { .. } => this.build(window, cx),
                    InputEvent::Change => {
                        // `maxlength`
                        let v = input.read(cx).value().to_string();
                        if v.chars().count() > NAME_LIMIT {
                            let cut: String = v.chars().take(NAME_LIMIT).collect();
                            input.update(cx, |s, cx| s.set_value(cut, window, cx));
                        }
                        cx.notify()
                    }
                    _ => {}
                },
            ),
        ];
        Self {
            state,
            stage: Stage::Link,
            second: false,
            look: Look::Channels,
            link,
            text,
            // with link reading off, the text is the only way in
            pasting: !by_link,
            busy: false,
            failure: None,
            cause: None,
            preview: None,
            name,
            icon: None,
            agreed: false,
            built: None,
            message,
            copied: None,
            copied_gen: 0,
            emoji: None,
            _subs: subs,
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.link.update(cx, |s, cx| s.focus(window, cx));
    }

    /// Development commands (through the host's `dev`): `import-link <url>`,
    /// `import-paste`, `import-text <json>`, `import-read`, `import-back`,
    /// `import-check`, `import-build`, `import-name <name>`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "import-link" => self
                .link
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "import-paste" => self.pasting = true,
            "import-text" => self
                .text
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "import-read" => self.read(window, cx),
            "import-back" => self.back(cx),
            // `import-look channels|roles|left`, `import-second`
            "import-look" => {
                self.look = match arg {
                    "roles" => Look::Roles,
                    "left" => Look::Left,
                    _ => Look::Channels,
                }
            }
            "import-second" => self.second = self.stage != Stage::Link,
            // a made-up answer, to look at the steps without asking the server
            #[cfg(debug_assertions)]
            "import-sample" => {
                let channel = |i: usize| json!({ "key": format!("c{i}"), "name": format!("channel-{i}"), "type": "Text", "nsfw": i % 5 == 0 });
                let role = |i: usize| json!({ "name": format!("Role {i}"), "colour": "#5fa8ff" });
                self.preview = Some(json!({
                    "name": "Sample",
                    "structure": {
                        "channels": (0..2).map(channel).collect::<Vec<_>>(),
                        "categories": [
                            { "title": "First", "channels": (2..9).map(channel).collect::<Vec<_>>() },
                            { "title": "Second", "channels": (9..14).map(channel).collect::<Vec<_>>() },
                        ],
                        "roles": (0..12).map(role).collect::<Vec<_>>(),
                    },
                    "report": {
                        "categories": 2, "channels": 14, "roles": 12, "held_back": ["Role 0", "Role 1"],
                        "skipped_channels": ["media-1"], "over_limit_channels": 3, "over_limit_roles": 1,
                        "shortened": ["a"], "unmatched_permissions": ["a", "b"], "member_overrides": 2, "mature_channels": 3,
                    },
                }));
                self.second = false;
                self.look = Look::Channels;
                self.stage = if arg == "done" {
                    Stage::Done
                } else {
                    Stage::Preview
                };
                if arg == "done" {
                    let invite = "https://example.invalid/sample".to_owned();
                    self.built = Some(Built {
                        server: String::new(),
                        channel: None,
                        invite,
                    });
                }
            }
            "import-check" => self.agreed = !self.agreed,
            "import-name" => self
                .name
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "import-build" => self.build(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn typed_name(&self, cx: &App) -> String {
        self.name.read(cx).value().trim().to_owned()
    }

    fn fail(&mut self, kind: Failure, cause: String) {
        log::warn!("server import failed: {kind:?}: {cause}");
        self.failure = Some(kind);
        self.cause = Some(cause);
        // `asksForText`
        if kind == Failure::Unavailable {
            self.pasting = true;
        }
    }

    fn read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let text = self.text.read(cx).value().to_string();
        let link = self.link.read(cx).value().to_string();
        let given = if self.pasting && !text.trim().is_empty() {
            text
        } else {
            link
        };
        self.failure = None;
        cx.notify();
        if given.trim().is_empty() {
            self.failure = Some(Failure::NothingGiven);
            return;
        }
        let source = source_of(&given);
        // a link can't be read here: ask for the text without a wasted request
        if source.get("link").is_some() && !availability(&self.state, cx).1 {
            self.pasting = true;
            self.failure = Some(Failure::Unavailable);
            return;
        }
        self.busy = true;
        call(
            &self.state,
            window,
            cx,
            move |api| async move {
                Ok(api
                    .import_preview(&source)
                    .await
                    .map_err(|e| (failure_of(&e), super::error_message(&e))))
            },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(Ok(preview)) => {
                        if this.typed_name(cx).is_empty() {
                            let name: String =
                                s(&preview, "name").chars().take(NAME_LIMIT).collect();
                            this.name.update(cx, |s, cx| s.set_value(name, window, cx));
                        }
                        this.preview = Some(preview);
                        this.stage = Stage::Preview;
                        this.second = false;
                        this.look = Look::Channels;
                    }
                    Ok(Err((kind, cause))) => this.fail(kind, cause),
                    Err(e) => this.fail(Failure::Other, e),
                }
                cx.notify();
            },
        );
    }

    fn can_build(&self, cx: &App) -> bool {
        !self.busy && self.preview.is_some() && !self.typed_name(cx).is_empty() && self.agreed
    }

    fn build(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_build(cx) {
            return;
        }
        let Some(layout) = self
            .preview
            .as_ref()
            .and_then(|p| p.get("structure"))
            .cloned()
        else {
            return;
        };
        let name = self.typed_name(cx);
        let icon = self.icon.clone();
        let base = self
            .state
            .read(cx)
            .config
            .as_ref()
            .and_then(|c| c.files_url())
            .unwrap_or_default();
        self.busy = true;
        self.failure = None;
        cx.notify();
        call(
            &self.state,
            window,
            cx,
            move |api| async move {
                let made = async {
                    let icon = match icon {
                        Some(path) => {
                            let bytes = std::fs::read(&path)
                                .map_err(|e| zrzur_core::ApiError::Decode(e.to_string()))?;
                            let filename = path
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| "icon.png".into());
                            let mime = crate::ui::settings::server::role_editor::mime_of(&filename);
                            Some(api.upload(&base, "icons", &filename, &bytes, mime).await?)
                        }
                        None => None,
                    };
                    let mut body = json!({ "name": name, "structure": layout });
                    if let Some(icon) = icon {
                        body["icon"] = icon.into();
                    }
                    api.import_server(&body).await
                }
                .await;
                let made = match made {
                    Ok(m) => m,
                    Err(e) => return Ok(Err((failure_of(&e), super::error_message(&e)))),
                };
                let channel = opening_channel_id(&layout, &made.channels);
                // an invite that never runs out: it is posted once and found
                // for months; the server is built without one too
                let mut invite = String::new();
                if let Some(c) = &channel
                    && let Ok(v0::Invite::Server { code, .. } | v0::Invite::Group { code, .. }) =
                        api.create_invite_with(c, &json!({ "never_expires": true }))
                            .await
                {
                    invite = super::invite_link(&code);
                }
                Ok(Ok((made, channel, invite)))
            },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(Ok((made, channel, invite))) => {
                        let server = made.server.id.clone();
                        this.state
                            .update(cx, |s, cx| s.joined_server(made.server, made.channels, cx));
                        if !invite.is_empty() {
                            let text = t_args(
                                "We are opening a home on Zrzur. The channels and roles are set up. Join here: {invite}",
                                &[("invite", arg(invite.clone()))],
                            );
                            this.message
                                .update(cx, |s, cx| s.set_value(text, window, cx));
                        }
                        this.built = Some(Built {
                            server,
                            channel,
                            invite,
                        });
                        this.stage = Stage::Done;
                        this.second = false;
                    }
                    Ok(Err((kind, cause))) => this.fail(kind, cause),
                    Err(e) => this.fail(Failure::Other, e),
                }
                cx.notify();
            },
        );
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        match self.stage {
            _ if self.second => {
                self.failure = None;
                self.second = false;
            }
            Stage::Preview => {
                self.failure = None;
                self.stage = Stage::Link;
            }
            Stage::Link => cx.emit(ImportEvent::Leave),
            Stage::Done => {}
        }
        cx.notify();
    }

    fn copy(&mut self, what: &'static str, value: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(value));
        self.copied = Some(what);
        self.copied_gen += 1;
        let generation = self.copied_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = this.update(cx, |this, cx| {
                if this.copied_gen == generation {
                    this.copied = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn pick_icon(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Add a server icon").into_owned().into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let weak = this.clone();
                let _ = this.update_in(cx, |_, window, cx| {
                    let options = super::crop::CropOptions::server_icon();
                    super::crop::crop_then(path, options, window, cx, move |path, _, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.icon = Some(path);
                            cx.notify();
                        });
                    });
                });
            }
        })
        .detach();
    }

    // ------------------------------------------------------------ emoji

    fn pick_emoji(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.emoji.as_ref().is_some_and(|e| e.busy) {
            return;
        }
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(t("Choose emoji files").into_owned().into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update_in(cx, |this, window, cx| this.add_emoji(paths, window, cx));
            }
        })
        .detach();
    }

    /// `addEmoji` + `planEmoji`: which files are added under which names,
    /// and why the rest are not; then one after another.
    fn add_emoji(&mut self, files: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(server) = self.built.as_ref().map(|b| b.server.clone()) else {
            return;
        };
        if files.is_empty() {
            return;
        }
        let (room, max, mut taken) = {
            let s = self.state.read(cx);
            let own: Vec<&v0::Emoji> = s
                .store
                .emojis
                .values()
                .filter(|e| matches!(&e.parent, v0::EmojiParent::Server { id } if *id == server))
                .collect();
            // Server settings → Emoji counts the slots the same way
            let slots = s
                .config
                .as_ref()
                .and_then(|c| c.features.pointer("/limits/global/server_emoji"))
                .and_then(Value::as_u64)
                .unwrap_or(100) as usize;
            (
                slots.saturating_sub(own.len()),
                crate::ui::settings::server::layout::upload_limit(s, "emojis"),
                own.iter()
                    .map(|e| e.name.clone())
                    .collect::<HashSet<String>>(),
            )
        };
        let mut add = Vec::new();
        let mut left = self
            .emoji
            .as_ref()
            .map(|e| e.left.clone())
            .unwrap_or_default();
        for path in files {
            let file = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let ext = file
                .rsplit_once('.')
                .map(|(_, e)| e.to_ascii_lowercase())
                .unwrap_or_default();
            let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            if !matches!(ext.as_str(), "png" | "gif" | "webp" | "jpg" | "jpeg") {
                left.push((file, Why::Type));
            } else if max > 0 && size > max {
                left.push((file, Why::Size));
            } else if add.len() >= room {
                left.push((file, Why::Room));
            } else {
                let name = emoji_name(&file, &taken);
                taken.insert(name.clone());
                add.push((path, file, name));
            }
        }
        let done = self.emoji.as_ref().map(|e| e.done).unwrap_or(0);
        self.emoji = Some(EmojiProgress {
            busy: true,
            done,
            total: done + add.len(),
            left,
        });
        cx.notify();
        add.reverse();
        self.next_emoji(server, add, window, cx);
    }

    fn next_emoji(
        &mut self,
        server: String,
        mut queue: Vec<(PathBuf, String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((path, file, name)) = queue.pop() else {
            if let Some(e) = self.emoji.as_mut() {
                e.busy = false;
            }
            cx.notify();
            return;
        };
        let base = self
            .state
            .read(cx)
            .config
            .as_ref()
            .and_then(|c| c.files_url())
            .unwrap_or_default();
        let parent = server.clone();
        let shown = file.clone();
        call(
            &self.state,
            window,
            cx,
            move |api| async move {
                let bytes = std::fs::read(&path)
                    .map_err(|e| zrzur_core::ApiError::Decode(e.to_string()))?;
                let mime = crate::ui::settings::server::role_editor::mime_of(&file);
                let id = api.upload(&base, "emojis", &file, &bytes, mime).await?;
                let data = v0::DataCreateEmoji {
                    name,
                    parent: v0::EmojiParent::Server { id: parent },
                    nsfw: false,
                };
                api.create_emoji(&id, &data).await
            },
            move |this: &mut Self, r, window, cx| {
                match r {
                    Ok(emoji) => {
                        this.state.update(cx, |s, cx| {
                            s.store.emojis.insert(emoji.id.clone(), emoji);
                            cx.notify();
                        });
                        if let Some(e) = this.emoji.as_mut() {
                            e.done += 1;
                        }
                    }
                    Err(_) => {
                        if let Some(e) = this.emoji.as_mut() {
                            e.left.push((shown, Why::Failed));
                        }
                    }
                }
                cx.notify();
                this.next_emoji(server, queue, window, cx);
            },
        );
    }

    // ------------------------------------------------------- the host's parts

    /// `title()`
    pub fn title(&self) -> String {
        match self.stage {
            Stage::Link => t("Move from Discord"),
            Stage::Preview if self.second => t("Make it yours"),
            Stage::Preview => t("This is what will be built"),
            Stage::Done => t("Your server is ready"),
        }
        .into_owned()
    }

    /// `description()`: the line under the title
    pub fn description(&self) -> Option<String> {
        match self.stage {
            Stage::Link => Some(t("Paste the link of your server's template.").into_owned()),
            Stage::Preview if self.second => {
                Some(t("Give it a name and a picture. Both can change later.").into_owned())
            }
            Stage::Preview => Some(t("Nothing exists yet. Check it, then build.").into_owned()),
            Stage::Done => None,
        }
    }

    /// `actions()`
    pub fn actions(&self, cx: &mut Context<Self>) -> Vec<Action> {
        let weak = cx.entity().downgrade();
        let busy = self.busy;
        let back = {
            let weak = weak.clone();
            Action::new(t("Back").into_owned())
                .variant(ActionVariant::Text)
                .start()
                .disabled(busy)
                .on_click(move |_, cx| {
                    let _ = weak.update(cx, |v, cx| v.back(cx));
                })
        };
        let next = || {
            let w = weak.clone();
            Action::new(t("Next").into_owned())
                .disabled(busy)
                .on_click(move |_, cx| {
                    let _ = w.update(cx, |v, cx| {
                        v.second = true;
                        cx.notify();
                    });
                })
        };
        match self.stage {
            Stage::Preview if !self.second => vec![back, next()],
            Stage::Done if !self.second => vec![next()],
            Stage::Link => {
                let w = weak.clone();
                vec![
                    back,
                    Action::new(
                        if busy {
                            t("Reading…")
                        } else {
                            t("Read the template")
                        }
                        .into_owned(),
                    )
                    .loading(busy)
                    .disabled(busy)
                    .on_click(move |window, cx| {
                        let _ = w.update(cx, |v, cx| v.read(window, cx));
                    }),
                ]
            }
            Stage::Preview => {
                let w = weak.clone();
                vec![
                    back,
                    Action::new(
                        if busy {
                            t("Building…")
                        } else {
                            t("Build the server")
                        }
                        .into_owned(),
                    )
                    .loading(busy)
                    .disabled(!self.can_build(cx))
                    .on_click(move |window, cx| {
                        let _ = w.update(cx, |v, cx| v.build(window, cx));
                    }),
                ]
            }
            Stage::Done => {
                let w = weak.clone();
                vec![
                    back,
                    Action::new(t("Open the server").into_owned()).on_click(move |_, cx| {
                        let _ = w.update(cx, |v, cx| {
                            if let Some(b) = v.built.clone() {
                                cx.emit(ImportEvent::Open {
                                    server: b.server,
                                    channel: b.channel,
                                });
                            }
                        });
                    }),
                ]
            }
        }
    }

    /// `failureText()`
    fn failure_text(&self) -> Option<String> {
        let kind = self.failure?;
        Some(
            match kind {
                Failure::InviteLink => t(
                    "This is an invite link, not a template link. Follow the three steps above to make a template link.",
                ),
                Failure::NotALink => t("This is not a server template link."),
                Failure::NotATemplate => {
                    t("This is not a complete server template. Copy the whole text and paste it again.")
                }
                Failure::Empty => t("This template has no channels or roles to copy."),
                Failure::TooLarge => t("This template is too large to read."),
                Failure::NothingGiven => t("Paste your template link first."),
                Failure::NotFound => {
                    t("This template link does not work any more. Generate a new one in Discord and paste it again.")
                }
                Failure::Unavailable => {
                    t("Zrzur can't read the link from Discord right now. Paste the template text instead.")
                }
                Failure::NotEmpty => t("This server already has channels or roles. Copy the setup into a new server."),
                Failure::Limited => t("Too many tries. Wait a little and try again."),
                Failure::Other => return self.cause.clone().or_else(|| Some(t("Something went wrong").into_owned())),
            }
            .into_owned(),
        )
    }

    /// `Failure`: the danger line in the app's box
    fn failure_box(&self, cx: &App) -> Option<gpui::Div> {
        let text = self.failure_text()?;
        Some(
            div()
                .p(px(12.))
                .rounded(px(crate::ui::kit::shape::card()))
                .bg(tok::box_bg())
                .border_1()
                .border_color(tok::card_border())
                .text_color(colors(cx).danger)
                .text_size(px(13.))
                .line_height(px(20.))
                .child(text),
        )
    }

    /// `Body`
    pub fn body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        match self.stage {
            Stage::Link => self.link_step(window, cx).into_any_element(),
            Stage::Preview => self.preview_step(window, cx).into_any_element(),
            Stage::Done => self.done_step(window, cx).into_any_element(),
        }
    }

    fn link_step(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let p = colors(cx);
        let weak = cx.entity().downgrade();
        let address =
            code_in(self.link.read(cx).value().as_ref()).map(|c| format!("{TEMPLATE_ADDRESS}{c}"));
        let mut col = stack().child(frame::text_field_ltr(
            window,
            cx,
            Some(t("Template link").into_owned().into()),
            &self.link,
            None,
        ));
        if !self.pasting {
            // where the link comes from, in the box everything else sits in
            col = col.child(
                v_flex()
                    .w_full()
                    .gap(px(12.))
                    .px(px(14.))
                    .py(px(14.))
                    .rounded(px(frame::box_radius()))
                    .bg(frame::box_bg())
                    .border_1()
                    .border_color(frame::box_border())
                    .child(how_step(1, &t("In Discord, open <0>Server Settings</0>, then <1>Server Templates</1>.")))
                    .child(how_step(2, &t("Give the template a name and press <0>Generate Template</0>.")))
                    .child(how_step(3, &t("Copy the link and paste it here."))),
            );
            let w = weak.clone();
            col = col.child(
                text_link(
                    "import-paste",
                    t("No link? Paste the template text instead").into_owned(),
                    p.link,
                )
                .on_click(move |_, _, cx| {
                    let _ = w.update(cx, |v, cx| {
                        v.pasting = true;
                        cx.notify();
                    });
                }),
            );
        } else {
            let lead = if address.is_some() {
                t(
                    "Open this address in your browser, copy all the text on that page and paste it here.",
                )
            } else {
                t(
                    "Open the template's address in your browser, copy all the text on that page and paste it here.",
                )
            };
            let mut paste = v_flex()
                .gap(px(12.))
                .min_w_0()
                .child(lead_text(lead.into_owned()));
            if let Some(a) = address {
                let w = weak.clone();
                let copied = self.copied == Some("address");
                paste = paste.child(copy_row(
                    "import-address",
                    a.clone(),
                    copied,
                    move |cx| {
                        let _ = w.update(cx, |v, cx| v.copy("address", a.clone(), cx));
                    },
                    cx,
                ));
            }
            paste = paste.child(area_field(
                window,
                cx,
                t("Template text").into_owned(),
                &self.text,
                "import-text",
            ));
            col = col.child(paste);
        }
        col = col.children(self.failure_box(cx));
        col.child(fine(t("Channels, roles and permissions come over. Messages, members and files stay in Discord.").into_owned()))
        .child(fine(t("Zrzur never asks for your Discord password and is not affiliated with Discord.").into_owned()))
    }

    fn preview_step(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let p = colors(cx);
        let Some(preview) = self.preview.clone() else {
            return stack();
        };
        let report = preview.get("report").cloned().unwrap_or(Value::Null);
        let layout = preview.get("structure").cloned().unwrap_or(Value::Null);
        let held: HashSet<String> = strs(&report, "held_back").into_iter().collect();
        if self.second {
            return self.preview_name(window, cx);
        }
        // how many of each, in one line
        let count = |icon_name: &'static str, word: String, v: u64| {
            hrow()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(6.))
                .text_size(px(13.))
                .line_height(px(18.))
                .text_color(p.fg_secondary)
                .child(icon(icon_name, 16., tok::icon_muted()))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(crate::ui::dir_text::says_line(word)),
                )
                .child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.fg_primary)
                        .child(v.to_string()),
                )
        };
        let weak = cx.entity().downgrade();
        let tabs = super::event_parts::part_tabs(
            &p,
            "import-look",
            self.look,
            vec![
                (Look::Channels, t("Channels").into_owned()),
                (Look::Roles, t("Roles").into_owned()),
                (Look::Left, t("Will not come over").into_owned()),
            ],
            move |look, _, cx| {
                let _ = weak.update(cx, |v, cx| {
                    v.look = look;
                    cx.notify();
                });
            },
        );
        let head = v_flex()
            .w_full()
            .gap(px(12.))
            .child(
                hrow()
                    .w_full()
                    .gap(px(8.))
                    .child(count(
                        "folder",
                        t("Categories").into_owned(),
                        n(&report, "categories"),
                    ))
                    .child(count(
                        "hash",
                        t("Channels").into_owned(),
                        n(&report, "channels"),
                    ))
                    .child(count("users", t("Roles").into_owned(), n(&report, "roles"))),
            )
            .child(tabs);
        // one part at a time, each a list that scrolls by itself
        let tallest =
            frame::creation_room(f32::from(window.viewport_size().height)) - 18. - 12. - 36. - 12.;
        let mut col = stack();
        // the channels under their categories
        let mut groups_col = v_flex().gap(px(16.)).min_w_0();
        for (gi, (title, rows)) in groups(&layout).into_iter().enumerate() {
            let mut sec = match title {
                Some(t) => parts::section(t),
                None => parts::untitled(),
            };
            for (ri, row) in rows.into_iter().enumerate() {
                let name = if row.kind == "Voice" {
                    "speaker-high"
                } else if row.kind == "Forum" {
                    "chats-circle"
                } else if row.announcement {
                    "megaphone"
                } else {
                    "hash"
                };
                let mut r = parts::row(
                    SharedString::from(format!("import-ch-{gi}-{ri}")),
                    bidi(&row.name),
                )
                .icon_el(icon(name, 20., tok::icon_muted()));
                if row.mature || row.private || row.read_only {
                    let mut tags = hrow().flex_wrap().gap(px(4.));
                    // "18+" keeps its order in Arabic too
                    if row.mature {
                        tags = tags.child(parts::status(&p, "\u{2066}18+\u{2069}", None));
                    }
                    if row.private {
                        tags = tags.child(parts::status(&p, t("Private").into_owned(), None));
                    }
                    if row.read_only {
                        tags = tags.child(parts::status(&p, t("Read-only").into_owned(), None));
                    }
                    r = r.control(tags);
                }
                sec = sec.row(r);
            }
            groups_col = groups_col.child(sec.render(&p));
        }
        if self.look == Look::Channels {
            col = col.child(groups_col);
        }
        // the roles, highest first
        let roles = list(&layout, "roles");
        if !roles.is_empty() && self.look == Look::Roles {
            let mut sec = parts::section(t("Roles, highest first").into_owned());
            for (i, role) in roles.iter().enumerate() {
                let colour = role
                    .get("colour")
                    .and_then(Value::as_str)
                    .and_then(crate::ui::chat::css_colour)
                    .unwrap_or(p.fg_muted);
                let mut r = parts::row(
                    SharedString::from(format!("import-role-{i}")),
                    bidi(s(role, "name")),
                )
                .icon_el(div().size(px(12.)).rounded_full().bg(colour));
                if held.contains(s(role, "name")) {
                    r = r.control(parts::status(
                        &p,
                        t("Control held back").into_owned(),
                        Some(tok::warning()),
                    ));
                }
                sec = sec.row(r);
            }
            col = col.child(sec.render(&p));
        }
        // what will not come over
        let wont = |id: &'static str, text: String, warn: bool| {
            parts::row(id, text).icon_el(if warn {
                icon("warning-circle", 20., tok::warning())
            } else {
                icon("minus-circle", 20., tok::icon_muted())
            })
        };
        let mut sec = parts::untitled();
        let held_back = strs(&report, "held_back");
        if !held_back.is_empty() {
            sec = sec.row(wont(
                "wont-held",
                tf(
                    "Control of the server (managing the server, its roles and permissions) is not copied. You switch it on yourself in Roles for: {0}",
                    &[arg(listed(&held_back))],
                ),
                true,
            ));
        }
        let skipped = strs(&report, "skipped_channels");
        if !skipped.is_empty() {
            sec = sec.row(wont(
                "wont-skipped",
                tf(
                    "Channels of a kind Zrzur can't build: {0}",
                    &[arg(listed(&skipped))],
                ),
                true,
            ));
        }
        let (over_c, over_r) = (
            n(&report, "over_limit_channels"),
            n(&report, "over_limit_roles"),
        );
        if over_c + over_r > 0 {
            sec = sec.row(wont(
                "wont-over",
                tf(
                    "Beyond what one server holds here and left out: {0} channels, {1} roles",
                    &[over_c.into(), over_r.into()],
                ),
                true,
            ));
        }
        let shortened = list(&report, "shortened").len() as u64;
        if shortened > 0 {
            sec = sec.row(wont(
                "wont-short",
                t_args(
                    "Names longer than {NAME_LIMIT} characters were shortened: {0}",
                    &[
                        ("NAME_LIMIT", (NAME_LIMIT as u64).into()),
                        ("0", shortened.into()),
                    ],
                ),
                true,
            ));
        }
        let unmatched = list(&report, "unmatched_permissions").len() as u64;
        if unmatched > 0 {
            sec = sec.row(wont(
                "wont-unmatched",
                tf(
                    "Kinds of permission Zrzur has no match for: {0}",
                    &[unmatched.into()],
                ),
                false,
            ));
        }
        if n(&report, "member_overrides") > 0 {
            sec = sec.row(wont(
                "wont-members",
                tf(
                    "Permissions set for single members: {0}",
                    &[n(&report, "member_overrides").into()],
                ),
                false,
            ));
        }
        if n(&report, "mature_channels") > 0 {
            sec = sec.row(wont(
                "wont-mature",
                tf(
                    "Age-restricted channels stay age-restricted and follow Zrzur's age rules: {0}",
                    &[n(&report, "mature_channels").into()],
                ),
                false,
            ));
        }
        sec = sec
            .row(wont("wont-voice", t("Voice quality settings, the AFK channel and the server picture").into_owned(), false))
            .row(wont(
                "wont-messages",
                t("Messages, members, bots, emoji, files and pins. Members join only through your invite link.").into_owned(),
                false,
            ));
        if self.look == Look::Left {
            col = col
                .child(sec.render(&p))
                .child(fine(t("Permissions are matched as closely as Zrzur can. Check them before you invite people.").into_owned()));
        }
        let id = match self.look {
            Look::Channels => "import-look-channels",
            Look::Roles => "import-look-roles",
            Look::Left => "import-look-left",
        };
        v_flex()
            .w_full()
            .gap(px(12.))
            .child(head)
            .child(super::event_parts::own_list(id, tallest, col))
    }

    /// After the look: the new server's picture, name and the owner rules.
    fn preview_name(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let mut col = stack().child(self.yours(window, cx)).child(fine(
            t("Only copy a server you run or have permission to copy.").into_owned(),
        ));
        if self.busy {
            col = col.child(
                div()
                    .text_size(px(13.))
                    .text_color(tok::fg_secondary())
                    .child(t("Building your server…").into_owned()),
            );
        }
        // the failure shows in the dialog's error line, which stays in view
        col
    }

    /// The failure of the preview step, for the dialog's own error line
    pub fn frame_error(&self) -> Option<String> {
        (self.stage == Stage::Preview)
            .then(|| self.failure_text())
            .flatten()
    }

    /// The same picture, name and rules as "Make it yours"
    fn yours(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let p = colors(cx);
        let weak = cx.entity().downgrade();
        let busy = self.busy;
        let empty = self.icon.is_none();
        let w = weak.clone();
        let picture = div()
            .id("import-icon")
            .relative()
            .size(px(80.))
            .flex_none()
            .rounded(crate::ui::frame::server_radius(80.))
            .overflow_hidden()
            .bg(tok::bg_input())
            .border_1()
            .border_color(tok::border_strong())
            .when(empty, |d| d.border_dashed())
            .cursor_pointer()
            .on_click(move |_, window, cx| {
                let _ = w.update(cx, |v, cx| v.pick_icon(window, cx));
            })
            .when_some(self.icon.clone(), |d, path| {
                d.child(
                    img(path)
                        .size_full()
                        .rounded(crate::ui::frame::server_radius(80.))
                        .object_fit(gpui::ObjectFit::Cover),
                )
            })
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(!empty, |d| {
                        d.bg(gpui::rgba(0x080a0e80))
                            .opacity(0.)
                            .hover(|d| d.opacity(1.))
                    })
                    .child(icon(
                        "upload-simple",
                        20.,
                        if empty {
                            tok::fg_muted()
                        } else {
                            gpui::white()
                        },
                    )),
            );
        let w = weak.clone();
        let remove = (!empty && !busy).then(|| {
            parts::icon_button(
                &p,
                "import-icon-remove",
                gpui_kit_assets::IconName::Trash,
                t("Remove server icon").into_owned(),
                parts::Variant::Text,
            )
            .on_click(move |_, _, cx| {
                let _ = w.update(cx, |v, cx| {
                    v.icon = None;
                    cx.notify();
                });
            })
        });
        let picker = div().relative().self_center().min_h(px(80.)).child(
            hrow()
                .items_center()
                .gap(px(8.))
                .child(picture)
                .children(remove),
        );

        let mut label = hrow().flex_wrap().flex_1().min_w_0();
        for node in zrzur_i18n::parse_rich(&t("I agree to <0>Zrzur's rules for server owners</0>"))
        {
            match node {
                RichNode::Text(s) => label = label.child(div().child(s)),
                RichNode::Element { children, .. } => {
                    let text: String = children
                        .iter()
                        .filter_map(|c| {
                            if let RichNode::Text(s) = c {
                                Some(s.as_str())
                            } else {
                                None
                            }
                        })
                        .collect();
                    label = label.child(
                        div()
                            .id("import-rules-link")
                            .text_color(p.link)
                            .underline()
                            .cursor_pointer()
                            .on_click(|_, _, cx| {
                                cx.stop_propagation();
                                cx.open_url(SERVER_RULES);
                            })
                            .child(text),
                    );
                }
            }
        }
        let (w, w2) = (weak.clone(), weak.clone());
        let rules = hrow()
            .id("import-rules")
            .items_center()
            .justify_between()
            .gap(px(12.))
            .text_size(px(13.))
            .line_height(px(20.))
            .text_color(tok::fg_secondary())
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                let _ = w.update(cx, |v, cx| {
                    if !v.busy {
                        v.agreed = !v.agreed;
                        cx.notify();
                    }
                });
            })
            .child(label)
            .child(parts::toggle(
                &p,
                "import-rules-toggle",
                self.agreed,
                move |on, _, cx| {
                    let _ = w2.update(cx, |v, cx| {
                        if !v.busy {
                            v.agreed = on;
                            cx.notify();
                        }
                    });
                },
            ));
        frame::column()
            .gap(px(12.))
            .child(picker)
            .child(frame::text_field(
                window,
                cx,
                Some(t("Server name").into_owned().into()),
                &self.name,
                Some(NAME_LIMIT),
            ))
            .child(rules)
    }

    fn done_step(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let p = colors(cx);
        let weak = cx.entity().downgrade();
        let report = self
            .preview
            .as_ref()
            .and_then(|v| v.get("report"))
            .cloned()
            .unwrap_or(Value::Null);
        if self.second {
            return stack().child(self.emoji_step(cx)).child(fine(
                t("Roles are empty until people join: give them out in Server settings. A role that belonged to a bot can be removed there.")
                    .into_owned(),
            ));
        }
        let mut col = stack().child(
            parts::untitled()
                .row(
                    parts::row(
                        "import-ready",
                        tf(
                            "{0} categories, {1} channels and {2} roles are in place.",
                            &[
                                n(&report, "categories").into(),
                                n(&report, "channels").into(),
                                n(&report, "roles").into(),
                            ],
                        ),
                    )
                    .icon_el(status_dot(tok::success())),
                )
                .render(&p),
        );
        let invite = self
            .built
            .as_ref()
            .map(|b| b.invite.clone())
            .unwrap_or_default();
        if invite.is_empty() {
            col = col.child(fine(
                t("Make an invite from the server's menu when you are ready to bring people in.")
                    .into_owned(),
            ));
        } else {
            let w = weak.clone();
            let i = invite.clone();
            let w2 = weak.clone();
            let message = self.message.read(cx).value().to_string();
            col = col
                .child(field_label(t("Invite link").into_owned()))
                .child(copy_row(
                    "import-invite",
                    invite,
                    self.copied == Some("invite"),
                    move |cx| {
                        let _ = w.update(cx, |v, cx| v.copy("invite", i.clone(), cx));
                    },
                    cx,
                ))
                .child(area_field(
                    window,
                    cx,
                    t("A message for your old community").into_owned(),
                    &self.message,
                    "import-message",
                ))
                .child(
                    hrow()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .child(div().flex_1().min_w_0().child(fine(
                            t("Yours to edit and post. Zrzur posts nothing anywhere.").into_owned(),
                        )))
                        .child(
                            parts::button(
                                &p,
                                "import-copy-message",
                                if self.copied == Some("message") {
                                    t("Copied")
                                } else {
                                    t("Copy message")
                                }
                                .into_owned(),
                                parts::Variant::Tonal,
                            )
                            .on_click(move |_, _, cx| {
                                let m = message.clone();
                                let _ = w2.update(cx, |v, cx| v.copy("message", m, cx));
                            }),
                        ),
                );
        }
        col
    }

    /// `EmojiStep`: bring your emoji, image files from your own computer
    fn emoji_step(&mut self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let p = colors(cx);
        let weak = cx.entity().downgrade();
        let state = self.emoji.clone();
        let status = match &state {
            None => t("Only add emoji you made or have the right to use.").into_owned(),
            Some(e) if e.busy => tf(
                "Adding emoji… {0} of {1}",
                &[(e.done as u64).into(), (e.total as u64).into()],
            ),
            Some(e) => tf("Emoji added: {0}", &[(e.done as u64).into()]),
        };
        // the files left out, one reason a line
        let mut reasons: BTreeMap<u8, (Why, Vec<String>)> = BTreeMap::new();
        for (name, why) in state.as_ref().map(|e| e.left.clone()).unwrap_or_default() {
            let key = match why {
                Why::Type => 0,
                Why::Size => 1,
                Why::Room => 2,
                Why::Failed => 3,
            };
            let entry = reasons.entry(key).or_insert((why, vec![]));
            if !name.is_empty() {
                entry.1.push(name);
            }
        }
        let busy = state.as_ref().is_some_and(|e| e.busy);
        let mut r = parts::row("import-emoji", status)
            .icon_el(icon("smiley", 20., tok::icon_muted()))
            .control(
                parts::button(
                    &p,
                    "import-emoji-files",
                    t("Choose emoji files").into_owned(),
                    parts::Variant::Tonal,
                )
                .when(busy, |d| d.opacity(0.5))
                .on_click(move |_, window, cx| {
                    let _ = weak.update(cx, |v, cx| v.pick_emoji(window, cx));
                }),
            );
        if !reasons.is_empty() {
            let mut left = v_flex().gap(px(2.));
            for (_, (why, names)) in reasons {
                let names = arg(listed(&names));
                let line = match why {
                    Why::Type => t_args(
                        "Not an image Zrzur can use (PNG, GIF, WebP or JPEG): {names}",
                        &[("names", names)],
                    ),
                    Why::Size => t_args("Too large for an emoji: {names}", &[("names", names)]),
                    Why::Room => {
                        t_args("No room left for more emoji: {names}", &[("names", names)])
                    }
                    Why::Failed => t_args("Could not be added: {names}", &[("names", names)]),
                };
                left = left.child(div().child(line));
            }
            r = r.description_el(super::event_parts::own_list(
                "import-emoji-left",
                120.,
                left,
            ));
        }
        parts::section(t("Bring your emoji").into_owned())
            .description(
                t("Save your server's emoji images from Discord to your computer, then choose them here. Each file's name becomes the emoji's name.")
                    .into_owned(),
            )
            .row(r)
            .render(&p)
    }
}

// ------------------------------------------------------------- parts

/// `Stack`: the parts of a step 16 px apart
fn stack() -> gpui::Div {
    v_flex().w_full().gap(px(16.)).min_w_0()
}

/// A name from the template keeps its own direction inside the row
fn bidi(s: &str) -> String {
    format!("\u{2068}{s}\u{2069}")
}

/// `Lead`: 15/22 secondary
fn lead_text(s: String) -> gpui::Div {
    div()
        .text_size(px(15.))
        .line_height(px(22.))
        .text_color(tok::fg_secondary())
        .child(s)
}

/// One of the three steps to a template link: its number, then the words,
/// what to press in Discord in bold.
fn how_step(n: usize, words: &str) -> gpui::Div {
    let mut text = String::new();
    let mut bold = Vec::new();
    for node in zrzur_i18n::parse_rich(words) {
        match node {
            RichNode::Text(s) => text.push_str(&s),
            RichNode::Element { children, .. } => {
                let from = text.len();
                for child in &children {
                    if let RichNode::Text(s) = child {
                        text.push_str(s);
                    }
                }
                let style = HighlightStyle {
                    font_weight: Some(FontWeight::SEMIBOLD),
                    color: Some(tok::fg_primary()),
                    ..Default::default()
                };
                bold.push((from..text.len(), style));
            }
        }
    }
    hrow()
        .items_start()
        .gap(px(10.))
        .text_size(px(14.))
        .line_height(px(20.))
        .text_color(tok::fg_secondary())
        .child(
            div()
                .flex_none()
                .w(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::accent())
                .child(n.to_string()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(StyledText::new(text).with_highlights(bold)),
        )
}

/// `Fine`: 13/20 muted
fn fine(s: String) -> gpui::Div {
    div()
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(tok::fg_muted())
        .child(s)
}

/// `FieldLabel`: 13/20 600 secondary
fn field_label(s: String) -> gpui::Div {
    div()
        .text_size(px(16.))
        .line_height(px(20.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(tok::fg_primary())
        .child(s)
}

/// `TextLink`: a quiet link-coloured button, underlined on hover
fn text_link(id: &'static str, s: String, link: gpui::Hsla) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .when(is_rtl(), |d| d.justify_end())
        .min_h(px(24.))
        .py(px(4.))
        .rounded(px(6.))
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(link)
        .cursor_pointer()
        .hover(|d| d.underline())
        .child(s)
}

/// `CopyRow`: a read-only field (44 high, monospace, left to right) and its
/// Copy button.
fn copy_row(
    id: &'static str,
    value: String,
    copied: bool,
    on_copy: impl Fn(&mut App) + 'static,
    cx: &App,
) -> gpui::Div {
    let p = colors(cx);
    hrow()
        .w_full()
        .gap(px(8.))
        .min_w_0()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h(px(44.))
                .px(px(12.))
                .flex()
                .items_center()
                .rounded(px(10.))
                .border_1()
                .border_color(tok::fg_primary().opacity(0.1))
                .bg(p.field)
                .text_color(p.fg_primary)
                .text_size(px(14.))
                .font_family(crate::ui::reading::code_font())
                .child(div().w_full().truncate().child(value)),
        )
        .child(
            parts::button(
                &p,
                id,
                if copied { t("Copied") } else { t("Copy") }.into_owned(),
                parts::Variant::Tonal,
            )
            .on_click(move |_, _, cx| on_copy(cx)),
        )
}

/// The web's `TextField` with `rows`: the label, then the box (radius 10,
/// 10 14 padding, the field colours, the accent border on focus).
fn area_field(
    window: &Window,
    cx: &App,
    label: String,
    input: &Entity<TextareaState>,
    id: &'static str,
) -> gpui::Div {
    let p = colors(cx);
    v_flex()
        .w_full()
        .gap(px(8.))
        .child(frame::field_label(&p, label))
        .child(crate::ui::kit::text_field::textarea_field(
            id,
            input,
            crate::ui::kit::text_field::FieldLook::default().height(64.),
            window,
            cx,
        ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emoji_names() {
        let mut taken = HashSet::new();
        assert_eq!(emoji_name("Party Parrot.gif", &taken), "party_parrot");
        taken.insert("party_parrot".to_owned());
        assert_eq!(emoji_name("party parrot.png", &taken), "party_parrot_2");
        assert_eq!(emoji_name("???.png", &taken), "emoji");
    }

    #[test]
    fn codes_and_sources() {
        assert_eq!(
            code_in("https://discord.new/AbC123").as_deref(),
            Some("AbC123")
        );
        assert_eq!(
            code_in("https://discord.com/template/xYz9/"),
            Some("xYz9".into())
        );
        assert!(source_of("{\"a\":1}").get("text").is_some());
        assert!(source_of("https://discord.new/x1").get("link").is_some());
    }
}

/// (lane sweep) Maher's rule: a status is a small coloured dot, never a
/// circled mark; 20 px wide so the rows stay aligned.
fn status_dot(c: gpui::Hsla) -> gpui::AnyElement {
    use gpui::{IntoElement as _, ParentElement as _, Styled as _};
    gpui::div()
        .flex_none()
        .size(gpui::px(20.))
        .flex()
        .items_center()
        .justify_center()
        .child(gpui::div().size(gpui::px(6.)).rounded_full().bg(c))
        .into_any_element()
}
