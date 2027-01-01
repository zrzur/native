//! The Lobby page, ported from the web's `LobbySettings.tsx` (switch,
//! welcome, buttons, sections, channels, questions, who runs it, the save
//! bar), `LobbyAppearanceEditor.tsx` (design presets, colours, layout,
//! sizes, what the lobby shows), `lobbyAppearance.ts` (colour checks) and
//! `lobbySections.ts`. The lobby's role questions (`LobbyRoleQuestionsEditor`)
//! are edited under Access (`joining_questions.rs`) and kept as they are.

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, Hsla, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window,
    div, linear_color_stop, linear_gradient, prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon, WindowExt as _,
    input::{Input, InputState, TextareaState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_core::models as v0;
use zrzur_i18n::{t, t_args};

use super::joining::{channel_label, edit_server, text_channels};
use super::layout::{self, SaveBar, error_text, field, page_stack, start};
use crate::state::{AppState, Route};
use crate::theme::Palette;
use crate::ui::colors;
use crate::ui::settings::parts::{self, Variant, hrow, row, text};

// ------------------------------------------------------------- lobbyAppearance.ts

/// `lobbyColour`: only six-digit colours, never arbitrary CSS.
pub fn lobby_colour(value: &str) -> Option<&str> {
    let ok = value.len() == 7
        && value.starts_with('#')
        && value[1..].chars().all(|c| c.is_ascii_hexdigit());
    ok.then_some(value)
}

fn luminance(hex: &str) -> f64 {
    let part = |i: usize| {
        let n = u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0) as f64 / 255.;
        if n <= 0.04045 {
            n / 12.92
        } else {
            ((n + 0.055) / 1.055).powf(2.4)
        }
    };
    part(1) * 0.2126 + part(3) * 0.7152 + part(5) * 0.0722
}

/// `lobbyContrast`: the WCAG contrast of two checked colours.
pub fn lobby_contrast(a: &str, b: &str) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// `lobbyInk`: a readable foreground on a colour.
pub fn lobby_ink(hex: &str) -> &'static str {
    if lobby_contrast(hex, "#FFFFFF") >= 4.5 {
        "#FFFFFF"
    } else {
        "#101116"
    }
}

fn hex_colour(hex: &str) -> Option<Hsla> {
    let hex = lobby_colour(hex)?;
    u32::from_str_radix(&hex[1..], 16)
        .ok()
        .map(|v| gpui::rgb(v).into())
}

// ------------------------------------------------------------- lobbySections.ts

/// `DEFAULT_SECTIONS`: the order when the managers chose none.
const DEFAULT_SECTIONS: [&str; 8] = [
    "Start",
    "News",
    "About",
    "Live",
    "Channels",
    "Questions",
    "Newcomers",
    "Team",
];

/// `SECTION_INFO`: icon, title, line.
fn section_info(id: &str) -> (L, String, String) {
    let (icon, title, line) = match id {
        "Start" => (
            L::ListChecks,
            t("Start here"),
            t("Steps for new members that tick themselves off."),
        ),
        "News" => (
            L::Megaphone,
            t("Latest news"),
            t("The newest message of your announcements."),
        ),
        "About" => (L::Info, t("About"), t("Your welcome text.")),
        "Live" => (
            L::Volume2,
            t("Live now"),
            t("Voice rooms with people in them."),
        ),
        "Channels" => (
            L::Hash,
            t("Main channels"),
            t("Where to talk, with how busy each one is."),
        ),
        "Questions" => (
            L::CircleQuestionMark,
            t("Questions and answers"),
            t("Answers to what new members ask most."),
        ),
        "Newcomers" => (
            L::UserPlus,
            t("New this week"),
            t("Who joined in the last seven days."),
        ),
        _ => (
            L::Shield,
            t("Who runs it"),
            t("The owner and the roles you pick."),
        ),
    };
    (icon, title.into_owned(), line.into_owned())
}

/// A serialised enum as its name (`"Start"`, `"Split"` …).
fn name<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

fn from_name<T: serde::de::DeserializeOwned>(s: &str) -> Option<T> {
    serde_json::from_value(Value::String(s.to_owned())).ok()
}

// ------------------------------------------------------------- the draft

/// The colour fields (`colourFields()`): accent is the lobby's own, the
/// rest live in the appearance.
const COLOUR_KEYS: [&str; 5] = ["accent", "secondary", "background", "surface", "text"];

fn colour_label(key: &str) -> String {
    match key {
        "accent" => t("Accent colour"),
        "secondary" => t("Gradient colour"),
        "background" => t("Page background"),
        "surface" => t("Card background"),
        _ => t("Text colour"),
    }
    .into_owned()
}

/// The swatch shown while a colour is empty.
fn colour_fallback(key: &str) -> u32 {
    match key {
        "background" => 0x1D1F2D,
        "surface" => 0x242638,
        "text" => 0xF0F1F8,
        _ => 0xE0195F,
    }
}

/// `ranges()`: key, label, min, max, fallback, unit.
const RANGES: [(&str, u16, u16, u16, &str); 6] = [
    ("blend", 0, 100, 28, "%"),
    ("angle", 0, 360, 120, "°"),
    ("banner_height", 100, 360, 208, "px"),
    ("radius", 0, 28, 14, "px"),
    ("channel_limit", 1, 9, 6, ""),
    ("newcomer_limit", 1, 24, 6, ""),
];

fn range_label(key: &str) -> String {
    match key {
        "blend" => t("Colour intensity"),
        "angle" => t("Gradient angle"),
        "banner_height" => t("Banner height"),
        "radius" => t("Corner radius"),
        "channel_limit" => t("Channels shown"),
        _ => t("New members shown"),
    }
    .into_owned()
}

fn range_get(a: &v0::LobbyAppearance, key: &str) -> Option<u16> {
    match key {
        "blend" => a.blend,
        "angle" => a.angle,
        "banner_height" => a.banner_height,
        "radius" => a.radius,
        "channel_limit" => a.channel_limit,
        _ => a.newcomer_limit,
    }
}

fn range_set(a: &mut v0::LobbyAppearance, key: &str, v: u16) {
    let slot = match key {
        "blend" => &mut a.blend,
        "angle" => &mut a.angle,
        "banner_height" => &mut a.banner_height,
        "radius" => &mut a.radius,
        "channel_limit" => &mut a.channel_limit,
        _ => &mut a.newcomer_limit,
    };
    *slot = Some(v);
}

/// `toggles()`: key, icon, label, line.
fn toggles() -> [(&'static str, L, String, String); 4] {
    [
        (
            "show_greeting",
            L::Hand,
            t("Personal greeting").into_owned(),
            t("Welcome, name! above the cards.").into_owned(),
        ),
        (
            "show_member_count",
            L::Users,
            t("Member count").into_owned(),
            t("How many people are in the server.").into_owned(),
        ),
        (
            "show_chat",
            L::MessageCircle,
            t("Open chat button").into_owned(),
            t("Takes people straight to the conversation.").into_owned(),
        ),
        (
            "show_invite",
            L::UserPlus,
            t("Invite people button").into_owned(),
            t("Lets members invite their friends.").into_owned(),
        ),
    ]
}

fn toggle_slot<'a>(a: &'a mut v0::LobbyAppearance, key: &str) -> &'a mut Option<bool> {
    match key {
        "show_greeting" => &mut a.show_greeting,
        "show_member_count" => &mut a.show_member_count,
        "show_chat" => &mut a.show_chat,
        _ => &mut a.show_invite,
    }
}

/// `presets()`: name, accent, gradient colour.
fn presets() -> [(String, &'static str, &'static str); 4] {
    [
        (t("Raspberry").into_owned(), "#E0195F", "#FF7AA8"),
        (t("Violet").into_owned(), "#9075FF", "#D462B3"),
        (t("Ocean").into_owned(), "#64A9FF", "#55DCC8"),
        (t("Sunset").into_owned(), "#F3B96B", "#F27488"),
    ]
}

/// The web's `Draft` (without `enabled`, which saves on its own).
#[derive(Clone, PartialEq, Default)]
struct Draft {
    tagline: String,
    about: String,
    accent: String,
    appearance: v0::LobbyAppearance,
    actions: Vec<(String, String, String)>,
    channels: Vec<String>,
    faq: Vec<(String, String)>,
    staff_roles: Vec<String>,
    sections: Vec<(String, bool)>,
    news_channel: String,
    intro_channel: String,
}

fn draft_of(lobby: Option<&v0::ServerLobby>) -> Draft {
    let chosen: Vec<String> = match lobby {
        Some(l) if l.hide_sections => vec![],
        Some(l) if !l.sections.is_empty() => l.sections.iter().map(name).collect(),
        _ => DEFAULT_SECTIONS.iter().map(|s| s.to_string()).collect(),
    };
    let mut sections: Vec<(String, bool)> = chosen.iter().map(|id| (id.clone(), true)).collect();
    sections.extend(
        DEFAULT_SECTIONS
            .iter()
            .filter(|id| !chosen.iter().any(|c| c == *id))
            .map(|id| (id.to_string(), false)),
    );
    Draft {
        tagline: lobby.and_then(|l| l.tagline.clone()).unwrap_or_default(),
        about: lobby.and_then(|l| l.about.clone()).unwrap_or_default(),
        accent: lobby.and_then(|l| l.accent.clone()).unwrap_or_default(),
        appearance: lobby.and_then(|l| l.appearance.clone()).unwrap_or_default(),
        actions: lobby
            .map(|l| {
                l.actions
                    .iter()
                    .map(|a| {
                        (
                            a.emoji.clone().unwrap_or_default(),
                            a.label.clone(),
                            a.channel.clone(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default(),
        channels: lobby.map(|l| l.channels.clone()).unwrap_or_default(),
        faq: lobby
            .map(|l| {
                l.faq
                    .iter()
                    .map(|q| (q.question.clone(), q.answer.clone()))
                    .collect()
            })
            .unwrap_or_default(),
        staff_roles: lobby.map(|l| l.staff_roles.clone()).unwrap_or_default(),
        sections,
        news_channel: lobby
            .and_then(|l| l.news_channel.clone())
            .unwrap_or_default(),
        intro_channel: lobby
            .and_then(|l| l.intro_channel.clone())
            .unwrap_or_default(),
    }
}

/// `move(list, from, to)`.
fn move_item<T>(list: &mut Vec<T>, from: usize, to: isize) {
    if to < 0 || to as usize >= list.len() || from >= list.len() {
        return;
    }
    let item = list.remove(from);
    list.insert(to as usize, item);
}

/// The inputs of a lobby button.
struct ActionInputs {
    emoji: Entity<InputState>,
    label: Entity<InputState>,
    channel: String,
}

/// The inputs of a question.
struct FaqInputs {
    question: Entity<InputState>,
    answer: Entity<TextareaState>,
}

// ------------------------------------------------------------- the page

pub struct LobbyPage {
    state: Entity<AppState>,
    server: String,
    tagline: Entity<InputState>,
    about: Entity<TextareaState>,
    /// accent, secondary, background, surface, text
    colours: Vec<Entity<InputState>>,
    appearance: v0::LobbyAppearance,
    actions: Vec<ActionInputs>,
    faq: Vec<FaqInputs>,
    channels: Vec<String>,
    staff_roles: Vec<String>,
    sections: Vec<(String, bool)>,
    news_channel: String,
    intro_channel: String,
    /// The stored lobby as a draft (what Reset goes back to).
    saved: Draft,
    saving: bool,
    switching: bool,
    error: Option<String>,
    saved_notice: bool,
}

fn stored(s: &AppState, server: &str) -> Option<v0::ServerLobby> {
    s.store.servers.get(server).and_then(|v| v.lobby.clone())
}

impl LobbyPage {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let saved = draft_of(stored(state.read(cx), &server).as_ref());
        let tagline = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("Where people who love games meet").into_owned())
        });
        let about = cx.new(|cx| {
            TextareaState::new(window, cx)
                .spell_checker(crate::ui::spellcheck::checker())
                .auto_grow(4, 16)
                .placeholder(t("What happens here, and how to take part.").into_owned())
        });
        cx.observe(&tagline, |_, _, cx| cx.notify()).detach();
        cx.observe(&about, |_, _, cx| cx.notify()).detach();
        let colours: Vec<Entity<InputState>> = COLOUR_KEYS
            .iter()
            .map(|_| {
                let input = cx
                    .new(|cx| InputState::new(window, cx).placeholder(t("Automatic").into_owned()));
                cx.observe(&input, |_, _, cx| cx.notify()).detach();
                input
            })
            .collect();
        let mut this = Self {
            state: state.clone(),
            server,
            tagline,
            about,
            colours,
            appearance: Default::default(),
            actions: vec![],
            faq: vec![],
            channels: vec![],
            staff_roles: vec![],
            sections: vec![],
            news_channel: String::new(),
            intro_channel: String::new(),
            saved: saved.clone(),
            saving: false,
            switching: false,
            error: None,
            saved_notice: false,
        };
        this.load(&saved, window, cx);
        // a change from elsewhere replaces the draft while it is not edited
        cx.observe_in(&state, window, |this: &mut Self, _, window, cx| {
            let next = draft_of(stored(this.state.read(cx), &this.server).as_ref());
            if next != this.saved {
                if this.current(cx) == this.saved {
                    this.load(&next, window, cx);
                }
                this.saved = next;
            }
            cx.notify();
        })
        .detach();
        // debug: `lobby-switch`, `lobby-save`, `lobby-reset`, `lobby-open`,
        // `lobby-preset <0-4>`, `lobby-tagline <text>`, `lobby-colour <key> <#hex>`,
        // `lobby-add-button`, `lobby-add-question`, `lobby-section <i> up|down|toggle`
        cx.subscribe_in(
            &state,
            window,
            |this, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    let arg = cmd.arg.clone();
                    match cmd.name.as_str() {
                        "lobby-switch" => this.switch_lobby(cx),
                        "lobby-save" => {
                            this.save(false, cx);
                        }
                        "lobby-reset" => this.reset(window, cx),
                        "lobby-open" => this.save(true, cx),
                        "lobby-preset" => this.preset(arg.parse().unwrap_or(0), window, cx),
                        "lobby-tagline" => this
                            .tagline
                            .update(cx, |i, cx| i.set_value(arg, window, cx)),
                        "lobby-colour" => {
                            let mut it = arg.split_whitespace();
                            if let (Some(key), value) = (it.next(), it.next().unwrap_or("")) {
                                if let Some(i) = COLOUR_KEYS.iter().position(|k| *k == key) {
                                    this.set_colour(i, value.to_owned(), window, cx);
                                }
                            }
                        }
                        "lobby-add-button" => this.add_action(window, cx),
                        "lobby-add-question" => this.add_question(window, cx),
                        "lobby-section" => {
                            let mut it = arg.split_whitespace();
                            let i: usize = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                            match it.next().unwrap_or("toggle") {
                                "up" => move_item(&mut this.sections, i, i as isize - 1),
                                "down" => move_item(&mut this.sections, i, i as isize + 1),
                                _ => {
                                    if let Some(s) = this.sections.get_mut(i) {
                                        s.1 = !s.1;
                                    }
                                }
                            }
                            cx.notify();
                        }
                        _ => {}
                    }
                }
            },
        )
        .detach();
        this
    }

    /// Puts a draft into the fields.
    fn load(&mut self, d: &Draft, window: &mut Window, cx: &mut Context<Self>) {
        let (tagline, about) = (d.tagline.clone(), d.about.clone());
        self.tagline
            .update(cx, |i, cx| i.set_value(tagline, window, cx));
        self.about
            .update(cx, |i, cx| i.set_value(about, window, cx));
        let a = &d.appearance;
        let values = [
            Some(d.accent.clone()),
            a.secondary.clone(),
            a.background.clone(),
            a.surface.clone(),
            a.text.clone(),
        ];
        for (input, v) in self.colours.clone().into_iter().zip(values) {
            input.update(cx, |i, cx| i.set_value(v.unwrap_or_default(), window, cx));
        }
        self.appearance = d.appearance.clone();
        self.actions = d
            .actions
            .iter()
            .map(|(e, l, c)| self.action_inputs(e, l, c.clone(), window, cx))
            .collect();
        self.faq = d
            .faq
            .iter()
            .map(|(q, a)| self.faq_inputs(q, a, window, cx))
            .collect();
        self.channels = d.channels.clone();
        self.staff_roles = d.staff_roles.clone();
        self.sections = d.sections.clone();
        self.news_channel = d.news_channel.clone();
        self.intro_channel = d.intro_channel.clone();
    }

    fn action_inputs(
        &self,
        emoji: &str,
        label: &str,
        channel: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> ActionInputs {
        let emoji = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("👋")
                .default_value(emoji.to_owned())
        });
        let label = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("Say hi").into_owned())
                .default_value(label.to_owned())
        });
        cx.observe(&emoji, |_, _, cx| cx.notify()).detach();
        cx.observe(&label, |_, _, cx| cx.notify()).detach();
        ActionInputs {
            emoji,
            label,
            channel,
        }
    }

    fn faq_inputs(
        &self,
        question: &str,
        answer: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FaqInputs {
        let question = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("How do I get a role?").into_owned())
                .default_value(question.to_owned())
        });
        let answer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .spell_checker(crate::ui::spellcheck::checker())
                .auto_grow(2, 12)
                .default_value(answer.to_owned())
        });
        cx.observe(&question, |_, _, cx| cx.notify()).detach();
        cx.observe(&answer, |_, _, cx| cx.notify()).detach();
        FaqInputs { question, answer }
    }

    fn colour_value(&self, i: usize, cx: &App) -> String {
        self.colours[i].read(cx).value().to_string()
    }

    /// The draft as the fields hold it.
    fn current(&self, cx: &App) -> Draft {
        let opt = |s: String| (!s.is_empty()).then_some(s);
        let mut appearance = self.appearance.clone();
        appearance.secondary = opt(self.colour_value(1, cx));
        appearance.background = opt(self.colour_value(2, cx));
        appearance.surface = opt(self.colour_value(3, cx));
        appearance.text = opt(self.colour_value(4, cx));
        Draft {
            tagline: self.tagline.read(cx).value().to_string(),
            about: self.about.read(cx).value().to_string(),
            accent: self.colour_value(0, cx),
            appearance,
            actions: self
                .actions
                .iter()
                .map(|a| {
                    (
                        a.emoji.read(cx).value().to_string(),
                        a.label.read(cx).value().to_string(),
                        a.channel.clone(),
                    )
                })
                .collect(),
            channels: self.channels.clone(),
            faq: self
                .faq
                .iter()
                .map(|q| {
                    (
                        q.question.read(cx).value().to_string(),
                        q.answer.read(cx).value().to_string(),
                    )
                })
                .collect(),
            staff_roles: self.staff_roles.clone(),
            sections: self.sections.clone(),
            news_channel: self.news_channel.clone(),
            intro_channel: self.intro_channel.clone(),
        }
    }

    /// `validation()`.
    fn validation(d: &Draft) -> Option<String> {
        let a = &d.appearance;
        let colours = [
            Some(&d.accent),
            a.secondary.as_ref(),
            a.background.as_ref(),
            a.surface.as_ref(),
            a.text.as_ref(),
        ];
        if colours
            .iter()
            .flatten()
            .any(|c| !c.is_empty() && lobby_colour(c).is_none())
        {
            return Some(t("Use a six-digit colour such as #E0195F.").into_owned());
        }
        let bg = a.background.as_deref().filter(|c| !c.is_empty());
        let surface = a.surface.as_deref().filter(|c| !c.is_empty());
        let text = a
            .text
            .as_deref()
            .filter(|c| !c.is_empty())
            .or(bg.map(lobby_ink));
        if let Some(text) = text
            && [bg, surface]
                .into_iter()
                .flatten()
                .any(|c| lobby_contrast(text, c) < 4.5)
        {
            return Some(
                t("Choose text and background colours with at least 4.5:1 contrast.").into_owned(),
            );
        }
        if d.actions
            .iter()
            .any(|(_, l, c)| l.trim().is_empty() || c.is_empty())
        {
            return Some(t("Complete every button label and channel.").into_owned());
        }
        if d.faq
            .iter()
            .any(|(q, a)| q.trim().is_empty() || a.trim().is_empty())
        {
            return Some(t("Complete every question and answer.").into_owned());
        }
        None
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let saved = self.saved.clone();
        self.load(&saved, window, cx);
        self.error = None;
        cx.notify();
    }

    /// `save()`; `open` then shows the lobby (`saveAndOpen`).
    fn save(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let d = self.current(cx);
        if d == self.saved {
            if open {
                self.open_lobby(cx);
            }
            return;
        }
        if let Some(e) = Self::validation(&d) {
            self.error = Some(e);
            cx.notify();
            return;
        }
        let stored = stored(self.state.read(cx), &self.server);
        // the stored lobby keeps what this page does not edit (onboarding)
        let mut lobby =
            serde_json::to_value(stored.clone().unwrap_or_default()).unwrap_or_else(|_| json!({}));
        let on: Vec<String> = d
            .sections
            .iter()
            .filter(|s| s.1)
            .map(|s| s.0.clone())
            .collect();
        let set = |lobby: &mut Value, key: &str, v: Option<Value>| {
            if let Some(map) = lobby.as_object_mut() {
                match v {
                    Some(v) => {
                        map.insert(key.to_owned(), v);
                    }
                    None => {
                        map.remove(key);
                    }
                }
            }
        };
        let text_opt = |s: &str| (!s.trim().is_empty()).then(|| Value::String(s.trim().to_owned()));
        set(
            &mut lobby,
            "enabled",
            Some(json!(stored.as_ref().is_some_and(|l| l.enabled))),
        );
        set(&mut lobby, "tagline", text_opt(&d.tagline));
        set(&mut lobby, "about", text_opt(&d.about));
        set(
            &mut lobby,
            "accent",
            (!d.accent.is_empty()).then(|| json!(d.accent)),
        );
        set(
            &mut lobby,
            "appearance",
            serde_json::to_value(&d.appearance).ok(),
        );
        set(&mut lobby, "hide_sections", Some(json!(on.is_empty())));
        let actions: Vec<Value> = d
            .actions
            .iter()
            .filter(|(_, l, c)| !l.trim().is_empty() && !c.is_empty())
            .map(|(e, l, c)| {
                let mut v = json!({ "label": l.trim(), "channel": c });
                if !e.is_empty() {
                    v["emoji"] = json!(e);
                }
                v
            })
            .collect();
        set(&mut lobby, "actions", Some(json!(actions)));
        set(&mut lobby, "channels", Some(json!(d.channels)));
        let faq: Vec<Value> = d
            .faq
            .iter()
            .filter(|(q, a)| !q.trim().is_empty() && !a.trim().is_empty())
            .map(|(q, a)| json!({ "question": q, "answer": a }))
            .collect();
        set(&mut lobby, "faq", Some(json!(faq)));
        set(&mut lobby, "staff_roles", Some(json!(d.staff_roles)));
        // the default order with nothing hidden is stored as "default"
        let default = on
            .iter()
            .map(String::as_str)
            .eq(DEFAULT_SECTIONS.iter().copied());
        set(
            &mut lobby,
            "sections",
            Some(if default { json!([]) } else { json!(on) }),
        );
        set(
            &mut lobby,
            "news_channel",
            (!d.news_channel.is_empty()).then(|| json!(d.news_channel)),
        );
        set(
            &mut lobby,
            "intro_channel",
            (!d.intro_channel.is_empty()).then(|| json!(d.intro_channel)),
        );

        self.saving = true;
        self.error = None;
        cx.notify();
        let server = self.server.clone();
        edit_server(
            &self.state,
            cx,
            &server,
            json!({ "lobby": lobby }),
            move |this: &mut Self, r, cx| {
                this.saving = false;
                match r {
                    Ok(()) => {
                        this.saved = draft_of(stored_of(this, cx).as_ref());
                        this.saved_notice = true;
                        if open {
                            this.open_lobby(cx);
                        }
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn open_lobby(&mut self, cx: &mut Context<Self>) {
        let server = self.server.clone();
        self.state.update(cx, |s, cx| {
            s.close_settings(cx);
            s.navigate(Route::Lobby { server }, cx);
        });
    }

    /// `switchLobby()`: the stored lobby with only `enabled` changed.
    fn switch_lobby(&mut self, cx: &mut Context<Self>) {
        if self.switching || self.saving {
            return;
        }
        let stored = stored(self.state.read(cx), &self.server);
        let next = !stored.as_ref().is_some_and(|l| l.enabled);
        let mut lobby =
            serde_json::to_value(stored.unwrap_or_default()).unwrap_or_else(|_| json!({}));
        lobby["enabled"] = json!(next);
        self.switching = true;
        self.error = None;
        cx.notify();
        let server = self.server.clone();
        edit_server(
            &self.state,
            cx,
            &server,
            json!({ "lobby": lobby }),
            |this: &mut Self, r, cx| {
                this.switching = false;
                if let Err(e) = r {
                    this.error = Some(e);
                }
                cx.notify();
            },
        );
    }

    fn set_colour(&mut self, i: usize, value: String, window: &mut Window, cx: &mut Context<Self>) {
        self.colours[i].update(cx, |input, cx| input.set_value(value, window, cx));
        cx.notify();
    }

    /// A design preset (`presets()`), or the app theme (index 4).
    fn preset(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        match presets().get(i) {
            Some((_, accent, secondary)) => {
                self.set_colour(0, accent.to_string(), window, cx);
                self.set_colour(1, secondary.to_string(), window, cx);
            }
            None => {
                for k in 0..COLOUR_KEYS.len() {
                    self.set_colour(k, String::new(), window, cx);
                }
                self.appearance = Default::default();
            }
        }
        cx.notify();
    }

    fn add_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let first = text_channels(self.state.read(cx), &self.server)
            .first()
            .map(|c| c.0.clone());
        if self.actions.len() >= 3 {
            return;
        }
        if let Some(channel) = first {
            let a = self.action_inputs("", "", channel, window, cx);
            self.actions.push(a);
            cx.notify();
        }
    }

    fn add_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.faq.len() >= 20 {
            return;
        }
        let q = self.faq_inputs("", "", window, cx);
        self.faq.push(q);
        cx.notify();
    }

    /// `toggleIn(key, id, max)`.
    fn toggle_in(list: &mut Vec<String>, id: &str, max: usize) {
        if let Some(i) = list.iter().position(|v| v == id) {
            list.remove(i);
        } else if list.len() < max {
            list.push(id.to_owned());
        }
    }
}

fn stored_of(this: &LobbyPage, cx: &App) -> Option<v0::ServerLobby> {
    stored(this.state.read(cx), &this.server)
}

// ------------------------------------------------------------- small parts

/// The settings' quiet icon button (colour only; dimmed when disabled).
fn tool(
    p: &Palette,
    id: SharedString,
    icon: L,
    disabled: bool,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let b = parts::toolbar_button(p, id, icon, 18.).size(px(32.));
    if disabled {
        b.opacity(0.35).into_any_element()
    } else {
        b.on_click(move |_, w, cx| on_click(w, cx))
            .into_any_element()
    }
}

/// `AddButton`: dashed, 44 high.
fn add_button(
    p: &Palette,
    id: &'static str,
    label: String,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let (hover, hover_fg) = (p.hover, p.fg_primary);
    hrow()
        .id(id)
        .min_h(px(44.))
        .px(px(16.))
        .gap(px(8.))
        .items_center()
        .justify_center()
        .rounded(px(10.))
        .border_1()
        .border_dashed()
        .border_color(parts::border_subtle())
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.fg_secondary)
        .cursor_pointer()
        .hover(move |d| d.bg(hover).text_color(hover_fg))
        .on_click(move |_, w, cx| on_click(w, cx))
        .child(Icon::new(L::Plus).size(px(18.)))
        .child(label)
        .into_any_element()
}

/// `Chip`: a pill that is pressed or not.
fn chip(
    p: &Palette,
    id: SharedString,
    pressed: bool,
    content: AnyElement,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let hover = p.hover;
    hrow()
        .id(id)
        .min_h(px(34.))
        .px(px(12.))
        .gap(px(6.))
        .items_center()
        .rounded(px(999.))
        .border_1()
        .text_size(px(14.))
        .cursor_pointer()
        .when(pressed, |d| {
            d.border_color(p.accent)
                .bg(p.accent.opacity(0.16))
                .text_color(p.fg_primary)
        })
        .when(!pressed, |d| {
            d.border_color(parts::border_subtle())
                .text_color(p.fg_secondary)
                .hover(move |d| d.bg(hover))
        })
        .on_click(move |_, w, cx| on_click(w, cx))
        .child(content)
        .into_any_element()
}

/// A label above a control (`Field` + `FieldLabel`).
fn labelled(p: &Palette, label: String, control: AnyElement) -> gpui::Div {
    v_flex()
        .gap(px(8.))
        .min_w_0()
        .child(start(text(
            label,
            12.,
            16.,
            FontWeight::BOLD,
            p.fg_secondary,
        )))
        .child(control)
}

/// A multi-line `TextField` (label, counter, autosize box).
fn textarea(
    p: &Palette,
    id: SharedString,
    label: Option<String>,
    input: &Entity<TextareaState>,
    max: Option<usize>,
    window: &Window,
    cx: &App,
) -> gpui::Div {
    use gpui::Focusable as _;
    let focus = input.read(cx).focus_handle(cx).is_focused(window);
    let len = input.read(cx).value().chars().count();
    v_flex()
        .w_full()
        .gap(px(8.))
        .when(label.is_some() || max.is_some(), |d| {
            d.child(
                hrow()
                    .w_full()
                    .justify_between()
                    .items_end()
                    .gap(px(12.))
                    .child(text(
                        label.unwrap_or_default(),
                        13.,
                        20.,
                        FontWeight::SEMIBOLD,
                        if focus { p.fg_primary } else { p.fg_secondary },
                    ))
                    .when_some(max, |d, max| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(if len * 10 >= max * 9 {
                                    p.warning
                                } else {
                                    p.fg_muted
                                })
                                .child(format!("{len}/{max}")),
                        )
                    }),
            )
        })
        .child(crate::ui::kit::text_field::textarea_field(
            id,
            input,
            crate::ui::kit::text_field::FieldLook::default().height(64.),
            window,
            cx,
        ))
}

// ------------------------------------------------------------- render

impl LobbyPage {
    fn channel_select(
        &self,
        p: &Palette,
        id: SharedString,
        value: &str,
        none: Option<String>,
        width: f32,
        on_pick: Rc<dyn Fn(&mut Self, String, &mut Context<Self>)>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let list = text_channels(self.state.read(cx), &self.server);
        let shown = list
            .iter()
            .find(|c| c.0 == value)
            .map(|c| channel_label(&c.1, false))
            .or_else(|| none.clone())
            .unwrap_or_default();
        let current = value.to_owned();
        let page = cx.entity().downgrade();
        parts::select(p, id, shown, width, move |mut menu, _, _| {
            if let Some(none) = &none {
                let (page, f) = (page.clone(), on_pick.clone());
                menu = menu.item(
                    SelectItem::new(none.clone())
                        .checked(current.is_empty())
                        .on_click(move |_, _, cx| {
                            let f = f.clone();
                            let _ = page.update(cx, |this, cx| {
                                f(this, String::new(), cx);
                                cx.notify();
                            });
                        }),
                );
            }
            for (cid, name) in list.clone() {
                let (page, f) = (page.clone(), on_pick.clone());
                menu = menu.item(
                    SelectItem::new(channel_label(&name, false))
                        .checked(cid == current)
                        .on_click(move |_, _, cx| {
                            let (f, cid) = (f.clone(), cid.clone());
                            let _ = page.update(cx, |this, cx| {
                                f(this, cid, cx);
                                cx.notify();
                            });
                        }),
                );
            }
            menu
        })
    }

    /// `LobbySettings`' first section: the switch and "Save and open lobby".
    fn head(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let on = stored(self.state.read(cx), &self.server).is_some_and(|l| l.enabled);
        let switching = self.switching;
        let (a, b, c) = (
            cx.entity().downgrade(),
            cx.entity().downgrade(),
            cx.entity().downgrade(),
        );
        parts::untitled()
            .description(t("The first page of your server: what it is about, what to do first and who runs it.").into_owned())
            .row(
                row("lobby-switch", t("Show the lobby").into_owned())
                    .icon(L::House)
                    .description(
                        t("On: everyone sees a Lobby row and the server opens on it. Off: nobody sees it; you can still edit and preview it here.")
                            .into_owned(),
                    )
                    .disabled(switching)
                    .on_click(move |_, cx| {
                        let _ = a.update(cx, |this, cx| this.switch_lobby(cx));
                    })
                    .control(parts::toggle(p, "lobby-switch-toggle", on, move |_, _, cx| {
                        let _ = b.update(cx, |this, cx| this.switch_lobby(cx));
                    })),
            )
            .row(row("lobby-open", t("Save and open lobby").into_owned()).icon(L::Eye).navigational().on_click(move |_, cx| {
                let _ = c.update(cx, |this, cx| this.save(true, cx));
            }))
            .render(p)
    }

    /// `LobbyAppearanceEditor`: Design.
    fn design(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let accent = self.colour_value(0, cx).to_lowercase();
        let secondary = self.colour_value(1, cx).to_lowercase();
        let app_theme = accent.is_empty()
            && (0..COLOUR_KEYS.len()).all(|i| self.colour_value(i, cx).is_empty())
            && self.appearance == v0::LobbyAppearance::default();
        let mut grid =
            crate::ui::home_kit::cells(if crate::ui::screens::phone() { 2 } else { 4 }, 12., 12.);
        let theme = |id: SharedString,
                     swatch: gpui::Background,
                     label: String,
                     pressed: bool,
                     f: Box<dyn Fn(&mut Window, &mut App)>| {
            let hover_bg = p.fg_primary.opacity(0.06);
            let hover_border = p.fg_primary.opacity(0.18);
            v_flex()
                .id(id)
                .min_w_0()
                .gap(px(8.))
                .p(px(8.))
                .rounded(px(12.))
                .border_1()
                .cursor_pointer()
                .when(pressed, |d| {
                    d.border_color(p.accent).bg(p.accent.opacity(0.10))
                })
                .when(!pressed, |d| {
                    d.border_color(parts::border_subtle())
                        .bg(crate::ui::modals::frame::box_bg()) // (lane sweep) real surface, not a pale wash
                        .hover(move |d| d.bg(hover_bg).border_color(hover_border))
                })
                .on_click(move |_, w, cx| f(w, cx))
                .child(div().h(px(48.)).rounded(px(8.)).bg(swatch))
                .child(
                    hrow()
                        .min_w_0()
                        .px(px(4.))
                        .gap(px(8.))
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.fg_primary)
                                .child(label),
                        ),
                    // (lane sweep) Maher's rule: the accent border marks the
                    // chosen look; no circled check
                )
        };
        for (i, (label, a, s)) in presets().into_iter().enumerate() {
            let pressed = accent == a.to_lowercase() && secondary == s.to_lowercase();
            let swatch = linear_gradient(
                135.,
                linear_color_stop(hex_colour(a).unwrap_or(p.accent), 0.),
                linear_color_stop(hex_colour(s).unwrap_or(p.accent), 1.),
            );
            let page = cx.entity().downgrade();
            grid = grid.child(theme(
                SharedString::from(format!("lobby-preset-{i}")),
                swatch,
                label,
                pressed,
                Box::new(move |w, cx| {
                    let _ = page.update(cx, |this, cx| this.preset(i, w, cx));
                }),
            ));
        }
        let page = cx.entity().downgrade();
        let app = linear_gradient(
            135.,
            linear_color_stop(gpui::rgb(0x0A0B12), 0.),
            linear_color_stop(p.accent, 1.),
        );
        grid = grid.child(theme(
            "lobby-preset-app".into(),
            app,
            t("App theme").into_owned(),
            app_theme,
            Box::new(move |w, cx| {
                let _ = page.update(cx, |this, cx| this.preset(99, w, cx));
            }),
        ));
        parts::section(t("Design").into_owned())
            .description(
                t("Make the lobby yours. Everything here shows in the lobby after saving.")
                    .into_owned(),
            )
            .child(grid.done().p(px(16.)))
            .render(p)
    }

    /// `LobbyAppearanceEditor`: Colours.
    fn colours(&self, p: &Palette, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let mut body = v_flex().w_full();
        // a narrow window: the name on its own line (a long German one broke)
        let phone = crate::ui::screens::phone();
        for (i, key) in COLOUR_KEYS.iter().enumerate() {
            let value = self.colour_value(i, cx);
            let swatch =
                hex_colour(&value).unwrap_or_else(|| gpui::rgb(colour_fallback(key)).into());
            let label = colour_label(key);
            let page = cx.entity().downgrade();
            let page2 = cx.entity().downgrade();
            let title = label.clone();
            let focus = layout::focused(&self.colours[i], window, cx);
            let hex = div()
                .w(px(144.))
                .flex_none()
                .h(px(36.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(crate::ui::kit::shape::field()))
                .bg(p.field)
                .border_1()
                .border_color(if focus {
                    p.accent.opacity(0.45)
                } else {
                    parts::field_border()
                })
                .text_size(px(13.))
                .text_color(p.fg_primary)
                .child(Input::new(&self.colours[i]).appearance(false).w_full());
            body = body.child(
                hrow()
                    .relative()
                    .w_full()
                    .min_h(px(56.))
                    .py(px(8.))
                    .px(px(16.))
                    .gap(px(12.))
                    .items_center()
                    .when(phone, |d| d.flex_wrap().gap_y(px(6.)))
                    .when(i > 0, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top_0()
                                .left(px(16.))
                                .right(px(16.))
                                .h(px(1.))
                                .bg(parts::border_subtle()),
                        )
                    })
                    .child(start(
                        div()
                            .map(|d| {
                                if phone {
                                    d.w_full().flex_none()
                                } else {
                                    d.flex_1()
                                }
                            })
                            .min_w_0()
                            .text_size(px(14.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.fg_primary)
                            .child(label),
                    ))
                    .child(
                        div()
                            .id(SharedString::from(format!("lobby-swatch-{key}")))
                            .flex_none()
                            .size(px(32.))
                            .rounded_full()
                            .border_1()
                            .border_color(parts::border_subtle())
                            .bg(swatch)
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                let page = page.clone();
                                open_picker(
                                    window,
                                    cx,
                                    title.clone(),
                                    move |colour, window, cx| {
                                        let _ = page.update(cx, |this, cx| {
                                            this.set_colour(
                                                i,
                                                colour.unwrap_or_default(),
                                                window,
                                                cx,
                                            )
                                        });
                                    },
                                );
                            }),
                    )
                    .child(hex)
                    .child(tool(
                        p,
                        SharedString::from(format!("lobby-colour-reset-{key}")),
                        L::RotateCcw,
                        value.is_empty(),
                        move |w, cx| {
                            let _ = page2
                                .update(cx, |this, cx| this.set_colour(i, String::new(), w, cx));
                        },
                    )),
            );
        }
        parts::section(t("Colours").into_owned())
            .description(
                t("Empty fields follow the theme. Text keeps 4.5:1 contrast.").into_owned(),
            )
            .child(body)
            .render(p)
    }

    /// `LobbyAppearanceEditor`: Layout (three selects).
    fn layout_section(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let a = &self.appearance;
        let select = |id: &'static str,
                      value: String,
                      options: Vec<(&'static str, String)>,
                      set: fn(&mut v0::LobbyAppearance, &str),
                      cx: &mut Context<Self>| {
            let shown = options
                .iter()
                .find(|o| o.0 == value)
                .map(|o| o.1.clone())
                .unwrap_or_default();
            let page = cx.entity().downgrade();
            parts::select(p, id, shown, 220., move |mut menu, _, _| {
                for (v, label) in options.clone() {
                    let page = page.clone();
                    menu = menu.item(SelectItem::new(label).checked(v == value).on_click(
                        move |_, _, cx| {
                            let _ = page.update(cx, |this, cx| {
                                set(&mut this.appearance, v);
                                cx.notify();
                            });
                        },
                    ));
                }
                menu
            })
        };
        let layout = a
            .layout
            .as_ref()
            .map(name)
            .unwrap_or_else(|| "Split".into());
        let density = a
            .density
            .as_ref()
            .map(name)
            .unwrap_or_else(|| "Comfortable".into());
        let banner = a
            .banner_mode
            .as_ref()
            .map(name)
            .unwrap_or_else(|| "Server".into());
        let layout_sel = select(
            "lobby-layout",
            layout,
            vec![
                ("Split", t("Main column and sidebar").into_owned()),
                ("Single", t("Single column").into_owned()),
            ],
            |a, v| a.layout = from_name(v),
            cx,
        );
        let density_sel = select(
            "lobby-density",
            density,
            vec![
                ("Comfortable", t("Comfortable").into_owned()),
                ("Compact", t("Compact").into_owned()),
            ],
            |a, v| a.density = from_name(v),
            cx,
        );
        let banner_sel = select(
            "lobby-banner",
            banner,
            vec![
                ("Server", t("Server banner").into_owned()),
                ("Gradient", t("Colour gradient").into_owned()),
                ("Hidden", t("Hidden").into_owned()),
            ],
            |a, v| a.banner_mode = from_name(v),
            cx,
        );
        parts::section(t("Layout").into_owned())
            .row(
                row("lobby-arrangement", t("Arrangement").into_owned())
                    .icon(L::LayoutGrid)
                    .description(t("Cards in two columns or one below the other.").into_owned())
                    .control(layout_sel),
            )
            .row(
                row("lobby-spacing", t("Spacing").into_owned())
                    .icon(L::MoveVertical)
                    .description(t("Room between cards and inside them.").into_owned())
                    .control(density_sel),
            )
            .row(
                row("lobby-banner-row", t("Banner").into_owned())
                    .icon(L::Image)
                    .description(t("The picture at the top of the lobby.").into_owned())
                    .control(banner_sel),
            )
            .render(p)
    }

    /// `LobbyAppearanceEditor`: Sizes (sliders).
    fn sizes(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let mut body = v_flex().w_full();
        for (i, (key, min, max, fallback, unit)) in RANGES.into_iter().enumerate() {
            let value = range_get(&self.appearance, key)
                .unwrap_or(fallback)
                .clamp(min, max);
            let fraction = (value - min) as f32 / (max - min) as f32;
            let page = cx.entity().downgrade();
            body = body.child(
                hrow()
                    .relative()
                    .w_full()
                    .min_h(px(56.))
                    .py(px(8.))
                    .px(px(16.))
                    .gap(px(16.))
                    .items_center()
                    .when(i > 0, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top_0()
                                .left(px(16.))
                                .right(px(16.))
                                .h(px(1.))
                                .bg(parts::border_subtle()),
                        )
                    })
                    .child(start(
                        div()
                            .flex_1()
                            .min_w(px(140.))
                            .text_size(px(14.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.fg_primary)
                            .child(range_label(key)),
                    ))
                    .child(parts::slider(
                        p,
                        SharedString::from(format!("lobby-range-{key}")),
                        fraction,
                        360.,
                        move |f, _, cx| {
                            let v = (min as f32 + f * (max - min) as f32).round() as u16;
                            let _ = page.update(cx, |this, cx| {
                                range_set(&mut this.appearance, key, v);
                                cx.notify();
                            });
                        },
                    ))
                    .child(parts::slider_value(p, format!("{value}{unit}"))),
            );
        }
        parts::section(t("Sizes").into_owned())
            .child(body)
            .render(p)
    }

    /// `LobbyAppearanceEditor`: Shown in the lobby.
    fn shown(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let mut sec = parts::section(t("Shown in the lobby").into_owned());
        for (key, icon, label, line) in toggles() {
            let checked = *toggle_slot(&mut self.appearance.clone(), key) != Some(false);
            let (a, b) = (cx.entity().downgrade(), cx.entity().downgrade());
            sec = sec.row(
                row(SharedString::from(format!("lobby-{key}")), label)
                    .icon(icon)
                    .description(line)
                    .on_click(move |_, cx| {
                        let _ = a.update(cx, |this, cx| {
                            let slot = toggle_slot(&mut this.appearance, key);
                            *slot = Some(*slot == Some(false));
                            cx.notify();
                        });
                    })
                    .control(parts::toggle(
                        p,
                        SharedString::from(format!("lobby-{key}-toggle")),
                        checked,
                        move |on, _, cx| {
                            let _ = b.update(cx, |this, cx| {
                                *toggle_slot(&mut this.appearance, key) = Some(on);
                                cx.notify();
                            });
                        },
                    )),
            );
        }
        sec.render(p)
    }

    /// Welcome: tagline and about.
    fn welcome(&self, p: &Palette, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let tagline = field(
            p,
            "lobby-tagline",
            Some(t("Tagline").into_owned().into()),
            &self.tagline,
            Some(120),
            window,
            cx,
        )
        .child(layout::helper(
            p,
            t("One line under the server name. Empty: the server description.").into_owned(),
        ));
        let about = textarea(
            p,
            "lobby-about".into(),
            Some(t("About").into_owned()),
            &self.about,
            Some(3000),
            window,
            cx,
        )
        .child(layout::helper(p, t("Markdown is supported.").into_owned()));
        parts::section(t("Welcome").into_owned())
            .child(layout::form_panel().child(tagline).child(about))
            .render(p)
    }

    /// Buttons: up to three.
    fn buttons(&self, p: &Palette, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let mut panel = layout::form_panel();
        for (i, a) in self.actions.iter().enumerate() {
            let pick: Rc<dyn Fn(&mut Self, String, &mut Context<Self>)> =
                Rc::new(move |this: &mut Self, id: String, _: &mut Context<Self>| {
                    if let Some(a) = this.actions.get_mut(i) {
                        a.channel = id;
                    }
                });
            let opens = self.channel_select(
                p,
                SharedString::from(format!("lobby-action-channel-{i}")),
                &a.channel,
                None,
                200.,
                pick,
                cx,
            );
            let page = cx.entity().downgrade();
            panel = panel.child(
                hrow()
                    .id(SharedString::from(format!("lobby-action-{i}")))
                    .w_full()
                    .items_end()
                    .gap(px(12.))
                    .pb(px(16.))
                    .border_b_1()
                    .border_color(parts::border_subtle())
                    .child(div().w(px(72.)).flex_none().child(field(
                        p,
                        SharedString::from(format!("lobby-action-emoji-{i}")),
                        Some(t("Emoji").into_owned().into()),
                        &a.emoji,
                        None,
                        window,
                        cx,
                    )))
                    .child(div().flex_1().min_w_0().child(field(
                        p,
                        SharedString::from(format!("lobby-action-label-{i}")),
                        Some(t("Label").into_owned().into()),
                        &a.label,
                        None,
                        window,
                        cx,
                    )))
                    .child(
                        div()
                            .flex_none()
                            .child(labelled(p, t("Opens").into_owned(), opens)),
                    )
                    .child(div().pb(px(4.)).child(tool(
                        p,
                        SharedString::from(format!("lobby-action-remove-{i}")),
                        L::Trash,
                        false,
                        move |_, cx| {
                            let _ = page.update(cx, |this, cx| {
                                if i < this.actions.len() {
                                    this.actions.remove(i);
                                }
                                cx.notify();
                            });
                        },
                    ))),
            );
        }
        if self.actions.len() < 3 && !text_channels(self.state.read(cx), &self.server).is_empty() {
            let page = cx.entity().downgrade();
            panel = panel.child(add_button(
                p,
                "lobby-add-button",
                t("Add a button").into_owned(),
                move |w, cx| {
                    let _ = page.update(cx, |this, cx| this.add_action(w, cx));
                },
            ));
        }
        parts::section(t("Buttons").into_owned())
            .description(
                t("Up to three buttons under the name, each opening a channel. Read the rules is added by itself when a rules channel is set.")
                    .into_owned(),
            )
            .child(panel)
            .render(p)
    }

    /// Sections: order and on/off.
    fn sections(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let mut sec = parts::section(t("Sections").into_owned()).description(
            t("Choose what the lobby shows and in which order. Sections with nothing to show stay hidden by themselves.").into_owned(),
        );
        let n = self.sections.len();
        for (i, (id, on)) in self.sections.iter().enumerate() {
            let (icon, title, line) = section_info(id);
            let (up, down, flip) = (
                cx.entity().downgrade(),
                cx.entity().downgrade(),
                cx.entity().downgrade(),
            );
            let tools = hrow()
                .gap(px(4.))
                .items_center()
                .child(tool(
                    p,
                    SharedString::from(format!("lobby-sec-up-{i}")),
                    L::ChevronUp,
                    i == 0,
                    move |_, cx| {
                        let _ = up.update(cx, |this, cx| {
                            move_item(&mut this.sections, i, i as isize - 1);
                            cx.notify();
                        });
                    },
                ))
                .child(tool(
                    p,
                    SharedString::from(format!("lobby-sec-down-{i}")),
                    L::ChevronDown,
                    i + 1 == n,
                    move |_, cx| {
                        let _ = down.update(cx, |this, cx| {
                            move_item(&mut this.sections, i, i as isize + 1);
                            cx.notify();
                        });
                    },
                ))
                .child(parts::toggle(
                    p,
                    SharedString::from(format!("lobby-sec-on-{i}")),
                    *on,
                    move |_, _, cx| {
                        let _ = flip.update(cx, |this, cx| {
                            if let Some(s) = this.sections.get_mut(i) {
                                s.1 = !s.1;
                            }
                            cx.notify();
                        });
                    },
                ));
            sec = sec.row(
                row(SharedString::from(format!("lobby-sec-{id}")), title)
                    .icon(icon)
                    .description(line)
                    .control(tools),
            );
        }
        sec.render(p)
    }

    /// Channels: hello and news channel, main channels.
    fn channels_section(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let auto = Some(t("Automatic").into_owned());
        let intro = self.channel_select(
            p,
            "lobby-intro".into(),
            &self.intro_channel,
            auto.clone(),
            220.,
            Rc::new(|this: &mut Self, id: String, _: &mut Context<Self>| this.intro_channel = id),
            cx,
        );
        let news = self.channel_select(
            p,
            "lobby-news".into(),
            &self.news_channel,
            auto,
            220.,
            Rc::new(|this: &mut Self, id: String, _: &mut Context<Self>| this.news_channel = id),
            cx,
        );
        let mut chips = hrow().flex_wrap().gap(px(8.));
        for (cid, name) in text_channels(self.state.read(cx), &self.server) {
            let pos = self.channels.iter().position(|c| *c == cid);
            let page = cx.entity().downgrade();
            let content = hrow()
                .gap(px(6.))
                .items_center()
                .when_some(pos, |d, pos| {
                    d.child(
                        div()
                            .size(px(18.))
                            .rounded_full()
                            .bg(crate::ui::frame::tok::current().accent_fill)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.))
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .text_color(gpui::white())
                            .child((pos + 1).to_string()),
                    )
                })
                .child(crate::ui::dir_text::auto_line(channel_label(&name, false)))
                .into_any_element();
            let id2 = cid.clone();
            chips = chips.child(chip(
                p,
                SharedString::from(format!("lobby-ch-{cid}")),
                pos.is_some(),
                content,
                move |_, cx| {
                    let _ = page.update(cx, |this, cx| {
                        Self::toggle_in(&mut this.channels, &id2, 9);
                        cx.notify();
                    });
                },
            ));
        }
        let main = v_flex()
            .w_full()
            .gap(px(8.))
            .p(px(16.))
            .border_t_1()
            .border_color(parts::border_subtle())
            .child(start(text(
                t("Main channels").into_owned(),
                12.,
                16.,
                FontWeight::BOLD,
                p.fg_secondary,
            )))
            .child(start(text(
                t("Pick up to nine. None picked: the busiest channels are shown.").into_owned(),
                13.,
                18.,
                FontWeight::NORMAL,
                p.fg_muted,
            )))
            .child(chips);
        parts::section(t("Channels").into_owned())
            .row(
                row("lobby-intro-row", t("Hello channel").into_owned())
                    .icon(L::Hand)
                    .description(t("Where new members say hello. Empty: the first button.").into_owned())
                    .control(intro),
            )
            .row(
                row("lobby-news-row", t("News channel").into_owned())
                    .icon(L::Megaphone)
                    .description(t("Its newest message is the latest news. Empty: your first announcement channel.").into_owned())
                    .control(news),
            )
            .child(main)
            .render(p)
    }

    /// Questions and answers: up to twenty.
    fn questions(&self, p: &Palette, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let mut panel = layout::form_panel();
        let n = self.faq.len();
        for (i, q) in self.faq.iter().enumerate() {
            let (up, down, rm) = (
                cx.entity().downgrade(),
                cx.entity().downgrade(),
                cx.entity().downgrade(),
            );
            let head = hrow()
                .w_full()
                .items_center()
                .justify_between()
                .child(text(
                    t_args("Question {0}", &[("0", (i + 1).to_string().into())]),
                    13.,
                    18.,
                    FontWeight::BOLD,
                    p.fg_secondary,
                ))
                .child(
                    hrow()
                        .gap(px(4.))
                        .items_center()
                        .child(tool(
                            p,
                            SharedString::from(format!("lobby-faq-up-{i}")),
                            L::ChevronUp,
                            i == 0,
                            move |_, cx| {
                                let _ = up.update(cx, |this, cx| {
                                    move_item(&mut this.faq, i, i as isize - 1);
                                    cx.notify();
                                });
                            },
                        ))
                        .child(tool(
                            p,
                            SharedString::from(format!("lobby-faq-down-{i}")),
                            L::ChevronDown,
                            i + 1 == n,
                            move |_, cx| {
                                let _ = down.update(cx, |this, cx| {
                                    move_item(&mut this.faq, i, i as isize + 1);
                                    cx.notify();
                                });
                            },
                        ))
                        .child(tool(
                            p,
                            SharedString::from(format!("lobby-faq-remove-{i}")),
                            L::Trash,
                            false,
                            move |_, cx| {
                                let _ = rm.update(cx, |this, cx| {
                                    if i < this.faq.len() {
                                        this.faq.remove(i);
                                    }
                                    cx.notify();
                                });
                            },
                        )),
                );
            panel = panel.child(
                v_flex()
                    .w_full()
                    .gap(px(12.))
                    .pt(px(12.))
                    .px(px(14.))
                    .pb(px(16.))
                    .rounded(px(crate::ui::kit::shape::card()))
                    .bg(layout::box_bg())
                    .border_1()
                    .border_color(parts::card_border())
                    .child(head)
                    .child(field(
                        p,
                        SharedString::from(format!("lobby-faq-q-{i}")),
                        Some(t("Question").into_owned().into()),
                        &q.question,
                        None,
                        window,
                        cx,
                    ))
                    .child(textarea(
                        p,
                        SharedString::from(format!("lobby-faq-a-{i}")),
                        Some(t("Answer").into_owned()),
                        &q.answer,
                        None,
                        window,
                        cx,
                    )),
            );
        }
        if n < 20 {
            let page = cx.entity().downgrade();
            panel = panel.child(add_button(
                p,
                "lobby-add-question",
                t("Add a question").into_owned(),
                move |w, cx| {
                    let _ = page.update(cx, |this, cx| this.add_question(w, cx));
                },
            ));
        }
        parts::section(t("Questions and answers").into_owned())
            .description(t("Answer what new members ask most. Up to twenty.").into_owned())
            .child(panel)
            .render(p)
    }

    /// Who runs it: role chips (up to ten).
    fn team(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let mut chips = hrow().flex_wrap().gap(px(8.));
        for (rid, role) in super::channel::ordered_roles(self.state.read(cx), &self.server) {
            let pressed = self.staff_roles.contains(&rid);
            let dot = role
                .colour
                .as_deref()
                .and_then(crate::ui::chat::css_colour)
                .unwrap_or(p.fg_muted);
            let content = hrow()
                .gap(px(6.))
                .items_center()
                .child(div().size(px(10.)).rounded_full().bg(dot))
                .child(role.name.clone())
                .into_any_element();
            let page = cx.entity().downgrade();
            let id2 = rid.clone();
            chips = chips.child(chip(
                p,
                SharedString::from(format!("lobby-role-{rid}")),
                pressed,
                content,
                move |_, cx| {
                    let _ = page.update(cx, |this, cx| {
                        Self::toggle_in(&mut this.staff_roles, &id2, 10);
                        cx.notify();
                    });
                },
            ));
        }
        parts::section(t("Who runs it").into_owned())
            .description(t("The owner is always listed. Pick the roles whose members are shown too, up to ten.").into_owned())
            .child(div().p(px(16.)).child(chips))
            .render(p)
    }
}

impl Render for LobbyPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let current = self.current(cx);
        let dirty = current != self.saved;
        let validation = Self::validation(&current);

        let mut stack = page_stack().gap(px(40.)).child(self.head(&p, cx));
        if self.saved_notice && !dirty {
            stack = stack.child(start(text(
                t("Lobby settings saved. Your members now see this design.").into_owned(),
                13.,
                18.,
                FontWeight::NORMAL,
                p.fg_muted,
            )));
        }
        stack = stack
            .child(self.design(&p, cx))
            .child(self.colours(&p, window, cx))
            .child(self.layout_section(&p, cx))
            .child(self.sizes(&p, cx))
            .child(self.shown(&p, cx))
            .child(self.welcome(&p, window, cx))
            .child(self.buttons(&p, window, cx))
            .child(self.sections(&p, cx))
            .child(self.channels_section(&p, cx))
            .child(self.questions(&p, window, cx))
            .child(self.team(&p, cx));
        // switching shows its error even with nothing to save
        if let (false, Some(e)) = (dirty, self.error.clone()) {
            stack = stack.child(error_text(&p, e));
        }
        let (a, b) = (cx.entity().downgrade(), cx.entity().downgrade());
        let bar = SaveBar::new(dirty)
            .saving(self.saving)
            .error(if dirty {
                validation.clone().or(self.error.clone())
            } else {
                None
            })
            .can_save(validation.is_none())
            .render(
                &p,
                "lobby",
                move |w, cx| {
                    let _ = a.update(cx, |this, cx| this.reset(w, cx));
                },
                move |_, cx| {
                    let _ = b.update(cx, |this, cx| this.save(false, cx));
                },
            );
        stack.children(bar)
    }
}

// ------------------------------------------------------------- colour picker

/// The `ColourPicker` dialog: the palette and "Default"; Done closes it.
fn open_picker(
    window: &mut Window,
    cx: &mut App,
    title: String,
    on_pick: impl Fn(Option<String>, &mut Window, &mut App) + 'static,
) {
    let on_pick: Rc<dyn Fn(Option<String>, &mut Window, &mut App)> = Rc::new(on_pick);
    // MotionPresence area "modals": follows the Animations switch
    let motion_entrance = crate::ui::kit::presence::dialog_entrance(cx);
    window.open_dialog(cx, move |dialog, _, cx| {
        let dialog = dialog.entrance(motion_entrance).centered();
        let p = colors(cx);
        let mut grid = v_flex().gap(px(4.));
        for line in PALETTE {
            let mut r = hrow().gap(px(4.));
            for colour in line {
                let f = on_pick.clone();
                r = r.child(
                    div()
                        .id(SharedString::from(format!("lobby-pick-{colour}")))
                        .size(px(28.))
                        .rounded_full()
                        .bg(hex_colour(colour).unwrap_or(p.fg_muted))
                        .cursor_pointer()
                        .on_click(move |_, w, cx| {
                            f(Some(colour.to_uppercase()), w, cx);
                            w.close_dialog(cx);
                        }),
                );
            }
            grid = grid.child(r);
        }
        let f = on_pick.clone();
        let default = parts::button(
            &p,
            "lobby-pick-default",
            t("Default").into_owned(),
            Variant::Outlined,
        )
        .on_click(move |_, w, cx| {
            f(None, w, cx);
            w.close_dialog(cx);
        });
        let done = parts::button(
            &p,
            "lobby-pick-done",
            t("Done").into_owned(),
            Variant::Filled,
        )
        .on_click(|_, w, cx| w.close_dialog(cx));
        // (lane kit, review item 2) the web Dialog surface, in the theme in effect
        crate::ui::modals::frame::shell(dialog.w(px(380.)).p_0().close_button(false), cx).child(
            v_flex()
                .p(px(24.))
                .gap(px(16.))
                .child(start(text(
                    title.clone(),
                    24.,
                    32.,
                    FontWeight::BOLD,
                    p.fg_primary,
                )))
                .child(grid)
                .child(
                    hrow()
                        .map(crate::ui::kit::justify_row_end)
                        .gap(px(8.))
                        .child(default)
                        .child(done),
                ),
        )
    });
}

/// `COLOUR_PALETTE` (the `ColourPicker`'s swatches).
const PALETTE: [[&str; 11]; 3] = [
    [
        "#fca5a5", "#fdba74", "#fcd34d", "#86efac", "#6ee7b7", "#67e8f9", "#93c5fd", "#c4b5fd",
        "#f0abfc", "#f9a8d4", "#cbd5e1",
    ],
    [
        "#ef4444", "#f97316", "#eab308", "#22c55e", "#10b981", "#06b6d4", "#3b82f6", "#8b5cf6",
        "#d946ef", "#ec4899", "#64748b",
    ],
    [
        "#991b1b", "#9a3412", "#854d0e", "#166534", "#065f46", "#155e75", "#1e40af", "#5b21b6",
        "#86198f", "#9d174d", "#334155",
    ],
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_and_contrast() {
        assert_eq!(lobby_colour("#E0195F"), Some("#E0195F"));
        assert_eq!(lobby_colour("red"), None);
        assert_eq!(lobby_ink("#FFFFFF"), "#101116");
        assert_eq!(lobby_ink("#000000"), "#FFFFFF");
        assert!(lobby_contrast("#000000", "#FFFFFF") > 20.);
    }

    #[test]
    fn sections_default_order() {
        let d = draft_of(None);
        assert_eq!(d.sections.len(), 8);
        assert!(d.sections.iter().all(|s| s.1));
    }
}
